//! The words and sites each server doesn't want in its messages, and the
//! roles and channels left out of it. Gerenciar filtro de palavras reads and
//! changes them (Gerenciar servidor alone doesn't); members only learn which term had their own message refused.

use super::*;
use crate::{
    entities::role,
    roles::{self, Permission},
};
use matcher::{Kind, Match};
use sea_orm::{DbBackend, PaginatorTrait, Statement};
use std::collections::HashSet;

pub(crate) const MAX_WORDS: usize = 200;
pub(crate) const MAX_LINKS: usize = 200;
const MAX_WORD: usize = 50;
const MAX_ROLES: usize = 250;
const MAX_CHANNELS: usize = 500;
/// Room for full lists, above the usual limit of a request.
pub(crate) const MAX_BYTES: usize = 128 * 1024;

#[derive(Debug, Serialize)]
pub(crate) struct FilterView {
    enabled: bool,
    words: Vec<String>,
    /// Sites, as `site.com`; international ones in punycode.
    links: Vec<String>,
    /// Roles whose members the filter leaves alone.
    roles: Vec<Uuid>,
    /// Channels without the filter, among those the reader sees.
    channels: Vec<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FilterInput {
    enabled: bool,
    words: Vec<String>,
    links: Vec<String>,
    #[serde(default)]
    roles: Vec<Uuid>,
    #[serde(default)]
    channels: Vec<Uuid>,
}

/// Refuses a text with something the server blocks, saying which term.
pub(super) async fn refuse(
    db: &impl ConnectionTrait,
    server: Uuid,
    channel: Uuid,
    user: Uuid,
    text: &str,
) -> ApiResult<()> {
    if text.trim().is_empty() {
        return Ok(());
    }
    let Some(row) = db
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"SELECT f.words, f.links, s.name FROM server_filters f
               JOIN servers s ON s.id = f.server_id
               WHERE f.server_id = $1 AND f.enabled
                 AND NOT EXISTS (SELECT 1 FROM server_filter_channels fc
                                 WHERE fc.server_id = $1 AND fc.channel_id = $2)
                 AND NOT EXISTS (SELECT 1 FROM server_filter_roles fr
                                 JOIN member_roles mr ON mr.role_id = fr.role_id
                                  AND mr.server_id = $1 AND mr.user_id = $3
                                 WHERE fr.server_id = $1)"#,
            [server.into(), channel.into(), user.into()],
        ))
        .await?
    else {
        return Ok(());
    };
    let words: Vec<String> = row.try_get("", "words")?;
    let links: Vec<String> = row.try_get("", "links")?;
    let Some(found) = matcher::find(&words, &links, text).into_iter().next() else {
        return Ok(());
    };
    let name: String = row.try_get("", "name")?;
    let why = match found.kind {
        Kind::Word => format!(
            "\"{}\" está na lista de palavras bloqueadas de {name}.",
            found.term
        ),
        Kind::Link => format!("Links de {} não são permitidos em {name}.", found.term),
    };
    Err(ApiError::coded(
        StatusCode::BAD_REQUEST,
        format!("Recusada pelas regras do servidor. {why}"),
        "server_filter",
        serde_json::json!({ "kind": found.kind, "term": found.term }),
    ))
}

/// The words without repeats (whatever their case and accents).
fn words(input: Vec<String>) -> ApiResult<Vec<String>> {
    if input.len() > MAX_WORDS {
        return Err(ApiError::bad("O filtro aceita até 200 palavras."));
    }
    let mut seen = HashSet::new();
    let mut words = Vec::with_capacity(input.len());
    for word in input {
        let word = word
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let folded = matcher::fold(&word);
        if word.chars().count() > MAX_WORD
            || word.chars().any(char::is_control)
            || folded.chars().filter(|c| *c != ' ').count() < 2
        {
            return Err(ApiError::bad(
                "Cada palavra deve ter entre 2 e 50 caracteres, com pelo menos 2 letras ou números.",
            ));
        }
        if seen.insert(folded) {
            words.push(word);
        }
    }
    Ok(words)
}

fn links(input: Vec<String>) -> ApiResult<Vec<String>> {
    if input.len() > MAX_LINKS {
        return Err(ApiError::bad("O filtro aceita até 200 sites."));
    }
    let mut links = Vec::with_capacity(input.len());
    for link in input {
        let site = matcher::site(&link)
            .ok_or_else(|| ApiError::bad("Digite cada site como um endereço, como site.com."))?;
        if !links.contains(&site) {
            links.push(site);
        }
    }
    Ok(links)
}

async fn ids(db: &impl ConnectionTrait, sql: &'static str, server: Uuid) -> ApiResult<Vec<Uuid>> {
    db.query_all(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        [server.into()],
    ))
    .await?
    .iter()
    .map(|row| row.try_get("", "id").map_err(Into::into))
    .collect()
}

const EXEMPT_ROLES: &str =
    "SELECT role_id AS id FROM server_filter_roles WHERE server_id = $1 ORDER BY role_id";
const EXEMPT_CHANNELS: &str =
    "SELECT channel_id AS id FROM server_filter_channels WHERE server_id = $1 ORDER BY channel_id";

/// The filter as this person may see it: a private channel hidden from them
/// is not mentioned.
async fn view(db: &impl ConnectionTrait, server: Uuid, user: Uuid) -> ApiResult<FilterView> {
    let row = db
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT enabled, words, links FROM server_filters WHERE server_id = $1",
            [server.into()],
        ))
        .await?;
    let (enabled, words, links) = match row {
        Some(row) => (
            row.try_get("", "enabled")?,
            row.try_get("", "words")?,
            row.try_get("", "links")?,
        ),
        // Ready to work as soon as something is listed.
        None => (true, Vec::new(), Vec::new()),
    };
    let hidden = crate::privacy::hidden(db, server, user).await?;
    let mut channels = ids(db, EXEMPT_CHANNELS, server).await?;
    channels.retain(|id| !hidden.contains(id));
    Ok(FilterView {
        enabled,
        words,
        links,
        roles: ids(db, EXEMPT_ROLES, server).await?,
        channels,
    })
}

pub(crate) async fn get(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<FilterView>> {
    roles::require(&state.db, id, user.id, Permission::ManageFilter).await?;
    Ok(Json(view(&state.db, id, user.id).await?))
}

/// Replaces the whole filter. It holds for messages sent or edited from now on.
pub(crate) async fn save(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
    Json(input): Json<FilterInput>,
) -> ApiResult<Json<FilterView>> {
    roles::require(&state.db, id, user.id, Permission::ManageFilter).await?;
    if input.roles.len() > MAX_ROLES || input.channels.len() > MAX_CHANNELS {
        return Err(ApiError::bad(
            "Escolha no máximo 250 cargos e 500 canais para ficar de fora.",
        ));
    }
    let words = words(input.words)?;
    let links = links(input.links)?;
    let exempt_roles: HashSet<Uuid> = input.roles.into_iter().collect();
    let exempt_channels: HashSet<Uuid> = input.channels.into_iter().collect();
    if exempt_roles.contains(&id) {
        return Err(ApiError::bad(
            "Para que ninguém passe pelo filtro, desligue-o.",
        ));
    }
    let tx = state.db.begin().await?;
    // The row also makes two people saving at once wait for each other.
    tx.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        r#"INSERT INTO server_filters (server_id, enabled, words, links) VALUES ($1, $2, $3, $4)
           ON CONFLICT (server_id) DO UPDATE SET enabled = EXCLUDED.enabled,
               words = EXCLUDED.words, links = EXCLUDED.links, updated_at = now()"#,
        [id.into(), input.enabled.into(), words.into(), links.into()],
    ))
    .await?;
    let known = role::Entity::find()
        .filter(role::Column::ServerId.eq(id))
        .filter(role::Column::Id.is_in(exempt_roles.iter().copied()))
        .count(&tx)
        .await?;
    if known != exempt_roles.len() as u64 {
        return Err(ApiError::bad("Um dos cargos não existe neste servidor."));
    }
    // A channel hidden from the editor answers like one that doesn't exist.
    let hidden = crate::privacy::hidden(&tx, id, user.id).await?;
    let known = channel::Entity::find()
        .filter(channel::Column::ServerId.eq(id))
        .filter(channel::Column::Id.is_in(exempt_channels.iter().copied()))
        .count(&tx)
        .await?;
    if known != exempt_channels.len() as u64 || !hidden.is_disjoint(&exempt_channels) {
        return Err(ApiError::bad("Um dos canais não existe neste servidor."));
    }
    // The editor can't take out what they were not shown: those stay.
    let kept: Vec<Uuid> = hidden.into_iter().collect();
    for (sql, values) in [
        (
            "DELETE FROM server_filter_roles WHERE server_id = $1",
            vec![id.into()],
        ),
        (
            "DELETE FROM server_filter_channels WHERE server_id = $1 AND NOT channel_id = ANY($2)",
            vec![id.into(), kept.into()],
        ),
        (
            "INSERT INTO server_filter_roles (server_id, role_id) SELECT $1, unnest($2::uuid[])",
            vec![
                id.into(),
                exempt_roles.into_iter().collect::<Vec<_>>().into(),
            ],
        ),
        (
            "INSERT INTO server_filter_channels (server_id, channel_id) SELECT $1, unnest($2::uuid[])",
            vec![
                id.into(),
                exempt_channels.into_iter().collect::<Vec<_>>().into(),
            ],
        ),
    ] {
        tx.execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            sql,
            values,
        ))
        .await?;
    }
    let saved = view(&tx, id, user.id).await?;
    tx.commit().await?;
    Ok(Json(saved))
}

/// The lists being edited, saved or not, and a message to try on them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TestInput {
    content: String,
    words: Vec<String>,
    links: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct TestView {
    /// Every term that would have the message refused.
    matches: Vec<Match>,
}

/// Tries a message on the lists without saving or sending anything, with the
/// same code that checks the real ones.
pub(crate) async fn test(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
    Json(input): Json<TestInput>,
) -> ApiResult<Json<TestView>> {
    roles::require(&state.db, id, user.id, Permission::ManageFilter).await?;
    if input.content.chars().count() > 4000 {
        return Err(ApiError::bad(
            "A mensagem deve ter entre 1 e 4000 caracteres.",
        ));
    }
    Ok(Json(TestView {
        matches: matcher::find(&words(input.words)?, &links(input.links)?, &input.content),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_the_lists() {
        let own = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            words(own(&[" Otário ", "OTARIO", "cara  de pau"])).unwrap(),
            ["otário", "cara de pau"]
        );
        for bad in ["", " ", "a", "!!", "a!", "\u{301}\u{301}"] {
            assert!(words(own(&[bad])).is_err(), "{bad:?}");
        }
        assert!(words(vec!["á".repeat(50)]).is_ok());
        assert!(words(vec!["á".repeat(51)]).is_err());
        assert!(words(vec!["ab".into(); MAX_WORDS]).is_ok());
        assert!(words(vec!["ab".into(); MAX_WORDS + 1]).is_err());
        assert_eq!(
            links(own(&["https://www.bit.ly/x", "BIT.LY", "go.bit.ly"])).unwrap(),
            ["bit.ly", "go.bit.ly"]
        );
        assert!(links(own(&["bitly"])).is_err());
        assert!(links(vec!["a.com".into(); MAX_LINKS + 1]).is_err());
    }
}
