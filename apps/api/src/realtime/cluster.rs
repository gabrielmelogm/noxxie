//! The realtime hub shared by several API instances.
//!
//! Every instance keeps a full copy of the [`Hub`]. Whatever changes it (or
//! sends an event) is an [`Op`], appended to one Redis stream and applied by
//! all of them in the same order, so they always agree: who took the last
//! place in a room, who was banned before joining. Each instance delivers the
//! resulting events only to its own sockets. Reads (presence, who is in a
//! room) use the local copy.
//!
//! - An operation must depend only on the hub and on itself. Time comes from
//!   Redis ([`Hub::now`]) and new ids travel in the operation.
//! - A new instance asks for the state (`Hello`); whoever is ready answers
//!   with the hub as it was at that point of the stream.
//! - Access is checked in the database before the operation. The check carries
//!   the [`Hub::epoch`] it was made under, and is refused ([`Stale`]) when
//!   someone's access changed in between.
//! - Each instance renews a lease. When it is gone, the others drop its
//!   connections; until then, an app that comes back through another instance
//!   takes its connection over, with its place in the call.
//! - On any doubt (Redis failed, a gap in the stream) an instance closes its
//!   sockets with 1012 and starts over from the others' state.
//!
//! Without `REDIS_URL` there is one instance and operations apply directly.

use super::*;
use redis::{aio::MultiplexedConnection, AsyncCommands, AsyncConnectionConfig, Script};
use std::{collections::VecDeque, ops::Deref, sync::atomic::AtomicUsize, time::Duration};
use tokio::sync::{mpsc, oneshot, Mutex as AsyncMutex};

/// Raise it whenever [`Op`], [`State`] or what an operation does changes:
/// instances of different versions must not share a stream. During a deploy
/// each version is then its own group, and the apps resume on the new one.
const PROTOCOL: u32 = 2;
/// How long an instance may be silent before the others drop its connections.
const LEASE_MS: i64 = 15_000;
const BEAT: Duration = Duration::from_secs(3);
/// Operations kept in the stream; a reader is never this far behind.
const STREAM_LEN: usize = 2_000;
/// Call signals may have up to 64 KB: with one of these around, fewer entries
/// are kept, so the stream never outgrows Redis' memory (stack.yaml).
const BIG_OP: usize = 4 * 1024;
const BIG_STREAM_LEN: usize = 300;
/// Operations waiting to be sent (e.g. while Redis restarts).
const QUEUE: usize = 10_000;
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// An app that resumed its connection rejoins its call within this.
const HOLD: Duration = Duration::from_secs(10);

type Failure = Box<dyn std::error::Error + Send + Sync>;

/// Something the API asks of the instance that talks to Discord.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum DiscordSignal {
    /// There are imports to run.
    Wake,
    /// An account was linked, unlinked or changed what it shares.
    Reshare {
        discord_id: String,
        user: Uuid,
        share: bool,
    },
}

#[derive(Serialize, Deserialize)]
enum Op {
    /// Does nothing; used to wait for the operations before it.
    Noop,
    /// A new instance wants the state at this point.
    Hello,
    Gone(Uuid),
    ExpireRings,
    Server(Uuid, Option<HashSet<Uuid>>, Value),
    Users(HashSet<Uuid>, Value),
    All(Value),
    Restrict(Uuid, Uuid, Option<HashSet<Uuid>>, u64),
    RestrictServer(Uuid, HashMap<Uuid, HashSet<Uuid>>),
    Profile(UserView, Vec<Uuid>),
    RemoveFromServer(Uuid, Option<Uuid>),
    RemoveChannel(Uuid),
    Revoke(String),
    ServerMuted(Uuid, Uuid, bool),
    RecheckTyping(Vec<Uuid>),
    Activity(Uuid, Option<crate::activity::Activity>),
    Status(Uuid, Status),
    Connect {
        resume: Option<Uuid>,
        client: Box<Client>,
        fresh: Uuid,
    },
    TakeResumed(Uuid),
    Settle(Uuid),
    Disconnect(Uuid, Uuid),
    Watch(Uuid, Option<Uuid>, u64),
    Join {
        id: Uuid,
        channel: channel::Model,
        muted: bool,
        deafened: bool,
        server_muted: bool,
        limits: RoomLimits,
        arrival: Arrival,
        epoch: u64,
    },
    Leave(Uuid),
    Update(Uuid, Controls),
    TakeOut {
        user: Uuid,
        channel: Uuid,
        by: UserView,
        to: Option<(channel::Model, usize)>,
    },
    Typing(Uuid, Uuid, Scope, u64),
    Signal(Uuid, Uuid, Value),
    Ring {
        id: Uuid,
        target: UserView,
        channel: (Uuid, String),
        server: (Uuid, String),
        phone: bool,
    },
    EndRing(Uuid, Uuid, Option<Moment>, RingEnd),
    Decline(Uuid, Uuid),
    Point(Uuid, Uuid, Option<Point>),
    Draw(Uuid, Uuid, u32, Tool, Color, Vec<Point>),
    Erase(Uuid, Uuid, Option<u32>, bool),
    Policy(Uuid, DrawMode, Vec<Uuid>),
    Ask(Uuid, Uuid),
    React(Uuid, Reaction),
    TableMode(Uuid, Option<TableRoom>),
    /// To a chair, or to a new table.
    Sit(Uuid, Option<Seat>),
    Discord(DiscordSignal),
    DiscordLive(bool),
    DiscordSeen(String),
}

enum Reply {
    Done,
    /// The access checks are out of date.
    Stale,
    Flag(bool),
    Connected(Option<(Uuid, bool, Option<Uuid>)>),
    Ringing(Moment, watch::Receiver<()>),
    Offline(Vec<Uuid>),
}

impl Reply {
    fn flag(self) -> bool {
        matches!(self, Self::Flag(true))
    }
}

struct Envelope {
    /// Zero when nobody waits for the reply.
    token: u64,
    op: String,
}

struct Link {
    queue: mpsc::Sender<Envelope>,
    pending: Mutex<HashMap<u64, oneshot::Sender<ApiResult<Reply>>>>,
    token: AtomicU64,
    /// In touch with the other instances.
    ready: AtomicBool,
    /// Was ready at least once.
    booted: AtomicBool,
    drain: watch::Sender<bool>,
    drained: watch::Sender<bool>,
}

pub(crate) struct Realtime {
    pub(super) hub: Hub,
    /// This instance's name, a new one each time it starts over.
    me: Mutex<Uuid>,
    /// Sockets open here.
    open: Arc<AtomicUsize>,
    link: Option<Link>,
    signals: broadcast::Sender<DiscordSignal>,
    offline: broadcast::Sender<Uuid>,
}

/// Reads go straight to this instance's copy. Everything that changes the hub
/// or sends events has a method of the same name on [`Realtime`], which wins.
impl Deref for Realtime {
    type Target = Hub;
    fn deref(&self) -> &Hub {
        &self.hub
    }
}

/// Counts an open socket until dropped.
pub(super) struct Open(Arc<AtomicUsize>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn unavailable() -> ApiError {
    ApiError(
        StatusCode::SERVICE_UNAVAILABLE,
        "O tempo real está reconectando. Tente de novo em instantes.".into(),
    )
}

impl Realtime {
    pub(crate) fn local(hub: Hub) -> Self {
        Self {
            hub,
            me: Mutex::new(Uuid::new_v4()),
            open: Arc::default(),
            link: None,
            signals: broadcast::channel(256).0,
            offline: broadcast::channel(256).0,
        }
    }

    /// Joins the other instances through Redis, in the background.
    pub(crate) fn clustered(hub: Hub, client: redis::Client) -> Arc<Self> {
        let (queue, receiver) = mpsc::channel(QUEUE);
        let mut realtime = Self::local(hub);
        realtime.link = Some(Link {
            queue,
            pending: Mutex::default(),
            token: AtomicU64::new(1),
            ready: AtomicBool::new(false),
            booted: AtomicBool::new(false),
            drain: watch::channel(false).0,
            drained: watch::channel(false).0,
        });
        let realtime = Arc::new(realtime);
        tokio::spawn(run(realtime.clone(), client, receiver));
        realtime
    }

    pub(super) fn replica(&self) -> Uuid {
        *self.me.lock().unwrap()
    }

    pub(crate) fn is_clustered(&self) -> bool {
        self.link.is_some()
    }

    /// Whether new connections can be served.
    pub(super) fn accepting(&self) -> bool {
        !self.hub.draining()
            && self
                .link
                .as_ref()
                .is_none_or(|link| link.ready.load(Ordering::SeqCst))
    }

    /// Whether the instance may receive traffic. Losing Redis later doesn't
    /// count: the rest of the API keeps working without it.
    pub(crate) fn healthy(&self) -> bool {
        !self.hub.draining()
            && self
                .link
                .as_ref()
                .is_none_or(|link| link.booted.load(Ordering::SeqCst))
    }

    pub(super) fn opened(&self) -> Open {
        self.open.fetch_add(1, Ordering::SeqCst);
        Open(self.open.clone())
    }

    /// Sockets open on this instance.
    pub(crate) fn sockets(&self) -> usize {
        self.open.load(Ordering::SeqCst)
    }

    pub(crate) fn discord_signals(&self) -> broadcast::Receiver<DiscordSignal> {
        self.signals.subscribe()
    }

    /// Accounts whose last connection went away with its instance.
    pub(crate) fn went_offline(&self) -> broadcast::Receiver<Uuid> {
        self.offline.subscribe()
    }

    /// Closes the sockets for a restart. The others keep this instance's
    /// connections until its lease ends, for the apps to resume.
    pub(crate) async fn drain(&self) {
        if let Some(link) = &self.link {
            let mut drained = link.drained.subscribe();
            link.drain.send_replace(true);
            let _ = timeout(Duration::from_secs(1), drained.wait_for(|done| *done)).await;
        }
        self.hub.shutdown();
    }

    /// Waits for the events sent so far to reach the other instances.
    pub(crate) async fn flush(&self) {
        if self.link.is_some() {
            let _ = timeout(Duration::from_secs(2), self.call(Op::Noop)).await;
        }
    }

    /// Applies an operation without waiting for it.
    fn cast(&self, op: Op) {
        let Some(link) = &self.link else {
            let _ = self.apply(op);
            return;
        };
        let Ok(op) = serde_json::to_string(&op) else {
            return;
        };
        // Kept while Redis is away: someone who lost access must still leave.
        if link.queue.try_send(Envelope { token: 0, op }).is_err() {
            tracing::error!("Fila do tempo real cheia: um evento foi descartado");
        }
    }

    /// Applies an operation and waits for its result.
    async fn call(&self, op: Op) -> ApiResult<Reply> {
        let Some(link) = &self.link else {
            return self.apply(op);
        };
        if !link.ready.load(Ordering::SeqCst) {
            return Err(unavailable());
        }
        let op = serde_json::to_string(&op).map_err(ApiError::internal)?;
        let token = link.token.fetch_add(1, Ordering::SeqCst);
        let (sender, receiver) = oneshot::channel();
        link.pending.lock().unwrap().insert(token, sender);
        let sent = link.queue.try_send(Envelope { token, op }).is_ok();
        let reply = match sent {
            true => timeout(REPLY_TIMEOUT, receiver).await,
            false => return Err(self.forget(token)),
        };
        match reply {
            Ok(Ok(reply)) => reply,
            _ => Err(self.forget(token)),
        }
    }

    fn forget(&self, token: u64) -> ApiError {
        if let Some(link) = &self.link {
            link.pending.lock().unwrap().remove(&token);
        }
        unavailable()
    }

    fn apply(&self, op: Op) -> ApiResult<Reply> {
        let hub = &self.hub;
        let stale = |epoch: u64| epoch != hub.epoch();
        match op {
            Op::Noop | Op::Hello => {}
            Op::Gone(replica) => return Ok(Reply::Offline(hub.replica_gone(replica))),
            Op::ExpireRings => hub.expire_rings(),
            Op::Server(server, allowed, payload) => {
                hub.publish_server_to(server, allowed.as_ref(), payload)
            }
            Op::Users(users, payload) => hub.publish_users(&users, payload),
            Op::All(payload) => {
                hub.publish_all(payload);
            }
            Op::Restrict(server, channel, users, epoch) => {
                if !stale(epoch) {
                    hub.restrict(server, channel, users);
                }
            }
            Op::RestrictServer(server, private) => hub.restrict_server(server, private),
            Op::Profile(user, servers) => hub.profile_updated(&user, &servers),
            Op::RemoveFromServer(server, user) => hub.remove_from_server(server, user),
            Op::RemoveChannel(channel) => hub.remove_channel(channel),
            Op::Revoke(hash) => hub.revoke(&hash),
            Op::ServerMuted(server, user, muted) => hub.set_server_muted(server, user, muted),
            Op::RecheckTyping(users) => hub.recheck_typing(&users),
            Op::Activity(user, activity) => {
                return Ok(Reply::Flag(hub.set_activity(user, activity)))
            }
            Op::Status(user, status) => return hub.set_status(user, status).map(Reply::Flag),
            Op::Connect {
                resume,
                client,
                fresh,
            } => {
                let connected = hub.admit(resume, *client, fresh);
                if let Some((id, _, Some(old))) = connected {
                    // The socket left behind here, if it is still open.
                    if self.link.is_some() && old == self.replica() {
                        hub.emit(vec![id], Value::Null, true);
                    }
                }
                return Ok(Reply::Connected(connected));
            }
            Op::TakeResumed(id) => return Ok(Reply::Flag(hub.take_resumed(id))),
            Op::Settle(id) => hub.settle(id),
            Op::Disconnect(id, replica) => {
                let owned = {
                    let clients = hub.clients.lock().unwrap();
                    clients.get(&id).is_some_and(|c| c.replica == replica)
                };
                // Otherwise it already moved to another instance.
                if owned {
                    hub.disconnect(id);
                }
            }
            Op::Watch(id, server, epoch) => {
                if stale(epoch) {
                    return Ok(Reply::Stale);
                }
                hub.watch(id, server);
            }
            Op::Join {
                id,
                channel,
                muted,
                deafened,
                server_muted,
                limits,
                arrival,
                epoch,
            } => {
                if stale(epoch) {
                    return Ok(Reply::Stale);
                }
                return hub
                    .enter(id, channel, muted, deafened, server_muted, limits, arrival)
                    .map(Reply::Flag);
            }
            Op::Leave(id) => hub.leave(id),
            Op::Update(id, controls) => hub.update(id, controls)?,
            Op::TakeOut {
                user,
                channel,
                by,
                to,
            } => return hub.take_out(user, channel, &by, to).map(Reply::Flag),
            Op::Typing(id, channel, scope, epoch) => {
                if stale(epoch) {
                    return Ok(Reply::Stale);
                }
                hub.allow_typing(id, channel, scope);
                hub.typing(id, channel, scope);
            }
            Op::Signal(id, target, data) => hub.signal(id, target, data)?,
            Op::Ring {
                id,
                target,
                channel,
                server,
                phone,
            } => {
                return hub
                    .ring(
                        id,
                        target,
                        (channel.0, &channel.1),
                        (server.0, &server.1),
                        phone,
                    )
                    .map(|(started, ended)| Reply::Ringing(started, ended))
            }
            Op::EndRing(caller, target, started, reason) => {
                hub.end_ring(caller, target, started, reason)
            }
            Op::Decline(id, caller) => hub.decline(id, caller),
            Op::Point(id, screen, at) => hub.point(id, screen, at)?,
            Op::Draw(id, screen, stroke, tool, color, points) => {
                hub.draw(id, screen, stroke, tool, color, points)?
            }
            Op::Erase(id, screen, stroke, all) => hub.erase(id, screen, stroke, all)?,
            Op::Policy(id, mode, allowed) => hub.set_policy(id, mode, allowed)?,
            Op::Ask(id, screen) => hub.ask_to_draw(id, screen)?,
            Op::React(id, reaction) => return hub.react(id, reaction).map(Reply::Flag),
            Op::TableMode(channel, room) => hub.table_mode(channel, room),
            Op::Sit(id, to) => hub.sit(id, to)?,
            Op::Discord(signal) => {
                let _ = self.signals.send(signal);
            }
            Op::DiscordLive(live) => hub.set_discord_live(live),
            Op::DiscordSeen(id) => {
                hub.discord_seen.lock().unwrap().insert(id);
            }
        }
        Ok(Reply::Done)
    }

    async fn checked(&self, op: Op) -> ApiResult<Result<Reply, Stale>> {
        Ok(match self.call(op).await? {
            Reply::Stale => Err(Stale),
            reply => Ok(reply),
        })
    }

    // The hub's operations, applied by every instance.

    pub(crate) fn publish_server(&self, server: Uuid, payload: Value) {
        self.cast(Op::Server(server, None, payload));
    }

    pub(crate) fn publish_server_to(
        &self,
        server: Uuid,
        allowed: Option<&HashSet<Uuid>>,
        payload: Value,
    ) {
        self.cast(Op::Server(server, allowed.cloned(), payload));
    }

    pub(crate) fn publish_users(&self, users: &HashSet<Uuid>, payload: Value) {
        self.cast(Op::Users(users.clone(), payload));
    }

    /// Returns how many connections there are, on every instance.
    pub(crate) fn publish_all(&self, payload: Value) -> usize {
        self.cast(Op::All(payload));
        self.hub.connections()
    }

    pub(super) fn restrict(
        &self,
        server: Uuid,
        channel: Uuid,
        users: Option<HashSet<Uuid>>,
        epoch: u64,
    ) {
        self.cast(Op::Restrict(server, channel, users, epoch));
    }

    pub(crate) fn restrict_server(&self, server: Uuid, private: HashMap<Uuid, HashSet<Uuid>>) {
        self.cast(Op::RestrictServer(server, private));
    }

    pub(crate) fn profile_updated(&self, user: &UserView, servers: &[Uuid]) {
        self.cast(Op::Profile(user.clone(), servers.to_vec()));
    }

    pub(crate) fn remove_from_server(&self, server: Uuid, user: Option<Uuid>) {
        self.cast(Op::RemoveFromServer(server, user));
    }

    pub(crate) fn remove_channel(&self, channel: Uuid) {
        self.cast(Op::RemoveChannel(channel));
    }

    pub(crate) fn revoke(&self, hash: &str) {
        self.cast(Op::Revoke(hash.to_owned()));
    }

    pub(crate) fn set_server_muted(&self, server: Uuid, user: Uuid, muted: bool) {
        self.cast(Op::ServerMuted(server, user, muted));
    }

    pub(crate) fn recheck_typing(&self, users: &[Uuid]) {
        self.cast(Op::RecheckTyping(users.to_vec()));
    }

    pub(crate) async fn set_activity(
        &self,
        user: Uuid,
        activity: Option<crate::activity::Activity>,
    ) -> ApiResult<bool> {
        Ok(self.call(Op::Activity(user, activity)).await?.flag())
    }

    pub(super) async fn set_status(&self, user: Uuid, status: Status) -> ApiResult<bool> {
        Ok(self.call(Op::Status(user, status)).await?.flag())
    }

    pub(super) async fn connect(
        self: &Arc<Self>,
        resume: Option<Uuid>,
        client: Client,
    ) -> ApiResult<Option<(Uuid, bool)>> {
        let op = Op::Connect {
            resume,
            client: Box::new(client),
            fresh: Uuid::new_v4(),
        };
        let Reply::Connected(connected) = self.call(op).await? else {
            return Err(unavailable());
        };
        if let Some((id, _, Some(_))) = connected {
            // Its place in the call waits for the app to come back to it.
            let realtime = self.clone();
            tokio::spawn(async move {
                tokio::time::sleep(HOLD).await;
                realtime.cast(Op::Settle(id));
            });
        }
        Ok(connected.map(|(id, first, _)| (id, first)))
    }

    pub(super) async fn take_resumed(&self, id: Uuid) -> ApiResult<bool> {
        Ok(self.call(Op::TakeResumed(id)).await?.flag())
    }

    /// The socket of `id`, opened by `replica`, ended.
    pub(super) async fn disconnect(&self, id: Uuid, replica: Uuid) {
        // Restarting: the connection waits for the app on another instance.
        if self.link.is_some() && self.hub.draining() {
            return;
        }
        if self.call(Op::Disconnect(id, replica)).await.is_err() {
            // Out of touch: the others drop it with this instance's old name.
            tracing::debug!("Conexão encerrada sem contato com as outras instâncias");
        }
    }

    pub(super) async fn watch(
        &self,
        id: Uuid,
        server: Option<Uuid>,
        epoch: u64,
    ) -> ApiResult<Result<(), Stale>> {
        let reply = self.checked(Op::Watch(id, server, epoch)).await?;
        Ok(reply.map(|_| ()))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn join(
        &self,
        id: Uuid,
        channel: &channel::Model,
        muted: bool,
        deafened: bool,
        server_muted: bool,
        limits: RoomLimits,
        arrival: Arrival,
        epoch: u64,
    ) -> ApiResult<Result<bool, Stale>> {
        let op = Op::Join {
            id,
            channel: channel.clone(),
            muted,
            deafened,
            server_muted,
            limits,
            arrival,
            epoch,
        };
        Ok(self.checked(op).await?.map(Reply::flag))
    }

    pub(super) fn leave(&self, id: Uuid) {
        self.cast(Op::Leave(id));
    }

    pub(super) async fn update(&self, id: Uuid, controls: Controls) -> ApiResult<()> {
        self.call(Op::Update(id, controls)).await.map(|_| ())
    }

    pub(crate) async fn take_out(
        &self,
        user: Uuid,
        channel: Uuid,
        by: &UserView,
        to: Option<(channel::Model, usize)>,
    ) -> ApiResult<bool> {
        let op = Op::TakeOut {
            user,
            channel,
            by: by.clone(),
            to,
        };
        Ok(self.call(op).await?.flag())
    }

    pub(super) async fn typing(
        &self,
        id: Uuid,
        channel: Uuid,
        scope: Scope,
        epoch: u64,
    ) -> ApiResult<Result<(), Stale>> {
        let reply = self.checked(Op::Typing(id, channel, scope, epoch)).await?;
        Ok(reply.map(|_| ()))
    }

    pub(super) async fn signal(&self, id: Uuid, target: Uuid, data: Value) -> ApiResult<()> {
        self.call(Op::Signal(id, target, data)).await.map(|_| ())
    }

    pub(super) async fn ring(
        &self,
        id: Uuid,
        target: UserView,
        channel: (Uuid, &str),
        server: (Uuid, &str),
        phone: bool,
    ) -> ApiResult<(Moment, watch::Receiver<()>)> {
        let op = Op::Ring {
            id,
            target,
            channel: (channel.0, channel.1.to_owned()),
            server: (server.0, server.1.to_owned()),
            phone,
        };
        match self.call(op).await? {
            Reply::Ringing(started, ended) => Ok((started, ended)),
            _ => Err(unavailable()),
        }
    }

    pub(super) fn end_ring(
        &self,
        caller: Uuid,
        target: Uuid,
        started: Option<Moment>,
        reason: RingEnd,
    ) {
        self.cast(Op::EndRing(caller, target, started, reason));
    }

    pub(super) fn decline(&self, id: Uuid, caller: Uuid) {
        self.cast(Op::Decline(id, caller));
    }

    pub(super) async fn point(&self, id: Uuid, screen: Uuid, at: Option<Point>) -> ApiResult<()> {
        self.call(Op::Point(id, screen, at)).await.map(|_| ())
    }

    pub(super) async fn draw(
        &self,
        id: Uuid,
        screen: Uuid,
        stroke: u32,
        tool: Tool,
        color: Color,
        points: Vec<Point>,
    ) -> ApiResult<()> {
        self.call(Op::Draw(id, screen, stroke, tool, color, points))
            .await
            .map(|_| ())
    }

    pub(super) async fn erase(
        &self,
        id: Uuid,
        screen: Uuid,
        stroke: Option<u32>,
        all: bool,
    ) -> ApiResult<()> {
        self.call(Op::Erase(id, screen, stroke, all))
            .await
            .map(|_| ())
    }

    pub(super) async fn set_policy(
        &self,
        id: Uuid,
        mode: DrawMode,
        allowed: Vec<Uuid>,
    ) -> ApiResult<()> {
        self.call(Op::Policy(id, mode, allowed)).await.map(|_| ())
    }

    pub(super) async fn ask_to_draw(&self, id: Uuid, screen: Uuid) -> ApiResult<()> {
        self.call(Op::Ask(id, screen)).await.map(|_| ())
    }

    pub(super) async fn react(&self, id: Uuid, reaction: Reaction) -> ApiResult<bool> {
        Ok(self.call(Op::React(id, reaction)).await?.flag())
    }

    pub(crate) fn table_mode(&self, channel: Uuid, room: Option<TableRoom>) {
        self.cast(Op::TableMode(channel, room));
    }

    pub(super) async fn sit(&self, id: Uuid, to: Option<Seat>) -> ApiResult<()> {
        self.call(Op::Sit(id, to)).await.map(|_| ())
    }

    pub(crate) fn signal_discord(&self, signal: DiscordSignal) {
        self.cast(Op::Discord(signal));
    }

    pub(crate) fn set_discord_live(&self, live: bool) {
        self.cast(Op::DiscordLive(live));
    }

    pub(crate) fn see_discord(&self, discord_id: &str) {
        if !self.hub.discord_seen(discord_id) {
            self.cast(Op::DiscordSeen(discord_id.to_owned()));
        }
    }
}

/// The hub's contents, handed to a new instance. Maps whose keys JSON can't
/// hold go as lists.
#[derive(Default, Serialize, Deserialize)]
struct State {
    epoch: u64,
    clients: Vec<(Uuid, Client)>,
    activities: Vec<(Uuid, crate::activity::Activity)>,
    typing: Vec<((Uuid, Uuid), Moment)>,
    statuses: Vec<(Uuid, Status)>,
    rings: Vec<((Uuid, Uuid), Ring)>,
    rung: Vec<((Uuid, Uuid), Moment)>,
    boards: Vec<(Uuid, Board)>,
    budgets: Vec<(Uuid, (Moment, u32))>,
    asks: Vec<((Uuid, Uuid), Moment)>,
    reacted: Vec<(Uuid, Moment)>,
    table_rooms: Vec<(Uuid, TableRoom)>,
    seated: Vec<(Uuid, (Moment, u32))>,
    departed: Vec<(Uuid, Moment)>,
    resumed: Vec<Uuid>,
    restricted: Vec<(Uuid, (Uuid, HashSet<Uuid>))>,
    discord_live: bool,
    discord_seen: Vec<String>,
}

fn list<K: Clone, V: Clone>(map: &Mutex<HashMap<K, V>>) -> Vec<(K, V)> {
    let map = map.lock().unwrap();
    map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

fn fill<K: Eq + std::hash::Hash, V>(map: &Mutex<HashMap<K, V>>, items: Vec<(K, V)>) {
    *map.lock().unwrap() = items.into_iter().collect();
}

impl Hub {
    fn state(&self) -> State {
        State {
            epoch: self.epoch(),
            clients: list(&self.clients),
            activities: list(&self.activities),
            typing: list(&self.typing),
            statuses: list(&self.statuses),
            rings: list(&self.rings),
            rung: list(&self.rung),
            boards: list(&self.boards),
            budgets: list(&self.budgets),
            asks: list(&self.asks),
            reacted: list(&self.reacted),
            table_rooms: list(&self.table_rooms),
            seated: list(&self.seated),
            departed: list(&self.departed),
            resumed: self.resumed.lock().unwrap().iter().copied().collect(),
            restricted: list(&self.restricted),
            discord_live: self.discord_live(),
            discord_seen: self.discord_seen.lock().unwrap().iter().cloned().collect(),
        }
    }

    fn load(&self, state: State) {
        self.epoch.store(state.epoch, Ordering::SeqCst);
        fill(&self.clients, state.clients);
        fill(&self.activities, state.activities);
        fill(&self.typing, state.typing);
        fill(&self.statuses, state.statuses);
        fill(&self.rings, state.rings);
        fill(&self.rung, state.rung);
        fill(&self.boards, state.boards);
        fill(&self.budgets, state.budgets);
        fill(&self.asks, state.asks);
        fill(&self.reacted, state.reacted);
        fill(&self.table_rooms, state.table_rooms);
        fill(&self.seated, state.seated);
        fill(&self.departed, state.departed);
        *self.resumed.lock().unwrap() = state.resumed.into_iter().collect();
        fill(&self.restricted, state.restricted);
        self.discord_live
            .store(state.discord_live, Ordering::SeqCst);
        *self.discord_seen.lock().unwrap() = state.discord_seen.into_iter().collect();
    }
}

fn key(name: &str) -> String {
    format!("noxxie:rt:{PROTOCOL}:{name}")
}

/// Appends an operation, numbered without gaps and stamped with Redis' time.
fn append() -> Script {
    Script::new(
        r"if #ARGV[3] > tonumber(ARGV[5]) then redis.call('XTRIM', KEYS[1], 'MAXLEN', ARGV[6]) end
          local n = redis.call('INCR', KEYS[2])
          local t = redis.call('TIME')
          local ms = string.format('%.0f', t[1] * 1000 + math.floor(t[2] / 1000))
          local id = redis.call('XADD', KEYS[1], 'MAXLEN', '~', ARGV[4], '*',
            'n', n, 't', ms, 'r', ARGV[1], 'k', ARGV[2], 'o', ARGV[3])
          return {n, id}",
    )
}

/// Renews (or, leaving, gives up) an instance's place and lists who is alive
/// (KEYS[1]) and who can hand out the state (KEYS[2]).
/// ARGV: name, lease, `ready`, `leaving` or `look`.
fn beat() -> Script {
    Script::new(
        r"local t = redis.call('TIME')
          local now = t[1] * 1000 + math.floor(t[2] / 1000)
          if ARGV[3] ~= 'look' then redis.call('ZADD', KEYS[1], now, ARGV[1]) end
          if ARGV[3] == 'ready' then redis.call('ZADD', KEYS[2], now, ARGV[1]) end
          if ARGV[3] == 'leaving' then redis.call('ZREM', KEYS[2], ARGV[1]) end
          for _, k in ipairs(KEYS) do redis.call('ZREMRANGEBYSCORE', k, '-inf', now - ARGV[2]) end
          return {redis.call('ZRANGE', KEYS[1], 0, -1), redis.call('ZRANGE', KEYS[2], 0, -1)}",
    )
}

struct Entry {
    id: String,
    number: u64,
    time: i64,
    from: Uuid,
    token: u64,
    op: String,
}

impl Entry {
    fn read(entry: &redis::streams::StreamId) -> Option<Self> {
        Some(Self {
            id: entry.id.clone(),
            number: entry.get("n")?,
            time: entry.get("t")?,
            from: Uuid::parse_str(&entry.get::<String>("r")?).ok()?,
            token: entry.get("k")?,
            op: entry.get("o")?,
        })
    }
}

async fn run(realtime: Arc<Realtime>, client: redis::Client, queue: mpsc::Receiver<Envelope>) {
    let queue = AsyncMutex::new((VecDeque::new(), queue));
    loop {
        if let Err(error) = generation(&realtime, &client, &queue).await {
            if realtime.hub.draining() {
                return;
            }
            tracing::warn!(%error, "Tempo real sem contato com as outras instâncias; reconectando");
        }
        reset(&realtime).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Closes this instance's sockets (the apps come back at once) and forgets
/// everything, since it no longer knows what it missed.
async fn reset(realtime: &Realtime) {
    let Some(link) = &realtime.link else { return };
    link.ready.store(false, Ordering::SeqCst);
    link.pending.lock().unwrap().clear();
    realtime.hub.closing.send_replace(true);
    let start = Instant::now();
    while realtime.sockets() > 0 && start.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    if !realtime.hub.draining() {
        realtime.hub.closing.send_replace(false);
    }
    realtime.hub.load(State::default());
}

type Queue = AsyncMutex<(VecDeque<Envelope>, mpsc::Receiver<Envelope>)>;

/// One stay in the group, from joining it to the first failure.
async fn generation(
    realtime: &Arc<Realtime>,
    client: &redis::Client,
    queue: &Queue,
) -> Result<(), Failure> {
    let link = realtime.link.as_ref().ok_or("sem Redis")?;
    let me = Uuid::new_v4();
    *realtime.me.lock().unwrap() = me;
    let connect = |wait: Option<Duration>| {
        let config = AsyncConnectionConfig::new()
            .set_connection_timeout(Some(Duration::from_secs(5)))
            .set_response_timeout(wait);
        async move {
            client
                .get_multiplexed_async_connection_with_config(&config)
                .await
        }
    };
    let commands = connect(Some(Duration::from_secs(3))).await?;
    let reads = connect(Some(Duration::from_secs(8))).await?;
    let (number, position) = send(&mut commands.clone(), me, 0, &hello()?).await?;
    let state = state_at(&mut commands.clone(), me).await?;
    realtime.hub.load(state);
    pulse(&mut commands.clone(), me, "ready").await?;
    link.ready.store(true, Ordering::SeqCst);
    link.booted.store(true, Ordering::SeqCst);
    tracing::info!(instance = %me, "Tempo real em contato com as outras instâncias");
    tokio::select! {
        result = follow(realtime, reads, commands.clone(), me, number, position) => result,
        result = forward(link, commands.clone(), me, queue) => result,
        result = keep(realtime, link, commands, me) => result,
    }
}

fn hello() -> Result<String, Failure> {
    Ok(serde_json::to_string(&Op::Hello)?)
}

async fn send(
    connection: &mut MultiplexedConnection,
    me: Uuid,
    token: u64,
    op: &str,
) -> Result<(u64, String), Failure> {
    Ok(append()
        .key(key("ops"))
        .key(key("count"))
        .arg(me.to_string())
        .arg(token)
        .arg(op)
        .arg(STREAM_LEN)
        .arg(BIG_OP)
        .arg(BIG_STREAM_LEN)
        .invoke_async(connection)
        .await?)
}

/// Returns the instances alive and the ones ready.
async fn pulse(
    connection: &mut MultiplexedConnection,
    me: Uuid,
    mode: &str,
) -> Result<(HashSet<String>, HashSet<String>), Failure> {
    Ok(beat()
        .key(key("live"))
        .key(key("ready"))
        .arg(me.to_string())
        .arg(LEASE_MS)
        .arg(mode)
        .invoke_async(connection)
        .await?)
}

/// The hub when our `Hello` was applied, from whoever was ready; empty when
/// nobody is (then nothing happened before it either).
async fn state_at(connection: &mut MultiplexedConnection, me: Uuid) -> Result<State, Failure> {
    for _ in 0..400 {
        let (_, ready) = pulse(connection, me, "look").await?;
        // After the look: whoever answered may have left since.
        let state: Option<String> = connection.get(key(&format!("state:{me}"))).await?;
        if let Some(state) = state {
            return Ok(serde_json::from_str(&state)?);
        }
        if ready.is_empty() {
            return Ok(State::default());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Err("nenhuma instância entregou o estado".into())
}

/// Applies the stream, in order.
async fn follow(
    realtime: &Arc<Realtime>,
    mut reads: MultiplexedConnection,
    mut commands: MultiplexedConnection,
    me: Uuid,
    mut number: u64,
    mut position: String,
) -> Result<(), Failure> {
    let link = realtime.link.as_ref().ok_or("sem Redis")?;
    let options = redis::streams::StreamReadOptions::default()
        .block(3_000)
        .count(200);
    let mut clock = 1;
    loop {
        let read: Option<redis::streams::StreamReadReply> = reads
            .xread_options(&[key("ops")], &[position.as_str()], &options)
            .await?;
        for entry in read.iter().flat_map(|r| &r.keys).flat_map(|k| &k.ids) {
            let entry = Entry::read(entry).ok_or("operação ilegível")?;
            if entry.number != number + 1 {
                return Err("faltam operações no stream".into());
            }
            number = entry.number;
            position = entry.id;
            clock = entry.time.max(clock);
            realtime.hub.clock.store(clock, Ordering::SeqCst);
            let op: Op = serde_json::from_str(&entry.op)?;
            if matches!(op, Op::Gone(replica) if replica == me) {
                return Err("as outras instâncias deram esta por encerrada".into());
            }
            if matches!(op, Op::Hello) {
                let state = serde_json::to_string(&realtime.hub.state())?;
                let _: () = redis::cmd("SET")
                    .arg(key(&format!("state:{}", entry.from)))
                    .arg(state)
                    .arg("EX")
                    .arg(60)
                    .arg("NX")
                    .query_async(&mut commands)
                    .await?;
                continue;
            }
            let reply = realtime.apply(op);
            if entry.from != me || entry.token == 0 {
                continue;
            }
            let waiting = link.pending.lock().unwrap().remove(&entry.token);
            if let Some(waiting) = waiting {
                let _ = waiting.send(reply);
            }
        }
    }
}

/// Sends this instance's operations, in order.
async fn forward(
    link: &Link,
    mut commands: MultiplexedConnection,
    me: Uuid,
    queue: &Queue,
) -> Result<(), Failure> {
    let mut queue = queue.lock().await;
    let (unsent, receiver) = &mut *queue;
    loop {
        // Peeked, so an operation is only dropped once Redis has it.
        if unsent.is_empty() {
            unsent.push_back(receiver.recv().await.ok_or("encerrado")?);
        }
        let next = &unsent[0];
        // Nobody waits anymore: the socket it was for is gone.
        let wanted = next.token == 0 || link.pending.lock().unwrap().contains_key(&next.token);
        if wanted {
            send(&mut commands, me, next.token, &next.op).await?;
        }
        unsent.pop_front();
    }
}

/// Keeps the lease and clears what dead instances left behind.
async fn keep(
    realtime: &Arc<Realtime>,
    link: &Link,
    mut commands: MultiplexedConnection,
    me: Uuid,
) -> Result<(), Failure> {
    let mut drain = link.drain.subscribe();
    let mut beats = interval(BEAT);
    loop {
        tokio::select! {
            _ = beats.tick() => {}
            _ = async { drain.wait_for(|leaving| *leaving).await.is_ok() } => {
                // From now on the lease runs out: the time the apps have to resume.
                pulse(&mut commands, me, "leaving").await?;
                link.drained.send_replace(true);
                return std::future::pending().await;
            }
        }
        let (alive, _) = pulse(&mut commands, me, "ready").await?;
        for replica in realtime.hub.replicas() {
            if replica == me || alive.contains(&replica.to_string()) {
                continue;
            }
            let realtime = realtime.clone();
            // Not awaited here: the lease comes first.
            tokio::spawn(async move {
                if let Ok(Reply::Offline(users)) = realtime.call(Op::Gone(replica)).await {
                    for user in users {
                        let _ = realtime.offline.send(user);
                    }
                }
            });
        }
        if realtime.hub.overdue_rings() {
            realtime.cast(Op::ExpireRings);
        }
    }
}
