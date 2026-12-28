//! What each site says about a link: oEmbed on YouTube and X, Open Graph
//! everywhere else. Nothing here touches the database.

use super::{
    html,
    net::{self, Answer, Failure},
    Author, Kind, LinkPreview,
};
use chrono::{DateTime, NaiveDate, Utc};
use reqwest::Url;
use serde::Deserialize;
use std::time::Duration;
use tokio::time::{timeout, timeout_at, Instant};

/// YouTube writes its `<meta>` after about 800 KB of scripts.
const MAX_HTML: usize = 2 * 1024 * 1024;
const MAX_JSON: usize = 256 * 1024;
const MAX_IMAGE: usize = 5 * 1024 * 1024;
const MAX_ICON: usize = 512 * 1024;
/// The page of a YouTube video only adds details: it can't take the time the
/// image needs.
const DETAILS: Duration = Duration::from_millis(1800);

const MAX_TITLE: usize = 200;
const MAX_DESCRIPTION: usize = 500;
/// A post can be long; the apps cut what doesn't fit.
const MAX_POST: usize = 1000;
const MAX_NAME: usize = 100;

const YOUTUBE_OEMBED: &str = "https://www.youtube.com/oembed?format=json";
const X_OEMBED: &str = "https://publish.twitter.com/oembed?omit_script=1&dnt=1";

/// What a site gave, with the images as they came.
pub(super) struct Found {
    pub preview: LinkPreview,
    pub image: Option<Vec<u8>>,
    pub icon: Option<Vec<u8>>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Site {
    YouTube {
        id: String,
        short: bool,
    },
    /// `reel` for a reel or a video; a post otherwise.
    Instagram {
        id: String,
        reel: bool,
    },
    X {
        id: u64,
    },
    Other,
}

/// The id of a video or post, as the sites write them.
pub(super) fn valid_id(provider: &str, id: &str) -> bool {
    let length = match provider {
        "youtube" => id.len() == 11,
        "instagram" => (5..=40).contains(&id.len()),
        _ => false,
    };
    length
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// The host without `www.`, as shown under the preview.
pub(super) fn host(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

impl Site {
    pub fn of(url: &Url) -> Self {
        let host = host(url);
        let path: Vec<&str> = url
            .path_segments()
            .map(|parts| parts.filter(|part| !part.is_empty()).collect())
            .unwrap_or_default();
        let youtube = |id: &str, short| match valid_id("youtube", id) {
            true => Self::YouTube {
                id: id.to_owned(),
                short,
            },
            false => Self::Other,
        };
        match host.as_str() {
            "youtu.be" => path.first().map_or(Self::Other, |id| youtube(id, false)),
            "youtube.com" | "m.youtube.com" | "music.youtube.com" | "youtube-nocookie.com" => {
                match path[..] {
                    ["watch"] => url
                        .query_pairs()
                        .find(|(key, _)| key == "v")
                        .map_or(Self::Other, |(_, id)| youtube(&id, false)),
                    ["shorts", id, ..] => youtube(id, true),
                    ["live" | "embed" | "v", id, ..] => youtube(id, false),
                    _ => Self::Other,
                }
            }
            "instagram.com" | "m.instagram.com" => {
                // Also `/<person>/reel/<id>`.
                let (kind, id) = match path[..] {
                    [kind @ ("reel" | "reels" | "tv" | "p"), id, ..] => (kind, id),
                    [_, kind @ ("reel" | "tv" | "p"), id, ..] => (kind, id),
                    _ => return Self::Other,
                };
                match valid_id("instagram", id) {
                    true => Self::Instagram {
                        id: id.to_owned(),
                        reel: kind != "p",
                    },
                    false => Self::Other,
                }
            }
            "x.com" | "twitter.com" | "mobile.twitter.com" | "mobile.x.com" => match path[..] {
                [_, "status", id, ..] | ["i", "web", "status", id, ..] => {
                    id.parse().map_or(Self::Other, |id| Self::X { id })
                }
                _ => Self::Other,
            },
            _ => Self::Other,
        }
    }

    /// The name shown under the preview.
    pub fn name(&self, url: &Url) -> String {
        match self {
            Self::YouTube { .. } => "youtube.com".into(),
            Self::Instagram { .. } => "instagram.com".into(),
            Self::X { .. } => "x.com".into(),
            Self::Other => host(url),
        }
    }
}

/// One line, without control or direction characters, up to `max` letters.
fn line(value: &str, max: usize) -> Option<String> {
    let clean = value.split_whitespace().collect::<Vec<_>>().join(" ");
    cut(&clean, max)
}

/// Like [`line`], keeping the line breaks.
fn lines(value: &str, max: usize) -> Option<String> {
    let clean: Vec<String> = value
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    cut(clean.join("\n").trim(), max)
}

fn cut(value: &str, max: usize) -> Option<String> {
    let mut letters = value.chars().filter(|&c| {
        // Direction overrides could make a title read as something else.
        (!c.is_control() || c == '\n')
            && !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    });
    let mut out: String = letters.by_ref().take(max).collect();
    if letters.next().is_some() {
        out.pop();
        out.truncate(out.trim_end().len());
        out.push('…');
    }
    (!out.trim().is_empty()).then_some(out)
}

/// Seconds of an ISO 8601 duration such as `PT1H2M3S`; `None` for zero, which
/// is what a live stream says.
fn seconds(value: &str) -> Option<u32> {
    let mut total: u32 = 0;
    let mut number = String::new();
    for c in value.strip_prefix("PT")?.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let unit = match c {
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            _ => return None,
        };
        let count: u32 = number.parse().ok()?;
        total = total.checked_add(count.checked_mul(unit)?)?;
        number.clear();
    }
    (total > 0).then_some(total)
}

/// When a post was made: its id has the time since late 2010; before that,
/// the day written in the embed (`March 21, 2006`).
fn posted_at(id: u64, embed: &str) -> Option<DateTime<Utc>> {
    const EPOCH: i64 = 1_288_834_974_657;
    if id > 30_000_000_000 {
        return DateTime::from_timestamp_millis(i64::try_from(id >> 22).ok()? + EPOCH);
    }
    let text = html::text(embed);
    let day = text.trim().rsplit(") ").next()?;
    let day = NaiveDate::parse_from_str(day, "%B %d, %Y").ok()?;
    Some(day.and_hms_opt(12, 0, 0)?.and_utc())
}

/// The text of a post, from the `<p>` of its embed.
fn post_text(embed: &str) -> Option<String> {
    let start = embed.find("<p")?;
    let start = start + embed[start..].find('>')? + 1;
    let end = start + embed[start..].find("</p>")?;
    let text = html::text(&embed[start..end]);
    // The link to the post's own photos says nothing.
    let text = match text.rfind("pic.twitter.com/").or(text.rfind("pic.x.com/")) {
        Some(at) if !text[at..].contains(char::is_whitespace) => &text[..at],
        _ => &text,
    };
    lines(text, MAX_POST)
}

#[derive(Deserialize)]
struct Embed {
    #[serde(default)]
    title: String,
    #[serde(default)]
    author_name: String,
    #[serde(default)]
    author_url: String,
    thumbnail_url: Option<String>,
    html: Option<String>,
}

impl Embed {
    /// The author, when the site gives the `@` too. It goes without the `@`.
    fn author(&self) -> Option<Author> {
        let url = Url::parse(&self.author_url).ok()?;
        let last = url.path_segments()?.next_back()?;
        let handle = match host(&url).as_str() {
            "youtube.com" => last.strip_prefix('@')?,
            _ => last,
        };
        Some(Author {
            name: line(&self.author_name, MAX_NAME)?,
            handle: line(&percent_decoded(handle), MAX_NAME)?,
        })
    }
}

/// `%C3%A7` as `ç`; YouTube's handles can have accents.
fn percent_decoded(value: &str) -> String {
    // The form decoder of `url` does it, but would turn `+` into a space.
    let query = format!("http://x/?v={}", value.replace('+', "%2B"));
    Url::parse(&query)
        .ok()
        .and_then(|url| Some(url.query_pairs().next()?.1.into_owned()))
        .unwrap_or_else(|| value.to_owned())
}

struct Fetch<'a> {
    client: &'a net::Client,
    until: Instant,
}

/// Everything about a link, by `until`. A site that gave nothing still gets a
/// preview of kind `none`, with its icon if it has one.
pub(super) async fn fetch(client: &net::Client, url: &Url, until: Instant) -> Found {
    let fetch = Fetch { client, until };
    let site = Site::of(url);
    let result = match &site {
        Site::YouTube { id, short } => fetch.youtube(url, id, *short).await,
        Site::Instagram { id, reel } => fetch.instagram(url, id, *reel).await,
        Site::X { id } => fetch.x(url, *id).await,
        Site::Other => fetch.page(url).await,
    };
    match result {
        Ok(found) => found,
        Err(error) => {
            // Only the host: the rest of a link can be private.
            tracing::debug!(host = %host(url), %error, "Link sem prévia");
            Found {
                preview: LinkPreview::empty(url, Kind::None),
                image: None,
                icon: fetch.icon(url, &html::Page::default()).await,
            }
        }
    }
}

impl Fetch<'_> {
    async fn within<T>(
        &self,
        work: impl std::future::Future<Output = Result<T, Failure>>,
    ) -> Result<T, Failure> {
        timeout_at(self.until, work)
            .await
            .unwrap_or_else(|_| Err("demorou demais".into()))
    }

    async fn image(&self, url: &Url, limit: usize) -> Option<Vec<u8>> {
        self.within(async {
            let answer = self.client.open(url).await?;
            answer.whole(limit).await
        })
        .await
        .ok()
        .filter(|bytes| !bytes.is_empty())
    }

    /// The first of these images that exists.
    async fn first_image(&self, urls: &[Url]) -> Option<Vec<u8>> {
        for url in urls {
            if let Some(bytes) = self.image(url, MAX_IMAGE).await {
                return Some(bytes);
            }
        }
        None
    }

    async fn icon(&self, base: &Url, page: &html::Page) -> Option<Vec<u8>> {
        let mut icons: Vec<_> = page
            .links
            .iter()
            .filter(|link| {
                link.rel
                    .split_ascii_whitespace()
                    .any(|rel| matches!(rel, "icon" | "apple-touch-icon"))
                    && !link.href.starts_with("data:")
                    && !link.href.to_ascii_lowercase().contains(".svg")
            })
            .collect();
        // The one closest to the size kept, larger if possible.
        let wanted = super::ICON_SIDE;
        icons.sort_by_key(|link| {
            let size = match link.size {
                0 if link.rel.contains("apple") => 180,
                0 => 32,
                size => size,
            };
            (size < wanted, size.abs_diff(wanted))
        });
        let mut urls: Vec<Url> = icons
            .iter()
            .take(1)
            .filter_map(|link| base.join(&link.href).ok())
            .collect();
        urls.extend(base.join("/favicon.ico").ok());
        for url in urls {
            if let Some(bytes) = self.image(&url, MAX_ICON).await {
                // Some sites answer any address with a page.
                if super::image_format(&bytes).is_some() {
                    return Some(bytes);
                }
            }
        }
        None
    }

    async fn read_page(answer: Answer) -> Result<html::Page, Failure> {
        if !matches!(
            answer.kind.as_str(),
            "" | "text/html" | "application/xhtml+xml"
        ) {
            return Err("não é uma página".into());
        }
        let charset = answer.charset.clone();
        let bytes = answer.start(MAX_HTML).await?;
        // Up to 2 MB of text: too long for a thread that serves requests.
        tokio::task::spawn_blocking(move || html::parse(&html::decode(&bytes, charset.as_deref())))
            .await
            .map_err(|error| error.to_string())
    }

    async fn embed(&self, endpoint: &str, link: &str) -> Result<Embed, Failure> {
        let mut url = Url::parse(endpoint).map_err(|error| error.to_string())?;
        url.query_pairs_mut().append_pair("url", link);
        self.within(async {
            let bytes = self.client.open(&url).await?.whole(MAX_JSON).await?;
            serde_json::from_slice(&bytes).map_err(|error| error.to_string())
        })
        .await
    }

    /// Any page, by its Open Graph tags; or a link straight to an image.
    async fn page(&self, url: &Url) -> Result<Found, Failure> {
        let answer = self.within(self.client.open(url)).await?;
        let base = answer.url.clone();
        if answer.kind.starts_with("image/") {
            let bytes = self.within(answer.whole(MAX_IMAGE)).await?;
            if super::image_format(&bytes).is_none() {
                return Err("imagem em outro formato".into());
            }
            return Ok(Found {
                preview: LinkPreview::empty(url, Kind::Article),
                image: Some(bytes),
                icon: None,
            });
        }
        let page = self.within(Self::read_page(answer)).await?;
        let mut preview = open_graph(url, &page);
        let image = match preview.kind {
            Kind::None => None,
            _ => image_of(&base, &page),
        };
        let (image, icon) = tokio::join!(
            async { self.image(image.as_ref()?, MAX_IMAGE).await },
            self.icon(&base, &page)
        );
        if preview.kind == Kind::None {
            preview = LinkPreview::empty(url, Kind::None);
        }
        Ok(Found {
            preview,
            image,
            icon,
        })
    }

    async fn youtube(&self, url: &Url, id: &str, short: bool) -> Result<Found, Failure> {
        let watch = format!("https://www.youtube.com/watch?v={id}");
        let page = async {
            let url = Url::parse(&watch).ok()?;
            let read = async { Self::read_page(self.client.open(&url).await?).await };
            timeout(DETAILS, self.within(read)).await.ok()?.ok()
        };
        let main = async {
            let embed = self.embed(YOUTUBE_OEMBED, &watch).await?;
            // oEmbed only offers a 4:3 image with black bars.
            let better = if short { "oardefault" } else { "hq720" };
            let images: Vec<Url> = [
                Some(format!("https://i.ytimg.com/vi/{id}/{better}.jpg")),
                embed.thumbnail_url.clone(),
            ]
            .into_iter()
            .flatten()
            .filter_map(|url| Url::parse(&url).ok())
            .collect();
            let image = self.first_image(&images).await;
            Ok::<_, Failure>((embed, image))
        };
        let icon = async {
            let url = Url::parse("https://www.youtube.com/").ok()?;
            self.icon(&url, &html::Page::default()).await
        };
        let (main, page, icon) = tokio::join!(main, page, icon);
        let (embed, image) = main?;
        let page = page.unwrap_or_default();
        let kind = if short { Kind::Reel } else { Kind::Video };
        let mut preview = LinkPreview::empty(url, kind);
        preview.title = line(&embed.title, MAX_TITLE);
        preview.author = embed.author();
        preview.duration = page.meta(&["duration"]).and_then(seconds);
        // Without the video's own data the page is YouTube's front door.
        if preview.duration.is_some() {
            preview.description = page
                .meta(&["og:description"])
                .and_then(|text| lines(text, MAX_DESCRIPTION));
        }
        preview.player = Some(super::player("youtube", id));
        Ok(Found {
            preview,
            image,
            icon,
        })
    }

    async fn instagram(&self, url: &Url, id: &str, reel: bool) -> Result<Found, Failure> {
        let kind = if reel { Kind::Reel } else { Kind::Article };
        let read = self.within(async {
            let answer = self.client.open(url).await?;
            let base = answer.url.clone();
            Ok((base, Self::read_page(answer).await?))
        });
        // Instagram often asks servers to sign in: the page is then its own.
        let page = read.await.ok().filter(|(base, page)| {
            Site::of(base) != Site::Other
                && page
                    .meta(&["og:title"])
                    .is_some_and(|title| !title.trim().eq_ignore_ascii_case("instagram"))
        });
        let Some((base, page)) = page else {
            if !reel {
                return Err("o Instagram não mostrou a publicação".into());
            }
            let mut preview = LinkPreview::empty(url, kind);
            preview.player = Some(super::player("instagram", id));
            let icon = self.icon(url, &html::Page::default()).await;
            return Ok(Found {
                preview,
                image: None,
                icon,
            });
        };
        let mut preview = open_graph(url, &page);
        preview.kind = kind;
        let video = page
            .meta(&["og:type"])
            .is_some_and(|kind| kind.starts_with("video"))
            || page
                .meta(&["og:video", "og:video:url", "og:video:secure_url"])
                .is_some();
        if reel || video {
            preview.player = Some(super::player("instagram", id));
        }
        let image = image_of(&base, &page);
        let (image, icon) = tokio::join!(
            async { self.image(image.as_ref()?, MAX_IMAGE).await },
            self.icon(&base, &page)
        );
        Ok(Found {
            preview,
            image,
            icon,
        })
    }

    async fn x(&self, url: &Url, id: u64) -> Result<Found, Failure> {
        let link = format!("https://twitter.com/i/status/{id}");
        let icon = async {
            let url = Url::parse("https://x.com/").ok()?;
            self.icon(&url, &html::Page::default()).await
        };
        let (embed, icon) = tokio::join!(self.embed(X_OEMBED, &link), icon);
        let embed = embed?;
        let source = embed.html.as_deref().unwrap_or_default();
        let mut preview = LinkPreview::empty(url, Kind::Post);
        preview.description = post_text(source);
        preview.author = embed.author();
        preview.published_at = posted_at(id, source);
        if preview.author.is_none() {
            return Err("publicação sem autor".into());
        }
        Ok(Found {
            preview,
            image: None,
            icon,
        })
    }
}

/// The page's own image, resolved against where the redirects ended.
fn image_of(base: &Url, page: &html::Page) -> Option<Url> {
    let image = page.meta(&[
        "og:image:secure_url",
        "og:image",
        "og:image:url",
        "twitter:image",
        "twitter:image:src",
    ])?;
    base.join(image.trim()).ok()
}

/// An article, or `none` when the page doesn't even have a title.
fn open_graph(url: &Url, page: &html::Page) -> LinkPreview {
    let title = page
        .meta(&["og:title", "twitter:title"])
        .or(page.title())
        .and_then(|title| line(title, MAX_TITLE));
    let kind = if title.is_some() {
        Kind::Article
    } else {
        Kind::None
    };
    let mut preview = LinkPreview::empty(url, kind);
    preview.title = title;
    preview.description = page
        .meta(&["og:description", "twitter:description", "description"])
        .and_then(|text| line(text, MAX_DESCRIPTION));
    preview.published_at = page
        .meta(&["article:published_time"])
        .and_then(|date| DateTime::parse_from_rfc3339(date.trim()).ok())
        .map(|date| date.to_utc());
    preview
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(url: &str) -> Site {
        Site::of(&Url::parse(url).unwrap())
    }

    #[test]
    fn recognizes_the_sites() {
        let video = |short| Site::YouTube {
            id: "dQw4w9WgXcQ".into(),
            short,
        };
        for url in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=10",
            "https://m.youtube.com/watch?app=x&v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "https://youtube.com/live/dQw4w9WgXcQ",
            "https://www.youtube.com/embed/dQw4w9WgXcQ",
        ] {
            assert_eq!(site(url), video(false), "{url}");
        }
        assert_eq!(site("https://youtube.com/shorts/dQw4w9WgXcQ"), video(true));
        let post = |reel| Site::Instagram {
            id: "CUbHfhpswxt".into(),
            reel,
        };
        assert_eq!(
            site("https://www.instagram.com/reel/CUbHfhpswxt/"),
            post(true)
        );
        assert_eq!(
            site("https://www.instagram.com/tv/CUbHfhpswxt/"),
            post(true)
        );
        assert_eq!(
            site("https://instagram.com/ana/reel/CUbHfhpswxt"),
            post(true)
        );
        assert_eq!(
            site("https://www.instagram.com/p/CUbHfhpswxt/?a=b"),
            post(false)
        );
        assert_eq!(site("https://x.com/jack/status/20?s=1"), Site::X { id: 20 });
        assert_eq!(
            site("https://twitter.com/jack/status/20"),
            Site::X { id: 20 }
        );
        for url in [
            "https://www.youtube.com/watch?v=curto",
            "https://www.youtube.com/@canal",
            "https://youtu.be/",
            "https://youtu.be/dQw4w9WgXc%22",
            "https://www.instagram.com/ana/",
            "https://x.com/jack",
            "https://x.com/jack/status/abc",
            "https://youtube.com.exemplo.com/watch?v=dQw4w9WgXcQ",
            "https://naoyoutube.com/watch?v=dQw4w9WgXcQ",
        ] {
            assert_eq!(site(url), Site::Other, "{url}");
        }
    }

    #[test]
    fn durations() {
        assert_eq!(seconds("PT3M34S"), Some(214));
        assert_eq!(seconds("PT1H2M3S"), Some(3723));
        for bad in [
            "PT0S",
            "P1D",
            "PT",
            "PTS",
            "PT99999999999H",
            "PT4294967295H",
        ] {
            assert_eq!(seconds(bad), None, "{bad}");
        }
    }

    #[test]
    fn posts_become_plain_text() {
        let embed =
            "<blockquote class=\"twitter-tweet\"><p lang=\"pt\" dir=\"ltr\">oi &amp; tchau<br>\
            <a href=\"https://t.co/a\">pic.twitter.com/abc</a></p>&mdash; jack (@jack) \
            <a href=\"https://x.com/jack/status/20\">March 21, 2006</a></blockquote>\n\n";
        assert_eq!(post_text(embed).as_deref(), Some("oi & tchau"));
        assert_eq!(
            posted_at(20, embed).unwrap().to_rfc3339(),
            "2006-03-21T12:00:00+00:00"
        );
        // From the id.
        assert_eq!(
            posted_at(1445078208190291973, "")
                .unwrap()
                .date_naive()
                .to_string(),
            "2021-10-04"
        );
        assert_eq!(posted_at(20, ""), None);
        assert_eq!(post_text("<p"), None);
    }

    #[test]
    fn texts_are_cleaned_and_cut() {
        assert_eq!(line("  a \n\t b\u{202e}c\0 ", 50).as_deref(), Some("a bc"));
        assert_eq!(line("abcdef", 4).as_deref(), Some("abc…"));
        assert_eq!(line("çççç", 4).as_deref(), Some("çççç"));
        assert_eq!(line(" \n ", 4), None);
        assert_eq!(lines("a  b\n\nc ", 50).as_deref(), Some("a b\n\nc"));
    }

    #[test]
    fn authors_have_a_handle() {
        let author = |url: &str| {
            Embed {
                title: String::new(),
                author_name: "Ana".into(),
                author_url: url.into(),
                thumbnail_url: None,
                html: None,
            }
            .author()
            .map(|a| a.handle)
        };
        assert_eq!(
            author("https://www.youtube.com/@Ana%C3%A7").as_deref(),
            Some("Anaç")
        );
        assert_eq!(author("https://x.com/ana").as_deref(), Some("ana"));
        assert_eq!(author("https://www.youtube.com/channel/UC123"), None);
        assert_eq!(author(""), None);
    }
}
