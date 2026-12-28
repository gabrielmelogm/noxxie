//! Reports of messages and people, which the administrators (`ADMIN_EMAILS`)
//! answer in the admin tab: dismissing them, removing the message, banning the
//! person from servers, or suspending the account. Reports of the same message
//! or person are shown and answered together.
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
use std::collections::HashSet;

const MAX_DETAILS: usize = 1000;
/// Descriptions listed for one target.
const MAX_ALL_DETAILS: usize = 100;
/// Servers one answer can ban from.
const MAX_BANS: usize = 100;
/// Shown to the server's moderation in its list of bans.
const BAN_REASON: &str = "Denúncia analisada pela administração do noxxie.";
/// Groups of reports in one page of the admin tab.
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
    // Removing a reported message deletes the files it shows, forwarded too.
    let attachments = match &view.forwarded {
        Some(_) => json!(view.attachments),
        None => message.attachments,
    };
    let snapshot = json!({
        "name": view.author.name,
        "avatar": view.author.avatar,
        "content": message.content,
        "attachments": attachments,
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

/// What a report is about, as SQL: the message, or the person when there is no
/// message. Reports with the same target are shown and answered together.
/// `row` is the alias of a row of `reports`.
pub(crate) fn target(row: &str) -> String {
    format!("COALESCE('m' || {row}.message_id, 'u' || {row}.reported_id, 'r' || {row}.id)")
}

/// The reports of one target: all the open ones, or those answered at once.
/// What is not a list or a count comes from the oldest report.
#[derive(Serialize, FromQueryResult)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportView {
    /// The oldest report, which stands for the group in the other routes.
    id: Uuid,
    /// How many reports there are.
    count: i64,
    reason: String,
    /// `[{ reason, count }]`, the most frequent first.
    reasons: Value,
    details: String,
    /// What each person wrote, oldest first, up to [`MAX_ALL_DETAILS`].
    all_details: Value,
    /// A copy of the message or profile when it was reported.
    snapshot: Value,
    /// Null for a report of a person.
    #[serde(serialize_with = "id_text")]
    message_id: Option<i64>,
    /// The message is still there, with what it said.
    message_exists: bool,
    server_name: Option<String>,
    /// Null in a direct conversation, or when the channel is gone.
    channel_name: Option<String>,
    /// Null when the account no longer exists.
    reported_id: Option<Uuid>,
    reported_name: Option<String>,
    reported_suspended: bool,
    reported_created_at: Option<chrono::DateTime<Utc>>,
    /// Other messages of this person (or their profile) that were reported.
    previous_reports: i64,
    /// `[{ id, name, members }]`: where the person can be banned from, that
    /// is, the servers they are in and don't own.
    reported_servers: Value,
    reporter_name: Option<String>,
    created_at: chrono::DateTime<Utc>,
    resolved_at: Option<chrono::DateTime<Utc>>,
    resolved_by_name: Option<String>,
    removed: bool,
    suspended: bool,
    banned_servers: i32,
}

/// Message ids go as text, like everywhere else.
fn id_text<S: serde::Serializer>(id: &Option<i64>, serializer: S) -> Result<S::Ok, S::Error> {
    id.map(|id| id.to_string()).serialize(serializer)
}

/// The query of [`list`]. Answered reports are also apart by when they were
/// answered: each answer closes its group in one statement, at one instant.
fn list_sql(resolved: bool) -> String {
    let (filter, order) = if resolved {
        ("r.resolved_at IS NOT NULL", "g.resolved_at DESC, g.target")
    } else {
        ("r.resolved_at IS NULL", "g.since, g.target")
    };
    let (of_row, of_other) = (target("r"), target("o"));
    format!(
        r#"WITH keyed AS (
               SELECT r.*, {of_row} AS target FROM reports r WHERE {filter}
           ), g AS (
               SELECT g.* FROM (
                   SELECT target, resolved_at, count(*) AS n, min(created_at) AS since,
                          (array_agg(id ORDER BY created_at, id))[1] AS first,
                          (array_agg(details ORDER BY created_at, id)
                              FILTER (WHERE details <> ''))[1:{MAX_ALL_DETAILS}] AS all_details,
                          bool_or(removed) AS removed, bool_or(suspended) AS suspended,
                          max(banned_servers) AS banned_servers
                   FROM keyed GROUP BY target, resolved_at
               ) g ORDER BY {order} LIMIT $1
           )
           SELECT r.id, g.n AS count, r.reason, r.details, r.snapshot, r.message_id,
                  (SELECT jsonb_agg(jsonb_build_object('reason', x.reason, 'count', x.n)
                                    ORDER BY x.n DESC, x.reason)
                   FROM (SELECT k.reason, count(*) AS n FROM keyed k
                         WHERE k.target = g.target
                           AND k.resolved_at IS NOT DISTINCT FROM g.resolved_at
                         GROUP BY k.reason) x) AS reasons,
                  COALESCE(to_jsonb(g.all_details), '[]'::jsonb) AS all_details,
                  EXISTS (SELECT 1 FROM messages m
                          WHERE m.id = r.message_id AND m.moderated IS NULL) AS message_exists,
                  s.name AS server_name, c.name AS channel_name,
                  r.reported_id, person.name AS reported_name,
                  (person.suspended_at IS NOT NULL) AS reported_suspended,
                  person.created_at AS reported_created_at,
                  (SELECT count(DISTINCT {of_other}) FROM reports o
                   WHERE o.reported_id = r.reported_id AND {of_other} <> g.target)
                      AS previous_reports,
                  COALESCE((SELECT jsonb_agg(jsonb_build_object(
                                       'id', v.id, 'name', v.name,
                                       'members', (SELECT count(*) FROM members a
                                                   WHERE a.server_id = v.id))
                                   ORDER BY v.name, v.id)
                            FROM members b JOIN servers v ON v.id = b.server_id
                            WHERE b.user_id = r.reported_id AND v.owner_id <> b.user_id),
                           '[]'::jsonb) AS reported_servers,
                  reporter.name AS reporter_name,
                  r.created_at, r.resolved_at, resolver.name AS resolved_by_name,
                  g.removed, g.suspended, g.banned_servers
           FROM g
           JOIN reports r ON r.id = g.first
           LEFT JOIN servers s ON s.id = r.server_id
           LEFT JOIN channels c ON c.id = r.channel_id AND c.server_id IS NOT NULL
           LEFT JOIN users person ON person.id = r.reported_id
           LEFT JOIN users reporter ON reporter.id = r.reporter_id
           LEFT JOIN users resolver ON resolver.id = r.resolved_by
           ORDER BY {order}"#
    )
}

#[derive(Deserialize)]
pub(crate) struct ListQuery {
    /// The answered ones instead of those waiting.
    #[serde(default)]
    resolved: bool,
}

/// Reports waiting, oldest first; or the ones answered, newest first. The
/// reports of the same target come as one.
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
    Ok(Json(
        ReportView::find_by_statement(Statement::from_sql_and_values(
            DbBackend::Postgres,
            list_sql(input.resolved),
            [PAGE.into()],
        ))
        .all(&state.db)
        .await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ResolveInput {
    /// Puts a notice in place of the reported message and deletes its files.
    #[serde(default)]
    remove_message: bool,
    /// Bans the reported person from these servers.
    #[serde(default)]
    ban_server_ids: Vec<Uuid>,
    /// Suspends the reported account.
    #[serde(default)]
    suspend: bool,
}

/// The open reports of one target.
struct Group {
    target: String,
    reported: Option<Uuid>,
    message: Option<i64>,
    /// Files the message had when it was reported.
    files: Vec<Uuid>,
}

impl Group {
    /// The group of an open report, whichever of its reports `id` is.
    async fn open(state: &AppState, id: Uuid) -> ApiResult<Self> {
        let (of_row, of_other) = (target("r"), target("o"));
        let rows = state
            .db
            .query_all(Statement::from_sql_and_values(
                DbBackend::Postgres,
                format!(
                    r#"SELECT {of_row} AS target, r.reported_id, r.message_id,
                              r.snapshot->'attachments' AS attachments
                       FROM reports r JOIN reports o ON {of_other} = {of_row}
                       WHERE o.id = $1 AND o.resolved_at IS NULL AND r.resolved_at IS NULL"#
                ),
                [id.into()],
            ))
            .await?;
        let first = rows.first().ok_or_else(|| {
            ApiError(
                StatusCode::NOT_FOUND,
                "Denúncia não encontrada ou já resolvida.".into(),
            )
        })?;
        let mut files = Vec::new();
        for row in &rows {
            if let Some(attachments) = row.try_get::<Option<Value>>("", "attachments")? {
                files.extend(stored_files(&attachments));
            }
        }
        Ok(Self {
            target: first.try_get("", "target")?,
            reported: first.try_get("", "reported_id")?,
            message: first.try_get("", "message_id")?,
            files,
        })
    }
}

/// Ids of the files kept here among a message's attachments.
fn stored_files(attachments: &Value) -> Vec<Uuid> {
    attachments
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| files::stored_id(a["url"].as_str()?))
        .collect()
}

/// Answers every open report of the same target; with no action, they are
/// dismissed. Nothing is done unless everything asked can be.
pub(crate) async fn resolve(
    State(state): State<AppState>,
    Extension(admin): Extension<UserView>,
    Path(id): Path<Uuid>,
    Json(input): Json<ResolveInput>,
) -> ApiResult<StatusCode> {
    require_admin(&state, &admin)?;
    if input.ban_server_ids.len() > MAX_BANS {
        return Err(ApiError::bad("Escolha no máximo 100 servidores."));
    }
    let servers: HashSet<Uuid> = input.ban_server_ids.iter().copied().collect();
    // Bans need it from the checks to the announcement (see `store_ban`).
    let access = if servers.is_empty() {
        None
    } else {
        Some(state.realtime.access.write().await)
    };
    let group = Group::open(&state, id).await?;
    if input.remove_message && group.message.is_none() {
        return Err(ApiError::bad(
            "Esta denúncia é de uma pessoa, não de uma mensagem.",
        ));
    }
    let person = if input.suspend || !servers.is_empty() {
        let id = group
            .reported
            .ok_or_else(|| ApiError(StatusCode::CONFLICT, "Esta conta não existe mais.".into()))?;
        Some(punishable(&state, &admin, id).await?)
    } else {
        None
    };
    if let Some(person) = person.as_ref().filter(|_| !servers.is_empty()) {
        let servers = bannable(&state, person.id, &servers).await?;
        ban(&state, &admin, &group, person.id, &servers).await?;
    }
    drop(access);
    if let Some(message) = group.message.filter(|_| input.remove_message) {
        remove_message(&state, message, &group.files).await?;
    }
    if let Some(person) = person.filter(|_| input.suspend) {
        suspend(&state, &admin, person).await?;
    }
    state
        .db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            format!(
                r#"UPDATE reports r SET resolved_at = now(), resolved_by = $2,
                       removed = removed OR $3, suspended = suspended OR $4
                   WHERE resolved_at IS NULL AND {} = $1"#,
                target("r")
            ),
            [
                group.target.into(),
                admin.id.into(),
                input.remove_message.into(),
                input.suspend.into(),
            ],
        ))
        .await?;
    tracing::info!(admin = %admin.id, report = %id, removed = input.remove_message, banned = servers.len(), suspended = input.suspend, "Denúncia resolvida");
    Ok(StatusCode::NO_CONTENT)
}

/// Opens an answered group again. What was done (the message removed, bans, a
/// suspension) stays done, and stays written in the reports.
pub(crate) async fn reopen(
    State(state): State<AppState>,
    Extension(admin): Extension<UserView>,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    require_admin(&state, &admin)?;
    let (of_row, of_other) = (target("r"), target("o"));
    let tx = state.db.begin().await?;
    // No report arrives between the check for repeated ones and the update.
    tx.execute_unprepared("LOCK TABLE reports IN SHARE ROW EXCLUSIVE MODE")
        .await?;
    // A person has one open report of each thing (the unique indexes). Who
    // reported it again after the answer already has it: the older report
    // opens without their name, to keep what it says.
    let opened = tx
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            format!(
                r#"UPDATE reports r SET resolved_at = NULL, resolved_by = NULL,
                       reporter_id = CASE WHEN EXISTS (
                           SELECT 1 FROM reports o
                           WHERE o.resolved_at IS NULL AND o.reporter_id = r.reporter_id
                             AND {of_other} = {of_row}
                       ) THEN NULL ELSE r.reporter_id END
                   FROM reports picked
                   WHERE picked.id = $1 AND r.resolved_at = picked.resolved_at
                     AND {of_row} = {}"#,
                target("picked")
            ),
            [id.into()],
        ))
        .await?
        .rows_affected();
    tx.commit().await?;
    if opened == 0 {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "Denúncia não encontrada ou ainda aberta.".into(),
        ));
    }
    tracing::info!(admin = %admin.id, report = %id, "Denúncia reaberta");
    Ok(StatusCode::NO_CONTENT)
}

/// Removes a reported message for everyone, leaving a notice, and deletes the
/// files sent in it. Fine when its author already deleted it.
async fn remove_message(state: &AppState, id: i64, reported_files: &[Uuid]) -> ApiResult<()> {
    let Some(message) = message::Entity::find_by_id(id).one(&state.db).await? else {
        return Ok(());
    };
    // The ones in the reports count too: they are all that is left to go by
    // when an earlier try removed the message but failed to delete a file.
    let mut files: HashSet<Uuid> = reported_files.iter().copied().collect();
    files.extend(stored_files(&message.attachments));
    messages::moderate(state, id).await?;
    for file in files {
        files::withdraw(state, file).await?;
    }
    Ok(())
}

/// The account, unless it belongs to an administrator.
async fn punishable(state: &AppState, admin: &UserView, id: Uuid) -> ApiResult<user::Model> {
    let person = user::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "Usuário não encontrado.".into()))?;
    if person.id == admin.id || state.is_admin(&person.email) {
        return Err(ApiError::bad(
            "Contas de administradores não podem ser suspensas nem banidas.",
        ));
    }
    Ok(person)
}

/// These servers, when the person is in all of them and owns none.
async fn bannable(
    state: &AppState,
    person: Uuid,
    ids: &HashSet<Uuid>,
) -> ApiResult<Vec<server::Model>> {
    let joined: Vec<Uuid> = member::Entity::find()
        .filter(member::Column::UserId.eq(person))
        .filter(member::Column::ServerId.is_in(ids.iter().copied()))
        .all(&state.db)
        .await?
        .into_iter()
        .map(|m| m.server_id)
        .collect();
    let servers = server::Entity::find()
        .filter(server::Column::Id.is_in(joined))
        .filter(server::Column::OwnerId.ne(person))
        .all(&state.db)
        .await?;
    if servers.len() != ids.len() {
        return Err(ApiError::bad(
            "A pessoa não está em um dos servidores escolhidos, ou é dona dele.",
        ));
    }
    Ok(servers)
}

/// Bans the person from every one of these servers, or from none.
async fn ban(
    state: &AppState,
    admin: &UserView,
    group: &Group,
    person: Uuid,
    servers: &[server::Model],
) -> ApiResult<()> {
    let tx = state.db.begin().await?;
    for server in servers {
        servers::store_ban(&tx, server.id, person, admin.id, BAN_REASON.into()).await?;
    }
    // Here and not with the answer, so that a failure after this keeps count.
    tx.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        format!(
            r#"UPDATE reports r SET banned_servers = banned_servers + $2
               WHERE resolved_at IS NULL AND {} = $1"#,
            target("r")
        ),
        [group.target.clone().into(), (servers.len() as i32).into()],
    ))
    .await?;
    tx.commit().await?;
    for server in servers {
        servers::announce_ban(state, server, person);
    }
    Ok(())
}

/// Ends every session of an account and keeps it from signing in again.
/// `person` comes from [`punishable`].
async fn suspend(state: &AppState, admin: &UserView, person: user::Model) -> ApiResult<()> {
    let id = person.id;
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
        let person = punishable(&state, &admin, id).await?;
        suspend(&state, &admin, person).await?;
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
