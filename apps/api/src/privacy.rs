//! Private channels. A private text or voice channel is seen only by the
//! server's owner and by the roles and members listed for it
//! (`channel_roles`, `channel_members`); for everyone else it does not
//! exist: it is left out of the channel list, search, unread counts and
//! realtime events, and every route that receives its id answers `404`.
//!
//! [`can_view`] is the single check, used by [`crate::require_channel`]
//! (and so by every handler that takes a channel or message id), by the
//! realtime commands and by voice moderation. Whoever has Gerenciar canais
//! chooses who has access; the owner always has it.

use super::*;
use crate::entities::{channel_member, channel_role, role};
use sea_orm::{ConnectionTrait, DbBackend, PaginatorTrait, Statement};
use std::collections::{HashMap, HashSet};

/// Roles and members one channel may list (a server has at most 250 roles).
pub(crate) const MAX_ROLES: usize = 250;
pub(crate) const MAX_MEMBERS: usize = 250;

/// SQL condition: the user `$1` sees channel `c`. Kept as a macro so the
/// queries that need it are still built at compile time.
macro_rules! sees {
    () => {
        r#"(NOT c.private
            OR EXISTS (SELECT 1 FROM servers so WHERE so.id = c.server_id AND so.owner_id = $1)
            OR EXISTS (SELECT 1 FROM channel_members cm WHERE cm.channel_id = c.id AND cm.user_id = $1)
            OR EXISTS (SELECT 1 FROM channel_roles cr
                       JOIN member_roles mr ON mr.role_id = cr.role_id
                        AND mr.server_id = c.server_id AND mr.user_id = $1
                       WHERE cr.channel_id = c.id))"#
    };
}
pub(crate) use sees;

/// The answer for a channel someone may not see: the same as for one that
/// does not exist, so its existence leaks nothing.
pub(crate) fn not_found() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "Canal não encontrado.".into())
}

/// Whether this member of the channel's server sees it.
pub(crate) async fn can_view(
    db: &impl ConnectionTrait,
    channel: &channel::Model,
    user: Uuid,
) -> ApiResult<bool> {
    if !channel.private {
        return Ok(true);
    }
    Ok(db
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            concat!(
                "SELECT 1 AS seen FROM channels c WHERE c.id = $2 AND ",
                sees!()
            ),
            [user.into(), channel.id.into()],
        ))
        .await?
        .is_some())
}

/// The private channels of a server this person does not see.
pub(crate) async fn hidden(
    db: &impl ConnectionTrait,
    server: Uuid,
    user: Uuid,
) -> ApiResult<HashSet<Uuid>> {
    let rows = db
        .query_all(Statement::from_sql_and_values(
            DbBackend::Postgres,
            concat!(
                "SELECT c.id FROM channels c WHERE c.server_id = $2 AND c.private AND NOT ",
                sees!()
            ),
            [user.into(), server.into()],
        ))
        .await?;
    rows.iter()
        .map(|row| row.try_get::<Uuid>("", "id").map_err(Into::into))
        .collect()
}

/// Who sees a channel: `None` when it is not private (the whole server, or
/// both people of a conversation).
pub(crate) async fn audience(
    db: &impl ConnectionTrait,
    channel: &channel::Model,
) -> ApiResult<Option<HashSet<Uuid>>> {
    let Some(server) = channel.server_id.filter(|_| channel.private) else {
        return Ok(None);
    };
    Ok(Some(private_audience(db, server, channel.id).await?))
}

async fn private_audience(
    db: &impl ConnectionTrait,
    server: Uuid,
    channel: Uuid,
) -> ApiResult<HashSet<Uuid>> {
    let rows = db
        .query_all(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"SELECT m.user_id FROM members m
               WHERE m.server_id = $2 AND (
                   EXISTS (SELECT 1 FROM servers s WHERE s.id = $2 AND s.owner_id = m.user_id)
                   OR EXISTS (SELECT 1 FROM channel_members cm
                              WHERE cm.channel_id = $1 AND cm.user_id = m.user_id)
                   OR EXISTS (SELECT 1 FROM channel_roles cr
                              JOIN member_roles mr ON mr.role_id = cr.role_id
                               AND mr.server_id = $2 AND mr.user_id = m.user_id
                              WHERE cr.channel_id = $1))"#,
            [channel.into(), server.into()],
        ))
        .await?;
    rows.iter()
        .map(|row| row.try_get::<Uuid>("", "user_id").map_err(Into::into))
        .collect()
}

/// Sends an event about a server channel to the server's audience, or, for
/// a private channel, only to whoever sees it.
pub(crate) async fn publish(
    state: &AppState,
    server: Uuid,
    channel: &channel::Model,
    payload: serde_json::Value,
) -> ApiResult<()> {
    let allowed = audience(&state.db, channel).await?;
    state
        .realtime
        .publish_server_to(server, allowed.as_ref(), payload);
    Ok(())
}

/// Who has access to a channel, as Gerenciar canais edits it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccessView {
    private: bool,
    /// Roles whose members see it (never @everyone).
    roles: Vec<Uuid>,
    /// Members who see it whatever their roles.
    members: Vec<Uuid>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccessInput {
    pub private: bool,
    #[serde(default)]
    pub roles: Vec<Uuid>,
    #[serde(default)]
    pub members: Vec<Uuid>,
}

/// The access lists of a channel, validated against its server: known roles
/// other than @everyone and current members, each once.
pub(crate) struct Access {
    pub private: bool,
    pub roles: Vec<Uuid>,
    pub members: Vec<Uuid>,
}

pub(crate) async fn validate(
    db: &impl ConnectionTrait,
    server: Uuid,
    input: AccessInput,
) -> ApiResult<Access> {
    if !input.private {
        return Ok(Access {
            private: false,
            roles: Vec::new(),
            members: Vec::new(),
        });
    }
    if input.roles.len() > MAX_ROLES || input.members.len() > MAX_MEMBERS {
        return Err(ApiError::bad(
            "Escolha no máximo 250 cargos e 250 pessoas com acesso ao canal.",
        ));
    }
    let mut roles = input.roles;
    roles.sort();
    roles.dedup();
    let mut members = input.members;
    members.sort();
    members.dedup();
    if roles.contains(&server) {
        return Err(ApiError::bad(
            "Para que todo mundo veja o canal, deixe-o público.",
        ));
    }
    if !roles.is_empty() {
        let known = role::Entity::find()
            .filter(role::Column::ServerId.eq(server))
            .filter(role::Column::Id.is_in(roles.clone()))
            .count(db)
            .await?;
        if known != roles.len() as u64 {
            return Err(ApiError::bad("Um dos cargos não existe neste servidor."));
        }
    }
    if !members.is_empty() {
        let known = member::Entity::find()
            .filter(member::Column::ServerId.eq(server))
            .filter(member::Column::UserId.is_in(members.clone()))
            .count(db)
            .await?;
        if known != members.len() as u64 {
            return Err(ApiError::bad("Uma das pessoas não faz parte do servidor."));
        }
    }
    Ok(Access {
        private: true,
        roles,
        members,
    })
}

/// Stores who has access to a channel, replacing the lists it had.
pub(crate) async fn store(
    db: &impl ConnectionTrait,
    server: Uuid,
    channel: Uuid,
    access: &Access,
) -> ApiResult<()> {
    channel_role::Entity::delete_many()
        .filter(channel_role::Column::ChannelId.eq(channel))
        .exec(db)
        .await?;
    channel_member::Entity::delete_many()
        .filter(channel_member::Column::ChannelId.eq(channel))
        .exec(db)
        .await?;
    channel::Entity::update_many()
        .col_expr(channel::Column::Private, access.private.into())
        .filter(channel::Column::Id.eq(channel))
        .exec(db)
        .await?;
    if !access.roles.is_empty() {
        channel_role::Entity::insert_many(access.roles.iter().map(|role| {
            channel_role::ActiveModel {
                channel_id: Set(channel),
                role_id: Set(*role),
            }
        }))
        .exec_without_returning(db)
        .await?;
    }
    if !access.members.is_empty() {
        channel_member::Entity::insert_many(access.members.iter().map(|user| {
            channel_member::ActiveModel {
                channel_id: Set(channel),
                server_id: Set(server),
                user_id: Set(*user),
            }
        }))
        .exec_without_returning(db)
        .await?;
    }
    Ok(())
}

async fn view_of(db: &DatabaseConnection, channel: &channel::Model) -> ApiResult<AccessView> {
    let mut roles: Vec<Uuid> = channel_role::Entity::find()
        .filter(channel_role::Column::ChannelId.eq(channel.id))
        .all(db)
        .await?
        .into_iter()
        .map(|r| r.role_id)
        .collect();
    roles.sort();
    let mut members: Vec<Uuid> = channel_member::Entity::find()
        .filter(channel_member::Column::ChannelId.eq(channel.id))
        .all(db)
        .await?
        .into_iter()
        .map(|m| m.user_id)
        .collect();
    members.sort();
    Ok(AccessView {
        private: channel.private,
        roles,
        members,
    })
}

/// Who has access to a channel; anyone who sees it may ask.
pub(crate) async fn get(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<AccessView>> {
    let channel = require_channel(&state.db, id, user.id, MESSAGES).await?;
    server_of(&channel)?;
    Ok(Json(view_of(&state.db, &channel).await?))
}

/// Makes a channel private or public and chooses who has access
/// (Gerenciar canais). Whoever loses access stops seeing it at once and
/// leaves its call.
pub(crate) async fn update(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
    Json(input): Json<AccessInput>,
) -> ApiResult<Json<AccessView>> {
    let (server, channel) = managed_channel(&state, id, user.id).await?;
    let tx = state.db.begin().await?;
    let access = validate(&tx, server, input).await?;
    store(&tx, server, channel.id, &access).await?;
    tx.commit().await?;
    let channel = channel::Entity::find_by_id(channel.id)
        .one(&state.db)
        .await?
        .ok_or_else(not_found)?;
    resync(&state, server).await?;
    Ok(Json(view_of(&state.db, &channel).await?))
}

/// After who sees the private channels of a server may have changed (their
/// lists, someone's roles, a role deleted, a new owner): the hub learns the
/// new audiences, whoever lost a room they are talking in leaves the call,
/// and every member's app reloads the channel list (`channels.changed`).
pub(crate) async fn resync(state: &AppState, server: Uuid) -> ApiResult<()> {
    let private = channel::Entity::find()
        .filter(channel::Column::ServerId.eq(server))
        .filter(channel::Column::Private.eq(true))
        .all(&state.db)
        .await?;
    let mut audiences = HashMap::new();
    for channel in &private {
        audiences.insert(
            channel.id,
            private_audience(&state.db, server, channel.id).await?,
        );
    }
    state.realtime.restrict_server(server, audiences);
    state.realtime.publish_users(
        &servers::member_ids(&state.db, server).await?,
        serde_json::json!({ "type": "channels.changed", "serverId": server }),
    );
    Ok(())
}

/// Whether the server has private channels at all, so changes to roles only
/// resync servers where they matter.
pub(crate) async fn has_private(db: &impl ConnectionTrait, server: Uuid) -> ApiResult<bool> {
    Ok(channel::Entity::find()
        .filter(channel::Column::ServerId.eq(server))
        .filter(channel::Column::Private.eq(true))
        .count(db)
        .await?
        > 0)
}

/// [`resync`], for changes that only matter when the server has private
/// channels (someone's roles, a role deleted, a new owner).
pub(crate) async fn resync_if_private(state: &AppState, server: Uuid) -> ApiResult<()> {
    if has_private(&state.db, server).await? {
        resync(state, server).await?;
    }
    Ok(())
}
