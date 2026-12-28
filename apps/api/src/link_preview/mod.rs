//! Previews of the links people send: the title, image and player shown under
//! a message.
//!
//! The API asks the site, never the apps: whoever reads a message doesn't
//! show their address to a site someone else chose. For the same reason the
//! images are copied here (small, in WebP) instead of linked.
//!
//! A message is sent right away, with a preview still `loading`; a task then
//! asks the site (up to [`DEADLINE`]) and tells the channel with a
//! `message.updated`. The message keeps the preview it got. What a site
//! answered is used again for [`REUSE`], by any message with the same link;
//! the worker erases the previews no message uses.

mod html;
mod net;
mod sites;

use super::*;
use crate::entities::{file, link_preview, message};
use axum::extract::Query;
use image::{imageops::FilterType, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use reqwest::Url;
use sea_orm::{sea_query::Expr, ConnectionTrait, DbBackend, QuerySelect, Statement};
use std::{collections::HashMap, io::Cursor, net::SocketAddr};
use tokio::{sync::Semaphore, time::Instant};

/// Everything a site has to answer, images included.
const DEADLINE: std::time::Duration = std::time::Duration::from_secs(3);
/// How long an answer is used again.
const REUSE: Duration = Duration::hours(24);
/// The same for a site that gave nothing, or no image.
const REUSE_NONE: Duration = Duration::minutes(10);
/// Unused previews are erased after this. Longer than [`REUSE`], so one that
/// was just picked for a message is never erased.
const KEEP: Duration = Duration::hours(25);
/// A message still without its preview after this never gets one: the
/// instance that was asking stopped. The apps use the same time.
const LOST: Duration = Duration::seconds(15);

const MAX_URL: usize = 2048;
const IMAGE_SIDE: u32 = 960;
const ICON_SIDE: u32 = 64;
const QUALITY: f32 = 80.0;
/// A smaller image is a tracking pixel or a logo that would look blurred.
const MIN_SIDE: u32 = 50;
/// Limits of the decoded image: a tiny file can expand to gigabytes.
const MAX_SIDE: u32 = 8192;
const MAX_DECODED_BYTES: u64 = 96 * 1024 * 1024;
/// Images decoded at the same time, each up to [`MAX_DECODED_BYTES`].
static DECODING: Semaphore = Semaphore::const_new(2);
/// Links asked at the same time by this instance, each a few megabytes.
static FETCHING: Semaphore = Semaphore::const_new(16);

/// Pages that may show the player inside them, besides the origins in
/// `CORS_ORIGINS`: the desktop app on each system and in development.
const APP_ORIGINS: &[&str] = &[
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
    "http://localhost:1420",
    "http://127.0.0.1:1420",
];

/// Asks the sites (see [`net`]).
pub struct LinkPreviews(net::Client);

impl Default for LinkPreviews {
    fn default() -> Self {
        Self::with_hosts(HashMap::new())
    }
}

impl LinkPreviews {
    /// For the tests: these names lead to servers of the test, on any address
    /// and port, without HTTPS. Every other name and address is checked as in production,
    /// where nothing calls this.
    pub fn with_hosts(hosts: HashMap<String, SocketAddr>) -> Self {
        Self(net::Client::new(hosts))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Loading,
    /// Only the site's name and icon.
    None,
    Article,
    Video,
    Reel,
    Post,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Author {
    name: String,
    /// Without the `@`.
    handle: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Image {
    url: String,
    width: u32,
    height: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LinkPreview {
    url: String,
    site: String,
    kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image: Option<Image>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    author: Option<Author>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    published_at: Option<chrono::DateTime<Utc>>,
    /// In seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    duration: Option<u32>,
    /// Path of the page with the player (see [`embed`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    player: Option<String>,
}

impl LinkPreview {
    fn empty(url: &Url, kind: Kind) -> Self {
        Self {
            url: url.as_str().to_owned(),
            site: sites::Site::of(url).name(url),
            kind,
            title: None,
            description: None,
            image: None,
            icon: None,
            author: None,
            published_at: None,
            duration: None,
            player: None,
        }
    }

    /// The preview a message shows. `since` is when its link was written.
    pub(crate) fn of(
        url: &str,
        found: Option<&link_preview::Model>,
        since: chrono::DateTime<Utc>,
    ) -> Option<Self> {
        if let Some(found) = found {
            let mut preview: Self = serde_json::from_value(found.data.clone()).ok()?;
            // The same page may have been asked with another `#part`.
            preview.url = url.to_owned();
            return Some(preview);
        }
        let kind = if Utc::now() - since < LOST {
            Kind::Loading
        } else {
            Kind::None
        };
        Some(Self::empty(&Url::parse(url).ok()?, kind))
    }
}

fn player(provider: &str, id: &str) -> String {
    format!("/api/embed/{provider}/{id}")
}

/// An address the API may ask for, as it is stored.
fn parse_link(value: &str) -> Option<Url> {
    if value.len() > MAX_URL {
        return None;
    }
    let url = Url::parse(value).ok()?;
    (net::allowed(&url) && url.as_str().len() <= MAX_URL).then_some(url)
}

/// The text with the code taken out, as the apps show it.
fn without_code(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find("```") {
        let Some(end) = rest[start + 3..].find("```") else {
            break;
        };
        out.push_str(&rest[..start]);
        out.push('\n');
        rest = &rest[start + 3 + end + 3..];
    }
    out.push_str(rest);
    let mut text = String::with_capacity(out.len());
    for line in out.split('\n') {
        let mut rest = line;
        while let Some(start) = rest.find('`') {
            let Some(end) = rest[start + 1..].find('`') else {
                break;
            };
            text.push_str(&rest[..start]);
            text.push(' ');
            rest = &rest[start + 1 + end + 1..];
        }
        text.push_str(rest);
        text.push('\n');
    }
    text
}

/// Drops what ends the sentence or the formatting rather than the link.
fn trim_link(mut link: &str) -> &str {
    loop {
        let unbalanced =
            link.ends_with(')') && link.matches('(').count() < link.matches(')').count();
        if unbalanced || link.ends_with(['.', ',', '!', '?', ';', ':', '\'', '"', '*', '~']) {
            link = &link[..link.len() - 1];
        } else {
            return link;
        }
    }
}

/// The link a message shows a preview of: the first one, outside code, that
/// is not an invite to this noxxie (the apps show those their own way).
pub(crate) fn link_of(web_url: &str, content: &str) -> Option<String> {
    let site = Url::parse(web_url).ok();
    let text = without_code(content);
    let mut rest = text.as_str();
    while let Some(at) = rest.find("http") {
        rest = &rest[at..];
        if !rest.starts_with("http://") && !rest.starts_with("https://") {
            rest = &rest[4..];
            continue;
        }
        let end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>'))
            .unwrap_or(rest.len());
        let link = parse_link(trim_link(&rest[..end]));
        rest = &rest[end..];
        let Some(link) = link else {
            continue;
        };
        let invite = site.as_ref().is_some_and(|s| s.origin() == link.origin())
            && link.path() == "/"
            && link.query_pairs().any(|(key, _)| key == "invite");
        if !invite {
            return Some(link.into());
        }
    }
    None
}

/// The formats decoded here, from the bytes and not from what the site says.
fn image_format(bytes: &[u8]) -> Option<ImageFormat> {
    files::check("preview", bytes).ok()?;
    image::guess_format(bytes).ok().filter(|format| {
        matches!(
            format,
            ImageFormat::Png
                | ImageFormat::Jpeg
                | ImageFormat::WebP
                | ImageFormat::Gif
                | ImageFormat::Ico
        )
    })
}

struct Picture {
    webp: Vec<u8>,
    width: u32,
    height: u32,
}

/// The image upright, within `side` pixels, in WebP and without metadata.
fn convert(bytes: &[u8], side: u32, min: u32) -> Option<Picture> {
    let format = image_format(bytes)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    // Not every decoder applies the limit by itself.
    if decoder.total_bytes() > MAX_DECODED_BYTES {
        return None;
    }
    let orientation = decoder.orientation().ok()?;
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    if image.width().min(image.height()) < min {
        return None;
    }
    if image.width().max(image.height()) > side {
        image = image.resize(side, side, FilterType::Triangle);
    }
    let image = image.into_rgba8();
    let (width, height) = image.dimensions();
    let webp = webp::Encoder::from_rgba(image.as_raw(), width, height)
        .encode_simple(false, QUALITY)
        .ok()?
        .to_vec();
    Some(Picture {
        webp,
        width,
        height,
    })
}

async fn picture(bytes: Option<Vec<u8>>, side: u32, min: u32, until: Instant) -> Option<Picture> {
    let bytes = bytes?;
    let work = async {
        let permit = DECODING.acquire().await.ok()?;
        // The permit goes along: a decoding that was given up still runs.
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            convert(&bytes, side, min)
        })
        .await
        .ok()?
    };
    tokio::time::timeout_at(until, work).await.ok()?
}

/// Keeps an image of a preview; it belongs to no one.
async fn keep(state: &AppState, name: &str, picture: &Picture) -> Option<file::Model> {
    match files::store(state, name, Some("image/webp"), &picture.webp).await {
        Ok(file) => Some(file),
        Err(error) => {
            tracing::warn!(error = %error.1, "Não foi possível guardar a imagem da prévia");
            None
        }
    }
}

/// What was already asked about this link, if it is recent.
async fn recent(db: &DatabaseConnection, key: &str) -> ApiResult<Option<link_preview::Model>> {
    let found = link_preview::Entity::find()
        .filter(link_preview::Column::Url.eq(key))
        .order_by_desc(link_preview::Column::FetchedAt)
        .one(db)
        .await?;
    Ok(found.filter(|row| {
        // A page whose image didn't arrive in time may also do better.
        let reuse = match row.data["kind"].as_str() {
            Some("post") => REUSE,
            Some("none") | None => REUSE_NONE,
            _ if row.image_id.is_none() => REUSE_NONE,
            _ => REUSE,
        };
        Utc::now() - row.fetched_at < reuse
    }))
}

/// The address without its `#part`, which the site never sees.
fn key(url: &Url) -> Url {
    let mut key = url.clone();
    key.set_fragment(None);
    key
}

/// Asks the site and keeps the answer.
async fn fetch(state: &AppState, url: &Url) -> ApiResult<link_preview::Model> {
    let until = Instant::now() + DEADLINE;
    let mut found = match tokio::time::timeout_at(until, FETCHING.acquire()).await {
        Ok(Ok(_permit)) => sites::fetch(&state.link_previews.0, url, until).await,
        _ => sites::Found {
            preview: LinkPreview::empty(url, Kind::None),
            image: None,
            icon: None,
        },
    };
    // What nobody could write in a message doesn't come in through a link.
    let texts = [&found.preview.title, &found.preview.description];
    let author = found.preview.author.as_ref().map(|a| &a.name);
    if texts
        .into_iter()
        .flatten()
        .chain(author)
        .any(|text| content_filter::check(text).is_err())
    {
        found.preview = LinkPreview::empty(url, Kind::None);
        found.image = None;
    }
    let (image, icon) = tokio::join!(
        picture(found.image, IMAGE_SIDE, MIN_SIDE, until),
        picture(found.icon, ICON_SIDE, 1, until)
    );
    let mut preview = found.preview;
    let mut image_id = None;
    if let Some(picture) = image {
        if let Some(file) = keep(state, "preview.webp", &picture).await {
            image_id = Some(file.id);
            preview.image = Some(Image {
                url: files::url(file.id, &file.name),
                width: picture.width,
                height: picture.height,
            });
        }
    }
    let mut icon_id = None;
    if let Some(picture) = icon {
        if let Some(file) = keep(state, "icon.webp", &picture).await {
            icon_id = Some(file.id);
            preview.icon = Some(files::url(file.id, &file.name));
        }
    }
    // A direct link to an image that could not be read.
    if preview.kind == Kind::Article && preview.title.is_none() && preview.image.is_none() {
        preview.kind = Kind::None;
    }
    let saved = async {
        let row = link_preview::ActiveModel {
            id: Set(Uuid::new_v4()),
            url: Set(url.as_str().to_owned()),
            data: Set(serde_json::to_value(&preview).map_err(ApiError::internal)?),
            image_id: Set(image_id),
            icon_id: Set(icon_id),
            fetched_at: Set(Utc::now()),
        };
        Ok(row.insert(&state.db).await?)
    }
    .await;
    if saved.is_err() {
        for id in [image_id, icon_id].into_iter().flatten() {
            files::discard(state, id).await;
        }
    }
    saved
}

async fn load(state: &AppState, url: &Url) -> ApiResult<link_preview::Model> {
    let key = key(url);
    if let Some(row) = recent(&state.db, key.as_str()).await? {
        return Ok(row);
    }
    fetch(state, &key).await
}

/// The preview a new link can use without asking the site again.
pub(crate) async fn ready(db: &DatabaseConnection, url: &str) -> ApiResult<Option<Uuid>> {
    let Ok(url) = Url::parse(url) else {
        return Ok(None);
    };
    Ok(recent(db, key(&url).as_str()).await?.map(|row| row.id))
}

/// The previews of these messages.
pub(crate) async fn of_messages(
    db: &DatabaseConnection,
    rows: &[message::Model],
) -> ApiResult<HashMap<Uuid, link_preview::Model>> {
    let ids: Vec<Uuid> = rows.iter().filter_map(|m| m.link_preview_id).collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(link_preview::Entity::find()
        .filter(link_preview::Column::Id.is_in(ids))
        .all(db)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect())
}

/// Gets the preview of a message already sent and tells its channel. If this
/// instance stops meanwhile, the message shows only the link (see [`LOST`]).
pub(crate) fn complete(state: &AppState, channel: &channel::Model, message: &message::Model) {
    let (Some(url), None) = (message.link_url.clone(), message.link_preview_id) else {
        return;
    };
    let (state, channel, id) = (state.clone(), channel.clone(), message.id);
    tokio::spawn(async move {
        if let Err(error) = attach(&state, &channel, id, &url).await {
            tracing::warn!(error = %error.1, "Não foi possível guardar a prévia do link");
        }
    });
}

async fn attach(state: &AppState, channel: &channel::Model, id: i64, link: &str) -> ApiResult<()> {
    let url = Url::parse(link).map_err(ApiError::internal)?;
    let preview = load(state, &url).await?;
    // Not if the link was changed, or the message removed, in the meantime.
    let updated = message::Entity::update_many()
        .col_expr(message::Column::LinkPreviewId, Expr::value(preview.id))
        .filter(message::Column::Id.eq(id))
        .filter(message::Column::LinkUrl.eq(link))
        .filter(message::Column::LinkPreviewId.is_null())
        .filter(message::Column::Moderated.is_null())
        .exec(&state.db)
        .await?;
    if updated.rows_affected == 0 {
        return Ok(());
    }
    let Some(message) = message::Entity::find_by_id(id).one(&state.db).await? else {
        return Ok(());
    };
    let view = messages::view_one(&state.db, message).await?;
    forward::publish(
        state,
        channel,
        &view,
        serde_json::json!({ "type": "message.updated", "message": view }),
    )
    .await
}

#[derive(Deserialize)]
pub(crate) struct Draft {
    #[serde(default)]
    url: String,
}

/// `GET /link-preview?url=`: the preview of a link still being written.
pub(crate) async fn draft(
    State(state): State<AppState>,
    Query(input): Query<Draft>,
) -> ApiResult<Json<LinkPreview>> {
    let url = parse_link(input.url.trim())
        .ok_or_else(|| ApiError::bad("Informe um link http ou https válido."))?;
    let link = url.as_str().to_owned();
    // Goes on if the person gives up, so no image is left behind.
    let row = tokio::spawn(async move { load(&state, &url).await })
        .await
        .map_err(ApiError::internal)??;
    LinkPreview::of(&link, Some(&row), Utc::now())
        .map(Json)
        .ok_or_else(|| ApiError::internal("prévia ilegível"))
}

/// Who may show the player inside a page.
pub(crate) fn frame_ancestors(origins: &[HeaderValue]) -> String {
    let mut all = vec!["'self'"];
    let configured = origins.iter().filter_map(|origin| origin.to_str().ok());
    for origin in configured.chain(APP_ORIGINS.iter().copied()) {
        if !all.contains(&origin) {
            all.push(origin);
        }
    }
    all.join(" ")
}

/// `GET /embed/{provider}/{id}`: a page with only the site's player. YouTube
/// refuses to play inside pages without an HTTP(S) address, such as those of
/// the desktop app (`tauri://`) and of a WebView; inside this one it plays.
pub(crate) async fn embed(
    Path((provider, id)): Path<(String, String)>,
    ancestors: Arc<str>,
) -> ApiResult<Response> {
    // Only letters, digits, `-` and `_`: safe to write in the page.
    if !sites::valid_id(&provider, &id) {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "Vídeo não encontrado.".into(),
        ));
    }
    let (source, site) = match provider.as_str() {
        "youtube" => (
            format!(
                "https://www.youtube-nocookie.com/embed/{id}?autoplay=1&amp;playsinline=1&amp;rel=0"
            ),
            "https://www.youtube-nocookie.com https://www.youtube.com",
        ),
        _ => (
            format!("https://www.instagram.com/p/{id}/embed/"),
            "https://www.instagram.com",
        ),
    };
    let page = format!(
        r#"<!DOCTYPE html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<meta name="robots" content="noindex">
<title>Vídeo</title>
<style>html,body{{margin:0;height:100%;background:#000;overflow:hidden}}iframe{{display:block;width:100%;height:100%;border:0}}</style>
</head>
<body><iframe src="{source}" title="Vídeo" allow="autoplay; encrypted-media; fullscreen; picture-in-picture" referrerpolicy="strict-origin-when-cross-origin" allowfullscreen></iframe></body>
</html>
"#
    );
    let policy = format!(
        "default-src 'none'; style-src 'unsafe-inline'; frame-src {site}; \
         frame-ancestors {ancestors}; base-uri 'none'; form-action 'none'"
    );
    let value = |v: &str| HeaderValue::from_str(v).map_err(ApiError::internal);
    let mut response = axum::response::Html(page).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_SECURITY_POLICY, value(&policy)?);
    headers.insert(
        header::REFERRER_POLICY,
        value("strict-origin-when-cross-origin")?,
    );
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, value("nosniff")?);
    headers.insert(header::CACHE_CONTROL, value("public, max-age=3600")?);
    Ok(response)
}

/// Erases, every hour, the previews no message uses. Only the worker does it.
pub fn spawn_cleanup(state: &AppState) {
    let state = state.clone();
    tokio::spawn(async move {
        let mut hourly = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            hourly.tick().await;
            if let Err(error) = clean(&state).await {
                tracing::warn!(%error, "Não foi possível apagar as prévias sem uso");
            }
        }
    });
}

/// Erases the previews older than [`KEEP`] that no message uses, with their
/// images. Returns how many.
pub async fn clean(state: &AppState) -> Result<usize, DbErr> {
    let mut total = 0;
    loop {
        // The rows go in one transaction and the bytes after it: stopping
        // midway never leaves a preview pointing to an image that is gone.
        let tx = state.db.begin().await?;
        let rows = tx
            .query_all(Statement::from_sql_and_values(
                DbBackend::Postgres,
                r#"DELETE FROM link_previews WHERE id IN (
                       SELECT p.id FROM link_previews p
                       WHERE p.fetched_at < $1 AND NOT EXISTS (
                           SELECT 1 FROM messages m WHERE m.link_preview_id = p.id)
                       LIMIT 200)
                   RETURNING image_id, icon_id"#,
                [(Utc::now() - KEEP).into()],
            ))
            .await?;
        if rows.is_empty() {
            return Ok(total);
        }
        let mut ids: Vec<Uuid> = Vec::new();
        for row in &rows {
            for column in ["image_id", "icon_id"] {
                ids.extend(row.try_get::<Option<Uuid>>("", column)?);
            }
        }
        let stored = file::Entity::find()
            .filter(file::Column::Id.is_in(ids.clone()))
            .lock_exclusive()
            .all(&tx)
            .await?;
        file::Entity::delete_many()
            .filter(file::Column::Id.is_in(ids))
            .exec(&tx)
            .await?;
        tx.commit().await?;
        for file in stored {
            files::erase(state, file.id, &file.storage).await;
        }
        total += rows.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEB: &str = "https://noxxie.example";

    #[test]
    fn finds_the_first_link() {
        let link = |text: &str| link_of(WEB, text);
        let found = |url: &str| Some(url.to_owned());
        assert_eq!(link("sem link"), None);
        assert_eq!(link("veja https://a.com/x."), found("https://a.com/x"));
        assert_eq!(link("(https://a.com/x_(y))"), found("https://a.com/x_(y)"));
        assert_eq!(link("**https://a.com/x**"), found("https://a.com/x"));
        assert_eq!(link("<https://a.com/x>"), found("https://a.com/x"));
        assert_eq!(
            link("http https://a.com e https://b.com"),
            found("https://a.com/")
        );
        assert_eq!(link("https://a.com/ç#p"), found("https://a.com/%C3%A7#p"));
        // Code shows as it was written.
        assert_eq!(
            link("`https://a.com` https://b.com"),
            found("https://b.com/")
        );
        assert_eq!(link("```\nhttps://a.com\n```"), None);
        assert_eq!(link("```sem fim https://a.com"), found("https://a.com/"));
        // Invites have their own card.
        assert_eq!(link("https://noxxie.example/?invite=abc"), None);
        assert_eq!(
            link("https://noxxie.example/?invite=abc https://b.com"),
            found("https://b.com/")
        );
        assert_eq!(
            link("https://outro.example/?invite=abc"),
            found("https://outro.example/?invite=abc")
        );
        // What the API would never ask for.
        assert_eq!(link("http://localhost:3000 http://10.0.0.1/"), None);
        assert_eq!(link("https://ana:senha@a.com/"), None);
        assert_eq!(
            link(&format!("https://a.com/{}", "a".repeat(MAX_URL))),
            None
        );
    }

    #[test]
    fn a_preview_that_never_came_is_none() {
        let kind = |age| {
            LinkPreview::of("https://www.a.com/x", None, Utc::now() - age)
                .map(|p| (p.kind, p.site))
                .unwrap()
        };
        assert_eq!(kind(Duration::seconds(1)), (Kind::Loading, "a.com".into()));
        assert_eq!(kind(Duration::seconds(16)), (Kind::None, "a.com".into()));
    }

    #[test]
    fn images_are_reduced() {
        let png = |width, height| {
            let mut out = Cursor::new(Vec::new());
            DynamicImage::new_rgb8(width, height)
                .write_to(&mut out, ImageFormat::Png)
                .unwrap();
            out.into_inner()
        };
        let picture = convert(&png(1920, 1080), IMAGE_SIDE, MIN_SIDE).unwrap();
        assert_eq!((picture.width, picture.height), (960, 540));
        assert_eq!(image_format(&picture.webp), Some(ImageFormat::WebP));
        let small = convert(&png(100, 60), IMAGE_SIDE, MIN_SIDE).unwrap();
        assert_eq!((small.width, small.height), (100, 60));
        assert!(convert(&png(1, 1), IMAGE_SIDE, MIN_SIDE).is_none());
        assert!(convert(&png(MAX_SIDE + 1, 60), IMAGE_SIDE, MIN_SIDE).is_none());
        assert!(convert(b"<html>", IMAGE_SIDE, MIN_SIDE).is_none());
        assert!(convert(&png(100, 60)[..60], IMAGE_SIDE, MIN_SIDE).is_none());
    }

    #[test]
    fn the_apps_can_frame_the_player() {
        let origins = [
            HeaderValue::from_static("https://noxxie.example"),
            HeaderValue::from_static("tauri://localhost"),
        ];
        assert_eq!(
            frame_ancestors(&origins),
            "'self' https://noxxie.example tauri://localhost http://tauri.localhost \
             https://tauri.localhost http://localhost:1420 http://127.0.0.1:1420"
        );
    }

    #[tokio::test]
    async fn the_player_page_only_takes_ids() {
        let page = |provider: &str, id: &str| {
            embed(Path((provider.into(), id.into())), Arc::from("'self'"))
        };
        let response = page("youtube", "dQw4w9WgXcQ").await.unwrap();
        let policy = response.headers()["content-security-policy"]
            .to_str()
            .unwrap();
        assert!(policy.contains("frame-src https://www.youtube-nocookie.com "));
        assert!(policy.contains("frame-ancestors 'self';"));
        assert!(page("instagram", "CUbHfhpswxt").await.is_ok());
        for (provider, id) in [
            ("youtube", "\"><script>x"),
            ("youtube", "curto"),
            ("vimeo", "dQw4w9WgXcQ"),
            ("instagram", "../../x"),
        ] {
            assert_eq!(
                page(provider, id).await.unwrap_err().0,
                StatusCode::NOT_FOUND
            );
        }
    }
}
