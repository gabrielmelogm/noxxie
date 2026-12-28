//! Forwarded messages: a copy of the text someone could read, sent to other
//! channels and conversations, with an optional comment.
//!
//! The message is an ordinary row of `messages`, sent through
//! [`messages::deliver`] like any other. Its text is the comment followed by
//! a plain rendition of what was forwarded (`fallback`), which is what search,
//! reply previews, notifications and older apps show. That rendition mentions
//! nobody: only the comment can. What newer apps show comes from
//! `forwarded_messages`, as `forwarded` in the message.
//!
//! **Where it came from** depends on who reads it. Every payload starts with
//! the version safe for everyone ([`Origin`] without names or ids), and only
//! who can open the original channel gets the other one: per person over HTTP
//! ([`reveal`]), in two audiences in realtime ([`publish`]). For the others:
//!
//! - a private channel is only "a private channel", member of the server or not;
//! - a channel of a server the person is not in is only "another server";
//! - a direct conversation is only that. The author's name and the mentions
//!   would tell whom the conversation was with, so they are left out too.
//!
//! **Files** are never copied nor charged: the forwarded message points to
//! the same ones, for as long as the original message and the file exist.
//! Both are checked on every read, so nobody keeps a file by forwarding it.
use super::*;
use crate::{
    entities::{dm_channel, file, forwarded_message, message},
    messages::{mentioned, Attachment, Authors, MessageView, SendMessage, EVERYONE},
};
use sea_orm::{ConnectionTrait, DbBackend, QuerySelect, Statement};
use std::collections::{HashMap, HashSet};

/// Channels and conversations one call can forward to.
const MAX_DESTINATIONS: usize = 5;
/// Longest comment, in characters.
const MAX_COMMENT: usize = 500;
/// Longest stored rendition: with the longest comment it still fits a message.
const MAX_FALLBACK: usize = 3400;
/// Forwarded messages updated on screen when the original goes away; the
/// others change when they are loaded again.
const MAX_REFRESHED: u64 = 50;

const TITLE: &str = "↪ Mensagem encaminhada";
/// Someone whose name the reader may not know.
const SOMEONE: &str = "alguém";

/// Where a forwarded message came from, as one reader may know it.
#[derive(Clone, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Origin {
    /// A channel the reader can open.
    Channel {
        channel_id: Uuid,
        channel_name: String,
        channel_type: String,
        server_id: Uuid,
        server_name: String,
        /// Absent when the original was deleted.
        #[serde(skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
    },
    /// A private channel the reader doesn't see.
    Private,
    /// A channel of a server the reader isn't in.
    Server,
    /// A direct conversation; the ids only for the two people in it.
    Direct {
        #[serde(skip_serializing_if = "Option::is_none")]
        channel_id: Option<Uuid>,
        #[serde(skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
    },
    /// A channel that no longer exists.
    Unknown,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ForwardView {
    /// What the person who forwarded wrote; may be empty.
    comment: String,
    /// The text as it was when forwarded.
    content: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    mentions: Vec<UserView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) attachments: Vec<Attachment>,
    /// Who wrote the original; null when that would tell whom a direct
    /// conversation was with.
    author: Option<UserView>,
    sent_at: chrono::DateTime<Utc>,
    /// The moderation removed the original (`message` or `media`): the
    /// content is only the notice.
    #[serde(skip_serializing_if = "Option::is_none")]
    moderated: Option<String>,
    origin: Origin,
}

/// `forwarded` in a message: the version for everyone, until [`reveal`].
#[derive(Clone, Serialize)]
pub(crate) struct Forwarded {
    #[serde(flatten)]
    pub(crate) shown: ForwardView,
    /// For who can open the original channel (`source`).
    #[serde(skip)]
    full: Box<ForwardView>,
    #[serde(skip)]
    source: Option<Uuid>,
}

/// Takes the mentions out of a text, leaving the names: nothing in the result
/// can notify anyone.
fn without_mentions(content: &str, name: impl Fn(Uuid) -> Option<String>) -> String {
    let mut plain = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find("<@") {
        plain.push_str(&rest[..start]);
        rest = &rest[start..];
        if let Some(after) = rest.strip_prefix(EVERYONE) {
            plain.push_str("@everyone");
            rest = after;
            continue;
        }
        rest = &rest[2..];
        let id = rest
            .get(..36)
            .filter(|_| rest[36..].starts_with('>'))
            .and_then(|id| Uuid::parse_str(id).ok());
        match id {
            Some(id) => {
                plain.push('@');
                plain.push_str(&name(id).unwrap_or_else(|| SOMEONE.into()));
                rest = &rest[37..];
            }
            None => plain.push_str("<@"),
        }
    }
    plain.push_str(rest);
    // What is left (a name, or "<" before a mention) must not form another one.
    plain.replace("<@", "‹@")
}

/// The message's text: the comment, then what was forwarded.
fn compose(comment: &str, fallback: &str) -> String {
    if comment.is_empty() {
        fallback.into()
    } else {
        format!("{comment}\n\n{fallback}")
    }
}

/// The comment in a message's text (the inverse of [`compose`]).
fn comment_of<'a>(content: &'a str, fallback: &str) -> &'a str {
    content.strip_suffix(fallback).unwrap_or(content).trim_end()
}

fn rendition(text: &str) -> String {
    if text.is_empty() {
        TITLE.into()
    } else {
        format!("{TITLE}:\n{text}")
    }
}

fn shorten(text: String, max: usize) -> String {
    if text.chars().count() <= max {
        return text;
    }
    let mut short: String = text.chars().take(max - 1).collect();
    short.push('…');
    short
}

/// What the forwarded messages of a page need to be shown.
#[derive(Default)]
pub(crate) struct Forwards {
    rows: HashMap<i64, forwarded_message::Model>,
    /// Files that still exist.
    files: HashSet<Uuid>,
    channels: HashMap<Uuid, channel::Model>,
    servers: HashMap<Uuid, String>,
}

impl Forwards {
    pub(crate) async fn load(db: &DatabaseConnection, rows: &[message::Model]) -> ApiResult<Self> {
        let ids: Vec<i64> = rows.iter().map(|m| m.id).collect();
        if ids.is_empty() {
            return Ok(Self::default());
        }
        let rows: HashMap<i64, _> = forwarded_message::Entity::find()
            .filter(forwarded_message::Column::MessageId.is_in(ids))
            .all(db)
            .await?
            .into_iter()
            .map(|f| (f.message_id, f))
            .collect();
        if rows.is_empty() {
            return Ok(Self::default());
        }
        let stored: Vec<Uuid> = rows
            .values()
            .flat_map(|f| attachments_of(&f.attachments))
            .filter_map(|a| files::stored_id(&a.url))
            .collect();
        let files = if stored.is_empty() {
            HashSet::new()
        } else {
            file::Entity::find()
                .select_only()
                .column(file::Column::Id)
                .filter(file::Column::Id.is_in(stored))
                .into_tuple::<Uuid>()
                .all(db)
                .await?
                .into_iter()
                .collect()
        };
        let channels: HashMap<_, _> = channel::Entity::find()
            .filter(channel::Column::Id.is_in(rows.values().filter_map(|f| f.source_channel_id)))
            .all(db)
            .await?
            .into_iter()
            .map(|c| (c.id, c))
            .collect();
        let servers = server::Entity::find()
            .filter(server::Column::Id.is_in(channels.values().filter_map(|c| c.server_id)))
            .all(db)
            .await?
            .into_iter()
            .map(|s| (s.id, s.name))
            .collect();
        Ok(Self {
            rows,
            files,
            channels,
            servers,
        })
    }

    pub(crate) fn authors(
        &self,
    ) -> impl Iterator<Item = (Option<Uuid>, Option<&serde_json::Value>)> {
        self.rows
            .values()
            .map(|f| (f.author_id, f.discord_author.as_ref()))
    }

    pub(crate) fn mentioned(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.rows.values().flat_map(|f| mentioned(&f.content))
    }

    /// The files that can still be opened, and the names of the others.
    fn attachments(&self, row: &forwarded_message::Model) -> Vec<Attachment> {
        attachments_of(&row.attachments)
            .into_iter()
            .map(|mut a| {
                let erased = files::stored_id(&a.url).is_some_and(|id| !self.files.contains(&id));
                if a.deleted || erased || row.source_message_id.is_none() {
                    a.deleted = true;
                    // The file may still be in its owner's gallery.
                    a.url = String::new();
                    a.still = None;
                    a.provider = None;
                }
                a
            })
            .collect()
    }

    pub(crate) fn view(&self, m: &message::Model, authors: &Authors) -> Option<Forwarded> {
        let row = self.rows.get(&m.id)?;
        let source = row.source_channel_id.and_then(|id| self.channels.get(&id));
        let message_id = row.source_message_id.map(|id| id.to_string());
        let author = authors.get(row.author_id, row.discord_author.as_ref());
        let full = ForwardView {
            comment: comment_of(&m.content, &row.fallback).into(),
            content: row.content.clone(),
            mentions: authors.mentions(&row.content),
            attachments: self.attachments(row),
            author,
            sent_at: row.sent_at,
            moderated: row.moderated.clone(),
            origin: match source {
                None if row.direct => Origin::Direct {
                    channel_id: None,
                    message_id: None,
                },
                None => Origin::Unknown,
                Some(channel) => match channel.server_id {
                    Some(server) => Origin::Channel {
                        channel_id: channel.id,
                        channel_name: channel.name.clone(),
                        channel_type: channel.kind.clone(),
                        server_id: server,
                        server_name: self.servers.get(&server).cloned().unwrap_or_default(),
                        message_id,
                    },
                    None => Origin::Direct {
                        channel_id: Some(channel.id),
                        message_id,
                    },
                },
            },
        };
        let mut shown = full.clone();
        if row.direct {
            shown.author = None;
            shown.content = without_mentions(&row.content, |_| None);
            shown.mentions = Vec::new();
        }
        shown.origin = match source {
            _ if row.direct => Origin::Direct {
                channel_id: None,
                message_id: None,
            },
            None => Origin::Unknown,
            Some(channel) if channel.private => Origin::Private,
            Some(_) => Origin::Server,
        };
        Some(Forwarded {
            shown,
            full: Box::new(full),
            source: source.map(|c| c.id),
        })
    }
}

fn attachments_of(value: &serde_json::Value) -> Vec<Attachment> {
    serde_json::from_value(value.clone()).unwrap_or_default()
}

/// Gives this person the origins of the messages whose original channel they
/// can open. Every answer with messages goes through it.
pub(crate) async fn reveal(
    db: &DatabaseConnection,
    user: Uuid,
    messages: &mut [MessageView],
) -> ApiResult<()> {
    let sources: HashSet<Uuid> = messages
        .iter()
        .filter_map(|m| m.forwarded.as_ref()?.source)
        .collect();
    if sources.is_empty() {
        return Ok(());
    }
    let rows = db
        .query_all(Statement::from_sql_and_values(
            DbBackend::Postgres,
            concat!(
                r#"SELECT c.id FROM channels c WHERE c.id = ANY($2) AND (
                     (EXISTS (SELECT 1 FROM members m
                              WHERE m.server_id = c.server_id AND m.user_id = $1) AND "#,
                crate::privacy::sees!(),
                r#") OR EXISTS (SELECT 1 FROM dm_channels d
                              WHERE d.channel_id = c.id AND $1 IN (d.user_a, d.user_b)))"#
            ),
            [
                user.into(),
                sources.into_iter().collect::<Vec<Uuid>>().into(),
            ],
        ))
        .await?;
    let mut open = HashSet::with_capacity(rows.len());
    for row in rows {
        open.insert(row.try_get::<Uuid>("", "id")?);
    }
    for forwarded in messages.iter_mut().filter_map(|m| m.forwarded.as_mut()) {
        if forwarded.source.is_some_and(|id| open.contains(&id)) {
            forwarded.shown = (*forwarded.full).clone();
        }
    }
    Ok(())
}

/// [`reveal`] for the answer with a single message.
pub(crate) async fn reveal_one(
    db: &DatabaseConnection,
    user: Uuid,
    message: MessageView,
) -> ApiResult<Json<MessageView>> {
    let mut one = [message];
    reveal(db, user, &mut one).await?;
    let [message] = one;
    Ok(Json(message))
}

/// Everyone who can open a channel.
async fn readers(db: &DatabaseConnection, channel: &channel::Model) -> ApiResult<HashSet<Uuid>> {
    Ok(match channel.server_id {
        Some(server) => match crate::privacy::audience(db, channel).await? {
            Some(audience) => audience,
            None => crate::servers::member_ids(db, server).await?,
        },
        None => dm_channel::Entity::find_by_id(channel.id)
            .one(db)
            .await?
            .map(|dm| HashSet::from([dm.user_a, dm.user_b]))
            .unwrap_or_default(),
    })
}

/// The event as each half of an audience gets it: who can open the original
/// channel, and everyone else.
async fn split(
    db: &DatabaseConnection,
    people: &HashSet<Uuid>,
    view: &MessageView,
    payload: serde_json::Value,
) -> ApiResult<Vec<(HashSet<Uuid>, serde_json::Value)>> {
    let Some(forwarded) = &view.forwarded else {
        return Ok(vec![(people.clone(), payload)]);
    };
    let source = match forwarded.source {
        Some(id) => channel::Entity::find_by_id(id).one(db).await?,
        None => None,
    };
    let open = match &source {
        Some(source) => readers(db, source).await?,
        None => HashSet::new(),
    };
    let (known, others): (HashSet<Uuid>, HashSet<Uuid>) =
        people.iter().partition(|id| open.contains(id));
    let mut named = payload.clone();
    named["message"]["forwarded"] =
        serde_json::to_value(&forwarded.full).map_err(ApiError::internal)?;
    Ok(vec![(known, named), (others, payload)])
}

/// Tells these people about a message, whatever server they have open.
pub(crate) async fn publish_to(
    state: &AppState,
    people: &HashSet<Uuid>,
    view: &MessageView,
    payload: serde_json::Value,
) -> ApiResult<()> {
    for (people, payload) in split(&state.db, people, view, payload).await? {
        if !people.is_empty() {
            state.realtime.publish_users(&people, payload);
        }
    }
    Ok(())
}

/// [`dms::publish`] for an event with a whole message in it.
pub(crate) async fn publish(
    state: &AppState,
    channel: &channel::Model,
    view: &MessageView,
    payload: serde_json::Value,
) -> ApiResult<()> {
    if view.forwarded.is_none() {
        return dms::publish(state, channel, payload).await;
    }
    let people = readers(&state.db, channel).await?;
    let Some(server) = channel.server_id else {
        return publish_to(state, &people, view, payload).await;
    };
    for (people, payload) in split(&state.db, &people, view, payload).await? {
        if !people.is_empty() {
            state
                .realtime
                .publish_server_to(server, Some(&people), payload);
        }
    }
    Ok(())
}

/// What [`messages::deliver`] stores besides the message.
#[derive(Clone)]
pub(crate) struct Forward {
    source_message: Option<i64>,
    source_channel: Option<Uuid>,
    direct: bool,
    author: Option<Uuid>,
    discord_author: Option<serde_json::Value>,
    content: String,
    attachments: serde_json::Value,
    sent_at: chrono::DateTime<Utc>,
    comment: String,
    fallback: String,
    /// The text as the destination's filters read it: nothing cut.
    checked: String,
    link_preview: bool,
}

fn gone() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "Mensagem não encontrada.".into())
}

impl Forward {
    /// `message` is one the person can read and people wrote. Forwarding what
    /// was already forwarded keeps the first origin, without its comment.
    async fn new(
        state: &AppState,
        channel: &channel::Model,
        message: message::Model,
        comment: &str,
    ) -> ApiResult<Self> {
        let db = &state.db;
        let previous = forwarded_message::Entity::find_by_id(message.id)
            .one(db)
            .await?;
        let mut forward = match previous {
            Some(first) => {
                if first.moderated.is_some() {
                    return Err(ApiError::bad("Esta mensagem foi excluída pela moderação."));
                }
                Self {
                    source_message: first.source_message_id,
                    source_channel: first.source_channel_id,
                    direct: first.direct,
                    author: first.author_id,
                    discord_author: first.discord_author,
                    content: first.content,
                    attachments: first.attachments,
                    sent_at: first.sent_at,
                    comment: comment.into(),
                    fallback: String::new(),
                    checked: String::new(),
                    link_preview: message.link_url.is_some(),
                }
            }
            None => Self {
                source_message: Some(message.id),
                source_channel: Some(channel.id),
                direct: channel.server_id.is_none(),
                author: message.author_id,
                discord_author: message.discord_author,
                content: message.content,
                attachments: message.attachments,
                sent_at: message.created_at,
                comment: comment.into(),
                fallback: String::new(),
                checked: String::new(),
                link_preview: message.link_url.is_some(),
            },
        };
        // Who sent a link without its preview keeps it so.
        forward.link_preview |= link_preview::link_of(&state.web_url, comment).is_some();
        let left = forward.source_message.is_some()
            && attachments_of(&forward.attachments)
                .iter()
                .any(|a| !a.deleted);
        if forward.content.trim().is_empty() && !left {
            return Err(ApiError::bad(
                "Não há mais nada para encaminhar nesta mensagem.",
            ));
        }
        let names = if forward.direct {
            HashMap::new()
        } else {
            dms::users(db, mentioned(&forward.content)).await?
        };
        let text = without_mentions(&forward.content, |id| {
            names.get(&id).map(|person| person.name.clone())
        });
        let whole = rendition(&text);
        forward.checked = compose(comment, &whole);
        forward.fallback = shorten(whole, MAX_FALLBACK);
        Ok(forward)
    }

    /// The text of the message.
    pub(crate) fn text(&self) -> String {
        compose(&self.comment, &self.fallback)
    }

    /// The filters of a message, over the comment and the copied text. The
    /// length was checked before: together they may pass a message's limit.
    pub(crate) fn check(&self) -> ApiResult<()> {
        content_filter::check(&self.checked)
    }

    /// Whether this message is the same thing, sent again.
    pub(crate) async fn repeats(
        &self,
        tx: &impl ConnectionTrait,
        message: &message::Model,
    ) -> ApiResult<bool> {
        Ok(forwarded_message::Entity::find_by_id(message.id)
            .one(tx)
            .await?
            .is_some_and(|row| {
                row.source_message_id == self.source_message
                    && row.source_channel_id == self.source_channel
                    && row.sent_at == self.sent_at
                    && comment_of(&message.content, &row.fallback) == self.comment
            }))
    }

    /// Stores it next to the message, unless the original was deleted or
    /// moderated meanwhile. The lock makes [`moderate`] wait and find it.
    pub(crate) async fn store(&self, tx: &impl ConnectionTrait, message: i64) -> ApiResult<()> {
        if let Some(source) = self.source_message {
            message::Entity::find_by_id(source)
                .filter(message::Column::Moderated.is_null())
                .lock_shared()
                .one(tx)
                .await?
                .ok_or_else(gone)?;
        }
        forwarded_message::ActiveModel {
            message_id: Set(message),
            source_message_id: Set(self.source_message),
            source_channel_id: Set(self.source_channel),
            direct: Set(self.direct),
            author_id: Set(self.author),
            discord_author: Set(self.discord_author.clone()),
            content: Set(self.content.clone()),
            attachments: Set(self.attachments.clone()),
            sent_at: Set(self.sent_at),
            fallback: Set(self.fallback.clone()),
            moderated: Set(None),
        }
        .insert(tx)
        .await?;
        Ok(())
    }
}

/// The new text of a forwarded message whose author edits it: only the
/// comment changes. None when the message wasn't forwarded.
pub(crate) async fn edited(
    db: &DatabaseConnection,
    message: &message::Model,
    content: &str,
) -> ApiResult<Option<String>> {
    let Some(row) = forwarded_message::Entity::find_by_id(message.id)
        .one(db)
        .await?
    else {
        return Ok(None);
    };
    // Older apps edit the whole text.
    let comment = comment_of(content, &row.fallback);
    check_comment(comment)?;
    content_filter::check(comment)?;
    Ok(Some(compose(comment, &row.fallback)))
}

fn check_comment(comment: &str) -> ApiResult<()> {
    if comment.chars().count() > MAX_COMMENT || comment.contains('\0') {
        return Err(ApiError::bad(
            "O comentário deve ter no máximo 500 caracteres.",
        ));
    }
    Ok(())
}

/// The moderation removed this message: what was forwarded in it goes, and so
/// does the text and media of the messages that forwarded it. Returns these.
pub(crate) async fn moderate(
    tx: &impl ConnectionTrait,
    id: i64,
    kind: &str,
    notice: &str,
) -> ApiResult<Vec<i64>> {
    forwarded_message::Entity::delete_by_id(id).exec(tx).await?;
    let fallback = rendition(notice);
    let rows = tx
        .query_all(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"WITH copies AS (
                   SELECT f.message_id, f.fallback AS before
                   FROM forwarded_messages f WHERE f.source_message_id = $1
               ), texts AS (
                   UPDATE messages m SET link_url = NULL, link_preview_id = NULL,
                       content = CASE WHEN right(m.content, length(c.before)) = c.before
                           THEN left(m.content, length(m.content) - length(c.before)) || $2
                           ELSE m.content END
                   FROM copies c WHERE m.id = c.message_id AND m.moderated IS NULL
               )
               UPDATE forwarded_messages f
               SET content = $3, attachments = '[]', moderated = $4, fallback = $2
               FROM copies c WHERE f.message_id = c.message_id
               RETURNING f.message_id"#,
            [id.into(), fallback.into(), notice.into(), kind.into()],
        ))
        .await?;
    let mut ids = Vec::with_capacity(rows.len());
    for row in rows {
        ids.push(row.try_get("", "message_id")?);
    }
    Ok(ids)
}

/// The most recent messages that forwarded this one.
pub(crate) async fn copies(db: &DatabaseConnection, id: i64) -> ApiResult<Vec<i64>> {
    Ok(forwarded_message::Entity::find()
        .select_only()
        .column(forwarded_message::Column::MessageId)
        .filter(forwarded_message::Column::SourceMessageId.eq(id))
        .order_by_desc(forwarded_message::Column::MessageId)
        .limit(MAX_REFRESHED)
        .into_tuple()
        .all(db)
        .await?)
}

/// Shows these forwarded messages again to who has them open, after the
/// original changed. Abandoned on shutdown: reloading shows the same.
pub(crate) fn refresh(state: &AppState, mut ids: Vec<i64>) {
    ids.truncate(MAX_REFRESHED as usize);
    if ids.is_empty() {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        for id in ids {
            if let Err(error) = announce(&state, id).await {
                tracing::warn!(error = %error.1, "Não foi possível atualizar a mensagem encaminhada");
            }
        }
    });
}

async fn announce(state: &AppState, id: i64) -> ApiResult<()> {
    let Some(message) = message::Entity::find_by_id(id).one(&state.db).await? else {
        return Ok(());
    };
    let Some(channel) = channel::Entity::find_by_id(message.channel_id)
        .one(&state.db)
        .await?
    else {
        return Ok(());
    };
    let view = messages::view_one(&state.db, message).await?;
    let payload = serde_json::json!({ "type": "message.updated", "message": view });
    publish(state, &channel, &view, payload).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Destination {
    channel_id: Uuid,
    /// Identifies this sending, like the one of an ordinary message.
    client_id: Uuid,
}

#[derive(Deserialize)]
pub(crate) struct ForwardInput {
    destinations: Vec<Destination>,
    #[serde(default)]
    comment: String,
}

/// What happened in one destination: the message sent, or why it wasn't.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Outcome {
    channel_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<Box<MessageView>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// The HTTP status sending there alone would have.
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<u16>,
}

/// `POST /channels/{id}/messages/{message}/forward`: sends a message the
/// person can read to other places. Each destination answers for itself: one
/// that refuses doesn't stop the others.
pub(crate) async fn send(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path((channel, id)): Path<(Uuid, i64)>,
    Json(input): Json<ForwardInput>,
) -> ApiResult<Response> {
    let comment = input.comment.trim();
    check_comment(comment)?;
    let wanted = &input.destinations;
    if wanted.is_empty() || wanted.len() > MAX_DESTINATIONS {
        return Err(ApiError::bad("Escolha de 1 a 5 destinos."));
    }
    let distinct = |ids: HashSet<Uuid>| ids.len() == wanted.len();
    if !distinct(wanted.iter().map(|d| d.channel_id).collect())
        || !distinct(wanted.iter().map(|d| d.client_id).collect())
    {
        return Err(ApiError::bad("Escolha cada destino uma vez só."));
    }
    // Each one is a message sent, and counts with the others.
    if let Some(limits) = &state.limits {
        if let Err(wait) = limits.spend_messages(user.id, wanted.len()).await {
            return Ok(rate_limit::refused(wait));
        }
    }
    let (channel, message) = messages::find_message(&state, &user, channel, id).await?;
    messages::reject_system(&message)?;
    let forward = Forward::new(&state, &channel, message, comment).await?;
    let mut results = Vec::with_capacity(wanted.len());
    for destination in wanted {
        let input = SendMessage::text(
            destination.client_id,
            forward.checked.clone(),
            forward.link_preview,
        );
        let sent = messages::deliver(
            state.clone(),
            user.clone(),
            destination.channel_id,
            input,
            Some(forward.clone()),
        )
        .await;
        let (message, error, status) = match sent {
            Ok(Json(message)) => (Some(Box::new(message)), None, None),
            Err(ApiError(status, error)) => (None, Some(error.text), Some(status.as_u16())),
        };
        results.push(Outcome {
            channel_id: destination.channel_id,
            message,
            error,
            status,
        });
    }
    Ok(Json(serde_json::json!({ "results": results })).into_response())
}

/// Saves an edited forwarded message, unless its text changed meanwhile (the
/// moderation removed the original): the edit would bring the old one back.
pub(crate) async fn save(
    db: &DatabaseConnection,
    active: message::ActiveModel,
    before: &str,
) -> ApiResult<message::Model> {
    match message::Entity::update(active)
        .filter(message::Column::Moderated.is_null())
        .filter(message::Column::Content.eq(before))
        .exec(db)
        .await
    {
        Err(DbErr::RecordNotUpdated) => Err(ApiError(
            StatusCode::CONFLICT,
            "Esta mensagem mudou enquanto você editava. Tente de novo.".into(),
        )),
        other => Ok(other?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copied_text_mentions_nobody() {
        let (ana, out) = (Uuid::new_v4(), Uuid::new_v4());
        let upper = ana.to_string().to_uppercase();
        let text = format!("oi <@{ana}>, <@{upper}>, <@{out}> e <@everyone> <<@{ana}> <@x>");
        // Even a name written like a mention.
        for name in ["Ana", "<@everyone>", "<"] {
            let plain = without_mentions(&text, |id| (id == ana).then(|| name.into()));
            assert!(mentioned(&plain).is_empty(), "{plain}");
            assert!(!plain.contains("<@"), "{plain}");
            assert!(!plain.contains(&ana.to_string()) && !plain.contains(&upper));
            assert!(plain.contains("@alguém e @everyone"), "{plain}");
        }
        // The cut between characters of more than one byte is safe.
        assert_eq!(without_mentions("<@çççç", |_| None), "‹@çççç");
    }

    #[test]
    fn the_comment_comes_back_from_the_text() {
        let whole = rendition("oi");
        for comment in ["", "olha", "duas\n\nlinhas"] {
            assert_eq!(comment_of(&compose(comment, &whole), &whole), comment);
        }
        assert_eq!(rendition(""), TITLE);
        assert_eq!(comment_of("só isto", &whole), "só isto");
        let long = shorten(rendition(&"ã".repeat(4000)), MAX_FALLBACK);
        assert_eq!(long.chars().count(), MAX_FALLBACK);
        assert!(compose(&"é".repeat(MAX_COMMENT), &long).chars().count() <= 4000);
    }
}
