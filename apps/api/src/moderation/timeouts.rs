//! Timeouts ("castigos"): for a while, someone reads the server but doesn't
//! send messages, react or enter its voice rooms.
//!
//! The end is `expires_at`, compared by the database in every check: nothing
//! has to run for a timeout to end. It belongs to the account and the server,
//! not to the membership, so leaving and coming back doesn't lift it. The
//! reason reaches only the person and whoever may give timeouts.

use super::*;
use crate::roles::{self, Permission};
use sea_orm::{DbBackend, QueryResult, Statement};
use std::collections::{HashMap, HashSet};

/// The only durations there are: never a free one.
const DURATIONS: [i32; 6] = [60, 300, 600, 3_600, 86_400, 604_800];
const MIN_REASON: usize = 3;
const MAX_REASON: usize = 300;
const MAX_HISTORY: i64 = 50;

/// SQL condition: the timeout `t` holds now. A server handed over to someone
/// in a timeout has an owner nobody could release, so it doesn't hold for them.
macro_rules! holds {
    () => {
        r#"(t.ended_at IS NULL AND t.expires_at > now()
            AND NOT EXISTS (SELECT 1 FROM servers so
                            WHERE so.id = t.server_id AND so.owner_id = t.user_id))"#
    };
}

type Time = chrono::DateTime<Utc>;

/// A timeout as the person in it sees it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OwnTimeout {
    server_id: Uuid,
    server_name: String,
    reason: String,
    created_at: Time,
    expires_at: Time,
}

/// A timeout as whoever may give them sees it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TimeoutView {
    id: Uuid,
    user: UserView,
    /// Null when the account of who gave it was deleted.
    by: Option<UserView>,
    reason: String,
    duration_seconds: i32,
    created_at: Time,
    expires_at: Time,
    /// When it was lifted before its end; null when it ran (or runs) in full.
    ended_at: Option<Time>,
    ended_by: Option<UserView>,
}

#[derive(Serialize)]
pub(crate) struct TimeoutsView {
    /// The ones that hold, the first to end first.
    active: Vec<TimeoutView>,
    /// The last ones that ended, most recent first.
    history: Vec<TimeoutView>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TimeoutInput {
    duration_seconds: i32,
    reason: String,
}

/// Refuses whoever is in a timeout in this server.
pub(crate) async fn refuse(db: &impl ConnectionTrait, server: Uuid, user: Uuid) -> ApiResult<()> {
    let Some(row) = db
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            concat!(
                r#"SELECT t.expires_at, t.reason FROM server_timeouts t
                   WHERE t.server_id = $1 AND t.user_id = $2 AND "#,
                holds!()
            ),
            [server.into(), user.into()],
        ))
        .await?
    else {
        return Ok(());
    };
    Err(ApiError::coded(
        StatusCode::FORBIDDEN,
        "Você está de castigo neste servidor. Até o fim do prazo, você pode ler, mas não pode mandar mensagens, reagir nem entrar nas salas de voz.".into(),
        "timed_out",
        serde_json::json!({
            "serverId": server,
            "expiresAt": row.try_get::<Time>("", "expires_at")?,
            "reason": row.try_get::<String>("", "reason")?,
        }),
    ))
}

fn own(row: &QueryResult) -> ApiResult<OwnTimeout> {
    Ok(OwnTimeout {
        server_id: row.try_get("", "server_id")?,
        server_name: row.try_get("", "server_name")?,
        reason: row.try_get("", "reason")?,
        created_at: row.try_get("", "created_at")?,
        expires_at: row.try_get("", "expires_at")?,
    })
}

/// The user's own timeouts that hold, in every server they are in.
pub(crate) async fn mine(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
) -> ApiResult<Json<Vec<OwnTimeout>>> {
    let rows = state
        .db
        .query_all(Statement::from_sql_and_values(
            DbBackend::Postgres,
            concat!(
                r#"SELECT t.server_id, s.name AS server_name, t.reason, t.created_at, t.expires_at
                   FROM server_timeouts t
                   JOIN servers s ON s.id = t.server_id
                   JOIN members m ON m.server_id = t.server_id AND m.user_id = t.user_id
                   WHERE t.user_id = $1 AND "#,
                holds!(),
                " ORDER BY t.expires_at"
            ),
            [user.id.into()],
        ))
        .await?;
    Ok(Json(rows.iter().map(own).collect::<ApiResult<_>>()?))
}

async fn views(db: &DatabaseConnection, rows: Vec<QueryResult>) -> ApiResult<Vec<TimeoutView>> {
    let mut people = HashSet::new();
    for row in &rows {
        people.insert(row.try_get::<Uuid>("", "user_id")?);
        people.extend(row.try_get::<Option<Uuid>>("", "created_by")?);
        people.extend(row.try_get::<Option<Uuid>>("", "ended_by")?);
    }
    let people: HashMap<Uuid, UserView> = dms::users(db, people).await?;
    let person = |id: Option<Uuid>| id.and_then(|id| people.get(&id).cloned());
    let mut views = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(user) = person(Some(row.try_get("", "user_id")?)) else {
            continue;
        };
        let expires_at: Time = row.try_get("", "expires_at")?;
        views.push(TimeoutView {
            id: row.try_get("", "id")?,
            user,
            by: person(row.try_get("", "created_by")?),
            reason: row.try_get("", "reason")?,
            duration_seconds: row.try_get("", "duration_seconds")?,
            created_at: row.try_get("", "created_at")?,
            expires_at,
            ended_at: row
                .try_get::<Option<Time>>("", "ended_at")?
                .filter(|ended| *ended < expires_at),
            ended_by: person(row.try_get("", "ended_by")?),
        });
    }
    Ok(views)
}

/// The timeouts of a server, for whoever may give them.
pub(crate) async fn list(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<TimeoutsView>> {
    roles::require(&state.db, id, user.id, Permission::TimeoutMembers).await?;
    let active = state
        .db
        .query_all(Statement::from_sql_and_values(
            DbBackend::Postgres,
            concat!(
                "SELECT t.* FROM server_timeouts t WHERE t.server_id = $1 AND ",
                holds!(),
                " ORDER BY t.expires_at, t.id LIMIT 500"
            ),
            [id.into()],
        ))
        .await?;
    let history = state
        .db
        .query_all(Statement::from_sql_and_values(
            DbBackend::Postgres,
            concat!(
                "SELECT t.* FROM server_timeouts t WHERE t.server_id = $1 AND NOT ",
                holds!(),
                " ORDER BY t.created_at DESC, t.id LIMIT $2"
            ),
            [id.into(), MAX_HISTORY.into()],
        ))
        .await?;
    Ok(Json(TimeoutsView {
        active: views(&state.db, active).await?,
        history: views(&state.db, history).await?,
    }))
}

/// The server, when the caller may give or lift this person's timeout: with
/// the permission and a higher role, never on the owner or on themselves.
async fn moderated(
    state: &AppState,
    actor: &UserView,
    server: Uuid,
    target: Uuid,
) -> ApiResult<server::Model> {
    let (server, access) =
        roles::require(&state.db, server, actor.id, Permission::TimeoutMembers).await?;
    if target == actor.id {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Você não pode dar castigo a si mesmo nem encerrar o seu.".into(),
        ));
    }
    if !roles::outranks(&state.db, &server, &access, target).await? {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Só dá para castigar quem tem cargo abaixo do seu.".into(),
        ));
    }
    Ok(server)
}

fn reason(value: &str) -> ApiResult<String> {
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if !(MIN_REASON..=MAX_REASON).contains(&value.chars().count())
        || value.chars().any(char::is_control)
    {
        return Err(ApiError::bad(
            "Escreva o motivo, com 3 a 300 caracteres. A pessoa vai ver.",
        ));
    }
    Ok(value)
}

/// Whoever may give timeouts, who keep the list on screen.
async fn moderators(db: &impl ConnectionTrait, server: Uuid) -> ApiResult<HashSet<Uuid>> {
    db.query_all(Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"SELECT m.user_id FROM members m
           JOIN servers s ON s.id = m.server_id
           WHERE m.server_id = $1 AND (s.owner_id = m.user_id OR EXISTS (
               SELECT 1 FROM roles r
               WHERE r.server_id = $1 AND r.permissions & $2 <> 0
                 AND (r.id = $1 OR EXISTS (
                     SELECT 1 FROM member_roles mr
                     WHERE mr.server_id = $1 AND mr.user_id = m.user_id AND mr.role_id = r.id))))"#,
        [server.into(), (Permission::TimeoutMembers as i64).into()],
    ))
    .await?
    .iter()
    .map(|row| row.try_get("", "user_id").map_err(Into::into))
    .collect()
}

/// Tells the person (with the reason) and whoever may give timeouts, who only
/// hear that the list changed. Nobody else is told.
async fn publish(
    state: &AppState,
    server: &server::Model,
    target: Uuid,
    timeout: Option<&OwnTimeout>,
) -> ApiResult<()> {
    state.realtime.publish_users(
        &HashSet::from([target]),
        serde_json::json!({
            "type": "timeout.updated", "serverId": server.id, "serverName": server.name,
            "timeout": timeout
        }),
    );
    state.realtime.publish_users(
        &moderators(&state.db, server.id).await?,
        serde_json::json!({ "type": "timeouts.changed", "serverId": server.id }),
    );
    Ok(())
}

/// Takes the person out of the server's calls. Whoever was joining one is
/// checked again (the access changed) and refused.
async fn hang_up(state: &AppState, server: Uuid, target: Uuid, by: &UserView) -> ApiResult<()> {
    state.realtime.recheck_typing(&[target]);
    state.realtime.flush().await;
    let rooms = channel::Entity::find()
        .filter(channel::Column::ServerId.eq(server))
        .filter(channel::Column::Kind.eq("voice"))
        .all(&state.db)
        .await?;
    for room in rooms {
        if state.realtime.user_in_room(target, room.id) {
            state.realtime.take_out(target, room.id, by, None).await?;
        }
    }
    Ok(())
}

/// Puts someone in a timeout (`PUT`). One at a time: to change it, it is
/// lifted first.
pub(crate) async fn give(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path((id, target)): Path<(Uuid, Uuid)>,
    Json(input): Json<TimeoutInput>,
) -> ApiResult<Json<OwnTimeout>> {
    let _access = state.realtime.access.write().await;
    let server = moderated(&state, &user, id, target).await?;
    if !DURATIONS.contains(&input.duration_seconds) {
        return Err(ApiError::bad("Escolha uma das durações da lista."));
    }
    let reason = reason(&input.reason)?;
    if member::Entity::find_by_id((id, target))
        .one(&state.db)
        .await?
        .is_none()
    {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "Pessoa não encontrada neste servidor.".into(),
        ));
    }
    let tx = state.db.begin().await?;
    // One that ran out gives its place to the new one; the unique index
    // refuses the second of two given at the same time.
    tx.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"UPDATE server_timeouts SET ended_at = expires_at
           WHERE server_id = $1 AND user_id = $2 AND ended_at IS NULL AND expires_at <= now()"#,
        [id.into(), target.into()],
    ))
    .await?;
    let row = tx
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"INSERT INTO server_timeouts
                   (id, server_id, user_id, created_by, reason, duration_seconds, created_at, expires_at)
               VALUES ($1, $2, $3, $4, $5, $6, now(), now() + $6 * interval '1 second')
               ON CONFLICT (server_id, user_id) WHERE ended_at IS NULL DO NOTHING
               RETURNING server_id, reason, created_at, expires_at,
                   (SELECT name FROM servers WHERE id = $2) AS server_name"#,
            [
                Uuid::new_v4().into(),
                id.into(),
                target.into(),
                user.id.into(),
                reason.into(),
                input.duration_seconds.into(),
            ],
        ))
        .await?
        .ok_or_else(|| {
            ApiError(
                StatusCode::CONFLICT,
                "Essa pessoa já está de castigo. Encerre o atual para dar outro.".into(),
            )
        })?;
    let timeout = own(&row)?;
    tx.commit().await?;
    publish(&state, &server, target, Some(&timeout)).await?;
    // It already holds: if the call can't be reached now, its sockets are
    // about to start over, and joining again is refused.
    if let Err(error) = hang_up(&state, id, target, &user).await {
        tracing::warn!(error = %error.1, "Não foi possível tirar da chamada quem está de castigo");
    }
    Ok(Json(timeout))
}

/// Lifts a timeout before its end.
pub(crate) async fn lift(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path((id, target)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let server = moderated(&state, &user, id, target).await?;
    let lifted = state
        .db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"UPDATE server_timeouts SET ended_at = now(), ended_by = $3
               WHERE server_id = $1 AND user_id = $2 AND ended_at IS NULL AND expires_at > now()"#,
            [id.into(), target.into(), user.id.into()],
        ))
        .await?
        .rows_affected();
    if lifted == 0 {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "Essa pessoa não está de castigo.".into(),
        ));
    }
    publish(&state, &server, target, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_is_required() {
        assert_eq!(reason("  Spam \n no #geral ").unwrap(), "Spam no #geral");
        assert!(reason("").is_err());
        assert!(reason("  a b".trim_end()).is_ok());
        assert!(reason("ab").is_err());
        assert!(reason(&"á".repeat(300)).is_ok());
        assert!(reason(&"á".repeat(301)).is_err());
        assert!(reason("abc\u{7}def").is_err());
    }
}
