//! Reports of messages and people, which the administrators (`ADMIN_EMAILS`)
//! answer in the admin tab: dismissing them, removing the message, or
//! suspending the account.
//!
//! A report keeps a copy of what was reported, so editing or deleting the
//! message (or the account) doesn't hide it. The reported person is never
//! told. Answered reports are erased after [`KEEP_RESOLVED_DAYS`], as the
//! privacy policy says.

use super::*;
use crate::admin::require_admin;
use crate::entities::message;
use axum::extract::Query;
use sea_orm::{ConnectionTrait, DbBackend, FromQueryResult, Statement};
use serde_json::{json, Value};

const MAX_DETAILS: usize = 1000;
/// Reports in one page of the admin tab.
const PAGE: i64 = 50;
const KEEP_RESOLVED_DAYS: i64 = 180;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Reason {
    Spam,
    Harassment,
    Hate,
    Sexual,
    /// Abuse or exploitation of children and teenagers.
    Minors,
    Violence,
    Impersonation,
    Other,
}

impl Reason {
    fn as_str(self) -> &'static str {
        match self {
            Self::Spam => "spam",
            Self::Harassment => "harassment",
            Self::Hate => "hate",
            Self::Sexual => "sexual",
            Self::Minors => "minors",
            Self::Violence => "violence",
            Self::Impersonation => "impersonation",
            Self::Other => "other",
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct ReportInput {
    reason: Reason,
    #[serde(default)]
    details: String,
}

impl ReportInput {
    fn details(&self) -> ApiResult<String> {
        let details = self.details.trim();
        if details.chars().count() > MAX_DETAILS || details.contains('\0') {
            return Err(ApiError::bad(
                "A descrição da denúncia deve ter até 1000 caracteres.",
            ));
        }
        Ok(details.into())
    }
}

/// Where a reported message is; empty for a person.
#[derive(Default)]
struct Target {
    message: Option<i64>,
    channel: Option<Uuid>,
    server: Option<Uuid>,
}

async fn insert(
    state: &AppState,
    reporter: Uuid,
    reported: Option<Uuid>,
    target: Target,
    input: &ReportInput,
    snapshot: Value,
) -> ApiResult<()> {
    // Reporting the same thing again while it waits changes nothing.
    state
        .db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"INSERT INTO reports (id, reporter_id, reported_id, message_id, channel_id,
                                    server_id, reason, details, snapshot)
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) ON CONFLICT DO NOTHING"#,
            [
                Uuid::new_v4().into(),
                reporter.into(),
                reported.into(),
                target.message.into(),
                target.channel.into(),
                target.server.into(),
                input.reason.as_str().into(),
                input.details()?.into(),
                snapshot.into(),
            ],
        ))
        .await?;
    Ok(())
}

/// Reports a message the user can read.
pub(crate) async fn report_message(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path((channel, id)): Path<(Uuid, i64)>,
    Json(input): Json<ReportInput>,
) -> ApiResult<StatusCode> {
    let (channel, message) = messages::find_message(&state, &user, channel, id).await?;
    messages::reject_system(&message)?;
    if message.author_id == Some(user.id) {
        return Err(ApiError::bad(
            "Você não pode denunciar as suas próprias mensagens.",
        ));
    }
    let author = message.author_id;
    let target = Target {
        message: Some(message.id),
        channel: Some(channel.id),
        server: channel.server_id,
    };
    let view = messages::view_one(&state.db, message.clone()).await?;
    let snapshot = json!({
        "name": view.author.name,
        "avatar": view.author.avatar,
        "content": message.content,
        "attachments": message.attachments,
        "sentAt": message.created_at,
    });
    insert(&state, user.id, author, target, &input, snapshot).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Reports a person the user is connected to: a shared server, a friendship
/// or request, or a conversation.
pub(crate) async fn report_user(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
    Json(input): Json<ReportInput>,
) -> ApiResult<StatusCode> {
    if id == user.id {
        return Err(ApiError::bad("Você não pode denunciar a si mesmo."));
    }
    let missing = || ApiError(StatusCode::NOT_FOUND, "Pessoa não encontrada.".into());
    let known = state
        .db
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"SELECT 1 AS found FROM members mine
               JOIN members theirs ON theirs.server_id = mine.server_id
               WHERE mine.user_id = $1 AND theirs.user_id = $2
               UNION ALL
               SELECT 1 FROM friendships
               WHERE (requester_id = $1 AND addressee_id = $2)
                  OR (requester_id = $2 AND addressee_id = $1)
               UNION ALL
               SELECT 1 FROM dm_channels
               WHERE (user_a = $1 AND user_b = $2) OR (user_a = $2 AND user_b = $1)
               LIMIT 1"#,
            [user.id.into(), id.into()],
        ))
        .await?;
    if known.is_none() {
        return Err(missing());
    }
    let person = user::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(missing)?;
    let snapshot = json!({
        "name": person.name,
        "avatar": person.avatar_url,
        "pronouns": person.pronouns,
        "bio": person.bio,
        "bannerGif": person.banner_gif,
    });
    insert(
        &state,
        user.id,
        Some(id),
        Target::default(),
        &input,
        snapshot,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, FromQueryResult)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportView {
    id: Uuid,
    reason: String,
    details: String,
    /// A copy of the message or profile when it was reported.
    snapshot: Value,
    /// Null for a report of a person.
    #[serde(serialize_with = "id_text")]
    message_id: Option<i64>,
    /// The message is still there.
    message_exists: bool,
    server_name: Option<String>,
    /// Null when the account no longer exists.
    reported_id: Option<Uuid>,
    reported_name: Option<String>,
    reported_suspended: bool,
    reporter_name: Option<String>,
    created_at: chrono::DateTime<Utc>,
    resolved_at: Option<chrono::DateTime<Utc>>,
    removed: bool,
    suspended: bool,
}

/// Message ids go as text, like everywhere else.
fn id_text<S: serde::Serializer>(id: &Option<i64>, serializer: S) -> Result<S::Ok, S::Error> {
    id.map(|id| id.to_string()).serialize(serializer)
}

const SELECT: &str = r#"SELECT r.id, r.reason, r.details, r.snapshot, r.message_id,
        EXISTS (SELECT 1 FROM messages m WHERE m.id = r.message_id) AS message_exists,
        s.name AS server_name, r.reported_id, target.name AS reported_name,
        (target.suspended_at IS NOT NULL) AS reported_suspended,
        reporter.name AS reporter_name,
        r.created_at, r.resolved_at, r.removed, r.suspended
    FROM reports r
    LEFT JOIN servers s ON s.id = r.server_id
    LEFT JOIN users target ON target.id = r.reported_id
    LEFT JOIN users reporter ON reporter.id = r.reporter_id "#;

#[derive(Deserialize)]
pub(crate) struct ListQuery {
    /// The answered ones instead of those waiting.
    #[serde(default)]
    resolved: bool,
}

/// Reports waiting, oldest first; or the ones answered, newest first.
pub(crate) async fn list(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Query(input): Query<ListQuery>,
) -> ApiResult<Json<Vec<ReportView>>> {
    require_admin(&state, &user)?;
    state
        .db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM reports WHERE resolved_at < now() - make_interval(days => $1::int)",
            [KEEP_RESOLVED_DAYS.into()],
        ))
        .await?;
    let filter = if input.resolved {
        "WHERE r.resolved_at IS NOT NULL ORDER BY r.resolved_at DESC, r.id LIMIT $1"
    } else {
        "WHERE r.resolved_at IS NULL ORDER BY r.created_at, r.id LIMIT $1"
    };
    Ok(Json(
        ReportView::find_by_statement(Statement::from_sql_and_values(
            DbBackend::Postgres,
            [SELECT, filter].concat(),
            [PAGE.into()],
        ))
        .all(&state.db)
        .await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ResolveInput {
    /// Deletes the reported message, with its files.
    #[serde(default)]
    remove_message: bool,
    /// Suspends the reported account.
    #[serde(default)]
    suspend: bool,
}

/// Answers a report; with neither action, it is dismissed. Removing the
/// message also closes the other reports of it.
pub(crate) async fn resolve(
    State(state): State<AppState>,
    Extension(admin): Extension<UserView>,
    Path(id): Path<Uuid>,
    Json(input): Json<ResolveInput>,
) -> ApiResult<StatusCode> {
    require_admin(&state, &admin)?;
    let row = state
        .db
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT reported_id, message_id FROM reports WHERE id = $1 AND resolved_at IS NULL",
            [id.into()],
        ))
        .await?
        .ok_or_else(|| {
            ApiError(
                StatusCode::NOT_FOUND,
                "Denúncia não encontrada ou já resolvida.".into(),
            )
        })?;
    let reported: Option<Uuid> = row.try_get("", "reported_id")?;
    let message: Option<i64> = row.try_get("", "message_id")?;
    if input.suspend {
        let person = reported
            .ok_or_else(|| ApiError(StatusCode::CONFLICT, "Esta conta não existe mais.".into()))?;
        suspend(&state, &admin, person).await?;
    }
    if input.remove_message {
        let message = message
            .ok_or_else(|| ApiError::bad("Esta denúncia é de uma pessoa, não de uma mensagem."))?;
        remove_message(&state, message).await?;
    }
    state
        .db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"UPDATE reports SET resolved_at = now(), resolved_by = $2, removed = $3, suspended = $4
               WHERE resolved_at IS NULL
                 AND (id = $1 OR ($3 AND message_id = $5))"#,
            [
                id.into(),
                admin.id.into(),
                input.remove_message.into(),
                input.suspend.into(),
                message.into(),
            ],
        ))
        .await?;
    tracing::info!(admin = %admin.id, report = %id, removed = input.remove_message, suspended = input.suspend, "Denúncia resolvida");
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes a reported message for everyone, and the files sent in it. Fine
/// when its author already deleted it.
async fn remove_message(state: &AppState, id: i64) -> ApiResult<()> {
    let Some(message) = message::Entity::find_by_id(id).one(&state.db).await? else {
        return Ok(());
    };
    let files: Vec<Uuid> = message
        .attachments
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| files::stored_id(a["url"].as_str()?))
        .collect();
    let channel = channel::Entity::find_by_id(message.channel_id)
        .one(&state.db)
        .await?
        .ok_or_else(|| ApiError::internal("mensagem sem canal"))?;
    messages::delete(state, &channel, message.id).await?;
    for file in files {
        files::withdraw(state, file).await?;
    }
    Ok(())
}

/// Ends every session of an account and keeps it from signing in again.
async fn suspend(state: &AppState, admin: &UserView, id: Uuid) -> ApiResult<()> {
    let person = user::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "Usuário não encontrado.".into()))?;
    if person.id == admin.id || state.is_admin(&person.email) {
        return Err(ApiError::bad(
            "Contas de administradores não podem ser suspensas.",
        ));
    }
    if person.suspended_at.is_none() {
        user::ActiveModel {
            id: Set(id),
            suspended_at: Set(Some(Utc::now())),
            ..Default::default()
        }
        .update(&state.db)
        .await?;
    }
    // After the mark, so no new session slips in between.
    let sessions = session::Entity::find()
        .filter(session::Column::UserId.eq(id))
        .all(&state.db)
        .await?;
    session::Entity::delete_many()
        .filter(session::Column::UserId.eq(id))
        .exec(&state.db)
        .await?;
    for session in sessions {
        state.realtime.revoke(&session.token_hash);
    }
    tracing::info!(admin = %admin.id, user = %id, "Conta suspensa");
    Ok(())
}

/// `PUT` suspends an account; `DELETE` lets it sign in again.
pub(crate) async fn suspension(
    State(state): State<AppState>,
    Extension(admin): Extension<UserView>,
    method: Method,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    require_admin(&state, &admin)?;
    if method == Method::PUT {
        suspend(&state, &admin, id).await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    let changed = user::Entity::update_many()
        .col_expr(
            user::Column::SuspendedAt,
            sea_orm::sea_query::Expr::value(Option::<chrono::DateTime<Utc>>::None),
        )
        .filter(user::Column::Id.eq(id))
        .exec(&state.db)
        .await?;
    if changed.rows_affected == 0 {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "Usuário não encontrado.".into(),
        ));
    }
    tracing::info!(admin = %admin.id, user = %id, "Conta reativada");
    Ok(StatusCode::NO_CONTENT)
}

/// What a suspended account gets when it tries to sign in.
pub(crate) fn suspended() -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        "Esta conta foi suspensa por violar os Termos de Serviço. Para contestar, use o contato que está nos termos."
            .into(),
    )
}
