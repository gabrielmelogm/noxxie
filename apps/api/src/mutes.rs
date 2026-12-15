//! Silenced channels: each person silences a server channel for 8 hours, a
//! day, a week or until they turn it back on. The preference lives here, so
//! it follows them to every device; the apps decide what notifies with it
//! and the clock (direct mentions still do), so a silence that ran out stops
//! counting without anyone touching it.

use super::*;
use crate::entities::channel_mute;
use chrono::SubsecRound;
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use std::collections::{HashMap, HashSet};

/// How long a channel stays silenced. Only these four: never a free timestamp.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub(crate) enum MuteFor {
    #[serde(rename = "8h")]
    EightHours,
    #[serde(rename = "1d")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "forever")]
    Forever,
}

impl MuteFor {
    fn until(self, now: chrono::DateTime<Utc>) -> Option<chrono::DateTime<Utc>> {
        match self {
            Self::EightHours => Some(now + Duration::hours(8)),
            Self::Day => Some(now + Duration::days(1)),
            Self::Week => Some(now + Duration::days(7)),
            Self::Forever => None,
        }
    }
}

/// A silenced channel, as the app sees it: `until` null lasts until undone.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MuteState {
    pub until: Option<chrono::DateTime<Utc>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MuteView {
    channel_id: Uuid,
    server_id: Uuid,
    until: Option<chrono::DateTime<Utc>>,
}

#[derive(Deserialize)]
pub(crate) struct MuteInput {
    duration: MuteFor,
}

/// Whether a stored silence still holds.
fn active(until: Option<chrono::DateTime<Utc>>, now: chrono::DateTime<Utc>) -> bool {
    until.is_none_or(|until| until > now)
}

/// The user's silences that still hold among these channels.
pub(crate) async fn of(
    db: &DatabaseConnection,
    user: Uuid,
    channels: impl IntoIterator<Item = Uuid>,
) -> ApiResult<HashMap<Uuid, MuteState>> {
    let now = Utc::now();
    Ok(channel_mute::Entity::find()
        .filter(channel_mute::Column::UserId.eq(user))
        .filter(channel_mute::Column::ChannelId.is_in(channels))
        .all(db)
        .await?
        .into_iter()
        .filter(|m| active(m.until, now))
        .map(|m| (m.channel_id, MuteState { until: m.until }))
        .collect())
}

/// The server channel (text or voice) the user silences, which they must see.
async fn mutable(state: &AppState, id: Uuid, user: Uuid) -> ApiResult<(Uuid, channel::Model)> {
    let channel = require_channel(&state.db, id, user, MESSAGES).await?;
    let server = server_of(&channel)?;
    Ok((server, channel))
}

/// Tells the user's devices, so the silence follows them everywhere.
fn publish(state: &AppState, user: Uuid, server: Uuid, channel: Uuid, mute: Option<&MuteState>) {
    state.realtime.publish_users(
        &HashSet::from([user]),
        serde_json::json!({ "type": "channel.mute", "serverId": server, "channelId": channel, "mute": mute }),
    );
}

/// Silences a channel for the user (`PUT`); silencing again replaces it.
pub(crate) async fn mute(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
    Json(input): Json<MuteInput>,
) -> ApiResult<Json<MuteView>> {
    let (server, channel) = mutable(&state, id, user.id).await?;
    // Whole seconds: the same value the database keeps and lists later.
    let until = input.duration.until(Utc::now().trunc_subsecs(0));
    state
        .db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            r#"INSERT INTO channel_mutes (user_id, channel_id, until) VALUES ($1, $2, $3)
               ON CONFLICT (user_id, channel_id) DO UPDATE SET until = EXCLUDED.until"#,
            [user.id.into(), channel.id.into(), until.into()],
        ))
        .await?;
    publish(
        &state,
        user.id,
        server,
        channel.id,
        Some(&MuteState { until }),
    );
    Ok(Json(MuteView {
        channel_id: channel.id,
        server_id: server,
        until,
    }))
}

/// Turns the channel's notifications back on for the user.
pub(crate) async fn unmute(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let (server, channel) = mutable(&state, id, user.id).await?;
    channel_mute::Entity::delete_by_id((user.id, channel.id))
        .exec(&state.db)
        .await?;
    publish(&state, user.id, server, channel.id, None);
    Ok(StatusCode::NO_CONTENT)
}

/// Every channel the user has silenced, in all their servers: the app needs
/// them for the servers it is not showing too (badges and notifications).
pub(crate) async fn list(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
) -> ApiResult<Json<Vec<MuteView>>> {
    // Silences that ran out are only history.
    state
        .db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM channel_mutes WHERE user_id = $1 AND until <= now()",
            [user.id.into()],
        ))
        .await?;
    let rows = state
        .db
        .query_all(Statement::from_sql_and_values(
            DbBackend::Postgres,
            concat!(
                r#"SELECT c.id AS channel_id, c.server_id, cm.until
                   FROM channel_mutes cm
                   JOIN channels c ON c.id = cm.channel_id
                   JOIN members m ON m.server_id = c.server_id AND m.user_id = $1
                   WHERE cm.user_id = $1 AND "#,
                crate::privacy::sees!()
            ),
            [user.id.into()],
        ))
        .await?;
    let mut mutes = Vec::with_capacity(rows.len());
    for row in rows {
        mutes.push(MuteView {
            channel_id: row.try_get("", "channel_id")?,
            server_id: row.try_get("", "server_id")?,
            until: row.try_get("", "until")?,
        });
    }
    Ok(Json(mutes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_come_only_from_the_known_set() {
        let now = Utc::now();
        for (text, expected) in [
            ("8h", Some(now + Duration::hours(8))),
            ("1d", Some(now + Duration::days(1))),
            ("7d", Some(now + Duration::days(7))),
            ("forever", None),
        ] {
            let input: MuteInput =
                serde_json::from_value(serde_json::json!({ "duration": text })).unwrap();
            assert_eq!(input.duration.until(now), expected, "{text}");
        }
        for text in ["2h", "", "2099-01-01T00:00:00Z", "FOREVER"] {
            assert!(
                serde_json::from_value::<MuteInput>(serde_json::json!({ "duration": text }))
                    .is_err(),
                "{text}"
            );
        }
        assert!(active(None, now));
        assert!(active(Some(now + Duration::seconds(1)), now));
        assert!(!active(Some(now), now));
    }
}
