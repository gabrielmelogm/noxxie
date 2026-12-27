//! The numbers on the first page of the admin tab. Only counts: nothing here
//! says who anyone is.

use super::*;
use crate::admin::require_admin;
use chrono::{DateTime, Datelike, NaiveDate};
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use std::collections::HashMap;

/// Months and days follow this time zone, whatever the server's.
const TIME_ZONE: &str = "America/Sao_Paulo";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Overview {
    users: Users,
    /// People (not connections) with the app open, in every instance. Who
    /// chose to look offline counts too: this is only a total.
    online: usize,
    /// People in a voice room now.
    in_voice: usize,
    signups: Signups,
    storage: Storage,
    reports: Reports,
    updated_at: DateTime<Utc>,
}

/// Accounts by the plan in effect: a grant past its end date is Free.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Users {
    total: i64,
    free: i64,
    pro: i64,
    pro_beta: i64,
    pro_admin: i64,
}

/// Accounts created this month and in the one before. Deleted accounts are
/// not counted.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Signups {
    /// `2026-12`.
    month: String,
    current: i64,
    previous: i64,
    /// The month before, up to the same day as today.
    previous_to_date: i64,
    /// One number per day, from the 1st to today.
    current_daily: Vec<i64>,
    /// One number per day of the whole month before.
    previous_daily: Vec<i64>,
}

impl Signups {
    fn new(today: NaiveDate, by_day: &HashMap<NaiveDate, i64>) -> Self {
        let first = today.with_day(1).unwrap_or(today);
        let last_of_previous = first.pred_opt().unwrap_or(first);
        let daily = |until: NaiveDate| -> Vec<i64> {
            (1..=until.day())
                .filter_map(|day| until.with_day(day))
                .map(|day| by_day.get(&day).copied().unwrap_or_default())
                .collect()
        };
        let (current_daily, previous_daily) = (daily(today), daily(last_of_previous));
        Self {
            month: today.format("%Y-%m").to_string(),
            current: current_daily.iter().sum(),
            previous: previous_daily.iter().sum(),
            previous_to_date: previous_daily.iter().take(today.day() as usize).sum(),
            current_daily,
            previous_daily,
        }
    }
}

/// Files kept where new ones go now: the bucket, or the disk without one.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Storage {
    used_bytes: i64,
    /// Null when `FILES_BUCKET_CAPACITY_GB` is not set.
    capacity_bytes: Option<u64>,
    attachments_bytes: i64,
    avatars_bytes: i64,
    /// Server icons, media imported from Discord.
    other_bytes: i64,
}

/// Reports by what was reported, as the admin tab lists them.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Reports {
    open: i64,
    resolved: i64,
    /// When the oldest one still open arrived.
    oldest_at: Option<DateTime<Utc>>,
}

/// Bytes in `FILES_BUCKET_CAPACITY_GB`, a whole number of GB; `None` when it
/// is missing or makes no sense.
pub(crate) fn capacity(value: &str) -> Option<u64> {
    value
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|gb| (1..=1_000_000).contains(gb))
        .map(|gb| gb << 30)
}

pub(crate) async fn overview(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
) -> ApiResult<Json<Overview>> {
    require_admin(&state, &user)?;
    let (online, in_voice) = state.realtime.people();
    Ok(Json(Overview {
        users: users(&state).await?,
        online,
        in_voice,
        signups: signups(&state).await?,
        storage: storage(&state).await?,
        reports: reports(&state).await?,
        updated_at: Utc::now(),
    }))
}

/// The only row of a query that always has one.
async fn row(state: &AppState, statement: Statement) -> ApiResult<sea_orm::QueryResult> {
    state
        .db
        .query_one(statement)
        .await?
        .ok_or_else(|| ApiError::internal("contagem sem resultado"))
}

async fn users(state: &AppState) -> ApiResult<Users> {
    let row = row(
        state,
        Statement::from_string(
            DbBackend::Postgres,
            r#"SELECT count(*) AS total,
                      count(*) FILTER (WHERE active) AS pro,
                      count(*) FILTER (WHERE active AND pro_source = 'beta') AS beta
               FROM (SELECT pro_source,
                            pro AND (pro_until IS NULL OR pro_until > now()) AS active
                     FROM users) u"#,
        ),
    )
    .await?;
    let total: i64 = row.try_get("", "total")?;
    let pro: i64 = row.try_get("", "pro")?;
    let beta: i64 = row.try_get("", "beta")?;
    Ok(Users {
        total,
        free: total - pro,
        pro,
        pro_beta: beta,
        pro_admin: pro - beta,
    })
}

async fn signups(state: &AppState) -> ApiResult<Signups> {
    let today: NaiveDate = row(
        state,
        Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT (now() AT TIME ZONE $1)::date AS today",
            [TIME_ZONE.into()],
        ),
    )
    .await?
    .try_get("", "today")?;
    let rows = state
        .db
        .query_all(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"SELECT (created_at AT TIME ZONE $1)::date AS day, count(*) AS n
               FROM users
               WHERE created_at >=
                     (date_trunc('month', $2::date::timestamp) - interval '1 month') AT TIME ZONE $1
               GROUP BY 1"#,
            [TIME_ZONE.into(), today.into()],
        ))
        .await?;
    let mut by_day = HashMap::new();
    for row in rows {
        by_day.insert(row.try_get("", "day")?, row.try_get("", "n")?);
    }
    Ok(Signups::new(today, &by_day))
}

async fn storage(state: &AppState) -> ApiResult<Storage> {
    let kind = if state.bucket.is_some() {
        "s3"
    } else {
        "local"
    };
    let row = row(
        state,
        Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"SELECT COALESCE(sum(size), 0)::bigint AS used,
                      COALESCE(sum(size) FILTER (WHERE avatar), 0)::bigint AS avatars,
                      COALESCE(sum(size) FILTER (WHERE owned AND NOT avatar), 0)::bigint
                          AS attachments
               FROM (SELECT size, owner_id IS NOT NULL AS owned,
                            id::text IN (SELECT split_part(avatar_url, '/', 4) FROM users
                                         WHERE avatar_url LIKE '/api/files/%') AS avatar
                     FROM files WHERE storage = $1) f"#,
            [kind.into()],
        ),
    )
    .await?;
    let used: i64 = row.try_get("", "used")?;
    let avatars: i64 = row.try_get("", "avatars")?;
    let attachments: i64 = row.try_get("", "attachments")?;
    Ok(Storage {
        used_bytes: used,
        capacity_bytes: state.bucket_capacity,
        attachments_bytes: attachments,
        avatars_bytes: avatars,
        other_bytes: used - avatars - attachments,
    })
}

async fn reports(state: &AppState) -> ApiResult<Reports> {
    let target = crate::reports::target("r");
    let row = row(
        state,
        Statement::from_string(
            DbBackend::Postgres,
            format!(
                r#"SELECT count(*) FILTER (WHERE resolved_at IS NULL) AS open,
                          count(*) FILTER (WHERE resolved_at IS NOT NULL) AS resolved,
                          min(since) FILTER (WHERE resolved_at IS NULL) AS oldest
                   FROM (SELECT r.resolved_at, min(r.created_at) AS since
                         FROM reports r GROUP BY {target}, r.resolved_at) g"#
            ),
        ),
    )
    .await?;
    Ok(Reports {
        open: row.try_get("", "open")?,
        resolved: row.try_get("", "resolved")?,
        oldest_at: row.try_get("", "oldest")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn signups_split_by_month_and_day() {
        let by_day = HashMap::from([
            (day("2027-01-01"), 2),
            (day("2027-01-03"), 1),
            (day("2026-12-02"), 4),
            (day("2026-12-31"), 5),
        ]);
        let signups = Signups::new(day("2027-01-03"), &by_day);
        assert_eq!(signups.month, "2027-01");
        assert_eq!(signups.current_daily, vec![2, 0, 1]);
        assert_eq!(signups.previous_daily.len(), 31);
        assert_eq!((signups.current, signups.previous), (3, 9));
        assert_eq!(signups.previous_to_date, 4);
    }

    #[test]
    fn a_shorter_previous_month_counts_whole() {
        let by_day = HashMap::from([(day("2027-02-28"), 3)]);
        let signups = Signups::new(day("2027-03-31"), &by_day);
        assert_eq!(signups.current_daily.len(), 31);
        assert_eq!(signups.previous_daily.len(), 28);
        assert_eq!(signups.previous_to_date, 3);
    }

    #[test]
    fn capacity_is_a_whole_number_of_gb() {
        assert_eq!(capacity(" 5 "), Some(5_368_709_120));
        for bad in ["", "0", "-5", "5.5", "5GB", "99999999999999999999"] {
            assert_eq!(capacity(bad), None, "{bad}");
        }
    }
}
