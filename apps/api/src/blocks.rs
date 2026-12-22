//! Blocked people. While a block exists, in either direction, neither person
//! opens or writes in their conversation, sends a friend request or calls the
//! other. Servers are shared spaces: both still see each other there, and the
//! clients hide the messages of whoever the user blocked. The same goes for a
//! voice room: it belongs to the server, so both may be in it.
//!
//! The blocked person is never told: refusals don't say who blocked whom.

use super::*;
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use std::collections::HashSet;

/// People one account can block.
const MAX_BLOCKS: i64 = 1000;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BlockView {
    user: UserView,
    created_at: chrono::DateTime<Utc>,
}

/// Refuses when either person blocked the other.
pub(crate) async fn refuse(db: &impl ConnectionTrait, user: Uuid, other: Uuid) -> ApiResult<()> {
    let rows = db
        .query_all(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"SELECT blocker_id FROM blocks
               WHERE (blocker_id = $1 AND blocked_id = $2)
                  OR (blocker_id = $2 AND blocked_id = $1)"#,
            [user.into(), other.into()],
        ))
        .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let mut mine = false;
    for row in &rows {
        mine |= row.try_get::<Uuid>("", "blocker_id")? == user;
    }
    Err(ApiError(
        StatusCode::FORBIDDEN,
        if mine {
            "Você bloqueou esta pessoa. Desbloqueie para falar com ela."
        } else {
            "Não é possível falar com esta pessoa."
        }
        .into(),
    ))
}

/// Refuses writing in a direct conversation with a block; server channels
/// are not affected.
pub(crate) async fn refuse_in(
    db: &impl ConnectionTrait,
    channel: &channel::Model,
    user: Uuid,
) -> ApiResult<()> {
    if channel.server_id.is_some() {
        return Ok(());
    }
    let dm = dms::require_participant(db, channel.id, user).await?;
    refuse(db, user, dm.other(user)).await
}

/// Whether `user` blocked `other`.
pub(crate) async fn blocked(db: &impl ConnectionTrait, user: Uuid, other: Uuid) -> ApiResult<bool> {
    Ok(db
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT 1 AS found FROM blocks WHERE blocker_id = $1 AND blocked_id = $2",
            [user.into(), other.into()],
        ))
        .await?
        .is_some())
}

/// Takes out of `recipients` whoever blocked `author`: nothing that person
/// does notifies them.
pub(crate) async fn spare(
    db: &impl ConnectionTrait,
    recipients: &mut HashSet<Uuid>,
    author: Uuid,
) -> ApiResult<()> {
    let rows = db
        .query_all(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT blocker_id FROM blocks WHERE blocked_id = $1",
            [author.into()],
        ))
        .await?;
    for row in rows {
        recipients.remove(&row.try_get::<Uuid>("", "blocker_id")?);
    }
    Ok(())
}

/// The user's other devices reload the list. Only theirs.
fn changed(state: &AppState, user: Uuid) {
    state.realtime.publish_users(
        &HashSet::from([user]),
        serde_json::json!({ "type": "blocks.changed" }),
    );
}

/// Who the user blocked, most recent first.
pub(crate) async fn list(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
) -> ApiResult<Json<Vec<BlockView>>> {
    let rows = state
        .db
        .query_all(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"SELECT blocked_id, created_at FROM blocks WHERE blocker_id = $1
               ORDER BY created_at DESC, blocked_id"#,
            [user.id.into()],
        ))
        .await?;
    let mut found = Vec::with_capacity(rows.len());
    for row in rows {
        found.push((
            row.try_get::<Uuid>("", "blocked_id")?,
            row.try_get("", "created_at")?,
        ));
    }
    let mut people = dms::users(&state.db, found.iter().map(|(id, _)| *id)).await?;
    Ok(Json(
        found
            .into_iter()
            .filter_map(|(id, created_at)| {
                Some(BlockView {
                    user: people.remove(&id)?,
                    created_at,
                })
            })
            .collect(),
    ))
}

/// Blocks someone, which also ends the friendship or request between them.
pub(crate) async fn add(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(other): Path<Uuid>,
) -> ApiResult<StatusCode> {
    if other == user.id {
        return Err(ApiError::bad("Você não pode bloquear a si mesmo."));
    }
    if user::Entity::find_by_id(other)
        .one(&state.db)
        .await?
        .is_none()
    {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "Pessoa não encontrada.".into(),
        ));
    }
    let tx = state.db.begin().await?;
    let count: i64 = tx
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT count(*) AS total FROM blocks WHERE blocker_id = $1 AND blocked_id <> $2",
            [user.id.into(), other.into()],
        ))
        .await?
        .ok_or_else(|| ApiError::internal("contagem sem linha"))?
        .try_get("", "total")?;
    if count >= MAX_BLOCKS {
        return Err(ApiError::bad("Você atingiu o limite de 1000 bloqueios."));
    }
    tx.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"INSERT INTO blocks (blocker_id, blocked_id) VALUES ($1, $2)
           ON CONFLICT DO NOTHING"#,
        [user.id.into(), other.into()],
    ))
    .await?;
    let ended = tx
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"DELETE FROM friendships
               WHERE (requester_id = $1 AND addressee_id = $2)
                  OR (requester_id = $2 AND addressee_id = $1)"#,
            [user.id.into(), other.into()],
        ))
        .await?
        .rows_affected();
    tx.commit().await?;
    state.realtime.recheck_typing(&[user.id, other]);
    changed(&state, user.id);
    if ended > 0 {
        // The other side only sees the friendship end, as when it is removed.
        friends::changed(&state, user.id, other);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Undoes the user's own block; the friendship doesn't come back.
pub(crate) async fn remove(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(other): Path<Uuid>,
) -> ApiResult<StatusCode> {
    state
        .db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM blocks WHERE blocker_id = $1 AND blocked_id = $2",
            [user.id.into(), other.into()],
        ))
        .await?;
    changed(&state, user.id);
    Ok(StatusCode::NO_CONTENT)
}
