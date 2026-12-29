use super::*;
use crate::plans::RoomLimits;
use crate::presence::Status;
use axum::{
    extract::ws::{Message, WebSocket, WebSocketUpgrade},
    http::HeaderMap,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{SinkExt, StreamExt};
use hmac::{Hmac, Mac};
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering},
        Mutex,
    },
    time::Instant,
};
use tokio::{
    sync::{broadcast, watch, RwLock},
    time::{interval, timeout, Duration as Timeout},
};

mod cluster;
pub(crate) use cluster::{DiscordSignal, Realtime};
mod annotations;
use annotations::{Board, Color, DrawMode, DrawPolicy, Point, Tool};
mod reactions;
use reactions::Reaction;
mod tables;
pub(crate) use tables::TableRoom;
use tables::{Arrival, Seat};

/// A point in time, in milliseconds. It comes from the operation being applied
/// (see [`cluster`]), so every instance takes the same decisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Moment(i64);

impl Moment {
    fn duration_since(self, earlier: Moment) -> std::time::Duration {
        std::time::Duration::from_millis(self.0.saturating_sub(earlier.0).max(0) as u64)
    }
}

/// Answer to an operation whose access checks are out of date: someone's
/// access changed since they were made, so they must be made again.
#[derive(Debug)]
pub(crate) struct Stale;

#[derive(Clone)]
struct Event {
    recipients: Vec<Uuid>,
    payload: Value,
    close: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Client {
    user: UserView,
    session: String,
    watching: Option<Uuid>,
    voice: Option<Voice>,
    /// Channels this connection was allowed to type in, and who sees it.
    typing: HashMap<Uuid, Scope>,
    /// The API instance that holds the socket.
    replica: Uuid,
    /// Resumed from another instance with its place in a call, until the app
    /// joins that call again (or [`Hub::settle`] gives the place up).
    held: bool,
}

/// Who can see activity in a channel.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Scope {
    /// The server's audience (everyone watching it or in one of its calls).
    Server(Uuid),
    /// The other person of a direct conversation.
    Direct(Uuid),
}

/// A person typing is announced at most this often per channel; clients
/// hide the indicator when the announcements stop.
const TYPING_INTERVAL: std::time::Duration = std::time::Duration::from_secs(2);

/// Open connections an account may keep at once (app, browser tabs, devices).
const MAX_CONNECTIONS_PER_USER: usize = 10;

#[derive(Clone, Serialize, Deserialize)]
struct Voice {
    channel: Uuid,
    server: Uuid,
    /// The participant's own microphone switch.
    muted: bool,
    /// Silenced by the moderation (`members.voice_muted`): the microphone
    /// stays off whatever `voice.state` says, until someone lifts it.
    server_muted: bool,
    deafened: bool,
    /// Sharing the screen: the video arrives over the peer connections.
    screen: bool,
    /// Webcam on: the video arrives over the peer connections.
    camera: bool,
    /// The shared screen carries the computer's audio (only while `screen`).
    screen_audio: bool,
    /// Who may draw on the shared screen (only while `screen`).
    draw: DrawPolicy,
    /// People who may share their screen at once in the room, from the plan
    /// of the server's owner when this connection joined.
    screens: usize,
    /// The app knows the table mode.
    tables: bool,
    /// Where they sit, while the room is in table mode.
    seat: Option<Seat>,
}

/// What a participant turned on or off in the call (`voice.state`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Controls {
    pub muted: bool,
    pub deafened: bool,
    pub screen: bool,
    pub camera: bool,
    pub screen_audio: bool,
}

/// How long a call to join a voice room rings before it counts as unanswered.
pub(crate) const RING_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// The same person can be called again by the same caller only after this.
const RING_INTERVAL: std::time::Duration = std::time::Duration::from_secs(15);

/// Calls a person may have ringing at once.
const MAX_RINGS_PER_CALLER: usize = 5;

/// Someone in a voice room calling another member into it (`voice.ring`).
#[derive(Clone, Serialize, Deserialize)]
struct Ring {
    caller: UserView,
    target: UserView,
    channel: Uuid,
    started: Moment,
    /// Dropped with the call: whoever waits on the other side learns that it
    /// stopped ringing, whatever the reason.
    #[serde(skip, default = "unheard")]
    _ringing: Arc<watch::Sender<()>>,
}

/// A ring copied from another instance: nobody waits for its end here.
fn unheard() -> Arc<watch::Sender<()>> {
    Arc::new(watch::channel(()).0)
}

/// Why a call stopped ringing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum RingEnd {
    /// The person joined the room.
    Accepted,
    Declined,
    /// Nobody answered in [`RING_TIMEOUT`].
    Timeout,
    /// The caller left the room (or it was deleted).
    Cancelled,
}

impl RingEnd {
    fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Declined => "declined",
            Self::Timeout => "timeout",
            Self::Cancelled => "cancelled",
        }
    }
}

pub(crate) struct Hub {
    /// Serializes database access changes and hub eviction against admission,
    /// including commands waiting on database queries after authorization.
    pub(crate) access: RwLock<()>,
    clients: Mutex<HashMap<Uuid, Client>>,
    events: broadcast::Sender<Event>,
    activities: Mutex<HashMap<Uuid, crate::activity::Activity>>,
    /// Last typing announcement relayed per (user, channel).
    typing: Mutex<HashMap<(Uuid, Uuid), Moment>>,
    /// Status each user chose (idle, do not disturb); online when absent.
    statuses: Mutex<HashMap<Uuid, Status>>,
    /// Calls ringing now, by (caller, called person). Locked after `clients`.
    rings: Mutex<HashMap<(Uuid, Uuid), Ring>>,
    /// When each caller last called each person, to throttle repeated calls.
    rung: Mutex<HashMap<(Uuid, Uuid), Moment>>,
    /// Drawings on each shared screen, by the sharer's connection. Locked after `clients`.
    boards: Mutex<HashMap<Uuid, Board>>,
    /// Pointer and drawing events each connection sent this second, since when.
    budgets: Mutex<HashMap<Uuid, (Moment, u32)>>,
    /// When each account last asked to draw on each screen.
    asks: Mutex<HashMap<(Uuid, Uuid), Moment>>,
    /// When each account last reacted in a call.
    reacted: Mutex<HashMap<Uuid, Moment>>,
    /// Rooms with people that are in table mode. Locked after `clients`.
    table_rooms: Mutex<HashMap<Uuid, TableRoom>>,
    /// Seat changes each account made lately, since when.
    seated: Mutex<HashMap<Uuid, (Moment, u32)>>,
    /// Connections that ended in this process, and when. Their ids cannot be
    /// resumed here: the others were already told they left (see [`Hub::connect`]).
    departed: Mutex<HashMap<Uuid, Moment>>,
    /// Connections that resumed their id (with a valid proof) and haven't
    /// joined a call yet: only these may rejoin it quietly (`voice.join` with
    /// `resume`).
    resumed: Mutex<HashSet<Uuid>>,
    /// Key of the resume proofs (see [`resume_mac`]).
    resume_key: Vec<u8>,
    /// Who sees each private channel the hub knows of, with its server (see
    /// [`crate::privacy`]): its call and typing reach only them. Filled when
    /// someone joins its call or types there, and by `restrict_server`
    /// whenever access changes. Locked after `clients`.
    restricted: Mutex<HashMap<Uuid, (Uuid, HashSet<Uuid>)>>,
    /// The process is shutting down (see [`Hub::shutdown`]): connections end
    /// without telling anyone that people left the calls or went offline.
    draining: AtomicBool,
    /// Time of the operation being applied; 0 outside a cluster, where the
    /// system clock is used.
    clock: AtomicI64,
    /// Goes up whenever someone may have lost access to something. Access
    /// checked under an older value must be checked again.
    epoch: AtomicU64,
    /// The Discord gateway is connected and receiving presences.
    discord_live: AtomicBool,
    /// Linked Discord accounts whose presence the gateway has seen.
    discord_seen: Mutex<HashSet<String>>,
    /// Turns `true` when every connection must close with 1012 (Service Restart).
    closing: watch::Sender<bool>,
}

/// How long the id of a connection that ended stays in [`Hub::departed`].
const DEPARTED_TTL: std::time::Duration = std::time::Duration::from_secs(600);

/// Close code that tells the app the API is restarting (a deploy): it
/// reconnects right away, without the backoff, and resumes its call.
const SERVICE_RESTART: u16 = 1012;

/// Proof that a connection id was given to this account and session, so the
/// app can ask for the same id after the API restarts. Keyed by a secret kept
/// in the database ([`stored_resume_key`]): the same in every process and
/// instance, and unknown to the apps, which only ever see the proofs.
fn resume_mac(key: &[u8], user: Uuid, session: &str, id: Uuid) -> Hmac<sha2::Sha256> {
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(key).expect("HMAC key");
    mac.update(b"noxxie-realtime-resume:");
    mac.update(user.as_bytes());
    mac.update(id.as_bytes());
    mac.update(session.as_bytes());
    mac
}

fn resume_proof(key: &[u8], user: Uuid, session: &str, id: Uuid) -> String {
    STANDARD.encode(resume_mac(key, user, session, id).finalize().into_bytes())
}

/// Compared in constant time.
fn valid_resume(key: &[u8], user: Uuid, session: &str, id: Uuid, proof: &str) -> bool {
    STANDARD.decode(proof).is_ok_and(|proof| {
        resume_mac(key, user, session, id)
            .verify_slice(&proof)
            .is_ok()
    })
}

/// The key of the resume proofs, created by the `ServerSecrets` migration.
pub(crate) async fn stored_resume_key(db: &DatabaseConnection) -> Result<Vec<u8>, DbErr> {
    let row = db
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT value FROM server_secrets WHERE name = $1",
            ["realtime_resume".into()],
        ))
        .await?
        .ok_or_else(|| DbErr::RecordNotFound("server_secrets.realtime_resume".into()))?;
    let key: Vec<u8> = row.try_get("", "value")?;
    if key.len() < 32 {
        return Err(DbErr::Custom(
            "server_secrets.realtime_resume is too short".into(),
        ));
    }
    Ok(key)
}

impl Hub {
    pub(crate) fn new() -> Self {
        // A key of this process alone, replaced by the stored one in the API
        // (`AppState::with_stored_secrets`): proofs don't survive a restart.
        let resume_key = [Uuid::new_v4(), Uuid::new_v4()]
            .iter()
            .flat_map(|id| *id.as_bytes())
            .collect();
        Self::with_resume_key(resume_key)
    }

    pub(crate) fn with_resume_key(resume_key: Vec<u8>) -> Self {
        Self {
            access: RwLock::new(()),
            departed: Mutex::new(HashMap::new()),
            resumed: Mutex::new(HashSet::new()),
            resume_key,
            restricted: Mutex::new(HashMap::new()),
            draining: AtomicBool::new(false),
            clock: AtomicI64::new(0),
            epoch: AtomicU64::new(0),
            discord_live: AtomicBool::new(false),
            discord_seen: Mutex::default(),
            closing: watch::channel(false).0,
            clients: Mutex::new(HashMap::new()),
            activities: Mutex::new(HashMap::new()),
            statuses: Mutex::new(HashMap::new()),
            typing: Mutex::new(HashMap::new()),
            rings: Mutex::new(HashMap::new()),
            rung: Mutex::new(HashMap::new()),
            boards: Mutex::new(HashMap::new()),
            budgets: Mutex::new(HashMap::new()),
            asks: Mutex::new(HashMap::new()),
            reacted: Mutex::new(HashMap::new()),
            table_rooms: Mutex::new(HashMap::new()),
            seated: Mutex::new(HashMap::new()),
            events: broadcast::channel(512).0,
        }
    }

    fn now(&self) -> Moment {
        match self.clock.load(Ordering::SeqCst) {
            0 => Moment(Utc::now().timestamp_millis()),
            now => Moment(now),
        }
    }

    /// The value access checks made from now on are good for.
    pub(crate) fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    fn access_changed(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
    }

    fn emit(&self, recipients: Vec<Uuid>, payload: Value, close: bool) {
        let _ = self.events.send(Event {
            recipients,
            payload,
            close,
        });
    }

    fn direct(&self, id: Uuid, payload: Value) {
        self.emit(vec![id], payload, false);
    }

    /// The server's audience, limited to these accounts when given.
    fn audience_of(
        clients: &HashMap<Uuid, Client>,
        server: Uuid,
        allowed: Option<&HashSet<Uuid>>,
    ) -> Vec<Uuid> {
        clients
            .iter()
            .filter(|(_, c)| {
                c.watching == Some(server) || c.voice.as_ref().is_some_and(|v| v.server == server)
            })
            .filter(|(_, c)| allowed.is_none_or(|users| users.contains(&c.user.id)))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Who of the server's audience sees this channel: everyone, unless it
    /// is a private one the hub knows of.
    fn channel_audience(
        &self,
        clients: &HashMap<Uuid, Client>,
        server: Uuid,
        channel: Uuid,
    ) -> Vec<Uuid> {
        let restricted = self.restricted.lock().unwrap();
        Self::audience_of(
            clients,
            server,
            restricted.get(&channel).map(|(_, users)| users),
        )
    }

    /// Whether this account sees the channel, as far as the hub knows.
    fn sees(&self, user: Uuid, channel: Uuid) -> bool {
        self.restricted
            .lock()
            .unwrap()
            .get(&channel)
            .is_none_or(|(_, users)| users.contains(&user))
    }

    /// Who sees a private channel (`None` once it is public again).
    pub(crate) fn restrict(&self, server: Uuid, channel: Uuid, users: Option<HashSet<Uuid>>) {
        let mut restricted = self.restricted.lock().unwrap();
        match users {
            Some(users) => restricted.insert(channel, (server, users)),
            None => restricted.remove(&channel),
        };
    }

    /// The private channels of a server and who sees each, after access
    /// changed. Whoever lost a room they are talking in leaves the call, and
    /// nobody keeps typing where they no longer see.
    pub(crate) fn restrict_server(&self, server: Uuid, private: HashMap<Uuid, HashSet<Uuid>>) {
        self.access_changed();
        let mut clients = self.clients.lock().unwrap();
        let changed: HashSet<Uuid> = {
            let mut restricted = self.restricted.lock().unwrap();
            let mut changed: HashSet<Uuid> = restricted
                .iter()
                .filter(|(_, (s, _))| *s == server)
                .map(|(channel, _)| *channel)
                .collect();
            restricted.retain(|_, (s, _)| *s != server);
            changed.extend(private.keys().copied());
            for (channel, users) in private {
                restricted.insert(channel, (server, users));
            }
            changed
        };
        let mut left = Vec::new();
        for (id, client) in clients.iter_mut() {
            client
                .typing
                .retain(|channel, _| !changed.contains(channel));
            let lost = client.voice.as_ref().is_some_and(|v| {
                v.server == server
                    && changed.contains(&v.channel)
                    && !self.sees(client.user.id, v.channel)
            });
            if lost {
                left.push((*id, client.voice.take().unwrap()));
            }
        }
        for (id, voice) in left {
            self.direct(
                id,
                json!({ "type": "voice.left", "channelId": voice.channel, "reason": "access" }),
            );
            self.changed(&clients, &voice);
        }
    }

    fn participants(clients: &HashMap<Uuid, Client>, channel: Uuid) -> Vec<Value> {
        let mut members: Vec<_> = clients.iter().filter_map(|(id, c)| {
            let voice = c.voice.as_ref().filter(|v| v.channel == channel)?;
            let mut member = json!({
                "peerId": id, "user": c.user, "muted": voice.muted || voice.server_muted, "serverMuted": voice.server_muted,
                "deafened": voice.deafened, "screen": voice.screen, "camera": voice.camera, "screenAudio": voice.screen_audio,
                "tables": voice.tables
            });
            if let Some(seat) = voice.seat {
                member["seat"] = json!(seat);
            }
            if voice.screen {
                member["draw"] = voice.draw.view();
            }
            Some(member)
        }).collect();
        members.sort_by_key(|m| m["peerId"].as_str().unwrap_or_default().to_owned());
        members
    }

    fn changed(&self, clients: &HashMap<Uuid, Client>, voice: &Voice) {
        self.prune_boards(clients);
        self.prune_tables(clients, voice.channel);
        self.emit(
            self.channel_audience(clients, voice.server, voice.channel),
            json!({
                "type": "voice.participants", "serverId": voice.server, "channelId": voice.channel,
                "participants": Self::participants(clients, voice.channel),
                "table": self.table_view(voice.channel)
            }),
            false,
        );
        self.settle_rings(clients, voice.channel);
    }

    /// Every live connection of these accounts.
    fn connections_of(clients: &HashMap<Uuid, Client>, users: &[Uuid]) -> Vec<Uuid> {
        clients
            .iter()
            .filter(|(_, c)| users.contains(&c.user.id))
            .map(|(id, _)| *id)
            .collect()
    }

    fn in_room(clients: &HashMap<Uuid, Client>, user: Uuid, channel: Uuid) -> bool {
        clients
            .values()
            .any(|c| c.user.id == user && c.voice.as_ref().is_some_and(|v| v.channel == channel))
    }

    /// Tells the caller and the called person that a call stopped ringing.
    fn ring_ended(&self, clients: &HashMap<Uuid, Client>, ring: &Ring, reason: RingEnd) {
        self.emit(
            Self::connections_of(clients, &[ring.caller.id, ring.target.id]),
            json!({
                "type": "voice.ring.ended", "caller": ring.caller, "user": ring.target,
                "channelId": ring.channel, "reason": reason.as_str()
            }),
            false,
        );
    }

    /// After a room changed: calls whose person arrived were answered, and
    /// calls whose caller is gone stop ringing.
    fn settle_rings(&self, clients: &HashMap<Uuid, Client>, channel: Uuid) {
        let mut rings = self.rings.lock().unwrap();
        let mut ended = Vec::new();
        rings.retain(|_, ring| {
            if ring.channel != channel {
                return true;
            }
            let reason = if Self::in_room(clients, ring.target.id, channel) {
                RingEnd::Accepted
            } else if !Self::in_room(clients, ring.caller.id, channel) {
                RingEnd::Cancelled
            } else {
                return true;
            };
            ended.push((ring.clone(), reason));
            false
        });
        drop(rings);
        for (ring, reason) in ended {
            self.ring_ended(clients, &ring, reason);
        }
    }

    /// The voice room this connection is talking in, as (server, channel).
    fn room_of(&self, id: Uuid) -> Option<(Uuid, Uuid)> {
        let clients = self.clients.lock().unwrap();
        let voice = clients.get(&id)?.voice.as_ref()?;
        Some((voice.server, voice.channel))
    }

    /// Checks what needs no database before calling someone: the throttle
    /// and how many calls are ringing.
    fn may_ring(&self, caller: Uuid, target: Uuid) -> ApiResult<()> {
        if caller == target {
            return Err(ApiError::bad("Você não pode chamar a si mesmo."));
        }
        let now = self.now();
        if self
            .rung
            .lock()
            .unwrap()
            .get(&(caller, target))
            .is_some_and(|last| now.duration_since(*last) < RING_INTERVAL)
        {
            return Err(ApiError(
                StatusCode::TOO_MANY_REQUESTS,
                "Você chamou essa pessoa agora há pouco. Aguarde um pouco para chamar de novo."
                    .into(),
            ));
        }
        let ringing = self
            .rings
            .lock()
            .unwrap()
            .keys()
            .filter(|(from, _)| *from == caller)
            .count();
        if ringing >= MAX_RINGS_PER_CALLER {
            return Err(ApiError(
                StatusCode::TOO_MANY_REQUESTS,
                "Você já está chamando muitas pessoas. Aguarde alguém responder.".into(),
            ));
        }
        Ok(())
    }

    /// Rings `target` into the room connection `id` is in (already checked
    /// to be `channel`, and the person a member who can join it). Returns
    /// when it started, which identifies the call for its timeout, and a
    /// receiver that closes when it stops ringing. With `phone`, the person
    /// gets it as a push notification and doesn't need to be connected.
    fn ring(
        &self,
        id: Uuid,
        target: UserView,
        channel: (Uuid, &str),
        server: (Uuid, &str),
        phone: bool,
    ) -> ApiResult<(Moment, watch::Receiver<()>)> {
        let clients = self.clients.lock().unwrap();
        let caller = clients.get(&id).ok_or_else(ApiError::unauthorized)?;
        if caller.voice.as_ref().is_none_or(|v| v.channel != channel.0) {
            return Err(ApiError::bad("Entre numa sala de voz para chamar alguém."));
        }
        let caller = caller.user.clone();
        self.may_ring(caller.id, target.id)?;
        if Self::in_room(&clients, target.id, channel.0) {
            return Err(ApiError::bad("Essa pessoa já está na sala."));
        }
        let recipients = Self::connections_of(&clients, &[target.id]);
        if recipients.is_empty() && !phone {
            return Err(ApiError::bad("Essa pessoa está offline agora."));
        }
        let started = self.now();
        {
            let mut rung = self.rung.lock().unwrap();
            if rung.len() > 1024 {
                rung.retain(|_, last| started.duration_since(*last) < RING_INTERVAL);
            }
            rung.insert((caller.id, target.id), started);
        }
        let (ringing, ended) = watch::channel(());
        let ring = Ring {
            caller: caller.clone(),
            target: target.clone(),
            channel: channel.0,
            started,
            _ringing: Arc::new(ringing),
        };
        // A newer call from the same caller replaces one to another room.
        if let Some(old) = self
            .rings
            .lock()
            .unwrap()
            .insert((caller.id, target.id), ring)
        {
            if old.channel != channel.0 {
                self.ring_ended(&clients, &old, RingEnd::Cancelled);
            }
        }
        self.emit(
            recipients,
            json!({
                "type": "voice.ring", "caller": caller, "serverId": server.0, "serverName": server.1,
                "channelId": channel.0, "channelName": channel.1,
                "expiresInMs": RING_TIMEOUT.as_millis() as u64
            }),
            false,
        );
        self.emit(
            Self::connections_of(&clients, &[caller.id]),
            json!({ "type": "voice.ring.started", "user": target, "channelId": channel.0 }),
            false,
        );
        Ok((started, ended))
    }

    /// Ends a call that is still ringing; `started` picks one call (for its
    /// timeout), so a later call between the same people is left alone.
    pub(crate) fn end_ring(
        &self,
        caller: Uuid,
        target: Uuid,
        started: Option<Moment>,
        reason: RingEnd,
    ) {
        let clients = self.clients.lock().unwrap();
        let mut rings = self.rings.lock().unwrap();
        let ring = match rings.get(&(caller, target)) {
            Some(ring) if started.is_none_or(|s| s == ring.started) => {
                rings.remove(&(caller, target)).unwrap()
            }
            _ => return,
        };
        drop(rings);
        self.ring_ended(&clients, &ring, reason);
    }

    /// The person on connection `id` declined a call from `caller`.
    fn decline(&self, id: Uuid, caller: Uuid) {
        let Some(target) = self.clients.lock().unwrap().get(&id).map(|c| c.user.id) else {
            return;
        };
        self.end_ring(caller, target, None, RingEnd::Declined);
    }

    /// Sends to the server's audience; only to these accounts when given
    /// (who sees a private channel).
    pub(crate) fn publish_server_to(
        &self,
        server: Uuid,
        allowed: Option<&HashSet<Uuid>>,
        payload: Value,
    ) {
        let clients = self.clients.lock().unwrap();
        self.emit(Self::audience_of(&clients, server, allowed), payload, false);
    }

    /// Sends to every live connection of these accounts.
    pub(crate) fn publish_users(&self, users: &std::collections::HashSet<Uuid>, payload: Value) {
        let clients = self.clients.lock().unwrap();
        let recipients = clients
            .iter()
            .filter(|(_, c)| users.contains(&c.user.id))
            .map(|(id, _)| *id)
            .collect();
        self.emit(recipients, payload, false);
    }

    /// Sends to every live connection; returns how many there are.
    pub(crate) fn publish_all(&self, payload: Value) -> usize {
        let clients = self.clients.lock().unwrap();
        let recipients: Vec<_> = clients.keys().copied().collect();
        let count = recipients.len();
        self.emit(recipients, payload, false);
        count
    }

    /// Which of these accounts have the app open somewhere.
    pub(crate) fn online(
        &self,
        users: &std::collections::HashSet<Uuid>,
    ) -> std::collections::HashSet<Uuid> {
        let clients = self.clients.lock().unwrap();
        clients
            .values()
            .map(|c| c.user.id)
            .filter(|id| users.contains(id))
            .collect()
    }

    /// Which of these accounts wouldn't be alerted that someone entered a
    /// voice room: in a call (on any device), or on "do not disturb".
    pub(crate) fn busy(
        &self,
        users: &std::collections::HashSet<Uuid>,
    ) -> std::collections::HashSet<Uuid> {
        let clients = self.clients.lock().unwrap();
        let statuses = self.statuses.lock().unwrap();
        clients
            .values()
            .filter(|c| users.contains(&c.user.id))
            .filter(|c| c.voice.is_some() || statuses.get(&c.user.id) == Some(&Status::Dnd))
            .map(|c| c.user.id)
            .collect()
    }

    /// Which of these accounts chose "do not disturb", connected or not.
    pub(crate) fn do_not_disturb(&self, users: &HashSet<Uuid>) -> HashSet<Uuid> {
        let statuses = self.statuses.lock().unwrap();
        users
            .iter()
            .filter(|id| statuses.get(id) == Some(&Status::Dnd))
            .copied()
            .collect()
    }

    /// A user's presence: offline without a live connection, else the status they chose.
    pub(crate) fn presence(&self, user: Uuid) -> Status {
        let online = self
            .clients
            .lock()
            .unwrap()
            .values()
            .any(|c| c.user.id == user);
        if !online {
            return Status::Offline;
        }
        self.statuses
            .lock()
            .unwrap()
            .get(&user)
            .copied()
            .unwrap_or_default()
    }

    /// Presence of each of these accounts.
    pub(crate) fn presences(
        &self,
        users: &std::collections::HashSet<Uuid>,
    ) -> HashMap<Uuid, Status> {
        let online = self.online(users);
        let statuses = self.statuses.lock().unwrap();
        users
            .iter()
            .map(|id| {
                let status = if online.contains(id) {
                    statuses.get(id).copied().unwrap_or_default()
                } else {
                    Status::Offline
                };
                (*id, status)
            })
            .collect()
    }

    /// Stores the status a user chose; returns whether it changed.
    fn set_status(&self, user: Uuid, status: Status) -> ApiResult<bool> {
        if status == Status::Offline {
            return Err(ApiError::bad("Escolha online, ausente ou não perturbe."));
        }
        let mut statuses = self.statuses.lock().unwrap();
        let previous = statuses.get(&user).copied().unwrap_or_default();
        if status == Status::Online {
            statuses.remove(&user);
        } else {
            statuses.insert(user, status);
        }
        Ok(previous != status)
    }

    /// Adds a connection; returns its id and whether it is the account's
    /// first one, or `None` when the account already has
    /// [`MAX_CONNECTIONS_PER_USER`] open.
    ///
    /// `resume` is the id the app had before the API restarted, already
    /// checked against its account and session. It is kept only when this
    /// process never saw it: on the process that knew it, the others were
    /// already told that connection left the call, so the app must join it
    /// again from scratch.
    ///
    /// Behind several instances, the id may still be connected to another
    /// one, which is restarting, died or lost the socket without noticing: the
    /// connection moves here with its place in the call, and nobody hears it.
    /// Returns the instance it came from, too. `fresh` is the id of a new one.
    fn admit(
        &self,
        resume: Option<Uuid>,
        mut client: Client,
        fresh: Uuid,
    ) -> Option<(Uuid, bool, Option<Uuid>)> {
        let mut clients = self.clients.lock().unwrap();
        let user = client.user.id;
        if let Some((id, old)) = resume.and_then(|id| Some((id, clients.get(&id)?))) {
            if old.replica != client.replica && old.user.id == user && old.session == client.session
            {
                let from = old.replica;
                client.voice = old.voice.clone();
                client.held = client.voice.is_some();
                self.resumed.lock().unwrap().insert(id);
                clients.insert(id, client);
                return Some((id, false, Some(from)));
            }
        }
        let open = clients.values().filter(|c| c.user.id == user).count();
        if open >= MAX_CONNECTIONS_PER_USER {
            return None;
        }
        let mut departed = self.departed.lock().unwrap();
        let now = self.now();
        departed.retain(|_, when| now.duration_since(*when) < DEPARTED_TTL);
        let resumed = resume.filter(|id| !clients.contains_key(id) && !departed.contains_key(id));
        let id = resumed.unwrap_or(fresh);
        if resumed.is_some() {
            self.resumed.lock().unwrap().insert(id);
        }
        clients.insert(id, client);
        Some((id, open == 0, None))
    }

    #[cfg(test)]
    fn connect(&self, resume: Option<Uuid>, client: Client) -> Option<(Uuid, bool)> {
        self.admit(resume, client, Uuid::new_v4())
            .map(|(id, first, _)| (id, first))
    }

    /// The app came back but did not return to the call its place was held in.
    fn settle(&self, id: Uuid) {
        if self
            .clients
            .lock()
            .unwrap()
            .get(&id)
            .is_some_and(|c| c.held)
        {
            self.leave(id);
        }
    }

    /// An instance is gone: whoever did not come back through another one
    /// left. Returns the accounts with no connection anymore.
    fn replica_gone(&self, replica: Uuid) -> Vec<Uuid> {
        let lost: Vec<(Uuid, Uuid)> = {
            let clients = self.clients.lock().unwrap();
            let mut lost: Vec<_> = clients
                .iter()
                .filter(|(_, c)| c.replica == replica)
                .map(|(id, c)| (*id, c.user.id))
                .collect();
            lost.sort();
            lost
        };
        for (id, _) in &lost {
            self.disconnect(*id);
        }
        let clients = self.clients.lock().unwrap();
        let users: HashSet<Uuid> = lost.into_iter().map(|(_, user)| user).collect();
        users
            .into_iter()
            .filter(|user| !clients.values().any(|c| c.user.id == *user))
            .collect()
    }

    /// The instances with connections.
    fn replicas(&self) -> HashSet<Uuid> {
        self.clients
            .lock()
            .unwrap()
            .values()
            .map(|c| c.replica)
            .collect()
    }

    /// Ends calls whose instance died before their timeout.
    fn expire_rings(&self) {
        let now = self.now();
        let old: Vec<_> = self
            .rings
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, ring)| now.duration_since(ring.started) > RING_TIMEOUT)
            .map(|(people, ring)| (*people, ring.started))
            .collect();
        for ((caller, target), started) in old {
            self.end_ring(caller, target, Some(started), RingEnd::Timeout);
        }
    }

    fn overdue_rings(&self) -> bool {
        let now = Utc::now().timestamp_millis();
        self.rings
            .lock()
            .unwrap()
            .values()
            .any(|ring| now - ring.started.0 > RING_TIMEOUT.as_millis() as i64 + 5_000)
    }

    pub(crate) fn discord_live(&self) -> bool {
        self.discord_live.load(Ordering::SeqCst)
    }

    pub(crate) fn discord_seen(&self, discord_id: &str) -> bool {
        self.discord_seen.lock().unwrap().contains(discord_id)
    }

    fn set_discord_live(&self, live: bool) {
        self.discord_live.store(live, Ordering::SeqCst);
        if !live {
            self.discord_seen.lock().unwrap().clear();
        }
    }

    /// Accounts with an activity now.
    pub(crate) fn active_users(&self) -> Vec<Uuid> {
        self.activities.lock().unwrap().keys().copied().collect()
    }

    /// Whether this connection resumed its id and is joining its first call
    /// since then: the others already saw it there, so nobody is told it
    /// arrived. Answers `true` only once.
    fn take_resumed(&self, id: Uuid) -> bool {
        self.resumed.lock().unwrap().remove(&id)
    }

    /// Starts the shutdown: every connection closes with
    /// [`SERVICE_RESTART`], and nobody is told that people left the calls or
    /// went offline, since the apps come back on the next process.
    pub(crate) fn shutdown(&self) {
        self.draining.store(true, Ordering::SeqCst);
        self.closing.send_replace(true);
    }

    fn draining(&self) -> bool {
        self.draining.load(Ordering::SeqCst)
    }

    /// How many people are connected, and how many of them are in a voice
    /// room, in every instance. Someone with two apps open counts once.
    pub(crate) fn people(&self) -> (usize, usize) {
        let clients = self.clients.lock().unwrap();
        let online: HashSet<Uuid> = clients.values().map(|c| c.user.id).collect();
        let in_voice: HashSet<Uuid> = clients
            .values()
            .filter(|c| c.voice.is_some())
            .map(|c| c.user.id)
            .collect();
        (online.len(), in_voice.len())
    }

    /// Open connections.
    pub(crate) fn connections(&self) -> usize {
        self.clients.lock().unwrap().len()
    }

    /// Stores a user's activity; returns whether it changed.
    pub(crate) fn set_activity(
        &self,
        user: Uuid,
        activity: Option<crate::activity::Activity>,
    ) -> bool {
        let mut activities = self.activities.lock().unwrap();
        if activities.get(&user) == activity.as_ref() {
            return false;
        }
        match activity {
            Some(activity) => activities.insert(user, activity),
            None => activities.remove(&user),
        };
        true
    }

    pub(crate) fn activities(
        &self,
        users: &std::collections::HashSet<Uuid>,
    ) -> HashMap<Uuid, crate::activity::Activity> {
        let activities = self.activities.lock().unwrap();
        users
            .iter()
            .filter_map(|id| Some((*id, activities.get(id)?.clone())))
            .collect()
    }

    /// Refreshes the profile kept by the user's live connections and tells
    /// everyone who can see them (the same servers, or their own devices).
    pub(crate) fn profile_updated(&self, user: &UserView, servers: &[Uuid]) {
        let mut clients = self.clients.lock().unwrap();
        let mut rooms = Vec::new();
        for client in clients.values_mut().filter(|c| c.user.id == user.id) {
            client.user = user.clone();
            rooms.extend(client.voice.clone());
        }
        let recipients = clients
            .iter()
            .filter(|(_, c)| {
                c.user.id == user.id
                    || c.watching.is_some_and(|s| servers.contains(&s))
                    || c.voice
                        .as_ref()
                        .is_some_and(|v| servers.contains(&v.server))
            })
            .map(|(id, _)| *id)
            .collect();
        self.emit(
            recipients,
            json!({ "type": "user.updated", "user": user }),
            false,
        );
        for voice in rooms {
            self.changed(&clients, &voice);
        }
    }

    /// Takes these people (everyone, when `users` is None) out of a server
    /// they lost: they stop watching it and leave its voice rooms.
    pub(crate) fn remove_from_server(&self, server: Uuid, users: Option<Uuid>) {
        self.access_changed();
        let mut clients = self.clients.lock().unwrap();
        let mut left = Vec::new();
        for (id, client) in clients
            .iter_mut()
            .filter(|(_, c)| users.is_none_or(|u| u == c.user.id))
        {
            if client.watching == Some(server) {
                client.watching = None;
            }
            client
                .typing
                .retain(|_, scope| *scope != Scope::Server(server));
            if client.voice.as_ref().is_some_and(|v| v.server == server) {
                left.push((*id, client.voice.take().unwrap()));
            }
        }
        for (id, voice) in left {
            self.direct(
                id,
                json!({ "type": "voice.left", "channelId": voice.channel, "reason": "removed" }),
            );
            self.changed(&clients, &voice);
        }
        // Whoever left no longer sees the server's private channels, should
        // they come back before the next reload of who sees them.
        let mut restricted = self.restricted.lock().unwrap();
        match users {
            Some(user) => {
                for (_, (_, allowed)) in restricted.iter_mut().filter(|(_, (s, _))| *s == server) {
                    allowed.remove(&user);
                }
            }
            None => restricted.retain(|_, (s, _)| *s != server),
        }
    }

    /// A deleted channel: whoever was talking in it leaves the call, and
    /// nobody can keep typing there.
    pub(crate) fn remove_channel(&self, channel: Uuid) {
        self.access_changed();
        let mut clients = self.clients.lock().unwrap();
        let mut left = Vec::new();
        for (id, client) in clients.iter_mut() {
            client.typing.remove(&channel);
            if client.voice.as_ref().is_some_and(|v| v.channel == channel) {
                left.push((*id, client.voice.take().unwrap()));
            }
        }
        for (id, voice) in left {
            self.direct(
                id,
                json!({ "type": "voice.left", "channelId": voice.channel, "reason": "removed" }),
            );
            self.changed(&clients, &voice);
        }
    }

    pub(crate) fn revoke(&self, hash: &str) {
        let mut clients = self.clients.lock().unwrap();
        let ids: Vec<_> = clients
            .iter()
            .filter(|(_, c)| c.session == hash)
            .map(|(id, _)| *id)
            .collect();
        for id in &ids {
            if let Some(client) = clients.remove(id) {
                if let Some(voice) = client.voice {
                    self.changed(&clients, &voice);
                }
            }
        }
        self.emit(ids, json!({ "type": "session.expired" }), true);
    }

    fn disconnect(&self, id: Uuid) {
        self.budgets.lock().unwrap().remove(&id);
        self.resumed.lock().unwrap().remove(&id);
        let mut clients = self.clients.lock().unwrap();
        if let Some(client) = clients.remove(&id) {
            self.departed.lock().unwrap().insert(id, self.now());
            // Shutting down: the others keep their calls and the app resumes
            // this one on the next process, so nobody hears it left.
            if self.draining() {
                return;
            }
            if let Some(voice) = client.voice {
                self.changed(&clients, &voice);
            }
        }
    }

    fn watch(&self, id: Uuid, server: Option<Uuid>) {
        let mut clients = self.clients.lock().unwrap();
        let Some(client) = clients.get_mut(&id) else {
            return;
        };
        client.watching = server;
        let watcher = client.user.id;
        let mut channels = HashMap::new();
        for client in clients.values() {
            if let Some(voice) = &client.voice {
                // Private rooms the watcher doesn't see stay out of the snapshot.
                if Some(voice.server) == server && self.sees(watcher, voice.channel) {
                    channels
                        .entry(voice.channel)
                        .or_insert_with(|| Self::participants(&clients, voice.channel));
                }
            }
        }
        self.direct(
            id,
            json!({ "type": "server.snapshot", "serverId": server, "channels": channels }),
        );
    }

    #[cfg(test)]
    fn join(
        &self,
        id: Uuid,
        channel: channel::Model,
        muted: bool,
        deafened: bool,
        server_muted: bool,
        limits: RoomLimits,
    ) -> ApiResult<bool> {
        let arrival = Arrival::default();
        self.enter(id, channel, muted, deafened, server_muted, limits, arrival)
    }

    #[allow(clippy::too_many_arguments)]
    fn enter(
        &self,
        id: Uuid,
        channel: channel::Model,
        muted: bool,
        deafened: bool,
        server_muted: bool,
        limits: RoomLimits,
        arrival: Arrival,
    ) -> ApiResult<bool> {
        let mut clients = self.clients.lock().unwrap();
        let user = clients.get(&id).ok_or_else(ApiError::unauthorized)?.user.id;
        let others = clients
            .values()
            .filter(|c| {
                c.user.id != user && c.voice.as_ref().is_some_and(|v| v.channel == channel.id)
            })
            .count();
        // The capacity counts who joins: with 10, the tenth gets in.
        if others >= limits.capacity {
            return Err(ApiError::bad("Este canal de voz está cheio."));
        }
        // Back in the call its place was held in: it goes on as it was, with
        // the screen and the drawings on it, until the app says otherwise.
        let client = clients.get_mut(&id).expect("checked above");
        if std::mem::take(&mut client.held) {
            if let Some(voice) = client.voice.as_mut().filter(|v| v.channel == channel.id) {
                voice.muted = muted;
                voice.deafened = deafened;
                voice.server_muted = server_muted;
                voice.screens = limits.screens;
                voice.tables = arrival.tables;
                let voice = voice.clone();
                let first = Some((id, arrival.seat));
                self.set_tables(&mut clients, channel.id, arrival.room, first);
                self.direct(id, self.joined(&clients, channel.id, id));
                self.changed(&clients, &voice);
                return Ok(false);
            }
        }
        // One active voice membership per account, including other tabs/devices.
        let old: Vec<_> = clients
            .iter_mut()
            .filter(|(_, c)| c.user.id == user)
            .filter_map(|(peer, c)| c.voice.take().map(|voice| (*peer, voice)))
            .collect();
        // Moving to another device in the same room is not a new arrival.
        let arrived = !old.iter().any(|(_, voice)| voice.channel == channel.id);
        // Nor does it change their place.
        let kept = old
            .iter()
            .find(|(_, voice)| voice.channel == channel.id)
            .and_then(|(_, voice)| voice.seat);
        for (peer, voice) in old {
            self.direct(
                peer,
                json!({ "type": "voice.left", "channelId": voice.channel, "reason": "replaced" }),
            );
            self.changed(&clients, &voice);
        }
        let voice = Voice {
            channel: channel.id,
            server: server_of(&channel)?,
            muted,
            server_muted,
            deafened,
            screen: false,
            camera: false,
            screen_audio: false,
            draw: DrawPolicy::default(),
            screens: limits.screens,
            tables: arrival.tables,
            seat: None,
        };
        clients.get_mut(&id).unwrap().voice = Some(voice.clone());
        let first = Some((id, arrival.seat.or(kept)));
        self.set_tables(&mut clients, channel.id, arrival.room, first);
        self.direct(id, self.joined(&clients, channel.id, id));
        self.changed(&clients, &voice);
        Ok(arrived)
    }

    fn joined(&self, clients: &HashMap<Uuid, Client>, channel: Uuid, id: Uuid) -> Value {
        json!({
            "type": "voice.joined", "channelId": channel, "peerId": id,
            "participants": Self::participants(clients, channel),
            "boards": self.boards_in(clients, channel), "table": self.table_view(channel)
        })
    }

    fn leave(&self, id: Uuid) {
        let mut clients = self.clients.lock().unwrap();
        if let Some(client) = clients.get_mut(&id) {
            client.held = false;
        }
        if let Some(voice) = clients.get_mut(&id).and_then(|c| c.voice.take()) {
            self.direct(
                id,
                json!({ "type": "voice.left", "channelId": voice.channel, "reason": "left" }),
            );
            self.changed(&clients, &voice);
        }
    }

    /// Applies what the participant turned on or off. Starting to share the
    /// screen in a room that already has as many screens as its owner's plan
    /// allows is refused; the rest of the state still applies.
    fn update(&self, id: Uuid, mut controls: Controls) -> ApiResult<()> {
        let mut clients = self.clients.lock().unwrap();
        let Some(current) = clients.get(&id).and_then(|c| c.voice.as_ref()) else {
            return Ok(());
        };
        let mut refused = None;
        if controls.screen && !current.screen {
            let sharing = clients
                .iter()
                .filter(|(peer, c)| {
                    **peer != id
                        && c.voice
                            .as_ref()
                            .is_some_and(|v| v.channel == current.channel && v.screen)
                })
                .count();
            if sharing >= current.screens {
                controls.screen = false;
                refused = Some(current.screens);
            }
        }
        let voice = clients
            .get_mut(&id)
            .and_then(|c| c.voice.as_mut())
            .expect("checked above");
        voice.muted = controls.muted;
        voice.deafened = controls.deafened;
        voice.screen = controls.screen;
        voice.camera = controls.camera;
        // Audio only travels with a shared screen.
        voice.screen_audio = controls.screen && controls.screen_audio;
        // A new sharing starts with anyone allowed to draw again.
        if !controls.screen {
            voice.draw = DrawPolicy::default();
        }
        let voice = voice.clone();
        self.changed(&clients, &voice);
        match refused {
            Some(limit) => Err(ApiError::bad(&format!(
                "Esta sala já tem {limit} {} compartilhada{}, o limite do servidor.",
                if limit == 1 { "tela" } else { "telas" },
                if limit == 1 { "" } else { "s" },
            ))),
            None => Ok(()),
        }
    }

    /// Whether this account is in this voice room, on any connection.
    pub(crate) fn user_in_room(&self, user: Uuid, channel: Uuid) -> bool {
        Self::in_room(&self.clients.lock().unwrap(), user, channel)
    }

    /// Silences (or lets speak again) this person in the server's voice
    /// rooms; everyone in the room sees it.
    pub(crate) fn set_server_muted(&self, server: Uuid, user: Uuid, muted: bool) {
        self.access_changed();
        let mut clients = self.clients.lock().unwrap();
        let mut rooms = Vec::new();
        for client in clients.values_mut().filter(|c| c.user.id == user) {
            if let Some(voice) = client.voice.as_mut().filter(|v| v.server == server) {
                voice.server_muted = muted;
                rooms.push(voice.clone());
            }
        }
        for voice in rooms {
            self.changed(&clients, &voice);
        }
    }

    /// Takes this person out of a voice room on the moderation's behalf:
    /// moved to `to` (their app joins it next) or disconnected. `Ok(false)`
    /// when they are not in the room.
    pub(crate) fn take_out(
        &self,
        user: Uuid,
        channel: Uuid,
        by: &UserView,
        to: Option<(channel::Model, usize)>,
    ) -> ApiResult<bool> {
        let mut clients = self.clients.lock().unwrap();
        if let Some((to, capacity)) = &to {
            let others = clients
                .values()
                .filter(|c| {
                    c.user.id != user && c.voice.as_ref().is_some_and(|v| v.channel == to.id)
                })
                .count();
            if others >= *capacity {
                return Err(ApiError::bad("A sala de destino está cheia."));
            }
        }
        let left: Vec<_> = clients
            .iter_mut()
            .filter(|(_, c)| {
                c.user.id == user && c.voice.as_ref().is_some_and(|v| v.channel == channel)
            })
            .map(|(id, c)| (*id, c.voice.take().unwrap()))
            .collect();
        let Some((_, voice)) = left.first().cloned() else {
            return Ok(false);
        };
        let payload = match to {
            Some((to, _)) => json!({
                "type": "voice.left", "channelId": channel, "reason": "moved",
                "by": by, "to": ChannelView::from(to)
            }),
            None => {
                json!({ "type": "voice.left", "channelId": channel, "reason": "disconnected", "by": by })
            }
        };
        for (id, _) in left {
            self.direct(id, payload.clone());
        }
        self.changed(&clients, &voice);
        Ok(true)
    }

    /// Where a connection may already type in a channel (checked before).
    fn typing_scope(&self, id: Uuid, channel: Uuid) -> Option<Scope> {
        let clients = self.clients.lock().unwrap();
        clients.get(&id)?.typing.get(&channel).copied()
    }

    /// Checks again, on the next message typed, where these people may write.
    pub(crate) fn recheck_typing(&self, users: &[Uuid]) {
        self.access_changed();
        for client in self.clients.lock().unwrap().values_mut() {
            if users.contains(&client.user.id) {
                client.typing.clear();
            }
        }
    }

    fn allow_typing(&self, id: Uuid, channel: Uuid, scope: Scope) {
        if let Some(client) = self.clients.lock().unwrap().get_mut(&id) {
            client.typing.insert(channel, scope);
        }
    }

    /// Tells who can see the channel that this connection's user is typing,
    /// except the user's own connections. Returns false when throttled.
    fn typing(&self, id: Uuid, channel: Uuid, scope: Scope) -> bool {
        let clients = self.clients.lock().unwrap();
        let Some(user) = clients.get(&id).map(|c| c.user.clone()) else {
            return false;
        };
        {
            let mut typing = self.typing.lock().unwrap();
            let now = self.now();
            if typing
                .get(&(user.id, channel))
                .is_some_and(|last| now.duration_since(*last) < TYPING_INTERVAL)
            {
                return false;
            }
            if typing.len() > 1024 {
                typing.retain(|_, last| now.duration_since(*last) < TYPING_INTERVAL);
            }
            typing.insert((user.id, channel), now);
        }
        let recipients = match scope {
            Scope::Server(server) => self.channel_audience(&clients, server, channel),
            Scope::Direct(other) => clients
                .iter()
                .filter(|(_, c)| c.user.id == other)
                .map(|(id, _)| *id)
                .collect(),
        }
        .into_iter()
        .filter(|peer| clients.get(peer).is_some_and(|c| c.user.id != user.id))
        .collect();
        self.emit(
            recipients,
            json!({ "type": "typing", "channelId": channel, "user": user }),
            false,
        );
        true
    }

    fn signal(&self, id: Uuid, target: Uuid, data: Value) -> ApiResult<()> {
        let clients = self.clients.lock().unwrap();
        let source = clients.get(&id).and_then(|c| c.voice.as_ref());
        let destination = clients.get(&target).and_then(|c| c.voice.as_ref());
        match (source, destination) {
            (Some(a), Some(b)) if id != target && a.channel == b.channel => {
                self.direct(target, json!({ "type": "voice.signal", "peerId": id, "channelId": a.channel, "data": data }));
                Ok(())
            }
            _ => Err(ApiError::bad("Participante indisponível neste canal.")),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum Command {
    #[serde(rename = "ping")]
    Ping,
    #[serde(rename = "server.watch", rename_all = "camelCase")]
    Watch { server_id: Option<Uuid> },
    #[serde(rename = "voice.join", rename_all = "camelCase")]
    Join {
        channel_id: Uuid,
        muted: bool,
        deafened: bool,
        /// The app is coming back to the call it was in before the API
        /// restarted: nobody is told it arrived. Honored only when the
        /// connection resumed its id (see [`Hub::take_resumed`]).
        #[serde(default)]
        resume: bool,
        /// The app knows the table mode. Absent in older ones.
        #[serde(default)]
        tables: bool,
        /// The chair it had, when coming back to a room in table mode.
        #[serde(default)]
        seat: Option<Seat>,
    },
    /// Sits at a chair of the room's tables. Always the user's own place.
    #[serde(rename = "voice.seat")]
    Sit {
        #[serde(flatten)]
        seat: Seat,
    },
    /// Sits at a new table.
    #[serde(rename = "voice.table.new")]
    NewTable,
    #[serde(rename = "voice.leave")]
    Leave,
    #[serde(rename = "voice.state")]
    VoiceState {
        muted: bool,
        deafened: bool,
        /// Absent in clients without screen sharing.
        #[serde(default)]
        screen: bool,
        /// Absent in clients without webcam video.
        #[serde(default)]
        camera: bool,
        /// Absent in clients without screen audio.
        #[serde(default, rename = "screenAudio")]
        screen_audio: bool,
    },
    #[serde(rename = "voice.signal", rename_all = "camelCase")]
    Signal { peer_id: Uuid, data: Value },
    #[serde(rename = "typing.start", rename_all = "camelCase")]
    Typing { channel_id: Uuid },
    /// The user chose a status: online, idle or dnd.
    #[serde(rename = "presence.set")]
    Presence { status: Status },
    /// Calls a member of the server into the voice room the user is in.
    #[serde(rename = "voice.ring", rename_all = "camelCase")]
    Ring { user_id: Uuid },
    /// Declines a call from `caller_id`.
    #[serde(rename = "voice.ring.decline", rename_all = "camelCase")]
    DeclineRing { caller_id: Uuid },
    /// Moves (or hides, with no `at`) the user's pointer on a shared screen.
    #[serde(rename = "screen.point", rename_all = "camelCase")]
    Point {
        screen_id: Uuid,
        #[serde(default)]
        at: Option<Point>,
    },
    /// Starts a stroke on a shared screen, or adds points to it.
    #[serde(rename = "screen.draw", rename_all = "camelCase")]
    Draw {
        screen_id: Uuid,
        stroke: u32,
        tool: Tool,
        color: Color,
        points: Vec<Point>,
    },
    /// Erases one of the user's strokes, all of them, or (`all`) everyone's.
    #[serde(rename = "screen.erase", rename_all = "camelCase")]
    Erase {
        screen_id: Uuid,
        #[serde(default)]
        stroke: Option<u32>,
        #[serde(default)]
        all: bool,
    },
    /// Who may draw on the screen the user shares.
    #[serde(rename = "screen.policy", rename_all = "camelCase")]
    Policy {
        mode: DrawMode,
        #[serde(default)]
        allowed: Vec<Uuid>,
    },
    /// Asks the person sharing a screen to let the user draw on it.
    #[serde(rename = "screen.ask", rename_all = "camelCase")]
    Ask { screen_id: Uuid },
    /// Shows a reaction over the user's tile to everyone in their call.
    #[serde(rename = "voice.react")]
    React { reaction: Reaction },
}

/// Calls `target` into the room connection `id` is in, if they are a member
/// of its server, and stops the ringing after [`RING_TIMEOUT`].
async fn ring(state: &AppState, id: Uuid, caller: &UserView, target: Uuid) -> ApiResult<()> {
    let (server_id, channel_id) = state
        .realtime
        .room_of(id)
        .ok_or_else(|| ApiError::bad("Entre numa sala de voz para chamar alguém."))?;
    // Cheap checks first: the database is only asked for calls that may ring.
    state.realtime.may_ring(caller.id, target)?;
    // The permission is checked in the server of the room the caller is in.
    let (server, _) = crate::roles::require(
        &state.db,
        server_id,
        caller.id,
        crate::roles::Permission::CallMembers,
    )
    .await?;
    let channel = channel::Entity::find_by_id(channel_id)
        .one(&state.db)
        .await?
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "Canal não encontrado.".into()))?;
    crate::blocks::refuse(&state.db, caller.id, target).await?;
    // A member of the server who sees the room (a private one only lets in
    // whoever was given access).
    if member::Entity::find_by_id((server_id, target))
        .one(&state.db)
        .await?
        .is_none()
        || !crate::privacy::can_view(&state.db, &channel, target).await?
    {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Essa pessoa não tem acesso a esta sala.".into(),
        ));
    }
    let person: UserView = user::Entity::find_by_id(target)
        .one(&state.db)
        .await?
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "Pessoa não encontrada.".into()))?
        .into();
    let phones = crate::push::phones(state, target, channel.id).await?;
    let (started, mut ended) = state
        .realtime
        .ring(
            id,
            person,
            (channel.id, &channel.name),
            (server.id, &server.name),
            phones.is_some(),
        )
        .await?;
    let hub = state.realtime.clone();
    let caller_id = caller.id;
    tokio::spawn(async move {
        tokio::time::sleep(RING_TIMEOUT).await;
        hub.end_ring(caller_id, target, Some(started), RingEnd::Timeout);
    });
    if let Some(phones) = phones {
        let (db, caller) = (state.db.clone(), caller.clone());
        tokio::spawn(async move {
            // Tells this call from a later one to the same room, whose
            // notification the end of this one must not remove.
            let ring_id = Uuid::new_v4();
            let expires = Utc::now() + RING_TIMEOUT;
            phones
                .tell(
                    &db,
                    &json!({
                        "type": "voice.ring", "ringId": ring_id,
                        "callerId": caller.id, "callerName": caller.name,
                        "serverId": server.id, "serverName": server.name,
                        "channelId": channel.id, "channelName": channel.name,
                        "expiresAt": expires.timestamp_millis().to_string(),
                    }),
                )
                .await;
            // Nothing is ever sent: it only closes.
            let _ = ended.changed().await;
            phones
                .tell(
                    &db,
                    &json!({ "type": "voice.ring.ended", "ringId": ring_id }),
                )
                .await;
        });
    }
    Ok(())
}

/// Tells every online member of the server, whatever they have open, that someone
/// entered one of its voice rooms.
async fn announce_arrival(
    state: &AppState,
    user: &UserView,
    channel: &channel::Model,
) -> ApiResult<()> {
    let server = server::Entity::find_by_id(server_of(channel)?)
        .one(&state.db)
        .await?
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "Servidor não encontrado.".into()))?;
    // A private room: only who sees it hears about it.
    let members = match crate::privacy::audience(&state.db, channel).await? {
        Some(audience) => audience,
        None => crate::servers::member_ids(&state.db, server.id).await?,
    };
    state.realtime.publish_users(
        &members,
        json!({
            "type": "voice.member.joined", "serverId": server.id, "serverName": server.name,
            "channelId": channel.id, "channelName": channel.name, "user": user
        }),
    );
    // The phone app may be closed: the same alert goes as a push notification.
    crate::push::voice_arrival(state, user, channel, &server, &members);
    Ok(())
}

/// Before a private channel's call or typing reaches anyone, the hub learns
/// who sees it.
async fn restrict(state: &AppState, channel: &channel::Model, epoch: u64) -> ApiResult<()> {
    if let (Some(server), Some(audience)) = (
        channel.server_id,
        crate::privacy::audience(&state.db, channel).await?,
    ) {
        state
            .realtime
            .restrict(server, channel.id, Some(audience), epoch);
    }
    Ok(())
}

/// How many times a command is checked again when someone's access changes
/// while it is being checked.
const ACCESS_ATTEMPTS: usize = 5;

fn busy() -> ApiError {
    ApiError(
        StatusCode::SERVICE_UNAVAILABLE,
        "Não foi possível concluir agora. Tente de novo.".into(),
    )
}

async fn command(state: &AppState, id: Uuid, user: &UserView, command: Command) -> ApiResult<()> {
    match command {
        Command::Ping => state.realtime.direct(id, json!({ "type": "pong" })),
        Command::Watch { server_id } => {
            let _access = state.realtime.access.read().await;
            for _ in 0..ACCESS_ATTEMPTS {
                let epoch = state.realtime.epoch();
                if let Some(server) = server_id {
                    require_member(&state.db, server, user.id).await?;
                }
                if state.realtime.watch(id, server_id, epoch).await?.is_ok() {
                    return Ok(());
                }
            }
            return Err(busy());
        }
        Command::Join {
            channel_id,
            muted,
            deafened,
            resume,
            tables,
            seat,
        } => {
            let _access = state.realtime.access.read().await;
            // Only a connection that really resumed its id may rejoin quietly,
            // and only in its first call: the app says which call it was in.
            let quiet = state.realtime.take_resumed(id).await? && resume;
            for _ in 0..ACCESS_ATTEMPTS {
                let epoch = state.realtime.epoch();
                let channel = require_channel(&state.db, channel_id, user.id, "voice").await?;
                // Also when the app resumes the call it was in.
                crate::moderation::timeouts::refuse(&state.db, server_of(&channel)?, user.id)
                    .await?;
                restrict(state, &channel, epoch).await?;
                // Silenced by the moderation: it lasts across calls.
                let server_muted = member::Entity::find_by_id((server_of(&channel)?, user.id))
                    .one(&state.db)
                    .await?
                    .is_some_and(|m| m.voice_muted);
                // People and screens follow the plan of the server's owner.
                let limits = crate::plans::room_limits(&state.db, server_of(&channel)?).await?;
                let room = match (channel.table_mode, channel.table_mode_by) {
                    (false, _) => None,
                    (true, None) => Some(TableRoom::default()),
                    (true, Some(by)) => Some(TableRoom {
                        by: user::Entity::find_by_id(by)
                            .one(&state.db)
                            .await?
                            .map(UserView::from),
                    }),
                };
                let arrival = Arrival { tables, seat, room };
                let joined = state
                    .realtime
                    .join(
                        id,
                        &channel,
                        muted,
                        deafened,
                        server_muted,
                        limits,
                        arrival,
                        epoch,
                    )
                    .await?;
                let Ok(arrived) = joined else { continue };
                if arrived && !quiet {
                    // The arrival is only a notification: a failure here must not undo the join.
                    if let Err(error) = announce_arrival(state, user, &channel).await {
                        tracing::warn!(error = %error.1, "Não foi possível avisar a entrada na sala de voz");
                    }
                }
                return Ok(());
            }
            return Err(busy());
        }
        Command::Leave => state.realtime.leave(id),
        Command::Sit { seat } => state.realtime.sit(id, Some(seat)).await?,
        Command::NewTable => state.realtime.sit(id, None).await?,
        Command::VoiceState {
            muted,
            deafened,
            screen,
            camera,
            screen_audio,
        } => {
            state
                .realtime
                .update(
                    id,
                    Controls {
                        muted,
                        deafened,
                        screen,
                        camera,
                        screen_audio,
                    },
                )
                .await?
        }
        Command::Signal { peer_id, data } => {
            let _access = state.realtime.access.read().await;
            state.realtime.signal(id, peer_id, data).await?;
        }
        Command::Typing { channel_id } => {
            let _access = state.realtime.access.read().await;
            // Access is checked once per connection and channel: typing is chatty.
            for _ in 0..ACCESS_ATTEMPTS {
                let epoch = state.realtime.epoch();
                let scope = match state.realtime.typing_scope(id, channel_id) {
                    Some(scope) => scope,
                    None => {
                        let channel =
                            require_channel(&state.db, channel_id, user.id, crate::MESSAGES)
                                .await?;
                        restrict(state, &channel, epoch).await?;
                        crate::blocks::refuse_in(&state.db, &channel, user.id).await?;
                        crate::moderation::refuse_in(&state.db, &channel, user.id, "").await?;
                        match channel.server_id {
                            Some(server) => Scope::Server(server),
                            None => Scope::Direct(
                                crate::dms::require_participant(&state.db, channel.id, user.id)
                                    .await?
                                    .other(user.id),
                            ),
                        }
                    }
                };
                if state
                    .realtime
                    .typing(id, channel_id, scope, epoch)
                    .await?
                    .is_ok()
                {
                    return Ok(());
                }
            }
            return Err(busy());
        }
        Command::Presence { status } => {
            if state.realtime.set_status(user.id, status).await? {
                announce(state, user.id).await;
            }
        }
        Command::Ring { user_id } => ring(state, id, user, user_id).await?,
        Command::DeclineRing { caller_id } => state.realtime.decline(id, caller_id),
        Command::Point { screen_id, at } => state.realtime.point(id, screen_id, at).await?,
        Command::Draw {
            screen_id,
            stroke,
            tool,
            color,
            points,
        } => {
            state
                .realtime
                .draw(id, screen_id, stroke, tool, color, points)
                .await?
        }
        Command::Erase {
            screen_id,
            stroke,
            all,
        } => state.realtime.erase(id, screen_id, stroke, all).await?,
        Command::Policy { mode, allowed } => state.realtime.set_policy(id, mode, allowed).await?,
        Command::Ask { screen_id } => state.realtime.ask_to_draw(id, screen_id).await?,
        Command::React { reaction } => {
            state.realtime.react(id, reaction).await?;
        }
    }
    Ok(())
}

pub(crate) async fn upgrade(
    State(state): State<AppState>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
    origins: Arc<Vec<HeaderValue>>,
) -> ApiResult<Response> {
    if let Some(origin) = headers.get(header::ORIGIN) {
        if !origins.contains(origin) {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "Origem não permitida.".into(),
            ));
        }
    }
    if !state.realtime.accepting() {
        return Err(busy());
    }
    Ok(ws
        .max_message_size(64 * 1024)
        .max_frame_size(64 * 1024)
        .on_upgrade(move |socket| connected(state, socket))
        .into_response())
}

async fn session_user(state: &AppState, hash: &str) -> ApiResult<UserView> {
    let session = session::Entity::find_by_id(hash)
        .filter(session::Column::ExpiresAt.gt(Utc::now()))
        .one(&state.db)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    let user = user::Entity::find_by_id(session.user_id)
        .one(&state.db)
        .await?
        .filter(|user| user.suspended_at.is_none())
        .ok_or_else(ApiError::unauthorized)?;
    Ok(user.into())
}

async fn connected(state: AppState, mut socket: WebSocket) {
    // Browser WebSockets cannot attach an Authorization header. Authenticate in
    // the first frame, never putting the session token in URLs or access logs.
    let (hash, resume) = match timeout(Timeout::from_secs(5), socket.recv()).await {
        Ok(Some(Ok(Message::Text(text)))) => {
            let input = serde_json::from_str::<Value>(&text).unwrap_or(Value::Null);
            match (input["type"].as_str(), input["token"].as_str()) {
                (Some("authenticate"), Some(token)) if token.len() == 64 => {
                    // The connection id the app had before the API restarted,
                    // checked once the account is known.
                    let resume = input["resume"]["peerId"]
                        .as_str()
                        .and_then(|id| Uuid::parse_str(id).ok())
                        .zip(
                            input["resume"]["proof"]
                                .as_str()
                                .filter(|p| p.len() <= 64)
                                .map(str::to_owned),
                        );
                    (token_hash(token), resume)
                }
                _ => return,
            }
        }
        _ => return,
    };
    let user = match session_user(&state, &hash).await {
        Ok(user) => user,
        // The database is away: the app tries again. `session.expired` would
        // sign the person out.
        Err(error) if error.0 != StatusCode::UNAUTHORIZED => return,
        Err(_) => {
            let _ = socket
                .send(Message::Text(
                    json!({ "type": "session.expired" }).to_string().into(),
                ))
                .await;
            return;
        }
    };
    let key = &state.realtime.resume_key;
    let resume = resume
        .filter(|(id, proof)| valid_resume(key, user.id, &hash, *id, proof))
        .map(|(id, _)| id);
    let mut events = state.realtime.events.subscribe();
    let mut closing = state.realtime.closing.subscribe();
    let _open = state.realtime.opened();
    // The instance's name now: it changes if it loses the others.
    let replica = state.realtime.replica();
    let connected = state
        .realtime
        .connect(
            resume,
            Client {
                user: user.clone(),
                session: hash.clone(),
                watching: None,
                voice: None,
                typing: HashMap::new(),
                replica,
                held: false,
            },
        )
        .await;
    // Not in touch with the other instances: the app tries again.
    let Ok(connected) = connected else { return };
    let Some((id, first)) = connected else {
        // Each connection receives every event; an account doesn't need more.
        let _ = socket
            .send(Message::Text(
                json!({
                    "type": "error",
                    "operation": "authenticate",
                    "message": "Há conexões demais abertas com esta conta. Feche o app em outro lugar e tente de novo."
                })
                .to_string()
                .into(),
            ))
            .await;
        return;
    };
    if first {
        announce(&state, user.id).await;
    }
    let (mut sender, mut receiver) = socket.split();
    let ready =
        json!({ "type": "ready", "peerId": id, "resume": resume_proof(key, user.id, &hash, id) });
    let ready = Message::Text(ready.to_string().into());
    if sender.send(ready).await.is_err() {
        state.realtime.disconnect(id, replica).await;
        went_offline(&state, user.id).await;
        return;
    }
    // Shutdown started before this connection subscribed.
    let mut restarting = *closing.borrow();
    let mut heartbeat = interval(Timeout::from_secs(15));
    let mut last_seen = Instant::now();
    let mut window = Instant::now();
    let mut count = 0;
    loop {
        if restarting {
            let frame = axum::extract::ws::CloseFrame {
                code: SERVICE_RESTART,
                reason: "API reiniciando".into(),
            };
            let _ = timeout(
                Timeout::from_secs(2),
                sender.send(Message::Close(Some(frame))),
            )
            .await;
            break;
        }
        tokio::select! {
            incoming = receiver.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        last_seen = Instant::now();
                        if window.elapsed().as_secs() >= 10 { window = Instant::now(); count = 0; }
                        count += 1;
                        if count > 300 { break; }
                        let value = serde_json::from_str::<Value>(&text).unwrap_or(Value::Null);
                        let operation = value["type"].as_str().unwrap_or("unknown").to_owned();
                        let result = match serde_json::from_value::<Command>(value) {
                            Ok(input) => command(&state, id, &user, input).await,
                            Err(_) => Err(ApiError::bad("Evento inválido.")),
                        };
                        if let Err(error) = result {
                            let mut payload = error.1.json("message");
                            payload["type"] = "error".into();
                            payload["operation"] = operation.into();
                            state.realtime.direct(id, payload);
                        }
                    }
                    Some(Ok(Message::Pong(_))) => last_seen = Instant::now(),
                    Some(Ok(Message::Ping(data))) => {
                        if sender.send(Message::Pong(data)).await.is_err() { break; }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
            event = events.recv() => {
                let Ok(event) = event else { break };
                if event.recipients.contains(&id) {
                    // The connection moved to another instance.
                    if event.payload.is_null() { break; }
                    let result = timeout(Timeout::from_secs(5), sender.send(Message::Text(event.payload.to_string().into()))).await;
                    if !matches!(result, Ok(Ok(()))) || event.close { break; }
                }
            }
            // The API is shutting down (a deploy): the app reconnects to the
            // next process at once and resumes its call there.
            // The only change is to `true`.
            Ok(()) = closing.changed(), if !restarting => restarting = true,
            _ = heartbeat.tick() => {
                if last_seen.elapsed().as_secs() > 45 { break; }
                let session = session_user(&state, &hash).await;
                if session.is_err_and(|error| error.0 == StatusCode::UNAUTHORIZED) {
                    let _ = sender.send(Message::Text(json!({ "type": "session.expired" }).to_string().into())).await;
                    break;
                }
                if sender.send(Message::Ping(Vec::new().into())).await.is_err() { break; }
            }
        }
    }
    state.realtime.disconnect(id, replica).await;
    went_offline(&state, user.id).await;
    let _ = timeout(Timeout::from_secs(1), sender.close()).await;
}

/// Presence is a courtesy: a failure to tell others must not drop the connection.
async fn announce(state: &AppState, user: Uuid) {
    if let Err(error) = crate::presence::announce(state, user).await {
        tracing::warn!(error = %error.1, "Não foi possível avisar a presença");
    }
}

/// After a connection ends (or a logout revoked it), the account may be gone.
async fn went_offline(state: &AppState, user: Uuid) {
    // Shutting down: the app reconnects in a moment, so it never looks offline.
    if !state.realtime.draining() && state.realtime.presence(user) == Status::Offline {
        announce(state, user).await;
    }
}

pub(crate) async fn ice_config(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
) -> ApiResult<Json<Value>> {
    if let Some(turn) = &state.turn {
        match turn.ice_servers().await {
            Ok(servers) => return Ok(Json(json!({ "iceServers": servers }))),
            Err(error) => tracing::warn!(
                %error,
                "Não foi possível obter o TURN da Cloudflare; usando STUN/TURN próprio"
            ),
        }
    }
    own_ice_config(&user)
}

/// `STUN_URL` plus, when `TURN_URLS` is set, TURN REST credentials signed
/// with `TURN_SECRET` (Coturn's `use-auth-secret`).
fn own_ice_config(user: &UserView) -> ApiResult<Json<Value>> {
    let mut servers = vec![json!({
        "urls": std::env::var("STUN_URL").unwrap_or_else(|_| "stun:stun.l.google.com:19302".into())
    })];
    if let Ok(urls) = std::env::var("TURN_URLS") {
        if !urls.trim().is_empty() {
            let secret = std::env::var("TURN_SECRET").map_err(ApiError::internal)?;
            if secret.is_empty() {
                return Err(ApiError::internal("TURN_SECRET está vazio"));
            }
            let username = format!(
                "{}:{}",
                (Utc::now() + Duration::hours(24)).timestamp(),
                user.id
            );
            let mut mac = Hmac::<sha1::Sha1>::new_from_slice(secret.as_bytes())
                .map_err(ApiError::internal)?;
            mac.update(username.as_bytes());
            servers.push(json!({
                "urls": urls.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>(),
                "username": username, "credential": STANDARD.encode(mac.finalize().into_bytes())
            }));
        }
    }
    Ok(Json(json!({ "iceServers": servers })))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rooms that hold everyone the tests put in them.
    const ROOM: RoomLimits = RoomLimits {
        capacity: 25,
        screens: 25,
    };

    fn client(hub: &Hub, user: Uuid) -> Uuid {
        let id = Uuid::new_v4();
        hub.clients.lock().unwrap().insert(
            id,
            Client {
                user: UserView {
                    id: user,
                    email: "voice@example.com".into(),
                    language: None,
                    name: "Voz".into(),
                    pronouns: String::new(),
                    bio: String::new(),
                    banner: "brand".into(),
                    avatar: None,
                    avatar_source: None,
                    discord: None,
                    ..Default::default()
                },
                session: id.to_string(),
                watching: None,
                voice: None,
                typing: HashMap::new(),
                replica: Uuid::nil(),
                held: false,
            },
        );
        id
    }

    #[tokio::test]
    async fn watching_joining_and_signaling_wait_for_access_revocation() {
        let state = AppState::new(
            DatabaseConnection::Disconnected,
            "https://app.example.com".into(),
            crate::google::GoogleConfig::disabled(),
        );
        let hub = &state.realtime.hub;
        let user = UserView {
            id: Uuid::new_v4(),
            ..Default::default()
        };
        let server = Uuid::new_v4();
        let room = room(server);
        let id = client(hub, user.id);
        let peer = client(hub, Uuid::new_v4());
        hub.join(id, room.clone(), false, false, false, ROOM)
            .unwrap();
        hub.join(peer, room.clone(), false, false, false, ROOM)
            .unwrap();
        hub.watch(id, Some(server));

        let revocation = hub.access.write().await;
        let mut commands = [
            Command::Watch {
                server_id: Some(server),
            },
            Command::Join {
                channel_id: room.id,
                muted: false,
                deafened: false,
                resume: false,
                tables: false,
                seat: None,
            },
            Command::Signal {
                peer_id: peer,
                data: Value::Null,
            },
        ]
        .map(|input| Box::pin(command(&state, id, &user, input)));
        for pending in &mut commands {
            assert!(futures_util::poll!(pending.as_mut()).is_pending());
        }
        let [watching, joining, signaling] = commands;
        // Admission would query the database after the lock is released.
        drop((watching, joining));
        hub.remove_from_server(server, Some(user.id));
        drop(revocation);
        assert!(signaling.await.is_err());
        let clients = hub.clients.lock().unwrap();
        assert!(clients[&id].watching.is_none());
        assert!(clients[&id].voice.is_none());
        assert!(clients[&peer].voice.is_some());
    }

    #[test]
    fn caps_connections_per_account() {
        let hub = Hub::new();
        let user = Uuid::new_v4();
        let open = |hub: &Hub, user: Uuid| {
            let id = Uuid::new_v4();
            let session = Client {
                user: UserView {
                    id: user,
                    ..Default::default()
                },
                session: id.to_string(),
                watching: None,
                voice: None,
                typing: HashMap::new(),
                replica: Uuid::nil(),
                held: false,
            };
            hub.connect(None, session).map(|(_, first)| first)
        };
        assert_eq!(open(&hub, user), Some(true));
        for _ in 1..MAX_CONNECTIONS_PER_USER {
            assert_eq!(open(&hub, user), Some(false));
        }
        assert_eq!(open(&hub, user), None);
        // Other accounts are not affected.
        assert_eq!(open(&hub, Uuid::new_v4()), Some(true));
        assert_eq!(
            hub.clients.lock().unwrap().len(),
            MAX_CONNECTIONS_PER_USER + 1
        );
    }

    fn session(user: Uuid) -> Client {
        Client {
            user: UserView {
                id: user,
                ..Default::default()
            },
            session: "hash".into(),
            watching: None,
            voice: None,
            typing: HashMap::new(),
            replica: Uuid::nil(),
            held: false,
        }
    }

    #[test]
    fn resume_proof_is_bound_to_the_key_the_account_the_session_and_the_id() {
        let (key, user, id) = (
            b"0123456789abcdef0123456789abcdef",
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let proof = resume_proof(key, user, "session-a", id);
        assert!(valid_resume(key, user, "session-a", id, &proof));
        assert!(!valid_resume(key, user, "session-b", id, &proof));
        assert!(!valid_resume(key, Uuid::new_v4(), "session-a", id, &proof));
        assert!(!valid_resume(
            key,
            user,
            "session-a",
            Uuid::new_v4(),
            &proof
        ));
        assert!(!valid_resume(
            b"another key, which the apps lack",
            user,
            "session-a",
            id,
            &proof
        ));
        assert!(!valid_resume(key, user, "session-a", id, "não é base64"));
        assert!(!valid_resume(key, user, "session-a", id, ""));
    }

    #[test]
    fn only_a_resumed_connection_joins_quietly_and_only_once() {
        let user = Uuid::new_v4();
        let hub = Hub::new();
        let (resumed, _) = hub.connect(Some(Uuid::new_v4()), session(user)).unwrap();
        let (fresh, _) = hub.connect(None, session(user)).unwrap();
        assert!(!hub.take_resumed(fresh));
        assert!(hub.take_resumed(resumed));
        assert!(!hub.take_resumed(resumed));
    }

    #[test]
    fn an_id_is_resumed_only_on_a_process_that_never_saw_it() {
        let user = Uuid::new_v4();
        // A new process (after a deploy) keeps the id the app had.
        let hub = Hub::new();
        let old = Uuid::new_v4();
        let (id, _) = hub.connect(Some(old), session(user)).unwrap();
        assert_eq!(id, old);
        // Taken by a live connection: a new id.
        let (other, _) = hub.connect(Some(old), session(user)).unwrap();
        assert_ne!(other, old);
        // Ended here: the others were told it left, so it starts over.
        hub.disconnect(old);
        let (again, _) = hub.connect(Some(old), session(user)).unwrap();
        assert_ne!(again, old);
    }

    #[test]
    fn shutting_down_closes_connections_without_announcing_departures() {
        let hub = Hub::new();
        let server = Uuid::new_v4();
        let channel = room(server);
        let (a, b) = (client(&hub, Uuid::new_v4()), client(&hub, Uuid::new_v4()));
        hub.join(a, channel.clone(), false, false, false, ROOM)
            .unwrap();
        hub.join(b, channel.clone(), false, false, false, ROOM)
            .unwrap();
        let mut closing = hub.closing.subscribe();
        let mut events = hub.events.subscribe();
        hub.shutdown();
        assert!(*closing.borrow_and_update());
        assert!(hub.draining());
        hub.disconnect(a);
        assert!(emitted(&mut events, "voice.participants").is_empty());
        assert_eq!(hub.connections(), 1);
    }

    fn room(server: Uuid) -> channel::Model {
        channel::Model {
            id: Uuid::new_v4(),
            server_id: Some(server),
            name: "voz".into(),
            kind: "voice".into(),
            created_by: Some(Uuid::new_v4()),
            created_at: Utc::now(),
            source: "local".into(),
            private: false,
            category_id: None,
            position: None,
            table_mode: false,
            table_mode_by: None,
        }
    }

    #[test]
    fn a_private_room_reaches_only_who_sees_it_and_losing_access_leaves_the_call() {
        let hub = Hub::new();
        let mut events = hub.events.subscribe();
        let server = Uuid::new_v4();
        let private = room(server);
        let public = room(server);
        let (allowed, other) = (Uuid::new_v4(), Uuid::new_v4());
        let talker = client(&hub, allowed);
        let watcher = client(&hub, other);
        hub.watch(watcher, Some(server));
        hub.restrict(server, private.id, Some(HashSet::from([allowed])));
        while events.try_recv().is_ok() {}

        // Who is in the private room, and typing there, reach only who sees it.
        hub.join(talker, private.clone(), false, false, false, ROOM)
            .unwrap();
        let participants = emitted(&mut events, "voice.participants");
        assert!(
            participants.iter().all(|(to, _)| to == &vec![talker]),
            "{participants:?}"
        );
        assert!(hub.typing(talker, private.id, Scope::Server(server)));
        assert!(recipients(&mut events).is_empty());
        // A public room of the same server still reaches everyone.
        assert!(hub.typing(talker, public.id, Scope::Server(server)));
        assert_eq!(recipients(&mut events), vec![watcher]);
        // Nor does the snapshot of a server name its private rooms.
        hub.watch(watcher, Some(server));
        let snapshot = emitted(&mut events, "server.snapshot");
        assert_eq!(snapshot[0].1["channels"], json!({}));
        hub.watch(talker, Some(server));
        let snapshot = emitted(&mut events, "server.snapshot");
        assert!(snapshot[0].1["channels"]
            .get(private.id.to_string())
            .is_some());

        // Given access, the other person hears the room.
        let mut both = HashMap::new();
        both.insert(private.id, HashSet::from([allowed, other]));
        hub.restrict_server(server, both);
        hub.update(
            talker,
            Controls {
                muted: true,
                ..Default::default()
            },
        )
        .unwrap();
        let participants = emitted(&mut events, "voice.participants");
        assert_eq!(participants[0].0, sorted(vec![talker, watcher]));

        // Taken off the list, the person in the room leaves the call at once.
        let mut none = HashMap::new();
        none.insert(private.id, HashSet::from([other]));
        hub.restrict_server(server, none);
        let left = emitted(&mut events, "voice.left");
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].0, vec![talker]);
        assert_eq!(left[0].1["reason"], "access");
        assert!(hub.clients.lock().unwrap()[&talker].voice.is_none());

        // Made public again, the hub forgets the list.
        hub.restrict_server(server, HashMap::new());
        assert!(hub.sees(allowed, private.id));
    }

    #[test]
    fn full_room_preserves_previous_membership_and_replacement_is_atomic() {
        let hub = Hub::new();
        const ROOM: RoomLimits = RoomLimits {
            capacity: 2,
            screens: 2,
        };
        let server = Uuid::new_v4();
        let target = room(server);
        let previous = room(server);
        let user = Uuid::new_v4();
        let first = client(&hub, user);
        let second = client(&hub, Uuid::new_v4());
        let third = client(&hub, Uuid::new_v4());
        assert!(hub
            .join(first, target.clone(), false, false, false, ROOM)
            .is_ok());
        assert!(hub
            .join(second, target.clone(), false, false, false, ROOM)
            .is_ok());
        assert!(hub
            .join(third, previous.clone(), false, false, false, ROOM)
            .is_ok());
        assert!(hub
            .join(third, target.clone(), false, false, false, ROOM)
            .is_err());
        assert_eq!(
            hub.clients.lock().unwrap()[&third]
                .voice
                .as_ref()
                .unwrap()
                .channel,
            previous.id
        );
        let replacement = client(&hub, user);
        assert!(hub
            .join(replacement, target.clone(), true, false, false, ROOM)
            .is_ok());
        {
            let clients = hub.clients.lock().unwrap();
            assert!(clients[&first].voice.is_none());
            assert_eq!(Hub::participants(&clients, target.id).len(), 2);
        }
        hub.disconnect(replacement);
        assert_eq!(
            Hub::participants(&hub.clients.lock().unwrap(), target.id).len(),
            1
        );
    }

    fn recipients(events: &mut broadcast::Receiver<Event>) -> Vec<Uuid> {
        let mut found = events.try_recv().expect("an event").recipients;
        found.sort();
        found
    }

    #[test]
    fn typing_reaches_others_and_is_throttled_per_user_and_channel() {
        let hub = Hub::new();
        let mut events = hub.events.subscribe();
        let server = Uuid::new_v4();
        let (me, other) = (Uuid::new_v4(), Uuid::new_v4());
        let desktop = client(&hub, me);
        let laptop = client(&hub, me);
        let watcher = client(&hub, other);
        let elsewhere = client(&hub, Uuid::new_v4());
        hub.watch(desktop, Some(server));
        hub.watch(laptop, Some(server));
        hub.watch(watcher, Some(server));
        hub.watch(elsewhere, Some(Uuid::new_v4()));
        while events.try_recv().is_ok() {}

        let channel = Uuid::new_v4();
        assert!(hub.typing(desktop, channel, Scope::Server(server)));
        // Neither of the typist's own connections hears it; other servers neither.
        assert_eq!(recipients(&mut events), vec![watcher]);
        // Another device of the same person is throttled too.
        assert!(!hub.typing(laptop, channel, Scope::Server(server)));
        assert!(events.try_recv().is_err());
        // Throttling is per channel.
        assert!(hub.typing(desktop, Uuid::new_v4(), Scope::Server(server)));
        let _ = events.try_recv();

        // A conversation reaches only the other person, wherever they are.
        let dm = Uuid::new_v4();
        assert!(hub.typing(desktop, dm, Scope::Direct(other)));
        assert_eq!(recipients(&mut events), vec![watcher]);
    }

    #[test]
    fn presence_follows_connections_and_the_chosen_status() {
        let hub = Hub::new();
        let user = Uuid::new_v4();
        assert_eq!(hub.presence(user), Status::Offline);
        let desktop = client(&hub, user);
        assert_eq!(hub.presence(user), Status::Online);
        assert!(hub.set_status(user, Status::Offline).is_err());
        assert_eq!(hub.set_status(user, Status::Dnd).ok(), Some(true));
        assert_eq!(hub.set_status(user, Status::Dnd).ok(), Some(false));
        let laptop = client(&hub, user);
        assert_eq!(
            hub.presences(&std::collections::HashSet::from([user])),
            HashMap::from([(user, Status::Dnd)])
        );
        hub.disconnect(desktop);
        assert_eq!(hub.presence(user), Status::Dnd);
        hub.disconnect(laptop);
        assert_eq!(hub.presence(user), Status::Offline);
        // The chosen status returns with the next connection.
        client(&hub, user);
        assert_eq!(hub.presence(user), Status::Dnd);
        assert_eq!(hub.set_status(user, Status::Online).ok(), Some(true));
        assert_eq!(hub.presence(user), Status::Online);
    }

    #[test]
    fn people_count_once_whatever_their_connections() {
        let hub = Hub::new();
        assert_eq!(hub.people(), (0, 0));
        let (ana, bia) = (Uuid::new_v4(), Uuid::new_v4());
        let desktop = client(&hub, ana);
        client(&hub, ana);
        client(&hub, bia);
        assert_eq!(hub.people(), (2, 0));
        let room = room(Uuid::new_v4());
        hub.join(desktop, room, false, false, false, ROOM)
            .ok()
            .unwrap();
        assert_eq!(hub.people(), (2, 1));
        hub.disconnect(desktop);
        assert_eq!(hub.people(), (2, 0));
    }

    #[test]
    fn only_new_arrivals_count_as_joins() {
        let hub = Hub::new();
        let server = Uuid::new_v4();
        let first_room = room(server);
        let second_room = room(server);
        let user = Uuid::new_v4();
        let desktop = client(&hub, user);
        assert_eq!(
            hub.join(desktop, first_room.clone(), false, false, false, ROOM)
                .ok(),
            Some(true)
        );
        // Same account, same room, another connection: not someone new.
        let laptop = client(&hub, user);
        assert_eq!(
            hub.join(laptop, first_room, false, false, false, ROOM).ok(),
            Some(false)
        );
        // Moving to another room is an arrival there.
        assert_eq!(
            hub.join(laptop, second_room, false, false, false, ROOM)
                .ok(),
            Some(true)
        );
    }

    #[test]
    fn moderation_silence_outlasts_voice_state_and_take_out_reaches_only_the_room() {
        let hub = Hub::new();
        let mut events = hub.events.subscribe();
        let server = Uuid::new_v4();
        let room_a = room(server);
        let room_b = room(server);
        let (alvo, mod_user) = (Uuid::new_v4(), Uuid::new_v4());
        let target = client(&hub, alvo);
        let moderator = client(&hub, mod_user);
        let by = hub.clients.lock().unwrap()[&moderator].user.clone();
        assert!(hub
            .join(target, room_a.clone(), false, false, false, ROOM)
            .is_ok());
        let muted = |hub: &Hub| {
            let clients = hub.clients.lock().unwrap();
            let entry = Hub::participants(&clients, room_a.id)[0].clone();
            (entry["muted"].clone(), entry["serverMuted"].clone())
        };
        hub.set_server_muted(server, alvo, true);
        assert_eq!(muted(&hub), (json!(true), json!(true)));
        // The person's own switch can't turn the microphone back on.
        hub.update(target, Controls::default()).unwrap();
        assert_eq!(muted(&hub), (json!(true), json!(true)));
        hub.set_server_muted(server, alvo, false);
        assert_eq!(muted(&hub), (json!(false), json!(false)));
        // Another server's silence changes nothing here.
        hub.set_server_muted(Uuid::new_v4(), alvo, true);
        assert_eq!(muted(&hub), (json!(false), json!(false)));

        assert!(hub.user_in_room(alvo, room_a.id) && !hub.user_in_room(alvo, room_b.id));
        // Not in that room: nothing happens.
        assert_eq!(hub.take_out(alvo, room_b.id, &by, None).ok(), Some(false));
        // A full destination keeps the person where they are.
        let others: Vec<_> = (0..2).map(|_| client(&hub, Uuid::new_v4())).collect();
        for other in &others {
            assert!(hub
                .join(*other, room_b.clone(), false, false, false, ROOM)
                .is_ok());
        }
        assert!(hub
            .take_out(alvo, room_a.id, &by, Some((room_b.clone(), 2)))
            .is_err());
        assert!(hub.user_in_room(alvo, room_a.id));
        hub.leave(others[0]);
        while events.try_recv().is_ok() {}
        assert_eq!(
            hub.take_out(alvo, room_a.id, &by, Some((room_b.clone(), 2)))
                .ok(),
            Some(true)
        );
        assert!(!hub.user_in_room(alvo, room_a.id));
        let left = events.try_recv().unwrap();
        assert_eq!(left.recipients, vec![target]);
        assert_eq!(left.payload["reason"], "moved");
        assert_eq!(left.payload["to"]["id"], json!(room_b.id));
        assert_eq!(left.payload["by"]["id"], json!(mod_user));
    }

    #[test]
    fn room_capacity_counts_who_joins_and_screens_follow_the_limit() {
        let hub = Hub::new();
        let mut events = hub.events.subscribe();
        let voice_room = room(Uuid::new_v4());
        let limits = RoomLimits {
            capacity: 3,
            screens: 2,
        };
        let people: Vec<_> = (0..4).map(|_| client(&hub, Uuid::new_v4())).collect();
        for id in &people[..3] {
            hub.join(*id, voice_room.clone(), false, false, false, limits)
                .unwrap();
        }
        // The third person filled a room for three; the fourth stays out.
        let full = hub
            .join(people[3], voice_room.clone(), false, false, false, limits)
            .unwrap_err();
        assert_eq!(full.1, "Este canal de voz está cheio.");

        let share = |id| {
            hub.update(
                id,
                Controls {
                    screen: true,
                    screen_audio: true,
                    muted: true,
                    ..Default::default()
                },
            )
        };
        assert!(share(people[0]).is_ok());
        assert!(share(people[1]).is_ok());
        // Sharing again (or changing other controls) while sharing is fine.
        assert!(share(people[1]).is_ok());
        let refused = share(people[2]).unwrap_err();
        assert_eq!(
            refused.1,
            "Esta sala já tem 2 telas compartilhadas, o limite do servidor."
        );
        {
            let clients = hub.clients.lock().unwrap();
            let third = clients[&people[2]].voice.as_ref().unwrap();
            // The screen stays off; the rest of the state still applies.
            assert!(!third.screen && !third.screen_audio && third.muted);
        }
        while events.try_recv().is_ok() {}
        // Once someone stops, another person may share.
        hub.update(people[0], Controls::default()).unwrap();
        assert!(share(people[2]).is_ok());
    }

    #[test]
    fn signals_cannot_cross_rooms_and_revocation_removes_presence() {
        let hub = Hub::new();
        let a = client(&hub, Uuid::new_v4());
        let b = client(&hub, Uuid::new_v4());
        let room_a = room(Uuid::new_v4());
        let room_b = room(Uuid::new_v4());
        assert!(hub
            .join(a, room_a.clone(), false, false, false, ROOM)
            .is_ok());
        assert!(hub.join(b, room_b, false, false, false, ROOM).is_ok());
        assert!(hub.signal(a, b, json!({})).is_err());
        assert!(hub
            .join(b, room_a.clone(), false, false, false, ROOM)
            .is_ok());
        assert!(hub.signal(a, b, json!({})).is_ok());
        hub.revoke(&b.to_string());
        assert!(hub.signal(a, b, json!({})).is_err());
        assert_eq!(
            Hub::participants(&hub.clients.lock().unwrap(), room_a.id).len(),
            1
        );
    }

    /// Events of one type in what was emitted so far, with their recipients.
    fn emitted(events: &mut broadcast::Receiver<Event>, kind: &str) -> Vec<(Vec<Uuid>, Value)> {
        let mut found = Vec::new();
        while let Ok(event) = events.try_recv() {
            if event.payload["type"] == kind {
                let mut recipients = event.recipients;
                recipients.sort();
                found.push((recipients, event.payload));
            }
        }
        found
    }

    fn sorted(mut ids: Vec<Uuid>) -> Vec<Uuid> {
        ids.sort();
        ids
    }

    fn person(id: Uuid) -> UserView {
        UserView {
            id,
            name: "Pessoa".into(),
            ..Default::default()
        }
    }

    #[test]
    fn rings_reach_the_person_and_end_when_they_join() {
        let hub = Hub::new();
        let server = Uuid::new_v4();
        let call = room(server);
        let (ana, bia) = (Uuid::new_v4(), Uuid::new_v4());
        let caller = client(&hub, ana);
        let (phone, desktop) = (client(&hub, bia), client(&hub, bia));
        let place = (call.id, "voz");
        let home = (server, "Servidor");

        // Only from inside the room.
        assert!(hub.ring(caller, person(bia), place, home, false).is_err());
        hub.join(caller, call.clone(), false, false, false, ROOM)
            .unwrap();
        let mut events = hub.events.subscribe();
        hub.ring(caller, person(bia), place, home, false).unwrap();
        let rang = emitted(&mut events, "voice.ring");
        assert_eq!(rang.len(), 1);
        assert_eq!(rang[0].0, sorted(vec![phone, desktop]));
        assert_eq!(rang[0].1["caller"]["id"], ana.to_string());
        assert_eq!(rang[0].1["channelId"], call.id.to_string());

        // Calling again right away is throttled.
        assert_eq!(
            hub.ring(caller, person(bia), place, home, false)
                .unwrap_err()
                .0,
            StatusCode::TOO_MANY_REQUESTS
        );
        assert!(hub.ring(caller, person(ana), place, home, false).is_err());

        // Joining from one device answers the call on all of them.
        hub.join(desktop, call, false, false, false, ROOM).unwrap();
        let ended = emitted(&mut events, "voice.ring.ended");
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].0, sorted(vec![caller, phone, desktop]));
        assert_eq!(ended[0].1["reason"], "accepted");
        assert!(hub.rings.lock().unwrap().is_empty());
    }

    #[test]
    fn rings_stop_when_declined_ignored_or_the_caller_leaves() {
        let hub = Hub::new();
        let server = Uuid::new_v4();
        let call = room(server);
        let (ana, bia, caio, duda) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let caller = client(&hub, ana);
        let bia_ws = client(&hub, bia);
        client(&hub, caio);
        client(&hub, duda);
        let place = (call.id, "voz");
        let home = (server, "Servidor");
        hub.join(caller, call.clone(), false, false, false, ROOM)
            .unwrap();
        // Nobody to ring without a connection.
        assert!(hub
            .ring(caller, person(Uuid::new_v4()), place, home, false)
            .is_err());
        hub.ring(caller, person(bia), place, home, false).unwrap();
        let caio_started = hub
            .ring(caller, person(caio), place, home, false)
            .unwrap()
            .0;
        let (_, duda_ended) = hub.ring(caller, person(duda), place, home, false).unwrap();
        // A phone with the app closed: no connection needed.
        hub.ring(caller, person(Uuid::new_v4()), place, home, true)
            .unwrap();
        hub.rings
            .lock()
            .unwrap()
            .retain(|_, ring| [bia, caio, duda].contains(&ring.target.id));
        assert!(duda_ended.has_changed().is_ok(), "still ringing");
        let mut events = hub.events.subscribe();

        // Only the called person can decline, and only their own call.
        hub.decline(caller, ana);
        hub.decline(bia_ws, Uuid::new_v4());
        assert!(emitted(&mut events, "voice.ring.ended").is_empty());
        hub.decline(bia_ws, ana);
        assert_eq!(
            emitted(&mut events, "voice.ring.ended")[0].1["reason"],
            "declined"
        );

        // A stale timeout leaves a newer call alone.
        hub.end_ring(
            ana,
            caio,
            Some(Moment(caio_started.0 + 1)),
            RingEnd::Timeout,
        );
        assert!(emitted(&mut events, "voice.ring.ended").is_empty());
        hub.end_ring(ana, caio, Some(caio_started), RingEnd::Timeout);
        assert_eq!(
            emitted(&mut events, "voice.ring.ended")[0].1["reason"],
            "timeout"
        );

        // The caller hanging up stops the rest.
        hub.leave(caller);
        let ended = emitted(&mut events, "voice.ring.ended");
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].1["user"]["id"], duda.to_string());
        assert_eq!(ended[0].1["reason"], "cancelled");
        assert!(hub.rings.lock().unwrap().is_empty());
        assert!(duda_ended.has_changed().is_err(), "the phone stops ringing");
    }

    #[test]
    fn a_caller_rings_a_few_people_at_once() {
        let hub = Hub::new();
        let server = Uuid::new_v4();
        let call = room(server);
        let caller = client(&hub, Uuid::new_v4());
        hub.join(caller, call.clone(), false, false, false, ROOM)
            .unwrap();
        for _ in 0..MAX_RINGS_PER_CALLER {
            let other = Uuid::new_v4();
            client(&hub, other);
            hub.ring(
                caller,
                person(other),
                (call.id, "voz"),
                (server, "S"),
                false,
            )
            .unwrap();
        }
        let other = Uuid::new_v4();
        client(&hub, other);
        assert_eq!(
            hub.ring(
                caller,
                person(other),
                (call.id, "voz"),
                (server, "S"),
                false
            )
            .unwrap_err()
            .0,
            StatusCode::TOO_MANY_REQUESTS
        );
    }

    fn sharing(hub: &Hub, id: Uuid) {
        hub.update(
            id,
            Controls {
                screen: true,
                ..Controls::default()
            },
        )
        .unwrap();
    }

    #[test]
    fn pointing_and_drawing_reach_only_the_room_and_follow_the_sharers_policy() {
        let hub = Hub::new();
        let server = Uuid::new_v4();
        let voice_room = room(server);
        let (owner, guest, other) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let sharer = client(&hub, owner);
        let viewer = client(&hub, guest);
        let third = client(&hub, other);
        let outsider = client(&hub, Uuid::new_v4());
        for id in [sharer, viewer, third] {
            hub.join(id, voice_room.clone(), false, false, false, ROOM)
                .unwrap();
        }
        hub.join(outsider, room(server), false, false, false, ROOM)
            .unwrap();

        // Nothing to point at before the screen is shared.
        assert!(hub.point(viewer, sharer, Some([10, 10])).is_err());
        sharing(&hub, sharer);
        let mut events = hub.events.subscribe();

        hub.point(viewer, sharer, Some([5_000, 2_500])).unwrap();
        let pointed = emitted(&mut events, "screen.point");
        assert_eq!(pointed.len(), 1);
        assert_eq!(pointed[0].0, sorted(vec![sharer, third]));
        assert_eq!(pointed[0].1["at"], json!([5_000, 2_500]));
        assert_eq!(pointed[0].1["userId"], json!(guest));
        // Another room can't point or draw at it, nor anywhere off the screen.
        assert!(hub.point(outsider, sharer, Some([1, 1])).is_err());
        assert!(hub
            .point(viewer, sharer, Some([annotations::SCALE + 1, 0]))
            .is_err());
        assert!(hub
            .draw(outsider, sharer, 1, Tool::Pen, Color::Red, vec![[1, 1]])
            .is_err());

        // Anyone draws by default; strokes arrive in pieces.
        hub.draw(
            viewer,
            sharer,
            7,
            Tool::Pen,
            Color::Red,
            vec![[1, 1], [2, 2]],
        )
        .unwrap();
        hub.draw(viewer, sharer, 7, Tool::Pen, Color::Red, vec![[3, 3]])
            .unwrap();
        hub.draw(third, sharer, 7, Tool::Marker, Color::Lime, vec![[9, 9]])
            .unwrap();
        assert_eq!(hub.strokes_on(sharer), 2);
        let drawn = emitted(&mut events, "screen.draw");
        assert_eq!(drawn.len(), 3);
        assert_eq!(drawn[0].0, sorted(vec![sharer, third]));
        assert_eq!(drawn[0].1["stroke"]["userId"], json!(guest));
        assert!(hub
            .draw(viewer, sharer, 8, Tool::Pen, Color::Red, vec![])
            .is_err());
        assert!(hub
            .draw(
                viewer,
                sharer,
                8,
                Tool::Pen,
                Color::Red,
                vec![[0, 0]; annotations::MAX_BATCH + 1]
            )
            .is_err());

        // Whoever joins later sees the drawings.
        let late = client(&hub, Uuid::new_v4());
        hub.join(late, voice_room.clone(), false, false, false, ROOM)
            .unwrap();
        let joined = emitted(&mut events, "voice.joined");
        assert_eq!(
            joined[0].1["boards"][sharer.to_string()]
                .as_array()
                .unwrap()
                .len(),
            2
        );

        // Only the sharer erases everyone's drawings; anyone erases their own.
        assert_eq!(
            hub.erase(viewer, sharer, None, true).unwrap_err().0,
            StatusCode::FORBIDDEN
        );
        hub.erase(viewer, sharer, Some(7), false).unwrap();
        assert_eq!(hub.strokes_on(sharer), 1);
        hub.erase(sharer, sharer, None, true).unwrap();
        assert_eq!(hub.strokes_on(sharer), 0);
        let erased = emitted(&mut events, "screen.erase");
        assert_eq!(erased.last().unwrap().1["userId"], Value::Null);

        // "Only me": nobody else draws, and the room learns it.
        hub.set_policy(sharer, DrawMode::OnlyMe, vec![]).unwrap();
        let participants = emitted(&mut events, "voice.participants");
        let me = participants[0].1["participants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["peerId"] == json!(sharer))
            .unwrap()
            .clone();
        assert_eq!(me["draw"]["mode"], "onlyMe");
        assert_eq!(
            hub.draw(viewer, sharer, 9, Tool::Pen, Color::Blue, vec![[1, 1]])
                .unwrap_err()
                .0,
            StatusCode::FORBIDDEN
        );
        hub.draw(sharer, sharer, 1, Tool::Pen, Color::White, vec![[1, 1]])
            .unwrap();
        // Nothing to ask while drawing is closed to everyone.
        assert!(hub.ask_to_draw(viewer, sharer).is_err());

        // "Chosen": the picked people draw, the others may ask (now and then).
        hub.set_policy(sharer, DrawMode::Chosen, vec![other])
            .unwrap();
        hub.draw(third, sharer, 2, Tool::Pen, Color::Yellow, vec![[1, 1]])
            .unwrap();
        assert!(hub
            .draw(viewer, sharer, 3, Tool::Pen, Color::Yellow, vec![[1, 1]])
            .is_err());
        hub.ask_to_draw(viewer, sharer).unwrap();
        let asked = emitted(&mut events, "screen.asked");
        assert_eq!(asked[0].0, vec![sharer]);
        assert_eq!(asked[0].1["user"]["id"], json!(guest));
        assert_eq!(
            hub.ask_to_draw(viewer, sharer).unwrap_err().0,
            StatusCode::TOO_MANY_REQUESTS
        );
        // A policy is only set for one's own screen.
        assert!(hub.set_policy(viewer, DrawMode::OnlyMe, vec![]).is_err());
        assert!(hub
            .set_policy(
                sharer,
                DrawMode::Chosen,
                vec![Uuid::new_v4(); annotations::MAX_ALLOWED + 1]
            )
            .is_err());

        // Stopping the sharing drops the drawings and reopens drawing next time.
        hub.update(sharer, Controls::default()).unwrap();
        assert_eq!(hub.strokes_on(sharer), 0);
        sharing(&hub, sharer);
        hub.draw(viewer, sharer, 4, Tool::Pen, Color::Red, vec![[1, 1]])
            .unwrap();
        hub.leave(sharer);
        assert_eq!(hub.strokes_on(sharer), 0);
    }

    #[test]
    fn reactions_reach_only_the_room_and_are_throttled_per_account() {
        let hub = Hub::new();
        let server = Uuid::new_v4();
        let voice_room = room(server);
        let me = Uuid::new_v4();
        let mine = client(&hub, me);
        let friend = client(&hub, Uuid::new_v4());
        let elsewhere = client(&hub, Uuid::new_v4());
        let watcher = client(&hub, Uuid::new_v4());
        for id in [mine, friend] {
            hub.join(id, voice_room.clone(), false, false, false, ROOM)
                .unwrap();
        }
        hub.join(elsewhere, room(server), false, false, false, ROOM)
            .unwrap();
        hub.watch(watcher, Some(server));
        // Out of a call there is nobody to react to.
        assert!(hub.react(watcher, Reaction::Heart).is_err());

        let mut events = hub.events.subscribe();
        assert!(hub.react(mine, Reaction::Fire).unwrap());
        let reacted = emitted(&mut events, "voice.reaction");
        assert_eq!(reacted.len(), 1);
        // The whole room sees it, the sender included; other rooms and watchers don't.
        assert_eq!(reacted[0].0, sorted(vec![mine, friend]));
        assert_eq!(reacted[0].1["reaction"], "fire");
        assert_eq!(reacted[0].1["peerId"], json!(mine));
        assert_eq!(reacted[0].1["userId"], json!(me));

        // Right away again, even from another device of the account: dropped.
        assert!(!hub.react(mine, Reaction::Clap).unwrap());
        let laptop = client(&hub, me);
        hub.join(laptop, voice_room.clone(), false, false, false, ROOM)
            .unwrap();
        while events.try_recv().is_ok() {}
        assert!(!hub.react(laptop, Reaction::Clap).unwrap());
        assert!(events.try_recv().is_err());
        // Others are not affected.
        assert!(hub.react(friend, Reaction::ThumbsUp).unwrap());
    }

    #[test]
    fn reactions_accept_only_the_known_set() {
        let parse = |text: &str| serde_json::from_str::<Command>(text);
        assert!(matches!(
            parse(r#"{"type":"voice.react","reaction":"party"}"#),
            Ok(Command::React {
                reaction: Reaction::Party
            })
        ));
        assert!(parse(r#"{"type":"voice.react","reaction":"🎉"}"#).is_err());
        assert!(parse(r#"{"type":"voice.react","reaction":"x"}"#).is_err());
        assert!(parse(r#"{"type":"voice.react"}"#).is_err());
    }

    #[test]
    fn pointer_moves_beyond_the_budget_are_dropped() {
        let hub = Hub::new();
        let voice_room = room(Uuid::new_v4());
        let sharer = client(&hub, Uuid::new_v4());
        let viewer = client(&hub, Uuid::new_v4());
        for id in [sharer, viewer] {
            hub.join(id, voice_room.clone(), false, false, false, ROOM)
                .unwrap();
        }
        sharing(&hub, sharer);
        let mut events = hub.events.subscribe();
        for _ in 0..40 {
            hub.point(viewer, sharer, Some([1, 1])).unwrap();
        }
        // Hiding the pointer always goes through.
        hub.point(viewer, sharer, None).unwrap();
        let pointed = emitted(&mut events, "screen.point");
        assert_eq!(pointed.len(), 26);
        assert_eq!(pointed.last().unwrap().1["at"], Value::Null);
        assert_eq!(
            hub.draw(viewer, sharer, 1, Tool::Pen, Color::Red, vec![[1, 1]])
                .unwrap_err()
                .0,
            StatusCode::TOO_MANY_REQUESTS
        );
    }
}
