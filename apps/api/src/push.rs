//! Push notifications for the iPhone app, through Apple's APNs, and for the
//! Android app, through Firebase (the transport is in [`fcm`](crate::fcm)).
//!
//! Both get voice room arrivals. Android also gets messages and calls: its
//! app closes the WebSocket in the background, so nothing else reaches it.
//!
//! The desktop learns that someone entered a voice room from the realtime
//! event `voice.member.joined` and shows its own notification. A closed
//! iPhone app has no WebSocket, so the API pushes the same alert to the
//! phones of whoever the desktop would alert: members who see the room,
//! aren't in a call themselves, aren't on "do not disturb" and didn't
//! silence the channel. The app shows it whether it is open or closed.
//!
//! Each install of the app registers its device token with `PUT /push/devices`
//! (see [`register`]); the token goes with the session, so logging out stops
//! the notifications. APNs authenticates the API with a JWT signed by the
//! team's `.p8` key (token-based authentication).

use super::*;
use crate::{
    entities::{channel_mute, push_device},
    fcm::{Delivery, Fcm},
    messages::MessageView,
};
use aws_lc_rs::{
    rand::SystemRandom,
    signature::{EcdsaKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING},
};
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use futures_util::StreamExt;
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
/// A voice room's arrival is old news after a while: it is dropped if the
/// phone stays unreachable this long.
const EXPIRATION_SECS: i64 = 5 * 60;
/// Above this many tracked arrivals, the expired ones are dropped.
const PRUNE_AT: usize = 1_000;
/// Device tokens are 32 bytes today (64 hex digits); Apple says they may grow.
const TOKEN_MIN: usize = 64;
const TOKEN_MAX: usize = 200;
/// Firebase tokens have no documented size (around 150 characters today).
const FCM_TOKEN_MIN: usize = 64;
const FCM_TOKEN_MAX: usize = 1024;
/// A message waits this long for a phone that is off.
const MESSAGE_TTL: Wait = Wait::from_secs(24 * 60 * 60);
/// Characters of a message in its notification. Firebase takes 4 KB in all.
const PREVIEW_CHARS: usize = 240;
/// Deliveries to Firebase at once for one event (a large server's message).
const FCM_CONCURRENCY: usize = 32;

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
}

/// When each person last pushed an arrival in each room.
#[derive(Default)]
pub(crate) struct Arrivals(Mutex<HashMap<(Uuid, Uuid), Instant>>);

impl Arrivals {
    /// Whether this arrival may push: not the same person in the same room
    /// moments ago.
    fn fresh(&self, user: Uuid, channel: Uuid) -> bool {
        let mut recent = self.0.lock().unwrap();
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

/// Which service knows a token: one of the APNs hosts for an iPhone
/// (development builds get sandbox tokens), or Firebase for an Android.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Environment {
    Sandbox,
    Production,
    Fcm,
}

impl Environment {
    fn as_str(self) -> &'static str {
        match self {
            Self::Sandbox => "sandbox",
            Self::Production => "production",
            Self::Fcm => "fcm",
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

/// A token as Firebase gives it to the Android app. Case matters, and the
/// `:` in all of them tells it from an iPhone's.
fn valid_fcm_token(token: &str) -> bool {
    (FCM_TOKEN_MIN..=FCM_TOKEN_MAX).contains(&token.len())
        && token.contains(':')
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-'))
}

/// What the Android app needs to receive notifications from this API; `fcm`
/// is null when they are off.
pub(crate) async fn config(State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "fcm": state.fcm.as_ref().map(|fcm| fcm.client_config()) }))
}

/// Registers this install of the iPhone or Android app for push notifications. The token
/// moves to this account and session if another one had it (someone else
/// signed in on the same phone).
pub(crate) async fn register(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Extension(hash): Extension<SessionHash>,
    Json(input): Json<DeviceInput>,
) -> ApiResult<StatusCode> {
    let (token, valid) = if input.environment == Environment::Fcm {
        let valid = valid_fcm_token(&input.token);
        (input.token, valid)
    } else {
        let token = input.token.to_ascii_lowercase();
        let valid = valid_token(&token);
        (token, valid)
    };
    if !valid {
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

/// Stops the notifications on this phone (the user turned them off). Only
/// the account's own tokens: someone else's stays as it is.
pub(crate) async fn unregister(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(token): Path<String>,
) -> ApiResult<StatusCode> {
    let token = if valid_token(&token) {
        token.to_ascii_lowercase()
    } else if valid_fcm_token(&token) {
        token
    } else {
        return Err(ApiError::bad("Token de notificação inválido."));
    };
    push_device::Entity::delete_many()
        .filter(push_device::Column::Token.eq(token))
        .filter(push_device::Column::UserId.eq(user.id))
        .exec(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// One phone to notify, with its owner's language.
struct Device {
    token: String,
    environment: String,
    language: Option<String>,
}

impl Device {
    fn android(&self) -> bool {
        self.environment == Environment::Fcm.as_str()
    }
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

/// The phones of these people, with a live session, who didn't silence the
/// channel. Whoever is `named` in a message hears about it even so.
async fn devices(
    db: &DatabaseConnection,
    users: &HashSet<Uuid>,
    channel: Uuid,
    named: &[Uuid],
) -> ApiResult<Vec<Device>> {
    let now = Utc::now();
    let silenced: HashSet<Uuid> = channel_mute::Entity::find()
        .filter(channel_mute::Column::ChannelId.eq(channel))
        .filter(channel_mute::Column::UserId.is_in(users.iter().copied()))
        .all(db)
        .await?
        .into_iter()
        .filter(|m| m.until.is_none_or(|until| until > now) && !named.contains(&m.user_id))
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

/// Forgets the phones whose app was removed.
async fn forget(db: &DatabaseConnection, gone: Vec<String>) {
    if gone.is_empty() {
        return;
    }
    let removed = push_device::Entity::delete_many()
        .filter(push_device::Column::Token.is_in(gone))
        .exec(db)
        .await;
    if let Err(error) = removed {
        tracing::error!(%error, "Não foi possível apagar tokens de notificação inválidos");
    }
}

/// Sends the same data to the Android phones among `devices`; returns the
/// tokens that are no longer valid.
async fn deliver(fcm: &Fcm, devices: &[Device], data: &Value, ttl: Wait) -> Vec<String> {
    // Collected first: the stream then borrows nothing from a closure over
    // `devices`, which `tokio::spawn` can't prove `Send`.
    let sends: Vec<_> = devices
        .iter()
        .filter(|device| device.android())
        .map(|device| async move {
            (fcm.send(&device.token, data, ttl).await == Delivery::Gone)
                .then(|| device.token.clone())
        })
        .collect();
    futures_util::stream::iter(sends)
        .buffer_unordered(FCM_CONCURRENCY)
        .filter_map(|gone| async move { gone })
        .collect()
        .await
}

/// A message's text for its notification: mentions by name, on one line, cut
/// at [`PREVIEW_CHARS`].
fn preview(content: &str, mentions: &[UserView]) -> String {
    let mut text = content.replace(crate::messages::EVERYONE, "@everyone");
    for id in crate::messages::mentioned(content) {
        let name = mentions
            .iter()
            .find(|person| person.id == id)
            .map_or("…", |person| person.name.as_str());
        text = text.replace(&format!("<@{id}>"), &format!("@{name}"));
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= PREVIEW_CHARS {
        return text;
    }
    let cut: String = text.chars().take(PREVIEW_CHARS - 1).collect();
    format!("{cut}…")
}

/// Pushes a message to the Android phones of who the desktop would alert:
/// whoever sees the channel, except its author, people on "do not disturb"
/// and those who silenced it without being mentioned. The chat of a voice
/// room only concerns who is in the call, whose app is connected. Runs in
/// the background: sending a message never waits for Firebase.
pub(crate) fn message(state: &AppState, channel: &channel::Model, message: &MessageView) {
    let Some(fcm) = state.fcm.clone() else {
        return;
    };
    if channel.kind == "voice" {
        return;
    }
    let (state, channel, message) = (state.clone(), channel.clone(), message.clone());
    tokio::spawn(async move {
        if let Err(error) = push_message(&state, &fcm, &channel, &message).await {
            tracing::error!(error = %error.1, "Não foi possível notificar a mensagem");
        }
    });
}

async fn push_message(
    state: &AppState,
    fcm: &Fcm,
    channel: &channel::Model,
    message: &MessageView,
) -> ApiResult<()> {
    let db = &state.db;
    let mut data = json!({
        "type": "message.created",
        "channelId": channel.id,
        "messageId": message.id,
        "authorId": message.author.id,
        "authorName": message.author.name,
        "text": preview(&message.content, &message.mentions),
        "attachments": message.attachments.len().to_string(),
    });
    let mut recipients = match channel.server_id {
        Some(id) => {
            let server = server::Entity::find_by_id(id)
                .one(db)
                .await?
                .ok_or_else(ApiError::missing)?;
            data["serverId"] = json!(server.id);
            data["serverName"] = json!(server.name);
            data["channelName"] = json!(channel.name);
            match crate::privacy::audience(db, channel).await? {
                Some(audience) => audience,
                None => crate::servers::member_ids(db, id).await?,
            }
        }
        None => {
            let dm = crate::dms::require_participant(db, channel.id, message.author.id).await?;
            HashSet::from([dm.other(message.author.id)])
        }
    };
    recipients.remove(&message.author.id);
    crate::blocks::spare(db, &mut recipients, message.author.id).await?;
    let quiet = state.realtime.do_not_disturb(&recipients);
    recipients.retain(|id| !quiet.contains(id));
    let named: Vec<Uuid> = message.mentions.iter().map(|person| person.id).collect();
    let devices = devices(db, &recipients, channel.id, &named).await?;
    let gone = deliver(fcm, &devices, &data, MESSAGE_TTL).await;
    forget(db, gone).await;
    Ok(())
}

/// The Android phones a call rings on: none on "do not disturb", or when the
/// person silenced the room.
pub(crate) async fn phones(
    state: &AppState,
    user: Uuid,
    channel: Uuid,
) -> ApiResult<Option<Phones>> {
    let Some(fcm) = state.fcm.clone() else {
        return Ok(None);
    };
    let person = HashSet::from([user]);
    if !state.realtime.do_not_disturb(&person).is_empty() {
        return Ok(None);
    }
    let mut devices = devices(&state.db, &person, channel, &[]).await?;
    devices.retain(Device::android);
    Ok((!devices.is_empty()).then_some(Phones { fcm, devices }))
}

pub(crate) struct Phones {
    fcm: Arc<Fcm>,
    devices: Vec<Device>,
}

impl Phones {
    /// Tells them a call started or stopped ringing; useless once it is over.
    pub(crate) async fn tell(&self, db: &DatabaseConnection, data: &Value) {
        let gone = deliver(
            &self.fcm,
            &self.devices,
            data,
            crate::realtime::RING_TIMEOUT,
        )
        .await;
        forget(db, gone).await;
    }
}

/// Pushes "`user` entered #`channel`" to the phones of `audience` (who sees
/// the room) who would get the desktop's alert: not the person who entered,
/// nobody in a call or on "do not disturb", nobody who silenced the channel.
/// Runs in the background: the join never waits for the push services.
pub(crate) fn voice_arrival(
    state: &AppState,
    user: &UserView,
    channel: &channel::Model,
    server: &server::Model,
    audience: &HashSet<Uuid>,
) {
    let (apns, fcm) = (state.apns.clone(), state.fcm.clone());
    if apns.is_none() && fcm.is_none() {
        return;
    }
    let (arrivals, shared) = (state.arrivals.clone(), state.shared.clone());
    let busy = state.realtime.busy(audience);
    let mut recipients: HashSet<Uuid> = audience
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
        // The same person in the same room moments ago, on any instance.
        let name = format!("arrival:{}:{}", user.id, channel.id);
        let counted = match &shared {
            Some(shared) => shared.count(&name, REPEAT_COOLDOWN).await,
            None => None,
        };
        let fresh = match counted {
            Some((count, _)) => count == 1,
            None => arrivals.fresh(user.id, channel.id),
        };
        if !fresh {
            return;
        }
        if let Err(error) = crate::blocks::spare(&db, &mut recipients, user.id).await {
            tracing::error!(error = %error.1, "Não foi possível conferir os bloqueios");
            return;
        }
        let devices = match devices(&db, &recipients, channel.id, &[]).await {
            Ok(devices) => devices,
            Err(error) => {
                tracing::error!(error = %error.1, "Não foi possível listar os aparelhos a notificar");
                return;
            }
        };
        let iphones = async {
            let Some(apns) = &apns else {
                return Vec::new();
            };
            let sends = devices
                .iter()
                .filter(|device| !device.android())
                .map(|device| {
                    let payload =
                        arrival_payload(device.language.as_deref(), &user, &channel, &server);
                    async move {
                        apns.send(device, &payload)
                            .await
                            .then(|| device.token.clone())
                    }
                });
            let gone = futures_util::future::join_all(sends).await;
            gone.into_iter().flatten().collect::<Vec<_>>()
        };
        let androids = async {
            let Some(fcm) = &fcm else {
                return Vec::new();
            };
            let data = json!({
                "type": "voice.member.joined",
                "serverId": server.id, "serverName": server.name,
                "channelId": channel.id, "channelName": channel.name,
                "userId": user.id, "userName": user.name,
            });
            let ttl = Wait::from_secs(EXPIRATION_SECS as u64);
            deliver(fcm, &devices, &data, ttl).await
        };
        let (mut gone, more) = tokio::join!(iphones, androids);
        gone.extend(more);
        forget(&db, gone).await;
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
        let arrivals = Arrivals::default();
        let (user, room, other) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        assert!(arrivals.fresh(user, room));
        assert!(!arrivals.fresh(user, room));
        assert!(arrivals.fresh(user, other));
    }

    #[test]
    fn validates_device_tokens() {
        assert!(valid_token(&"ab".repeat(32)));
        assert!(!valid_token(&"ab".repeat(31)));
        assert!(!valid_token(&format!("{}zz", "ab".repeat(32))));
        assert!(!valid_token(&"a".repeat(TOKEN_MAX + 1)));
    }

    #[test]
    fn validates_firebase_tokens() {
        let token = format!("dQw4w9WgXcQ:APA91b{}", "aZ0_-".repeat(26));
        assert!(valid_fcm_token(&token));
        assert!(!valid_fcm_token("curto:demais"));
        assert!(!valid_fcm_token(&"ab".repeat(70)), "an iPhone's token");
        assert!(!valid_fcm_token(&format!("{token}/../x")));
        assert!(!valid_fcm_token(&format!(
            "a:{}",
            "b".repeat(FCM_TOKEN_MAX)
        )));
    }

    #[test]
    fn previews_name_people_and_fit_the_notification() {
        let ana = UserView {
            id: Uuid::new_v4(),
            name: "Ana".into(),
            ..Default::default()
        };
        let text = format!("oi <@{}>,\n\n veja <@everyone> <@{}>", ana.id, Uuid::nil());
        assert_eq!(preview(&text, &[ana]), "oi @Ana, veja @everyone @…");
        let long = preview(&"é".repeat(4000), &[]);
        assert_eq!(long.chars().count(), PREVIEW_CHARS);
        assert!(long.ends_with('…'));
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
