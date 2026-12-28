//! Global search (Ctrl+K) over the servers the user belongs to and their own
//! direct conversations.
use super::*;
use axum::extract::Query;
use sea_orm::{DbBackend, FromQueryResult, Statement};

const MESSAGE_PAGE: i64 = 20;
const NAME_LIMIT: i64 = 8;

#[derive(Deserialize)]
pub(crate) struct SearchInput {
    q: String,
    /// Message cursor: only messages with a lower id. Channels and people are
    /// returned on the first page only.
    before: Option<i64>,
    /// Cursor of the direct messages, apart from `before`: a request with only
    /// one of the two loads more of that group and leaves the other empty.
    #[serde(rename = "beforeDirect")]
    before_direct: Option<i64>,
}

#[derive(Serialize, FromQueryResult)]
#[serde(rename_all = "camelCase")]
struct ChannelHit {
    id: Uuid,
    server_id: Uuid,
    name: String,
    #[serde(rename = "type")]
    kind: String,
    server_name: String,
}

#[derive(FromQueryResult)]
struct MessageRow {
    id: i64,
    channel_id: Uuid,
    author_id: Option<Uuid>,
    discord_author: Option<serde_json::Value>,
    content: String,
    created_at: chrono::DateTime<Utc>,
    channel_name: String,
    server_id: Uuid,
    server_name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MessageHit {
    id: String,
    channel_id: Uuid,
    channel_name: String,
    server_id: Uuid,
    server_name: String,
    author: UserView,
    content: String,
    created_at: chrono::DateTime<Utc>,
    /// People mentioned as `<@id>` in the text.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    mentions: Vec<UserView>,
}

#[derive(FromQueryResult)]
struct DirectRow {
    id: i64,
    channel_id: Uuid,
    author_id: Option<Uuid>,
    content: String,
    created_at: chrono::DateTime<Utc>,
    other_id: Uuid,
}

/// A message of a direct conversation, with who it was with.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DirectHit {
    id: String,
    channel_id: Uuid,
    /// The other person of the conversation, whoever wrote the message.
    user: UserView,
    author: UserView,
    content: String,
    created_at: chrono::DateTime<Utc>,
    /// People mentioned as `<@id>` in the text.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    mentions: Vec<UserView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Results {
    channels: Vec<ChannelHit>,
    people: Vec<UserView>,
    messages: Vec<MessageHit>,
    /// Pass as `before` to load more messages; absent on the last page.
    next_cursor: Option<String>,
    /// Apart from `messages`, whose readers expect a server in every result.
    direct_messages: Vec<DirectHit>,
    /// Pass as `beforeDirect` to load more direct messages.
    next_direct_cursor: Option<String>,
}

/// Messages of the user's own conversations. Being one of the two people in
/// `dm_channels` is the only way in, on every page.
async fn direct_messages(
    db: &DatabaseConnection,
    user: Uuid,
    query: &str,
    before: Option<i64>,
) -> ApiResult<(Vec<DirectHit>, Option<String>)> {
    let mut rows = DirectRow::find_by_statement(Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"SELECT msg.id, msg.channel_id, msg.author_id, msg.content, msg.created_at,
                  CASE WHEN d.user_a = $1 THEN d.user_b ELSE d.user_a END AS other_id
           FROM dm_channels d
           JOIN messages msg ON msg.channel_id = d.channel_id
           WHERE (d.user_a = $1 OR d.user_b = $1)
             AND to_tsvector('simple', msg.content) @@ to_tsquery('simple', $2)
             AND msg.moderated IS NULL
             AND ($3::bigint IS NULL OR msg.id < $3)
           ORDER BY msg.id DESC
           LIMIT $4"#,
        [
            user.into(),
            query.into(),
            before.into(),
            (MESSAGE_PAGE + 1).into(),
        ],
    ))
    .all(db)
    .await?;
    let more = rows.len() > MESSAGE_PAGE as usize;
    rows.truncate(MESSAGE_PAGE as usize);
    let next = more
        .then(|| rows.last().map(|m| m.id.to_string()))
        .flatten();
    let authors = messages::Authors::load(
        db,
        rows.iter()
            .flat_map(|m| [(m.author_id, None), (Some(m.other_id), None)]),
        rows.iter().flat_map(|m| messages::mentioned(&m.content)),
    )
    .await?;
    let hits = rows
        .into_iter()
        .filter_map(|m| {
            Some(DirectHit {
                user: authors.get(Some(m.other_id), None)?,
                author: authors.get(m.author_id, None)?,
                mentions: authors.mentions(&m.content),
                id: m.id.to_string(),
                channel_id: m.channel_id,
                content: m.content,
                created_at: m.created_at,
            })
        })
        .collect();
    Ok((hits, next))
}

/// Prefix query over the words of the input. Words keep only letters and
/// digits, so the input can never inject tsquery operators.
fn text_query(input: &str) -> Option<String> {
    let words: Vec<_> = input
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(8)
        .map(|w| format!("{}:*", w.to_lowercase()))
        .collect();
    (!words.is_empty()).then(|| words.join(" & "))
}

/// ILIKE pattern that matches the input literally anywhere in the name.
fn like_pattern(input: &str) -> String {
    let escaped = input
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

pub(crate) async fn search(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Query(input): Query<SearchInput>,
) -> ApiResult<Json<Results>> {
    let q = input.q.trim();
    if q.is_empty() || q.chars().count() > 100 {
        return Err(ApiError::bad("A busca deve ter entre 1 e 100 caracteres."));
    }
    let (mut channels, mut people) = (Vec::new(), Vec::new());
    if input.before.is_none() && input.before_direct.is_none() {
        let pattern = like_pattern(q);
        channels = ChannelHit::find_by_statement(Statement::from_sql_and_values(
            DbBackend::Postgres,
            concat!(
                r#"SELECT c.id, c.server_id, c.name, c.type AS kind, s.name AS server_name
               FROM channels c
               JOIN members m ON m.server_id = c.server_id AND m.user_id = $1
               JOIN servers s ON s.id = c.server_id
               WHERE c.name ILIKE $2 ESCAPE '\' AND "#,
                crate::privacy::sees!(),
                r#"
               ORDER BY position(lower($3) IN c.name), c.name, s.name
               LIMIT $4"#
            ),
            [
                user.id.into(),
                pattern.clone().into(),
                q.into(),
                NAME_LIMIT.into(),
            ],
        ))
        .all(&state.db)
        .await?;
        people = user::Entity::find()
            .from_raw_sql(Statement::from_sql_and_values(
                DbBackend::Postgres,
                r#"SELECT u.* FROM users u
                   WHERE u.id <> $1 AND u.name ILIKE $2 ESCAPE '\'
                     AND EXISTS (
                       SELECT 1 FROM members mine
                       JOIN members theirs ON theirs.server_id = mine.server_id
                       WHERE mine.user_id = $1 AND theirs.user_id = u.id)
                   ORDER BY position(lower($3) IN lower(u.name)), u.name
                   LIMIT $4"#,
                [user.id.into(), pattern.into(), q.into(), NAME_LIMIT.into()],
            ))
            .all(&state.db)
            .await?
            .into_iter()
            .map(UserView::from)
            .collect();
    }

    let text = text_query(q);
    let (direct_messages, next_direct_cursor) = match &text {
        Some(query) if input.before.is_none() || input.before_direct.is_some() => {
            direct_messages(&state.db, user.id, query, input.before_direct).await?
        }
        _ => (Vec::new(), None),
    };
    let mut rows = match text {
        // The expression matches the messages_search GIN index.
        Some(query) if input.before_direct.is_none() || input.before.is_some() => {
            MessageRow::find_by_statement(Statement::from_sql_and_values(
                DbBackend::Postgres,
                concat!(r#"SELECT msg.id, msg.channel_id, msg.author_id, msg.discord_author, msg.content, msg.created_at,
                          c.name AS channel_name, c.server_id, s.name AS server_name
                   FROM messages msg
                   JOIN channels c ON c.id = msg.channel_id
                   JOIN members m ON m.server_id = c.server_id AND m.user_id = $1
                   JOIN servers s ON s.id = c.server_id
                   WHERE to_tsvector('simple', msg.content) @@ to_tsquery('simple', $2)
                     AND c.type = 'text'
                     AND msg.moderated IS NULL
                     AND ($3::bigint IS NULL OR msg.id < $3)
                     AND "#, crate::privacy::sees!(), r#"
                   ORDER BY msg.id DESC
                   LIMIT $4"#),
                [
                    user.id.into(),
                    query.into(),
                    input.before.into(),
                    (MESSAGE_PAGE + 1).into(),
                ],
            ))
            .all(&state.db)
            .await?
        }
        _ => Vec::new(),
    };
    let more = rows.len() > MESSAGE_PAGE as usize;
    rows.truncate(MESSAGE_PAGE as usize);
    let next_cursor = more
        .then(|| rows.last().map(|m| m.id.to_string()))
        .flatten();
    let authors = messages::Authors::load(
        &state.db,
        rows.iter()
            .map(|m| (m.author_id, m.discord_author.as_ref())),
        rows.iter().flat_map(|m| messages::mentioned(&m.content)),
    )
    .await?;
    let messages = rows
        .into_iter()
        .filter_map(|m| {
            Some(MessageHit {
                author: authors.get(m.author_id, m.discord_author.as_ref())?,
                mentions: authors.mentions(&m.content),
                id: m.id.to_string(),
                channel_id: m.channel_id,
                channel_name: m.channel_name,
                server_id: m.server_id,
                server_name: m.server_name,
                content: m.content,
                created_at: m.created_at,
            })
        })
        .collect();
    Ok(Json(Results {
        channels,
        people,
        messages,
        next_cursor,
        direct_messages,
        next_direct_cursor,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_safe_queries() {
        assert_eq!(
            text_query("Olá, mundo!").as_deref(),
            Some("olá:* & mundo:*")
        );
        assert_eq!(
            text_query("a & !b | c:*").as_deref(),
            Some("a:* & b:* & c:*")
        );
        assert_eq!(text_query("  ...  "), None);
        assert_eq!(like_pattern("50%_a\\b"), "%50\\%\\_a\\\\b%");
    }
}
