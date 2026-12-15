//! Push notifications for the iPhone app, through Apple's APNs.
//!
//! The desktop learns that someone entered a voice room from the realtime
//! event `voice.member.joined` and shows its own notification. A closed
//! iPhone app has no WebSocket, so the API pushes the same alert to the
//! iPhones of whoever the desktop would alert: members who see the room,
//! aren't in a call themselves, aren't on "do not disturb" and didn't
//! silence the channel. The app shows it whether it is open or closed.
//!
//! Each install of the app registers its device token with `PUT /push/devices`
//! (see [`register`]); the token goes with the session, so logging out stops
//! the notifications. APNs authenticates the API with a JWT signed by the
//! team's `.p8` key (token-based authentication).

use super::*;
use crate::entities::{channel_mute, push_device};
use aws_lc_rs::{
    rand::SystemRandom,
    signature::{EcdsaKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING},
};
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::{Duration as Wait, Instant},
};

const PRODUCTION_URL: &str = "https://api.push.apple.com";
const SANDBOX_URL: &str = "https://api.sandbox.push.apple.com";
/// The iPhone app's bundle id (`xtool.yml` in the iOS repository).
const DEFAULT_TOPIC: &str = "dev.noxxie.ios";
/// APNs accepts a provider token for an hour and rejects refreshing it more
/// than once every 20 minutes.
const TOKEN_TTL: Wait = Wait::from_secs(40 * 60);
/// The same person entering the same room again within this time (a flaky
/// connection, leaving and coming back) doesn't push again.
const REPEAT_COOLDOWN: Wait = Wait::from_secs(120);
/// A voice room's arrival is old news after a while: APNs drops it if the
/// phone stays unreachable this long.
const EXPIRATION_SECS: i64 = 5 * 60;
/// Above this many tracked arrivals, the expired ones are dropped.
const PRUNE_AT: usize = 1_000;
/// Device tokens are 32 bytes today (64 hex digits); Apple says they may grow.
const TOKEN_MIN: usize = 64;
const TOKEN_MAX: usize = 200;

pub struct ApnsConfig {
    pub key_id: String,
    pub team_id: String,
    /// The `.p8` key downloaded from the Apple Developer site (PEM).
    pub key: String,
    /// The app's bundle id.
    pub topic: String,
    /// Hosts for production and development (sandbox) tokens.
    pub production_url: String,
    pub sandbox_url: String,
}

impl ApnsConfig {
    /// `APNS_KEY_ID`, `APNS_TEAM_ID` and the key in `APNS_KEY` (the PEM, with
    /// `\n` allowed for line breaks) or in the file at `APNS_KEY_PATH`.
    /// `APNS_TOPIC` defaults to the app's bundle id.
    pub fn from_env() -> Option<Self> {
        let var = |name: &str| {
            std::env::var(name)
                .ok()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let key = match var("APNS_KEY") {
            Some(key) => key.replace("\\n", "\n"),
            None => std::fs::read_to_string(var("APNS_KEY_PATH")?).ok()?,
        };
        Some(Self {
            key_id: var("APNS_KEY_ID")?,
            team_id: var("APNS_TEAM_ID")?,
            key,
            topic: var("APNS_TOPIC").unwrap_or_else(|| DEFAULT_TOPIC.into()),
            production_url: PRODUCTION_URL.into(),
            sandbox_url: SANDBOX_URL.into(),
        })
    }
}

pub struct Apns {
    config: ApnsConfig,
    key: EcdsaKeyPair,
    /// APNs only speaks HTTP/2.
    http: reqwest::Client,
    /// The provider token and when it was signed.
    token: Mutex<Option<(String, Instant)>>,
    /// When each person last pushed an arrival in each room.
    recent: Mutex<HashMap<(Uuid, Uuid), Instant>>,
}

/// Reads the `.p8` key: PKCS#8 (what Apple hands out) or SEC1.
fn parse_key(pem: &str) -> Result<EcdsaKeyPair, &'static str> {
    let body: String = pem
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("-----"))
        .collect();
    let der = STANDARD
        .decode(body)
        .map_err(|_| "a chave do APNs não é um PEM válido")?;
    EcdsaKeyPair::from_private_key_der(&ECDSA_P256_SHA256_FIXED_SIGNING, &der)
        .map_err(|_| "a chave do APNs não é uma chave P-256")
}

impl Apns {
    pub fn new(config: ApnsConfig) -> Result<Self, &'static str> {
        let key = parse_key(&config.key)?;
        let http = reqwest::Client::builder()
            .http2_prior_knowledge()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|_| "não foi possível criar o cliente HTTP/2 do APNs")?;
        Ok(Self {
            config,
            key,
            http,
            token: Mutex::new(None),
            recent: Mutex::new(HashMap::new()),
        })
    }

    /// The JWT APNs expects in `authorization`, reused while it is fresh.
    fn bearer(&self) -> Result<String, &'static str> {
        let mut cached = self.token.lock().unwrap();
        if let Some((token, signed)) = cached.as_ref() {
            if signed.elapsed() < TOKEN_TTL {
                return Ok(token.clone());
            }
        }
        let header = json!({ "alg": "ES256", "kid": self.config.key_id });
        let claims = json!({ "iss": self.config.team_id, "iat": Utc::now().timestamp() });
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        let signature = self
            .key
            .sign(&SystemRandom::new(), input.as_bytes())
            .map_err(|_| "não foi possível assinar o token do APNs")?;
        let token = format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.as_ref()));
        *cached = Some((token.clone(), Instant::now()));
        Ok(token)
    }

    /// Whether this arrival may push: not the same person in the same room
    /// moments ago.
    fn fresh(&self, user: Uuid, channel: Uuid) -> bool {
        let mut recent = self.recent.lock().unwrap();
        if recent.len() > PRUNE_AT {
            recent.retain(|_, at| at.elapsed() < REPEAT_COOLDOWN);
        }
        match recent.get(&(user, channel)) {
            Some(at) if at.elapsed() < REPEAT_COOLDOWN => false,
            _ => {
                recent.insert((user, channel), Instant::now());
                true
            }
        }
    }

    /// Sends one notification; returns whether APNs says the token is no
    /// longer valid (the app was removed, or the token belongs elsewhere).
    async fn send(&self, device: &Device, payload: &Value) -> bool {
        let base = if device.environment == Environment::Sandbox.as_str() {
            &self.config.sandbox_url
        } else {
            &self.config.production_url
        };
        let bearer = match self.bearer() {
            Ok(bearer) => bearer,
            Err(error) => {
                tracing::error!(error, "Notificação push não enviada");
                return false;
            }
        };
        let expiration = Utc::now().timestamp() + EXPIRATION_SECS;
        let response = self
            .http
            .post(format!("{base}/3/device/{}", device.token))
            .bearer_auth(bearer)
            .header("apns-topic", &self.config.topic)
            .header("apns-push-type", "alert")
            .header("apns-priority", "10")
            .header("apns-expiration", expiration.to_string())
            .json(payload)
            .send()
            .await;
        let response = match response {
            Ok(response) => response,
            Err(error) => {
                tracing::warn!(%error, "Não foi possível falar com o APNs");
                return false;
            }
        };
        let status = response.status();
        if status.is_success() {
            return false;
        }
        let reason = response
            .json::<Value>()
            .await
            .ok()
            .and_then(|body| body["reason"].as_str().map(str::to_owned))
            .unwrap_or_default();
        if reason == "ExpiredProviderToken" {
            *self.token.lock().unwrap() = None;
        }
        let gone = status == StatusCode::GONE
            || matches!(reason.as_str(), "BadDeviceToken" | "DeviceTokenNotForTopic");
        if !gone {
            tracing::warn!(%status, reason, "O APNs recusou a notificação push");
        }
        gone
    }
}

/// Which APNs host knows a token: development builds get sandbox tokens.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Environment {
    Sandbox,
    Production,
}

impl Environment {
    fn as_str(self) -> &'static str {
        match self {
            Self::Sandbox => "sandbox",
            Self::Production => "production",
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct DeviceInput {
    token: String,
    environment: Environment,
}

/// A token in hex, as the app gets it from `didRegisterForRemoteNotifications`.
fn valid_token(token: &str) -> bool {
    (TOKEN_MIN..=TOKEN_MAX).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Registers this install of the iPhone app for push notifications. The token
/// moves to this account and session if another one had it (someone else
/// signed in on the same phone).
pub(crate) async fn register(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Extension(hash): Extension<SessionHash>,
    Json(input): Json<DeviceInput>,
) -> ApiResult<StatusCode> {
    let token = input.token.to_ascii_lowercase();
    if !valid_token(&token) {
        return Err(ApiError::bad("Token de notificação inválido."));
    }
    let device = push_device::ActiveModel {
        token: Set(token),
        user_id: Set(user.id),
        session_hash: Set(hash.0),
        environment: Set(input.environment.as_str().into()),
        updated_at: Set(Utc::now()),
    };
    push_device::Entity::insert(device)
        .on_conflict(
            OnConflict::column(push_device::Column::Token)
                .update_columns([
                    push_device::Column::UserId,
                    push_device::Column::SessionHash,
                    push_device::Column::Environment,
                    push_device::Column::UpdatedAt,
                ])
                .to_owned(),
        )
        .exec(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Stops the notifications on this iPhone (the user turned them off). Only
/// the account's own tokens: someone else's stays as it is.
pub(crate) async fn unregister(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(token): Path<String>,
) -> ApiResult<StatusCode> {
    let token = token.to_ascii_lowercase();
    if !valid_token(&token) {
        return Err(ApiError::bad("Token de notificação inválido."));
    }
    push_device::Entity::delete_many()
        .filter(push_device::Column::Token.eq(token))
        .filter(push_device::Column::UserId.eq(user.id))
        .exec(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// One iPhone to notify, with its owner's language.
struct Device {
    token: String,
    environment: String,
    language: Option<String>,
}

/// The notification's title, in the recipient's language, as the desktop
/// words it (`joinedVoice` in its locales).
fn joined_title(language: Option<&str>, name: &str, channel: &str) -> String {
    match language {
        Some("en") => format!("{name} joined #{channel}"),
        Some("es") => format!("{name} entró a #{channel}"),
        _ => format!("{name} entrou em #{channel}"),
    }
}

fn arrival_payload(
    language: Option<&str>,
    user: &UserView,
    channel: &channel::Model,
    server: &server::Model,
) -> Value {
    json!({
        "aps": {
            "alert": { "title": joined_title(language, &user.name, &channel.name), "body": server.name },
            "sound": "default",
            // Grouped by room in the notification center.
            "thread-id": format!("voice-{}", channel.id),
        },
        "type": "voice.member.joined",
        "serverId": server.id,
        "channelId": channel.id,
    })
}

/// The iPhones of these people, with a live session, who didn't silence the
/// channel.
async fn devices(
    db: &DatabaseConnection,
    users: &HashSet<Uuid>,
    channel: Uuid,
) -> ApiResult<Vec<Device>> {
    let now = Utc::now();
    let silenced: HashSet<Uuid> = channel_mute::Entity::find()
        .filter(channel_mute::Column::ChannelId.eq(channel))
        .filter(channel_mute::Column::UserId.is_in(users.iter().copied()))
        .all(db)
        .await?
        .into_iter()
        .filter(|m| m.until.is_none_or(|until| until > now))
        .map(|m| m.user_id)
        .collect();
    let rows: Vec<_> = push_device::Entity::find()
        .filter(
            push_device::Column::UserId
                .is_in(users.iter().filter(|id| !silenced.contains(id)).copied()),
        )
        .all(db)
        .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let live: HashSet<String> = session::Entity::find()
        .filter(session::Column::TokenHash.is_in(rows.iter().map(|d| d.session_hash.clone())))
        .filter(session::Column::ExpiresAt.gt(now))
        .all(db)
        .await?
        .into_iter()
        .map(|s| s.token_hash)
        .collect();
    let languages: HashMap<Uuid, Option<String>> = user::Entity::find()
        .filter(user::Column::Id.is_in(rows.iter().map(|d| d.user_id)))
        .all(db)
        .await?
        .into_iter()
        .map(|u| (u.id, u.language))
        .collect();
    Ok(rows
        .into_iter()
        .filter(|d| live.contains(&d.session_hash))
        .map(|d| Device {
            language: languages.get(&d.user_id).cloned().flatten(),
            token: d.token,
            environment: d.environment,
        })
        .collect())
}

/// Pushes "`user` entered #`channel`" to the iPhones of `audience` (who sees
/// the room) who would get the desktop's alert: not the person who entered,
/// nobody in a call or on "do not disturb", nobody who silenced the channel.
/// Runs in the background: the join never waits for APNs.
pub(crate) fn voice_arrival(
    state: &AppState,
    user: &UserView,
    channel: &channel::Model,
    server: &server::Model,
    audience: &HashSet<Uuid>,
) {
    let Some(apns) = state.apns.clone() else {
        return;
    };
    if !apns.fresh(user.id, channel.id) {
        return;
    }
    let busy = state.realtime.busy(audience);
    let recipients: HashSet<Uuid> = audience
        .iter()
        .filter(|id| **id != user.id && !busy.contains(id))
        .copied()
        .collect();
    if recipients.is_empty() {
        return;
    }
    let (db, user, channel, server) = (
        state.db.clone(),
        user.clone(),
        channel.clone(),
        server.clone(),
    );
    // Abandoned on shutdown: at worst a notification is lost.
    tokio::spawn(async move {
        let devices = match devices(&db, &recipients, channel.id).await {
            Ok(devices) => devices,
            Err(error) => {
                tracing::error!(error = %error.1, "Não foi possível listar os iPhones a notificar");
                return;
            }
        };
        let sends = devices.iter().map(|device| {
            let payload = arrival_payload(device.language.as_deref(), &user, &channel, &server);
            let apns = apns.clone();
            async move {
                apns.send(device, &payload)
                    .await
                    .then(|| device.token.clone())
            }
        });
        let gone: Vec<String> = futures_util::future::join_all(sends)
            .await
            .into_iter()
            .flatten()
            .collect();
        if !gone.is_empty() {
            let removed = push_device::Entity::delete_many()
                .filter(push_device::Column::Token.is_in(gone))
                .exec(&db)
                .await;
            if let Err(error) = removed {
                tracing::error!(%error, "Não foi possível apagar tokens de notificação inválidos");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{KeyPair, UnparsedPublicKey, ECDSA_P256_SHA256_FIXED};

    pub(crate) fn test_key() -> String {
        let pkcs8 =
            EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
                .unwrap();
        let body = STANDARD.encode(pkcs8.as_ref());
        format!("-----BEGIN PRIVATE KEY-----\n{body}\n-----END PRIVATE KEY-----\n")
    }

    fn config(key: String) -> ApnsConfig {
        ApnsConfig {
            key_id: "ABC123DEFG".into(),
            team_id: "TEAM456789".into(),
            key,
            topic: DEFAULT_TOPIC.into(),
            production_url: PRODUCTION_URL.into(),
            sandbox_url: SANDBOX_URL.into(),
        }
    }

    #[test]
    fn signs_a_provider_token_apple_can_verify() {
        let apns = Apns::new(config(test_key())).unwrap();
        let token = apns.bearer().unwrap();
        let parts: Vec<_> = token.split('.').collect();
        assert_eq!(parts.len(), 3);
        let header: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
        assert_eq!(header, json!({ "alg": "ES256", "kid": "ABC123DEFG" }));
        let claims: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(claims["iss"], "TEAM456789");
        assert!(claims["iat"].as_i64().unwrap() > 0);
        let signature = URL_SAFE_NO_PAD.decode(parts[2]).unwrap();
        assert_eq!(signature.len(), 64, "JWS wants r||s, not DER");
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, apns.key.public_key().as_ref())
            .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &signature)
            .unwrap();
        // Reused while fresh.
        assert_eq!(apns.bearer().unwrap(), token);
    }

    #[test]
    fn rejects_a_key_that_is_not_p256() {
        assert!(Apns::new(config(
            "-----BEGIN PRIVATE KEY-----\nnão é base64\n-----END PRIVATE KEY-----".into()
        ))
        .is_err());
        assert!(Apns::new(config(format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----",
            STANDARD.encode([1u8; 40])
        )))
        .is_err());
    }

    #[test]
    fn the_same_arrival_pushes_once_in_a_while() {
        let apns = Apns::new(config(test_key())).unwrap();
        let (user, room, other) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        assert!(apns.fresh(user, room));
        assert!(!apns.fresh(user, room));
        assert!(apns.fresh(user, other));
    }

    #[test]
    fn validates_device_tokens() {
        assert!(valid_token(&"ab".repeat(32)));
        assert!(!valid_token(&"ab".repeat(31)));
        assert!(!valid_token(&format!("{}zz", "ab".repeat(32))));
        assert!(!valid_token(&"a".repeat(TOKEN_MAX + 1)));
    }

    #[test]
    fn titles_follow_the_recipients_language() {
        assert_eq!(joined_title(None, "Ana", "geral"), "Ana entrou em #geral");
        assert_eq!(
            joined_title(Some("pt-BR"), "Ana", "geral"),
            "Ana entrou em #geral"
        );
        assert_eq!(
            joined_title(Some("en"), "Ana", "geral"),
            "Ana joined #geral"
        );
        assert_eq!(
            joined_title(Some("es"), "Ana", "geral"),
            "Ana entró a #geral"
        );
    }
}
