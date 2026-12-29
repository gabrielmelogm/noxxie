mod account;
mod activity;
mod admin;
pub mod app_links;
pub mod apple;
mod avatar;
mod blocks;
pub mod bucket_plan;
mod categories;
mod content_filter;
pub mod discord;
mod dms;
mod entities;
pub mod fcm;
mod files;
mod forward;
mod friends;
pub mod google;
mod invites;
pub mod klipy;
pub mod link_preview;
mod members;
mod messages;
pub mod migration;
mod moderation;
mod mutes;
pub mod observability;
mod overview;
pub mod plans;
mod presence;
mod privacy;
mod profile;
pub mod push;
pub mod rate_limit;
mod reads;
mod realtime;
mod releases;
mod reports;
mod roles;
mod search;
mod servers;
mod shared;
pub mod storage;
mod terms;
pub mod turn;
mod voice;

use axum::{
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{header, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Extension, Json, Router,
};
use chrono::{Duration, Utc};
use entities::{channel, invite, member, server, session, user};
use invites::InviteView;
use sea_orm::{
    sea_query::OnConflict, ActiveModelTrait, ColumnTrait, DatabaseConnection, DbErr, EntityTrait,
    QueryFilter, QueryOrder, Set, SqlErr, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tower_http::{cors::CorsLayer, trace::TraceLayer};
use uuid::Uuid;

#[derive(Clone)]
pub struct AppState {
    pub db: DatabaseConnection,
    pub web_url: String,
    google: Arc<google::GoogleConfig>,
    http: reqwest::Client,
    realtime: Arc<realtime::Realtime>,
    /// Present when several instances share their state (see [`shared`]).
    shared: Option<shared::Shared>,
    /// Present when the Discord integration is configured.
    discord: Option<Arc<discord::Discord>>,
    /// Present when Cloudflare's managed TURN is configured.
    turn: Option<Arc<turn::CloudflareTurn>>,
    /// Present when Sign in with Apple is configured (see [`apple`]).
    apple: Option<Arc<apple::Apple>>,
    /// Present when GIFs from Klipy are configured.
    klipy: Option<Arc<klipy::Klipy>>,
    /// Asks the sites for the previews of links (see [`link_preview`]).
    link_previews: Arc<link_preview::LinkPreviews>,
    /// Where stored files live (see [`files`]) without a bucket, and files
    /// kept before it existed.
    uploads: std::path::PathBuf,
    /// Present when the S3 bucket for files is configured.
    bucket: Option<Arc<storage::Bucket>>,
    /// Present when the size of the bucket's plan can be read (see
    /// [`bucket_plan`]).
    bucket_plan: Option<Arc<bucket_plan::BucketPlan>>,
    /// Present when the release workflow may announce new app versions
    /// (see [`releases`]).
    release_token: Option<Arc<str>>,
    /// Present when request limits are on (see [`rate_limit`]).
    limits: Option<Arc<rate_limit::Limiter>>,
    /// Present when push notifications to the iPhone app are configured
    /// (see [`push`]).
    apns: Option<Arc<push::Apns>>,
    /// E-mail addresses (lowercase) of the people who may use the admin tab
    /// (see [`admin`]).
    admins: Arc<std::collections::HashSet<String>>,
    /// Present when push notifications to the Android app are configured
    /// (see [`fcm`]).
    fcm: Option<Arc<fcm::Fcm>>,
    /// Voice room arrivals pushed moments ago.
    arrivals: Arc<push::Arrivals>,
    /// Present when links to this site may open in the Android app (see
    /// [`app_links`]).
    app_links: Option<Arc<serde_json::Value>>,
    /// Creating content waits for the terms to be accepted (see [`terms`]).
    require_terms: bool,
}

impl AppState {
    pub fn new(db: DatabaseConnection, web_url: String, google: google::GoogleConfig) -> Self {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("HTTP client");
        Self {
            db,
            web_url,
            google: Arc::new(google),
            http,
            realtime: Arc::new(realtime::Realtime::local(realtime::Hub::new())),
            shared: None,
            discord: None,
            turn: None,
            apple: None,
            klipy: None,
            link_previews: Arc::default(),
            uploads: std::env::temp_dir().join("noxxie-files"),
            bucket: None,
            bucket_plan: None,
            release_token: None,
            limits: None,
            apns: None,
            admins: Arc::default(),
            fcm: None,
            arrivals: Default::default(),
            app_links: None,
            require_terms: false,
        }
    }

    /// Closes every realtime connection with 1012 (Service Restart), without
    /// telling anyone that people left the calls or went offline, and waits
    /// up to `limit` for them to end. The apps reconnect to the next process
    /// (the deploy already points Caddy at it) and resume their calls there.
    pub async fn shutdown_realtime(&self, limit: std::time::Duration) {
        self.realtime.drain().await;
        let start = std::time::Instant::now();
        while self.realtime.sockets() > 0 && start.elapsed() < limit {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }

    /// Limits how often each client may call the costly routes.
    /// Loads the secrets kept in the database (see `ServerSecrets` in
    /// [`migration`]), so that what they sign holds across restarts and
    /// instances. Without it each process uses keys of its own.
    pub async fn with_stored_secrets(mut self) -> Result<Self, DbErr> {
        let key = realtime::stored_resume_key(&self.db).await?;
        self.realtime = Arc::new(realtime::Realtime::local(realtime::Hub::with_resume_key(
            key,
        )));
        Ok(self)
    }

    /// Shares the realtime state, the request limits and the sign-ins in
    /// progress with the other instances through this Redis. Call it after
    /// [`Self::with_stored_secrets`] and before the features that use it.
    pub async fn with_redis(mut self, url: &str) -> Result<Self, String> {
        let client = redis::Client::open(url).map_err(|e| e.to_string())?;
        self.shared = Some(shared::Shared::connect(&client).await?);
        let key = realtime::stored_resume_key(&self.db)
            .await
            .map_err(|e| e.to_string())?;
        self.realtime = realtime::Realtime::clustered(realtime::Hub::with_resume_key(key), client);
        // Whoever was connected only to an instance that died is offline now.
        let state = self.clone();
        tokio::spawn(async move {
            let mut offline = state.realtime.went_offline();
            loop {
                match offline.recv().await {
                    Ok(user) => {
                        if let Err(error) = presence::announce(&state, user).await {
                            tracing::warn!(error = %error.1, "Não foi possível avisar a presença");
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => return,
                }
            }
        });
        Ok(self)
    }

    /// Whether this instance can receive traffic.
    pub fn healthy(&self) -> bool {
        self.realtime.healthy()
    }

    /// Waits for the last events to reach the other instances, before exiting.
    pub async fn flush(&self) {
        self.realtime.flush().await;
    }

    pub fn with_rate_limits(mut self) -> Self {
        self.limits = Some(Arc::new(rate_limit::Limiter::new(self.shared.clone())));
        self
    }

    /// Lets `POST /api/releases/notify` with this bearer token announce a new
    /// desktop version to every open app.
    pub fn with_release_token(mut self, token: impl Into<String>) -> Self {
        let token = token.into();
        self.release_token = (!token.trim().is_empty()).then(|| Arc::from(token.trim()));
        self
    }

    /// Refuses to create content until the person accepts the terms.
    pub fn with_required_terms(mut self) -> Self {
        self.require_terms = true;
        self
    }

    /// Lets these accounts (a comma-separated list of e-mail addresses, in
    /// any case) use the admin tab: plan limits and who is Pro.
    pub fn with_admins(mut self, emails: &str) -> Self {
        self.admins = Arc::new(
            emails
                .split(',')
                .map(|email| email.trim().to_lowercase())
                .filter(|email| !email.is_empty())
                .collect(),
        );
        self
    }

    /// Whether this e-mail address belongs to an admin.
    fn is_admin(&self, email: &str) -> bool {
        self.admins.contains(&email.trim().to_lowercase())
    }

    /// Offers Sign in with Apple to the iPhone app.
    pub fn with_apple(mut self, apple: apple::Apple) -> Self {
        self.apple = Some(Arc::new(apple));
        self
    }

    /// Keeps new files in this S3 bucket instead of the uploads directory.
    pub fn with_bucket(mut self, config: storage::BucketConfig) -> Self {
        self.bucket = Some(Arc::new(storage::Bucket::new(config, self.http.clone())));
        self
    }

    /// Shows the size of the bucket's plan in the admin tab.
    pub fn with_bucket_plan(mut self, plan: bucket_plan::BucketPlan) -> Self {
        self.bucket_plan = Some(Arc::new(plan));
        self
    }

    /// Directory for stored files; it must persist across restarts.
    pub fn with_uploads(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.uploads = dir.into();
        self
    }

    /// Enables the Discord integration (bot, imports and activity).
    pub fn with_discord(mut self, config: discord::DiscordConfig) -> Self {
        self.discord = Some(Arc::new(discord::Discord::new(
            config,
            self.http.clone(),
            self.shared.clone(),
        )));
        self
    }

    /// Serves TURN relays from Cloudflare Realtime on `/voice/config`.
    pub fn with_cloudflare_turn(mut self, config: turn::CloudflareTurnConfig) -> Self {
        self.turn = Some(Arc::new(turn::CloudflareTurn::new(
            config,
            self.http.clone(),
        )));
        self
    }

    /// Pushes notifications to the iPhone app through APNs.
    pub fn with_apns(mut self, apns: push::Apns) -> Self {
        self.apns = Some(Arc::new(apns));
        self
    }

    /// Pushes notifications to the Android app through Firebase.
    pub fn with_fcm(mut self, fcm: fcm::Fcm) -> Self {
        self.fcm = Some(Arc::new(fcm));
        self
    }

    /// Lets the Android app signed with these certificates open this site's
    /// links (invites).
    pub fn with_app_links(mut self, statements: serde_json::Value) -> Self {
        self.app_links = Some(Arc::new(statements));
        self
    }

    /// Asks for link previews through another client; for the tests.
    pub fn with_link_previews(mut self, previews: link_preview::LinkPreviews) -> Self {
        self.link_previews = Arc::new(previews);
        self
    }

    /// Serves GIF search and trending from Klipy on `/gifs`.
    pub fn with_klipy(mut self, config: klipy::KlipyConfig) -> Self {
        self.klipy = Some(Arc::new(klipy::Klipy::new(config, self.http.clone())));
        self
    }
}

pub fn router(state: AppState, origins: Vec<HeaderValue>) -> Router {
    let ws_origins = Arc::new(origins.clone());
    let ancestors: Arc<str> = link_preview::frame_ancestors(&origins).into();
    // Applied inside each router's `route_layer`, so it sees the matched route
    // and, on protected routes, the signed-in user.
    let limited = |router: Router<AppState>| match &state.limits {
        Some(limiter) => router.route_layer(middleware::from_fn_with_state(
            limiter.clone(),
            rate_limit::limit,
        )),
        None => router,
    };
    let protected = Router::new()
        .route(
            "/me",
            get(me).patch(profile::update).delete(account::remove),
        )
        .route(
            "/me/avatar",
            axum::routing::put(avatar::upload)
                .delete(avatar::remove)
                .layer(DefaultBodyLimit::max(avatar::MAX_BYTES)),
        )
        .route("/me/terms", post(terms::accept))
        .route("/me/export", get(account::export))
        .route("/me/timeouts", get(moderation::timeouts::mine))
        .route(
            "/servers/{id}/filter",
            get(moderation::filter::get)
                .put(moderation::filter::save)
                .layer(DefaultBodyLimit::max(moderation::filter::MAX_BYTES)),
        )
        .route(
            "/servers/{id}/filter/test",
            post(moderation::filter::test)
                .layer(DefaultBodyLimit::max(moderation::filter::MAX_BYTES)),
        )
        .route("/servers/{id}/timeouts", get(moderation::timeouts::list))
        .route(
            "/servers/{id}/timeouts/{user}",
            axum::routing::put(moderation::timeouts::give).delete(moderation::timeouts::lift),
        )
        .route("/me/pro/trial", post(admin::start_trial))
        .route("/config", get(admin::config))
        .route("/admin/overview", get(overview::overview))
        .route("/admin/config", get(admin::get_config))
        .route("/admin/config/plans", axum::routing::put(admin::save_plans))
        .route(
            "/admin/config/pricing",
            axum::routing::put(admin::save_pricing),
        )
        .route("/admin/users", get(admin::users))
        .route(
            "/admin/users/{id}/pro",
            axum::routing::put(admin::grant_pro).delete(admin::revoke_pro),
        )
        .route(
            "/admin/users/{id}/suspension",
            axum::routing::put(reports::suspension).delete(reports::suspension),
        )
        .route("/admin/reports", get(reports::list))
        .route("/admin/reports/{id}/resolve", post(reports::resolve))
        .route("/admin/reports/{id}/reopen", post(reports::reopen))
        .route("/users/{id}/report", post(reports::report_user))
        .route(
            "/channels/{id}/messages/{message}/report",
            post(reports::report_message),
        )
        .route("/search", get(search::search))
        .route("/auth/logout", post(logout))
        .route("/servers", get(list_servers).post(create_server))
        .route("/servers/{id}/invite", get(invites::share))
        .route(
            "/servers/{id}/invites",
            get(invites::list).post(invites::create),
        )
        .route(
            "/servers/{id}/invites/{code}",
            axum::routing::delete(invites::revoke),
        )
        .route(
            "/servers/{id}",
            axum::routing::patch(servers::update).delete(servers::remove),
        )
        .route("/servers/{id}/members", get(members::list))
        .route("/servers/{id}/leave", axum::routing::post(servers::leave))
        .route(
            "/servers/{id}/members/{user}/roles/{role}",
            axum::routing::put(roles::assign).delete(roles::assign),
        )
        .route(
            "/servers/{id}/roles",
            get(roles::list).post(roles::create).put(roles::reorder),
        )
        .route(
            "/servers/{id}/roles/{role}",
            axum::routing::patch(roles::update).delete(roles::remove),
        )
        .route("/servers/{id}/bans", get(servers::bans))
        .route(
            "/servers/{id}/bans/{user}",
            axum::routing::put(servers::ban).delete(servers::unban),
        )
        .route(
            "/servers/{id}/channels",
            get(list_channels).post(create_channel),
        )
        .route(
            "/channels/{id}",
            axum::routing::patch(update_channel).delete(remove_channel),
        )
        .route(
            "/servers/{id}/categories",
            get(categories::list).post(categories::create),
        )
        .route("/servers/{id}/channels/move", post(categories::reorder))
        .route(
            "/categories/{id}",
            axum::routing::patch(categories::update).delete(categories::remove),
        )
        .route("/categories/{id}/access", get(categories::access))
        .route(
            "/categories/{id}/collapse",
            axum::routing::put(categories::collapse).delete(categories::collapse),
        )
        .route("/invites/{code}", get(invites::preview))
        .route("/invites/{code}/join", post(join_invite))
        .route(
            "/channels/{id}/messages",
            get(messages::list).post(messages::send),
        )
        .route(
            "/channels/{id}/messages/{message}",
            axum::routing::patch(messages::edit).delete(messages::remove),
        )
        .route(
            "/channels/{id}/messages/{message}/reactions/{emoji}",
            axum::routing::put(messages::react).delete(messages::react),
        )
        .route(
            "/channels/{id}/messages/{message}/pin",
            axum::routing::put(messages::pin).delete(messages::pin),
        )
        .route(
            "/channels/{id}/messages/{message}/forward",
            post(forward::send),
        )
        .route("/channels/{id}/pins", get(messages::pins))
        .route(
            "/channels/{id}/voice/{user}",
            axum::routing::delete(voice::disconnect),
        )
        .route(
            "/channels/{id}/voice/{user}/mute",
            axum::routing::put(voice::mute).delete(voice::mute),
        )
        .route("/channels/{id}/voice/{user}/move", post(voice::move_member))
        .route(
            "/channels/{id}/table-mode",
            axum::routing::put(voice::table_mode).delete(voice::table_mode),
        )
        .route("/channels/{id}/read", post(reads::mark))
        .route(
            "/channels/{id}/access",
            get(privacy::get).put(privacy::update),
        )
        .route(
            "/channels/{id}/mute",
            axum::routing::put(mutes::mute).delete(mutes::unmute),
        )
        .route("/mutes", get(mutes::list))
        .route("/push/config", get(push::config))
        .route("/push/devices", axum::routing::put(push::register))
        .route(
            "/push/devices/{token}",
            axum::routing::delete(push::unregister),
        )
        .route("/reads", get(reads::list))
        .route("/dms", get(dms::list).post(dms::open))
        .route("/friends", get(friends::list))
        .route("/friends/requests", post(friends::request))
        .route("/friends/requests/{id}/accept", post(friends::accept))
        .route("/friends/{id}", axum::routing::delete(friends::remove))
        .route("/users/{id}/profile", get(friends::profile))
        .route("/blocks", get(blocks::list))
        .route(
            "/blocks/{id}",
            axum::routing::put(blocks::add).delete(blocks::remove),
        )
        .route(
            "/files",
            get(files::list)
                .post(files::upload)
                .layer(DefaultBodyLimit::max(files::MAX_FILE_BYTES as usize)),
        )
        .route("/files/{id}", axum::routing::delete(files::remove))
        .route("/voice/config", get(realtime::ice_config))
        .route("/gifs", get(klipy::list))
        .route("/link-preview", get(link_preview::draft))
        .route("/activities", get(activity::list))
        .route("/discord", get(discord::routes::status))
        .route("/discord/link", post(discord::routes::link_account))
        .route("/discord/consent", post(discord::routes::consent))
        .route("/discord/guilds", get(discord::routes::managed_guilds))
        .route(
            "/discord/guilds/{guild}/import",
            post(discord::routes::import_guild),
        )
        .route(
            "/discord/account",
            axum::routing::patch(discord::routes::update_account)
                .delete(discord::routes::unlink_account),
        )
        .route("/servers/{id}/discord", get(discord::routes::server))
        .route(
            "/servers/{id}/discord/install",
            post(discord::routes::install),
        )
        .route(
            "/servers/{id}/discord/guilds/{guild}",
            axum::routing::delete(discord::routes::unlink_guild),
        )
        .route(
            "/servers/{id}/discord/imports",
            post(discord::routes::create_import),
        )
        .route(
            "/discord/imports/{channel}/retry",
            post(discord::routes::retry_import),
        )
        .route(
            "/discord/imports/{channel}/finish",
            post(discord::routes::finish_import),
        );
    let protected = limited(protected.route_layer(middleware::from_fn_with_state(
        state.clone(),
        terms::require,
    )))
    .route_layer(middleware::from_fn_with_state(state.clone(), authenticate));
    let sign_in = limited(
        Router::new()
            .route("/auth/google", post(google_login))
            .route("/auth/apple", post(apple::login))
            .route("/auth/discord/start", post(discord::routes::login_start))
            .route("/auth/discord", post(discord::routes::login_finish)),
    );
    // Public routes limited per client IP.
    let public = limited(
        Router::new()
            .route(
                "/discord/callback",
                get(discord::routes::callback).post(discord::routes::confirm),
            )
            .route("/releases/notify", post(releases::notify))
            // The limits and the price of each plan, for the site's /pro page.
            .route("/plans", get(admin::config))
            // The bytes of an image instead of the redirect to the bucket, which has no CORS.
            .route("/files/{id}/{name}/raw", get(files::serve_raw))
            // The player of a link preview, shown inside the apps.
            .route(
                "/embed/{provider}/{id}",
                get(move |path| link_preview::embed(path, ancestors.clone())),
            )
            .route(
                "/realtime",
                get(move |state, headers, ws| {
                    realtime::upgrade(state, headers, ws, ws_origins.clone())
                }),
            ),
    );

    Router::new()
        .route("/.well-known/assetlinks.json", get(app_links::serve))
        .nest(
            "/api",
            Router::new()
                .route("/health", get(health))
                .route("/auth/google/config", get(google_config))
                .route("/auth/apple/config", get(apple::config))
                .route("/auth/discord/config", get(discord::routes::login_config))
                .merge(sign_in)
                .merge(public)
                .route("/files/{id}/{name}", get(files::serve))
                .merge(protected)
                .fallback(|| async {
                    ApiError(StatusCode::NOT_FOUND, "Rota não encontrada.".into())
                })
                .layer(middleware::map_response(generic_rejection)),
        )
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(
            CorsLayer::new()
                .allow_origin(origins)
                .allow_methods([
                    Method::GET,
                    Method::POST,
                    Method::PUT,
                    Method::PATCH,
                    Method::DELETE,
                ])
                .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION]),
        )
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

#[derive(Debug)]
struct ApiError(StatusCode, Refusal);

/// What an error tells the person and, for the few the apps act on, a code
/// with its details. It reads as its text.
#[derive(Debug)]
struct Refusal {
    text: String,
    code: Option<Box<(&'static str, serde_json::Value)>>,
}

impl Refusal {
    /// The JSON of the answer, with the text under `key`: `code` and the
    /// details (an object) only when there are any.
    fn json(&self, key: &str) -> serde_json::Value {
        let mut body = serde_json::Map::new();
        if let Some((code, details)) = self.code.as_deref() {
            if let Some(details) = details.as_object() {
                body.extend(details.clone());
            }
            body.insert("code".into(), (*code).into());
        }
        body.insert(key.into(), self.text.clone().into());
        body.into()
    }
}

impl From<String> for Refusal {
    fn from(text: String) -> Self {
        Self { text, code: None }
    }
}

impl From<&str> for Refusal {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

impl PartialEq<&str> for Refusal {
    fn eq(&self, other: &&str) -> bool {
        self.text == *other
    }
}

impl From<Refusal> for String {
    fn from(refusal: Refusal) -> Self {
        refusal.text
    }
}

impl std::ops::Deref for Refusal {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}
type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    fn bad(message: &str) -> Self {
        Self(StatusCode::BAD_REQUEST, message.into())
    }
    /// An error the apps tell apart by its code; `details` is an object.
    fn coded(
        status: StatusCode,
        message: String,
        code: &'static str,
        details: serde_json::Value,
    ) -> Self {
        Self(
            status,
            Refusal {
                text: message,
                code: Some(Box::new((code, details))),
            },
        )
    }
    fn unauthorized() -> Self {
        Self(
            StatusCode::UNAUTHORIZED,
            "Entre na sua conta para continuar.".into(),
        )
    }
    fn missing() -> Self {
        Self(
            StatusCode::NOT_FOUND,
            "Servidor ou convite não encontrado.".into(),
        )
    }
    fn internal(error: impl std::fmt::Display) -> Self {
        tracing::error!(%error, "Falha interna");
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Não foi possível concluir a operação.".into(),
        )
    }
}

impl From<DbErr> for ApiError {
    fn from(error: DbErr) -> Self {
        if matches!(error.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) {
            Self(
                StatusCode::CONFLICT,
                "Este e-mail ou nome de canal já está em uso.".into(),
            )
        } else {
            Self::internal(error)
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(self.1.json("error"))).into_response()
    }
}

/// Axum's own rejections (malformed JSON, path or query, body too large…)
/// answer in plain text with serde's message, which names fields and types.
/// They become the usual `{"error": …}`, and the detail stays in the log.
async fn generic_rejection(response: Response) -> Response {
    let status = response.status();
    let plain = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/plain"));
    if !plain || !status.is_client_error() {
        return response;
    }
    if let Ok(detail) = axum::body::to_bytes(response.into_body(), 4096).await {
        tracing::debug!(%status, detail = %String::from_utf8_lossy(&detail), "Requisição recusada");
    }
    let message = match status {
        StatusCode::PAYLOAD_TOO_LARGE => "O conteúdo enviado é grande demais.",
        StatusCode::UNSUPPORTED_MEDIA_TYPE => "Envie os dados em JSON.",
        _ => "Requisição inválida.",
    };
    ApiError(status, message.into()).into_response()
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UserView {
    pub id: Uuid,
    /// Never sent with the view, which goes to other people too: only the
    /// account itself sees it, through [`OwnUserView`].
    #[serde(skip)]
    pub email: String,
    /// Interface language; private like the e-mail address.
    #[serde(skip)]
    pub language: Option<String>,
    pub name: String,
    pub pronouns: String,
    pub bio: String,
    pub banner: String,
    /// Profile photo URL (from Google or Discord), or null to show initials.
    pub avatar: Option<String>,
    /// `google` or `discord`: the account the photo follows; `gif` for a GIF
    /// from Klipy; `upload` for a photo the person sent (see [`avatar`]).
    pub avatar_source: Option<String>,
    /// Still frame of a GIF avatar, for people who prefer reduced motion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_still: Option<String>,
    /// A GIF from Klipy over the banner color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub banner_gif: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub banner_still: Option<String>,
    /// Discord username of an author known only from imported messages.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discord: Option<String>,
    /// Author of messages whose account was deleted ("Usuário removido").
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
    /// The Pro badge: present only while the plan is active and the person
    /// chose to show it somewhere.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pro: bool,
    /// Where the badge shows; sent only with `pro`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pro_badge_in: Option<Vec<plans::ProBadgePlace>>,
    /// The plan in effect (private, through [`OwnUserView`]).
    #[serde(skip)]
    pub plan: plans::PlanName,
    #[serde(skip)]
    pub pro_until: Option<chrono::DateTime<Utc>>,
    #[serde(skip)]
    pub show_pro_badge: bool,
    /// When the Pro plan was granted (private).
    #[serde(skip)]
    pub pro_since: Option<chrono::DateTime<Utc>>,
    /// Where the person chose to show the badge, even while it is hidden
    /// (private).
    #[serde(skip)]
    pub badge_places: Vec<plans::ProBadgePlace>,
    /// How the Pro plan was granted (private).
    #[serde(skip)]
    pub pro_source: Option<plans::ProSource>,
    /// The version of the terms the person accepted (private).
    #[serde(skip)]
    pub terms_version: Option<String>,
    /// Closed the explanation of the table mode (private).
    #[serde(skip)]
    pub table_tip_hidden: bool,
}

impl UserView {
    /// The terms in force were not accepted yet.
    pub(crate) fn terms_pending(&self) -> bool {
        self.terms_version.as_deref() != Some(terms::VERSION)
    }

    /// Stands for a deleted account on the messages it left in servers.
    pub(crate) fn removed() -> Self {
        Self {
            id: Uuid::nil(),
            name: "Usuário removido".into(),
            banner: profile::DEFAULT_BANNER.into(),
            removed: true,
            ..Default::default()
        }
    }
}

impl From<user::Model> for UserView {
    fn from(user: user::Model) -> Self {
        let plan = plans::plan_of(&user);
        let badge_places = plans::ProBadgePlace::from_stored(&user.pro_badge_in);
        let pro = plan == plans::PlanName::Pro && user.show_pro_badge && !badge_places.is_empty();
        Self {
            id: user.id,
            email: user.email,
            language: user.language,
            name: user.name,
            pronouns: user.pronouns,
            bio: user.bio,
            banner: user.banner,
            avatar: user.avatar_url,
            avatar_source: user.avatar_source.filter(|s| s != avatar::NONE),
            avatar_still: user.avatar_still,
            banner_gif: user.banner_gif,
            banner_still: user.banner_still,
            discord: None,
            removed: false,
            pro,
            pro_badge_in: pro.then(|| badge_places.clone()),
            plan,
            pro_until: user.pro_until,
            show_pro_badge: user.show_pro_badge,
            pro_since: user.pro_since,
            pro_source: plans::ProSource::from_stored(user.pro_source.as_deref()),
            terms_version: user.terms_version,
            table_tip_hidden: user.table_tip_hidden,
            badge_places,
        }
    }
}

/// The signed-in user's own profile: the public view plus the e-mail
/// address, the plan and its limits.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OwnUserView {
    #[serde(flatten)]
    user: UserView,
    email: String,
    /// The space the photo the person sent takes; null for any other photo.
    avatar_bytes: Option<i64>,
    /// Interface language, or null to follow the operating system.
    language: Option<String>,
    plan: plans::PlanName,
    /// When the Pro plan ends; null without an end date or without Pro.
    pro_until: Option<chrono::DateTime<Utc>>,
    /// When the Pro plan was granted; null without Pro.
    pro_since: Option<chrono::DateTime<Utc>>,
    /// `beta` (free while the app is in beta) or `admin`; null without Pro.
    pro_source: Option<plans::ProSource>,
    show_pro_badge: bool,
    /// Where the badge shows, even while it is hidden.
    #[serde(rename = "proBadgeIn")]
    own_badge_in: Vec<plans::ProBadgePlace>,
    /// May use the admin tab (`ADMIN_EMAILS`).
    admin: bool,
    /// The limits of the plan in effect.
    limits: plans::PlanLimits,
    /// The app must show the acceptance screen for `terms_version`.
    terms_pending: bool,
    /// The version in force.
    terms_version: &'static str,
    /// Closed the explanation of the table mode, on any device.
    #[serde(rename = "tableTipHidden")]
    own_table_tip_hidden: bool,
}

impl OwnUserView {
    fn new(mut user: UserView, admin: bool, plans: &plans::Plans) -> Self {
        // The own `proBadgeIn` below always carries the places; the public
        // one would repeat the key.
        user.pro_badge_in = None;
        Self {
            email: user.email.clone(),
            avatar_bytes: None,
            language: user.language.clone(),
            plan: user.plan,
            pro_until: user.pro_until.filter(|_| user.plan == plans::PlanName::Pro),
            pro_since: user.pro_since.filter(|_| user.plan == plans::PlanName::Pro),
            pro_source: user
                .pro_source
                .filter(|_| user.plan == plans::PlanName::Pro),
            show_pro_badge: user.show_pro_badge,
            own_badge_in: user.badge_places.clone(),
            admin,
            limits: plans.limits(user.plan),
            terms_pending: user.terms_pending(),
            terms_version: terms::VERSION,
            own_table_tip_hidden: user.table_tip_hidden,
            user,
        }
    }

    /// Reads the plan limits from the remote configuration.
    pub(crate) async fn load(state: &AppState, user: UserView) -> ApiResult<Self> {
        let plans = plans::plans(&state.db).await?;
        let admin = state.is_admin(&user.email);
        let avatar_bytes = avatar::bytes(&state.db, &user).await?;
        Ok(Self {
            avatar_bytes,
            ..Self::new(user, admin, &plans)
        })
    }
}

fn user_name(name: &str) -> ApiResult<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.chars().count() > 32 || name.chars().any(char::is_control) {
        return Err(ApiError::bad("O nome deve ter entre 1 e 32 caracteres."));
    }
    content_filter::check(&name)?;
    Ok(name)
}

fn token_hash(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

/// Sessions end after this long without use; each use pushes it forward.
const SESSION_LIFETIME: Duration = Duration::days(30);

/// Slides the expiry of a session in use, writing at most once a day.
async fn renew(db: &DatabaseConnection, session: session::Model) -> ApiResult<()> {
    let expires_at = Utc::now() + SESSION_LIFETIME;
    if expires_at - session.expires_at >= Duration::days(1) {
        let mut active: session::ActiveModel = session.into();
        active.expires_at = Set(expires_at);
        active.update(db).await?;
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AuthView {
    user: OwnUserView,
    token: String,
    /// Signed in with Discord and not yet asked what the integration may use.
    discord_consent: bool,
}

async fn new_session(state: &AppState, user: UserView) -> ApiResult<Json<AuthView>> {
    let db = &state.db;
    let suspended = user::Entity::find_by_id(user.id)
        .filter(user::Column::SuspendedAt.is_not_null())
        .one(db)
        .await?;
    if suspended.is_some() {
        return Err(reports::suspended());
    }
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    session::ActiveModel {
        token_hash: Set(token_hash(&token)),
        user_id: Set(user.id),
        expires_at: Set(Utc::now() + SESSION_LIFETIME),
    }
    .insert(db)
    .await?;
    Ok(Json(AuthView {
        user: OwnUserView::load(state, user).await?,
        token,
        discord_consent: false,
    }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GoogleClientIds {
    desktop_client_id: Option<String>,
    web_client_id: Option<String>,
}

async fn google_config(State(state): State<AppState>) -> Json<GoogleClientIds> {
    Json(GoogleClientIds {
        desktop_client_id: state.google.desktop.as_ref().map(|c| c.id.clone()),
        web_client_id: state.google.web.as_ref().map(|c| c.id.clone()),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleLogin {
    code: String,
    code_verifier: String,
    redirect_uri: String,
    platform: google::Platform,
}

/// Display name for a new account: the Google name, or the e-mail's local part.
fn google_name(claims: &google::Claims) -> String {
    let local = claims.email.split('@').next().unwrap_or_default();
    [claims.name.as_deref().unwrap_or_default(), local]
        .into_iter()
        .map(|name| name.chars().take(32).collect::<String>())
        .find_map(|name| user_name(&name).ok())
        .unwrap_or_else(|| "Usuário".into())
}

async fn google_login(
    State(state): State<AppState>,
    Json(input): Json<GoogleLogin>,
) -> ApiResult<Json<AuthView>> {
    let client = match input.platform {
        google::Platform::Desktop => state.google.desktop.as_ref(),
        google::Platform::Web => state.google.web.as_ref(),
    }
    .ok_or_else(|| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "O login com Google não está configurado neste servidor.".into(),
        )
    })?;
    if !google::valid_redirect(input.platform, &input.redirect_uri)
        || input.code.is_empty()
        || input.code.len() > 512
        || !(43..=128).contains(&input.code_verifier.len())
    {
        return Err(ApiError::bad("Requisição de login inválida."));
    }
    let claims = google::exchange(
        &state.http,
        &state.google.token_url,
        client,
        &input.code,
        &input.code_verifier,
        &input.redirect_uri,
    )
    .await?;

    let existing = user::Entity::find()
        .filter(user::Column::GoogleSub.eq(&claims.sub))
        .one(&state.db)
        .await?;
    // The photo follows the Google account (refreshed on every sign-in)
    // unless the user chose another photo, or none.
    let follows_google =
        |user: &user::Model| matches!(user.avatar_source.as_deref(), None | Some("google"));
    let google_source = claims.picture.as_ref().map(|_| "google".to_owned());
    let user = match existing {
        Some(user) if follows_google(&user) && user.avatar_url != claims.picture => {
            let mut active: user::ActiveModel = user.into();
            active.avatar_url = Set(claims.picture.clone());
            active.avatar_source = Set(google_source.clone());
            active.update(&state.db).await?
        }
        Some(user) => user,
        None => match user::Entity::find()
            .filter(user::Column::Email.eq(&claims.email))
            .one(&state.db)
            .await?
        {
            // Accounts created before Google Sign-In (or with Discord) are
            // linked by verified e-mail.
            Some(user) if user.google_sub.is_none() => {
                let keep_photo = !follows_google(&user);
                let mut active: user::ActiveModel = user.into();
                active.google_sub = Set(Some(claims.sub.clone()));
                if !keep_photo {
                    active.avatar_url = Set(claims.picture.clone());
                    active.avatar_source = Set(google_source.clone());
                }
                active.update(&state.db).await?
            }
            Some(_) => {
                return Err(ApiError(
                    StatusCode::CONFLICT,
                    "Este e-mail já está ligado a outra conta Google.".into(),
                ))
            }
            None => {
                user::ActiveModel {
                    id: Set(Uuid::new_v4()),
                    email: Set(claims.email.clone()),
                    name: Set(google_name(&claims)),
                    pronouns: Set(String::new()),
                    bio: Set(String::new()),
                    banner: Set(profile::DEFAULT_BANNER.into()),
                    password_hash: Set(None),
                    google_sub: Set(Some(claims.sub.clone())),
                    avatar_url: Set(claims.picture.clone()),
                    avatar_source: Set(google_source),
                    created_at: Set(Utc::now()),
                    ..Default::default()
                }
                .insert(&state.db)
                .await?
            }
        },
    };
    new_session(&state, user.into()).await
}

#[derive(Clone)]
struct SessionHash(String);

async fn authenticate(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> ApiResult<Response> {
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .filter(|s| s.len() == 64)
        .ok_or_else(ApiError::unauthorized)?;
    let hash = token_hash(token);
    let session = session::Entity::find_by_id(hash.clone())
        .filter(session::Column::ExpiresAt.gt(Utc::now()))
        .one(&state.db)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    renew(&state.db, session.clone()).await?;
    let user = user::Entity::find_by_id(session.user_id)
        .one(&state.db)
        .await?
        .filter(|user| user.suspended_at.is_none())
        .ok_or_else(ApiError::unauthorized)?;
    request.extensions_mut().insert(UserView::from(user));
    request.extensions_mut().insert(SessionHash(hash));
    Ok(next.run(request).await)
}

async fn me(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
) -> ApiResult<Json<OwnUserView>> {
    Ok(Json(OwnUserView::load(&state, user).await?))
}

/// Answers 503 until the instance joined the others and while it shuts down.
async fn health(State(state): State<AppState>) -> Response {
    let (code, status) = match state.healthy() {
        true => (StatusCode::OK, "ok"),
        false => (StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
    };
    (code, Json(serde_json::json!({ "status": status }))).into_response()
}

/// What an instance that only runs background work serves.
pub fn worker_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .with_state(state)
}

async fn logout(
    State(state): State<AppState>,
    Extension(hash): Extension<SessionHash>,
) -> ApiResult<StatusCode> {
    session::Entity::delete_by_id(hash.0.clone())
        .exec(&state.db)
        .await?;
    state.realtime.revoke(&hash.0);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerView {
    id: Uuid,
    name: String,
    owner_id: Uuid,
    /// Icon URL (servers imported from Discord), or null for initials.
    icon: Option<String>,
    description: String,
    /// How many people are in the server. Only in the user's server list.
    #[serde(skip_serializing_if = "Option::is_none")]
    member_count: Option<u64>,
    /// How many of them have the app open. Only in the user's server list.
    #[serde(skip_serializing_if = "Option::is_none")]
    online_count: Option<u64>,
}
impl From<server::Model> for ServerView {
    fn from(s: server::Model) -> Self {
        Self {
            id: s.id,
            name: s.name,
            owner_id: s.owner_id,
            icon: s.icon_url,
            description: s.description,
            member_count: None,
            online_count: None,
        }
    }
}

async fn require_member(db: &DatabaseConnection, server_id: Uuid, user_id: Uuid) -> ApiResult<()> {
    if member::Entity::find_by_id((server_id, user_id))
        .one(db)
        .await?
        .is_none()
    {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Você não faz parte deste servidor.".into(),
        ));
    }
    Ok(())
}

async fn list_servers(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
) -> ApiResult<Json<Vec<ServerView>>> {
    let ids: Vec<_> = member::Entity::find()
        .filter(member::Column::UserId.eq(user.id))
        .all(&state.db)
        .await?
        .into_iter()
        .map(|m| m.server_id)
        .collect();
    let servers = server::Entity::find()
        .filter(server::Column::Id.is_in(ids))
        .order_by_asc(server::Column::CreatedAt)
        .order_by_asc(server::Column::Id)
        .all(&state.db)
        .await?;
    // Members and who of them is online, for the "Seus servidores" grid.
    use std::collections::{HashMap, HashSet};
    let memberships = member::Entity::find()
        .filter(member::Column::ServerId.is_in(servers.iter().map(|s| s.id)))
        .all(&state.db)
        .await?;
    let people: HashSet<Uuid> = memberships.iter().map(|m| m.user_id).collect();
    let online = state.realtime.online(&people);
    let mut counts: HashMap<Uuid, (u64, u64)> = HashMap::new();
    for membership in &memberships {
        let count = counts.entry(membership.server_id).or_default();
        count.0 += 1;
        if online.contains(&membership.user_id) {
            count.1 += 1;
        }
    }
    Ok(Json(
        servers
            .into_iter()
            .map(|s| {
                let (members, live) = counts.get(&s.id).copied().unwrap_or_default();
                ServerView {
                    member_count: Some(members),
                    online_count: Some(live),
                    ..ServerView::from(s)
                }
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
struct NameInput {
    name: String,
}

fn server_name(name: &str) -> ApiResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        return Err(ApiError::bad(
            "O nome do servidor deve ter entre 1 e 100 caracteres.",
        ));
    }
    content_filter::check(name)?;
    Ok(name.into())
}

fn channel_name(name: &str) -> ApiResult<String> {
    let name = name.trim().to_lowercase();
    if name.is_empty()
        || name.chars().count() > 64
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ApiError::bad(
            "Use de 1 a 64 letras, números, hífens ou sublinhados no canal.",
        ));
    }
    content_filter::check(&name)?;
    Ok(name)
}

async fn create_server(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Json(input): Json<NameInput>,
) -> ApiResult<(StatusCode, Json<InviteView>)> {
    let name = server_name(&input.name)?;
    let view = insert_server(&state, user.id, name, None).await?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// Creates a server owned by `owner`, with its invite.
async fn insert_server(
    state: &AppState,
    owner: Uuid,
    name: String,
    icon: Option<String>,
) -> ApiResult<InviteView> {
    let tx = state.db.begin().await?;
    let server = server::ActiveModel {
        id: Set(Uuid::new_v4()),
        name: Set(name),
        owner_id: Set(owner),
        created_at: Set(Utc::now()),
        icon_url: Set(icon),
        description: Set(String::new()),
    }
    .insert(&tx)
    .await?;
    roles::create_everyone(&tx, server.id).await?;
    member::ActiveModel {
        server_id: Set(server.id),
        user_id: Set(owner),
        joined_at: Set(Utc::now()),
        voice_muted: Set(false),
    }
    .insert(&tx)
    .await?;
    let invite = invites::insert(&tx, server.id, owner, invites::Limits::default()).await?;
    tx.commit().await?;
    Ok(invites::view(state, &invite, server))
}

async fn join_invite(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(code): Path<String>,
) -> ApiResult<Json<ServerView>> {
    let (invite, server) = invites::resolve(&state, &code).await?;
    if servers::banned(&state.db, server.id, user.id).await? {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Você foi banido deste servidor.".into(),
        ));
    }
    let member = member::ActiveModel {
        server_id: Set(server.id),
        user_id: Set(user.id),
        joined_at: Set(Utc::now()),
        voice_muted: Set(false),
    };
    let tx = state.db.begin().await?;
    let inserted = member::Entity::insert(member)
        .on_conflict(
            OnConflict::columns([member::Column::ServerId, member::Column::UserId])
                .do_nothing()
                .to_owned(),
        )
        .exec_without_returning(&tx)
        .await?;
    // Only someone new spends a use; members opening the link again don't.
    if inserted == 1 {
        invites::spend(&tx, invite.code).await?;
    }
    tx.commit().await?;
    if inserted == 1 {
        // Whoever has the server open sees the newcomer in its people list.
        if let Some(member) = member::Entity::find_by_id((server.id, user.id))
            .one(&state.db)
            .await?
        {
            let view = members::view(&state, &server, &member, user.clone(), Vec::new());
            state.realtime.publish_server(
                server.id,
                serde_json::json!({ "type": "member.joined", "serverId": server.id, "member": view }),
            );
        }
    }
    Ok(Json(server.into()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChannelView {
    id: Uuid,
    /// Null for direct message conversations.
    server_id: Option<Uuid>,
    name: String,
    #[serde(rename = "type")]
    kind: String,
    /// `discord` for channels imported from Discord.
    source: String,
    /// Still importing its Discord history: nobody can send messages yet.
    read_only: bool,
    /// Seen only by the owner and the roles and people chosen for it.
    private: bool,
    /// Its category, when the user sees it: in the channel list and when the
    /// channel is created. Absent in other events, where it did not change.
    #[serde(skip_serializing_if = "Option::is_none")]
    category_id: Option<Uuid>,
    /// The user silenced it: only in the user's own channel list.
    #[serde(skip_serializing_if = "Option::is_none")]
    mute: Option<mutes::MuteState>,
    /// Voice rooms: people sit at tables, and the other tables sound lower.
    table_mode: bool,
}
impl From<channel::Model> for ChannelView {
    fn from(c: channel::Model) -> Self {
        Self {
            id: c.id,
            server_id: c.server_id,
            name: c.name,
            kind: c.kind,
            source: c.source,
            read_only: false,
            private: c.private,
            category_id: None,
            mute: None,
            table_mode: c.table_mode,
        }
    }
}

async fn list_channels(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ChannelView>>> {
    require_member(&state.db, id, user.id).await?;
    // Private channels the user doesn't see are not there at all.
    let channels = categories::channels_for(&state.db, id, user.id).await?;
    let importing = discord::importing(&state.db, id).await?;
    let mut muted = mutes::of(&state.db, user.id, channels.iter().map(|c| c.id)).await?;
    Ok(Json(
        channels
            .into_iter()
            .map(|c| ChannelView {
                read_only: importing.contains(&c.id),
                mute: muted.remove(&c.id),
                category_id: c.category_id,
                ..c.into()
            })
            .collect(),
    ))
}

async fn create_channel(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
    Json(input): Json<ChannelInput>,
) -> ApiResult<(StatusCode, Json<ChannelView>)> {
    let (server, _) =
        roles::require(&state.db, id, user.id, roles::Permission::ManageChannels).await?;
    let name = channel_name(&input.name)?;
    let mut access = privacy::AccessInput {
        private: input.private,
        roles: input.roles,
        members: input.members,
    };
    // Whoever creates a private channel keeps seeing it.
    if access.private && server.owner_id != user.id && !access.members.contains(&user.id) {
        access.members.push(user.id);
    }
    let tx = state.db.begin().await?;
    // A private category's channels follow its access.
    let inherited = match input.category_id {
        Some(category) => categories::for_new_channel(&tx, id, category, user.id).await?,
        None => None,
    };
    let access = match inherited {
        Some(access) => access,
        None => privacy::validate(&tx, id, access).await?,
    };
    let channel = channel::ActiveModel {
        id: Set(Uuid::new_v4()),
        server_id: Set(Some(id)),
        name: Set(name),
        kind: Set(input.kind.as_str().into()),
        created_by: Set(Some(user.id)),
        created_at: Set(Utc::now()),
        source: Set("local".into()),
        private: Set(false),
        category_id: Set(input.category_id),
        ..Default::default()
    }
    .insert(&tx)
    .await?;
    if access.private {
        privacy::store(&tx, id, channel.id, &access).await?;
    }
    tx.commit().await?;
    let channel = channel::Model {
        private: access.private,
        ..channel
    };
    // Whoever sees the channel sees its category: it is public, or both have
    // the same access.
    let view = ChannelView {
        category_id: channel.category_id,
        ..channel.clone().into()
    };
    privacy::publish(
        &state,
        id,
        &channel,
        serde_json::json!({ "type": "channel.created", "channel": view }),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// A server's channel that whoever has Gerenciar canais may change, if they
/// see it.
async fn managed_channel(
    state: &AppState,
    id: Uuid,
    user: Uuid,
) -> ApiResult<(Uuid, channel::Model)> {
    let channel = channel::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(privacy::not_found)?;
    let server = server_of(&channel)?;
    roles::require(&state.db, server, user, roles::Permission::ManageChannels).await?;
    if !privacy::can_view(&state.db, &channel, user).await? {
        return Err(privacy::not_found());
    }
    Ok((server, channel))
}

#[derive(Deserialize)]
struct ChannelUpdate {
    name: String,
}

/// Renames a text or voice channel; everyone on the server sees it.
async fn update_channel(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
    Json(input): Json<ChannelUpdate>,
) -> ApiResult<Json<ChannelView>> {
    let (server, channel) = managed_channel(&state, id, user.id).await?;
    let name = channel_name(&input.name)?;
    let mut active: channel::ActiveModel = channel.into();
    active.name = Set(name);
    let channel = active.update(&state.db).await?;
    let importing = discord::importing(&state.db, server).await?;
    let view = ChannelView {
        read_only: importing.contains(&channel.id),
        ..channel.clone().into()
    };
    privacy::publish(
        &state,
        server,
        &channel,
        serde_json::json!({ "type": "channel.updated", "channel": view }),
    )
    .await?;
    Ok(Json(view))
}

/// Deletes a channel with its messages for everyone; its call ends.
async fn remove_channel(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let _access = state.realtime.access.write().await;
    let (server, channel) = managed_channel(&state, id, user.id).await?;
    // Only who saw a private channel hears it is gone.
    let audience = match privacy::audience(&state.db, &channel).await? {
        Some(audience) => audience,
        None => servers::member_ids(&state.db, server).await?,
    };
    // Messages, read marks, access lists, silences and Discord imports go
    // with it (ON DELETE CASCADE).
    channel::Entity::delete_by_id(channel.id)
        .exec(&state.db)
        .await?;
    // Every member, so unread badges of servers they aren't viewing go too.
    state.realtime.publish_users(
        &audience,
        serde_json::json!({ "type": "channel.deleted", "serverId": server, "channelId": channel.id }),
    );
    state.realtime.remove_channel(channel.id);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ChannelKind {
    #[default]
    Text,
    Voice,
}

impl ChannelKind {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Voice => "voice",
        }
    }
}

#[derive(Deserialize)]
struct ChannelInput {
    name: String,
    #[serde(default, rename = "type")]
    kind: ChannelKind,
    /// Seen only by the owner, `roles` and `members` (and its creator).
    #[serde(default)]
    private: bool,
    #[serde(default)]
    roles: Vec<Uuid>,
    #[serde(default)]
    members: Vec<Uuid>,
    /// The category it goes in, last. A private one decides who sees it,
    /// whatever is asked for here.
    #[serde(default, rename = "categoryId")]
    category_id: Option<Uuid>,
}

/// Channels that hold messages: text channels, direct messages and the room
/// chat of voice channels.
const MESSAGES: &str = "messages";

/// Whether an operation on channels of `kind` accepts a channel of `actual`.
fn kind_allows(kind: &str, actual: &str) -> bool {
    match kind {
        // Direct messages hold messages like text channels do.
        "text" => matches!(actual, "text" | "dm"),
        MESSAGES => matches!(actual, "text" | "dm" | "voice"),
        _ => kind == actual,
    }
}

/// A channel the user may use: a member of its server who sees it (private
/// channels answer `404` to everyone else), or a person of the conversation.
/// `kind` is a channel type, or [`MESSAGES`] for any channel with messages.
async fn require_channel(
    db: &DatabaseConnection,
    id: Uuid,
    user: Uuid,
    kind: &str,
) -> ApiResult<channel::Model> {
    let channel = channel::Entity::find_by_id(id)
        .one(db)
        .await?
        .ok_or_else(privacy::not_found)?;
    match channel.server_id {
        Some(server) => {
            require_member(db, server, user).await?;
            if !privacy::can_view(db, &channel, user).await? {
                return Err(privacy::not_found());
            }
        }
        None => {
            dms::require_participant(db, channel.id, user).await?;
        }
    }
    if !kind_allows(kind, &channel.kind) {
        return Err(ApiError::bad(
            "Este tipo de canal não suporta esta operação.",
        ));
    }
    Ok(channel)
}

/// The server of a channel that must belong to one (anything but a DM).
fn server_of(channel: &channel::Model) -> ApiResult<Uuid> {
    channel
        .server_id
        .ok_or_else(|| ApiError::bad("Este tipo de canal não suporta esta operação."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_own_view_carries_the_email() {
        let user = UserView {
            id: Uuid::nil(),
            email: "ana@example.com".into(),
            language: None,
            name: "Ana".into(),
            ..Default::default()
        };
        let public = serde_json::to_value(&user).unwrap();
        assert!(public.get("email").is_none(), "{public}");
        assert_eq!(public["name"], "Ana");
        let own = serde_json::to_value(OwnUserView::new(user, false, &Default::default())).unwrap();
        assert_eq!(own["email"], "ana@example.com");
        assert_eq!(own["name"], "Ana");
        assert_eq!(own["plan"], "free");
        assert_eq!(own["limits"]["roomCapacity"], 10);
        assert_eq!(own["admin"], false);
        assert!(own.get("pro").is_none(), "{own}");
    }

    #[test]
    fn the_pro_badge_shows_only_while_active_and_chosen() {
        let row = |pro: bool, until: Option<chrono::DateTime<Utc>>, badge: bool| user::Model {
            id: Uuid::nil(),
            email: "ana@example.com".into(),
            name: "Ana".into(),
            pronouns: String::new(),
            bio: String::new(),
            banner: profile::DEFAULT_BANNER.into(),
            password_hash: None,
            google_sub: None,
            avatar_url: None,
            created_at: Utc::now(),
            avatar_source: None,
            avatar_still: None,
            banner_gif: None,
            banner_still: None,
            language: None,
            pro,
            pro_until: until,
            show_pro_badge: badge,
            pro_since: None,
            pro_badge_in: vec!["profile".into(), "messages".into()],
            pro_source: None,
            pro_reason: None,
            terms_version: None,
            terms_accepted_at: None,
            suspended_at: None,
            table_tip_hidden: false,
        };
        let badge = |model| {
            serde_json::to_value(UserView::from(model))
                .unwrap()
                .get("pro")
                .cloned()
        };
        assert_eq!(badge(row(true, None, true)), Some(serde_json::json!(true)));
        assert_eq!(badge(row(true, None, false)), None);
        assert_eq!(badge(row(false, None, true)), None);
        assert_eq!(
            badge(row(true, Some(Utc::now() - Duration::days(1)), true)),
            None
        );
        let expired = UserView::from(row(true, Some(Utc::now() - Duration::days(1)), true));
        assert_eq!(expired.plan, plans::PlanName::Free);
        // The places go with the badge, and no place means no badge.
        let public = serde_json::to_value(UserView::from(row(true, None, true))).unwrap();
        assert_eq!(
            public["proBadgeIn"],
            serde_json::json!(["profile", "messages"])
        );
        let hidden = serde_json::to_value(UserView::from(row(true, None, false))).unwrap();
        assert!(hidden.get("proBadgeIn").is_none(), "{hidden}");
        let nowhere = user::Model {
            pro_badge_in: vec![],
            ..row(true, None, true)
        };
        let nowhere = serde_json::to_value(UserView::from(nowhere)).unwrap();
        assert!(nowhere.get("pro").is_none(), "{nowhere}");
        // The own view always says where, once.
        let own = OwnUserView::new(
            UserView::from(row(true, None, true)),
            false,
            &Default::default(),
        );
        let text = serde_json::to_string(&own).unwrap();
        assert_eq!(text.matches("\"proBadgeIn\"").count(), 1, "{text}");
        let own = serde_json::to_value(own).unwrap();
        assert_eq!(
            own["proBadgeIn"],
            serde_json::json!(["profile", "messages"])
        );
        assert_eq!(own["proSince"], serde_json::Value::Null);
        let state = AppState::new(
            DatabaseConnection::Disconnected,
            "https://noxxie.example".into(),
            google::GoogleConfig {
                desktop: None,
                web: None,
                token_url: String::new(),
            },
        )
        .with_admins(" Ana@Example.com , ,bia@example.com");
        assert!(state.is_admin("ana@example.com"));
        assert!(state.is_admin("BIA@example.com"));
        assert!(!state.is_admin("caio@example.com"));
    }

    #[tokio::test]
    async fn rejections_do_not_leak_details() {
        use axum::body::Body;
        use tower::ServiceExt;
        let state = AppState::new(
            DatabaseConnection::Disconnected,
            "https://noxxie.example".into(),
            google::GoogleConfig {
                desktop: None,
                web: None,
                token_url: String::new(),
            },
        );
        let app = router(state, vec![]);
        let cases = [
            // Malformed JSON, a missing field, the wrong content type, a bad
            // UUID in the path and a body over the limit.
            (
                "/api/auth/google",
                "application/json",
                "{".to_owned(),
                StatusCode::BAD_REQUEST,
            ),
            (
                "/api/auth/google",
                "application/json",
                "{}".to_owned(),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                "/api/auth/google",
                "text/plain",
                "oi".to_owned(),
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
            ),
            (
                "/api/files/nao-e-uuid/a.png",
                "",
                String::new(),
                StatusCode::BAD_REQUEST,
            ),
            (
                "/api/auth/google",
                "application/json",
                "x".repeat(20 * 1024),
                StatusCode::PAYLOAD_TOO_LARGE,
            ),
        ];
        for (path, kind, body, expected) in cases {
            let method = if path.starts_with("/api/files") {
                "GET"
            } else {
                "POST"
            };
            let mut request = Request::builder().method(method).uri(path);
            if !kind.is_empty() {
                request = request.header(header::CONTENT_TYPE, kind);
            }
            let response = app
                .clone()
                .oneshot(request.body(Body::from(body)).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), expected, "{path} {kind}");
            assert_eq!(
                response.headers()[header::CONTENT_TYPE],
                "application/json",
                "{path} {kind}"
            );
            let body = axum::body::to_bytes(response.into_body(), 4096)
                .await
                .unwrap();
            let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
            let error = json["error"].as_str().unwrap();
            for leak in ["deserialize", "field", "UUID", "line", "length limit"] {
                assert!(!error.contains(leak), "{path}: {error}");
            }
        }
    }
}
