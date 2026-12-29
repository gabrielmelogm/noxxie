//! Per-client request limits for the routes that cost money, reach other
//! services or fan out to other people (sign-in, messages, uploads, GIFs,
//! search, friend requests…).
//!
//! Signed-in requests are counted per account; the rest per client IP. The API
//! only listens behind Caddy, so for a peer on a private or loopback address
//! (the proxy) the client is the last `X-Forwarded-For` entry, the one Caddy
//! appended; a public peer is the client itself and its header is ignored.

use crate::{shared::Shared, UserView};
use axum::{
    extract::{ConnectInfo, MatchedPath, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// At most `max` requests per `window` for one client on one route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub max: u32,
    pub window: Duration,
}

const fn per(max: u32, seconds: u64) -> Option<Rule> {
    Some(Rule {
        max,
        window: Duration::from_secs(seconds),
    })
}

/// The limit for a route, by method and route template (without `/api`).
pub fn rule(method: &Method, path: &str) -> Option<Rule> {
    let path = path.strip_prefix("/api").unwrap_or(path);
    match (method.as_str(), path) {
        // Each sign-in calls Google or Discord; `start` also holds a pending flow.
        ("POST", "/auth/google" | "/auth/apple" | "/auth/discord/start" | "/auth/discord") => {
            per(10, 60)
        }
        ("POST", "/channels/{id}/messages") => per(10, 10),
        // Up to 5 messages each, which also count above (see `spend_messages`).
        ("POST", "/channels/{id}/messages/{message}/forward") => per(10, 10),
        ("PATCH", "/channels/{id}/messages/{message}") => per(20, 60),
        ("PUT" | "DELETE", "/channels/{id}/messages/{message}/reactions/{emoji}") => per(30, 10),
        // Renaming or deleting a channel reaches every member of the server.
        ("PATCH" | "DELETE", "/channels/{id}") => per(10, 60),
        // Who sees a private channel: every member reloads their channel
        // list, and whoever lost access leaves its call.
        ("PUT", "/channels/{id}/access") => per(10, 60),
        // Categories: these reach every member of the server, who reload
        // their channel list. Moving sends one request per change of place.
        ("POST", "/servers/{id}/categories") => per(10, 60),
        ("PATCH" | "DELETE", "/categories/{id}") => per(10, 60),
        ("POST", "/servers/{id}/channels/move") => per(30, 60),
        // Closing one reaches the user's other devices.
        ("PUT" | "DELETE", "/categories/{id}/collapse") => per(20, 10),
        // Silencing reaches the user's other devices.
        ("PUT" | "DELETE", "/channels/{id}/mute") => per(20, 10),
        ("POST", "/files") => per(20, 60),
        // Changes the plan and tells the person's servers (the badge).
        ("POST", "/me/pro/trial") => per(5, 60),
        // Public, and each one reads the image from the bucket through the API.
        ("GET", "/files/{id}/{name}/raw") => per(30, 60),
        // Public: the plans and the price, read by the site's /pro page.
        ("GET", "/plans") => per(60, 60),
        ("PUT" | "DELETE", "/blocks/{id}") => per(30, 60),
        // Each search spends the paid Klipy quota.
        ("GET", "/gifs") => per(30, 60),
        ("GET", "/search") => per(30, 60),
        // Each one may ask another site and keep its images.
        ("GET", "/link-preview") => per(30, 60),
        // Public: the page with the player of a link preview.
        ("GET", "/embed/{provider}/{id}") => per(60, 60),
        ("POST", "/me/terms") => per(10, 60),
        // Chat cards fetch previews automatically; also prevents invite enumeration.
        ("GET", "/invites/{code}") => per(60, 60),
        (
            "POST",
            "/friends/requests"
            | "/dms"
            | "/servers"
            | "/servers/{id}/channels"
            | "/servers/{id}/invites"
            | "/invites/{code}/join"
            | "/discord/link",
        ) => per(10, 60),
        // Each one calls Discord, and an import creates a server and copies
        // its history.
        // Makes an invite when the user has none that still works.
        ("GET", "/servers/{id}/invite") => per(30, 60),
        ("DELETE", "/servers/{id}/invites/{code}") => per(20, 60),
        ("GET", "/discord/guilds") => per(10, 60),
        ("POST", "/discord/guilds/{guild}/import" | "/servers/{id}/discord/imports") => per(3, 60),
        (
            "POST",
            "/servers/{id}/discord/install"
            | "/discord/imports/{channel}/retry"
            | "/discord/imports/{channel}/finish",
        ) => per(10, 60),
        ("GET" | "POST", "/discord/callback") => per(20, 60),
        // Each one may ask Cloudflare for TURN credentials.
        ("GET", "/voice/config") => per(30, 60),
        // These reach every member of a server (or everyone who sees the user).
        ("PATCH", "/me" | "/servers/{id}") => per(10, 60),
        // Decodes an image, writes to the bucket and reaches everyone who sees the user.
        ("PUT" | "DELETE", "/me/avatar") => per(10, 60),
        // Deleting the account erases stored files and reaches every server
        // and friend; the export reads everything the person ever wrote.
        ("DELETE", "/me") | ("GET", "/me/export") => per(3, 60),
        // Leaving may post a notice and hand the server to someone else.
        ("POST", "/servers/{id}/leave") => per(10, 60),
        ("POST" | "PUT", "/servers/{id}/roles") => per(10, 60),
        ("PATCH" | "DELETE", "/servers/{id}/roles/{role}") => per(20, 60),
        (
            "PUT" | "DELETE",
            "/servers/{id}/members/{user}/roles/{role}" | "/servers/{id}/bans/{user}",
        ) => per(30, 60),
        // The server's own filter, tried as the editor types; a timeout reaches
        // the person and ends their call.
        ("PUT", "/servers/{id}/filter") => per(20, 60),
        ("POST", "/servers/{id}/filter/test") => per(120, 60),
        ("PUT" | "DELETE", "/servers/{id}/timeouts/{user}") => per(30, 60),
        // Voice moderation reaches everyone in the room.
        ("PUT" | "DELETE", "/channels/{id}/voice/{user}/mute") => per(30, 60),
        ("POST", "/channels/{id}/voice/{user}/move")
        | ("DELETE", "/channels/{id}/voice/{user}") => per(20, 60),
        // Changes the volumes of the whole room and reaches the server.
        ("PUT" | "DELETE", "/channels/{id}/table-mode") => per(10, 60),
        ("DELETE", "/channels/{id}/messages/{message}") => per(30, 60),
        ("PUT" | "DELETE", "/channels/{id}/messages/{message}/pin") => per(20, 10),
        ("POST", "/channels/{id}/read") => per(120, 60),
        // Registering a phone writes a row; the app does it once per launch.
        ("PUT", "/push/devices") | ("DELETE", "/push/devices/{token}") => per(10, 60),
        // Admin tab (see `admin.rs`): saving the plans or the price reaches every open
        // app; granting or taking Pro reaches the person's servers.
        ("PUT", "/admin/config/plans" | "/admin/config/pricing") => per(10, 60),
        // The overview and the lists scan whole tables.
        ("GET", "/admin/overview" | "/admin/users" | "/admin/reports") => per(30, 60),
        ("PUT" | "DELETE", "/admin/users/{id}/pro") => per(20, 60),
        // A report waits for a person to read it.
        ("POST", "/users/{id}/report" | "/channels/{id}/messages/{message}/report") => per(10, 60),
        // Answering one may remove a message for everyone, ban from servers or
        // end sessions.
        ("POST", "/admin/reports/{id}/resolve" | "/admin/reports/{id}/reopen")
        | ("PUT" | "DELETE", "/admin/users/{id}/suspension") => per(30, 60),
        // A guessed bearer token would publish a fake update notice.
        ("POST", "/releases/notify") => per(5, 60),
        // Each connection subscribes to every event; reconnecting backs off.
        ("GET", "/realtime") => per(30, 60),
        _ => None,
    }
}

/// Above this many tracked clients, expired windows are dropped.
const PRUNE_AT: usize = 10_000;

#[derive(Default)]
pub struct Limiter {
    windows: Mutex<HashMap<(String, String), (Instant, u32)>>,
    /// With several instances, the counts they share.
    shared: Option<Shared>,
}

impl Limiter {
    pub(crate) fn new(shared: Option<Shared>) -> Self {
        Self {
            shared,
            ..Self::default()
        }
    }

    /// Counts a request on every instance; only on this one if Redis is away.
    async fn count(&self, route: &str, client: String, rule: Rule) -> Result<(), Duration> {
        if let Some(shared) = &self.shared {
            let name = format!("limit:{route}:{client}");
            if let Some((count, left)) = shared.count(&name, rule.window).await {
                return if count > rule.max { Err(left) } else { Ok(()) };
            }
        }
        self.hit(route, client, rule, Instant::now())
    }

    /// Counts messages someone sends through another route as if each were a
    /// request to send one, so no route sends more than that one allows.
    pub(crate) async fn spend_messages(
        &self,
        user: uuid::Uuid,
        messages: usize,
    ) -> Result<(), Duration> {
        const SEND: &str = "/api/channels/{id}/messages";
        let Some(rule) = rule(&Method::POST, SEND) else {
            return Ok(());
        };
        for _ in 0..messages {
            self.count(&format!("POST {SEND}"), format!("user:{user}"), rule)
                .await?;
        }
        Ok(())
    }

    /// Counts a request; `Err` holds how long until the client may try again.
    fn hit(&self, route: &str, client: String, rule: Rule, now: Instant) -> Result<(), Duration> {
        let mut windows = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        if windows.len() >= PRUNE_AT {
            // Every rule's window is at most a minute.
            windows.retain(|_, (start, _)| now.duration_since(*start) < Duration::from_secs(60));
        }
        let (start, count) = windows
            .entry((route.to_owned(), client))
            .or_insert((now, 0));
        if now.duration_since(*start) >= rule.window {
            *start = now;
            *count = 0;
        }
        if *count >= rule.max {
            return Err(rule.window.saturating_sub(now.duration_since(*start)));
        }
        *count += 1;
        Ok(())
    }
}

fn private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => {
            ip.is_loopback()
                || (ip.segments()[0] & 0xfe00) == 0xfc00
                || ip
                    .to_ipv4_mapped()
                    .is_some_and(|v4| private(IpAddr::V4(v4)))
        }
    }
}

/// The client's IP: the connection's peer, or behind the proxy the address
/// the proxy appended to `X-Forwarded-For`.
pub fn client_ip(peer: Option<IpAddr>, headers: &HeaderMap) -> Option<IpAddr> {
    let forwarded = || {
        headers
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .last()
            .and_then(|ip| ip.trim().parse().ok())
    };
    match peer {
        Some(ip) if !private(ip) => Some(ip),
        Some(ip) => forwarded().or(Some(ip)),
        None => forwarded(),
    }
}

pub async fn limit(State(limiter): State<Arc<Limiter>>, request: Request, next: Next) -> Response {
    let Some(path) = request.extensions().get::<MatchedPath>() else {
        return next.run(request).await;
    };
    let Some(rule) = rule(request.method(), path.as_str()) else {
        return next.run(request).await;
    };
    let route = format!("{} {}", request.method(), path.as_str());
    let client = match request.extensions().get::<UserView>() {
        Some(user) => format!("user:{}", user.id),
        None => {
            let peer = request
                .extensions()
                .get::<ConnectInfo<SocketAddr>>()
                .map(|info| info.0.ip());
            match client_ip(peer, request.headers()) {
                Some(ip) => format!("ip:{ip}"),
                None => "ip:unknown".into(),
            }
        }
    };
    match limiter.count(&route, client, rule).await {
        Ok(()) => next.run(request).await,
        Err(wait) => refused(wait),
    }
}

/// The answer to who passed a limit.
pub(crate) fn refused(wait: Duration) -> Response {
    let seconds = wait.as_secs().max(1);
    let mut response = (
        StatusCode::TOO_MANY_REQUESTS,
        Json(serde_json::json!({
            "error": "Muitas tentativas seguidas. Espere um pouco e tente de novo."
        })),
    )
        .into_response();
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from(seconds));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, middleware, routing::post, Router};
    use tower::ServiceExt;

    fn app(limiter: Arc<Limiter>) -> Router {
        Router::new()
            .route("/api/auth/google", post(|| async { "ok" }))
            .route("/api/health", post(|| async { "ok" }))
            .route_layer(middleware::from_fn_with_state(limiter, limit))
    }

    async fn status(app: &Router, path: &str, forwarded: &str) -> StatusCode {
        let request = Request::post(path)
            .header("x-forwarded-for", forwarded)
            .extension(ConnectInfo(SocketAddr::from(([172, 18, 0, 3], 40000))))
            .body(Body::empty())
            .unwrap();
        app.clone().oneshot(request).await.unwrap().status()
    }

    #[tokio::test]
    async fn limits_each_client_per_route() {
        let app = app(Arc::new(Limiter::new(None)));
        for _ in 0..10 {
            assert_eq!(
                status(&app, "/api/auth/google", "203.0.113.7").await,
                StatusCode::OK
            );
        }
        assert_eq!(
            status(&app, "/api/auth/google", "203.0.113.7").await,
            StatusCode::TOO_MANY_REQUESTS
        );
        // Another client, and routes without a rule, are not affected.
        assert_eq!(
            status(&app, "/api/auth/google", "203.0.113.8").await,
            StatusCode::OK
        );
        for _ in 0..20 {
            assert_eq!(
                status(&app, "/api/health", "203.0.113.7").await,
                StatusCode::OK
            );
        }
    }

    #[tokio::test]
    async fn the_api_router_limits_sign_in() {
        let state = crate::AppState::new(
            sea_orm::DatabaseConnection::Disconnected,
            "https://noxxie.example".into(),
            crate::google::GoogleConfig {
                desktop: None,
                web: None,
                token_url: String::new(),
            },
        )
        .with_rate_limits();
        let app = crate::router(state, vec![]);
        let mut last = StatusCode::OK;
        for _ in 0..11 {
            // An invalid body never reaches the database.
            let request = Request::post("/api/auth/google")
                .header("content-type", "application/json")
                .extension(ConnectInfo(SocketAddr::from(([198, 51, 100, 9], 1))))
                .body(Body::from("{}"))
                .unwrap();
            last = app.clone().oneshot(request).await.unwrap().status();
            if last == StatusCode::TOO_MANY_REQUESTS {
                break;
            }
            assert!(last.is_client_error(), "{last}");
        }
        assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
    }

    #[test]
    fn window_resets() {
        let limiter = Limiter::new(None);
        let rule = Rule {
            max: 2,
            window: Duration::from_secs(10),
        };
        let start = Instant::now();
        assert!(limiter.hit("r", "c".into(), rule, start).is_ok());
        assert!(limiter.hit("r", "c".into(), rule, start).is_ok());
        let wait = limiter
            .hit("r", "c".into(), rule, start + Duration::from_secs(4))
            .unwrap_err();
        assert_eq!(wait, Duration::from_secs(6));
        assert!(limiter
            .hit("r", "c".into(), rule, start + Duration::from_secs(10))
            .is_ok());
    }

    #[test]
    fn trusts_forwarded_only_from_the_proxy() {
        let mut headers = HeaderMap::new();
        headers.append("x-forwarded-for", "1.1.1.1, 203.0.113.7".parse().unwrap());
        let proxy: IpAddr = "172.18.0.3".parse().unwrap();
        let public: IpAddr = "198.51.100.4".parse().unwrap();
        // Caddy appends the real client last; earlier entries are the client's own.
        assert_eq!(client_ip(Some(proxy), &headers), "203.0.113.7".parse().ok());
        // A client reaching the API directly cannot pick its key.
        assert_eq!(client_ip(Some(public), &headers), Some(public));
        assert_eq!(client_ip(Some(proxy), &HeaderMap::new()), Some(proxy));
    }

    #[test]
    fn rules_cover_costly_routes() {
        assert!(rule(&Method::POST, "/api/channels/{id}/messages").is_some());
        assert!(rule(&Method::GET, "/api/gifs").is_some());
        assert!(rule(&Method::GET, "/api/channels/{id}/messages").is_none());
        for (method, path) in [
            (Method::PUT, "/api/blocks/{id}"),
            (
                Method::POST,
                "/api/channels/{id}/messages/{message}/forward",
            ),
            (Method::DELETE, "/api/blocks/{id}"),
            (Method::PUT, "/api/channels/{id}/table-mode"),
            (Method::DELETE, "/api/channels/{id}/table-mode"),
            (Method::GET, "/api/discord/guilds"),
            (Method::POST, "/api/auth/apple"),
            (Method::POST, "/api/discord/guilds/{guild}/import"),
            (Method::POST, "/api/servers/{id}/discord/imports"),
            (Method::POST, "/api/discord/imports/{channel}/retry"),
            (Method::GET, "/api/discord/callback"),
            (Method::GET, "/api/voice/config"),
            (Method::GET, "/api/files/{id}/{name}/raw"),
            (Method::GET, "/api/plans"),
            (Method::GET, "/api/link-preview"),
            (Method::GET, "/api/embed/{provider}/{id}"),
            (Method::PATCH, "/api/channels/{id}/messages/{message}"),
            (Method::GET, "/api/invites/{code}"),
            (Method::GET, "/api/servers/{id}/invite"),
            (Method::POST, "/api/servers/{id}/invites"),
            (Method::DELETE, "/api/servers/{id}/invites/{code}"),
            (Method::PATCH, "/api/me"),
            (Method::PUT, "/api/me/avatar"),
            (Method::DELETE, "/api/me/avatar"),
            (Method::DELETE, "/api/me"),
            (Method::GET, "/api/me/export"),
            (Method::POST, "/api/servers/{id}/roles"),
            (Method::PUT, "/api/servers/{id}/bans/{user}"),
            (Method::POST, "/api/servers/{id}/leave"),
            (Method::DELETE, "/api/channels/{id}/messages/{message}"),
            (Method::PUT, "/api/channels/{id}/messages/{message}/pin"),
            (Method::POST, "/api/channels/{id}/read"),
            (Method::PUT, "/api/channels/{id}/access"),
            (Method::PUT, "/api/channels/{id}/mute"),
            (Method::DELETE, "/api/channels/{id}/mute"),
            (Method::PUT, "/api/channels/{id}/voice/{user}/mute"),
            (Method::DELETE, "/api/channels/{id}/voice/{user}/mute"),
            (Method::POST, "/api/channels/{id}/voice/{user}/move"),
            (Method::DELETE, "/api/channels/{id}/voice/{user}"),
            (Method::POST, "/api/servers/{id}/categories"),
            (Method::PATCH, "/api/categories/{id}"),
            (Method::DELETE, "/api/categories/{id}"),
            (Method::POST, "/api/servers/{id}/channels/move"),
            (Method::PUT, "/api/categories/{id}/collapse"),
            (Method::DELETE, "/api/categories/{id}/collapse"),
            (Method::POST, "/api/releases/notify"),
            (Method::GET, "/api/realtime"),
            (Method::PUT, "/api/push/devices"),
            (Method::DELETE, "/api/push/devices/{token}"),
            (Method::PUT, "/api/admin/config/plans"),
            (Method::PUT, "/api/admin/config/pricing"),
            (Method::POST, "/api/me/pro/trial"),
            (Method::GET, "/api/admin/users"),
            (Method::PUT, "/api/admin/users/{id}/pro"),
            (Method::DELETE, "/api/admin/users/{id}/pro"),
            (Method::POST, "/api/me/terms"),
            (Method::POST, "/api/users/{id}/report"),
            (Method::POST, "/api/channels/{id}/messages/{message}/report"),
            (Method::GET, "/api/admin/overview"),
            (Method::GET, "/api/admin/reports"),
            (Method::POST, "/api/admin/reports/{id}/resolve"),
            (Method::POST, "/api/admin/reports/{id}/reopen"),
            (Method::PUT, "/api/admin/users/{id}/suspension"),
            (Method::PUT, "/api/servers/{id}/filter"),
            (Method::POST, "/api/servers/{id}/filter/test"),
            (Method::PUT, "/api/servers/{id}/timeouts/{user}"),
            (Method::DELETE, "/api/servers/{id}/timeouts/{user}"),
        ] {
            assert!(rule(&method, path).is_some(), "{method} {path}");
        }
    }

    #[tokio::test]
    async fn the_api_router_limits_public_routes() {
        let state = crate::AppState::new(
            sea_orm::DatabaseConnection::Disconnected,
            "https://noxxie.example".into(),
            crate::google::GoogleConfig {
                desktop: None,
                web: None,
                token_url: String::new(),
            },
        )
        .with_rate_limits();
        let app = crate::router(state, vec![]);
        let mut statuses = Vec::new();
        for _ in 0..6 {
            // The invalid body never reaches the token check, but still counts.
            let request = Request::post("/api/releases/notify")
                .header("content-type", "application/json")
                .extension(ConnectInfo(SocketAddr::from(([198, 51, 100, 10], 1))))
                .body(Body::from("{}"))
                .unwrap();
            statuses.push(app.clone().oneshot(request).await.unwrap().status());
        }
        assert_eq!(
            statuses.last(),
            Some(&StatusCode::TOO_MANY_REQUESTS),
            "{statuses:?}"
        );
    }
}
