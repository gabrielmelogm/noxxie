//! The Free and Pro plans and the remote configuration that holds their
//! limits (`app_config`, edited in the admin tab, see [`crate::admin`]).
//!
//! The configuration is read from the database on every use, without a cache
//! in memory: during a blue/green deploy two processes serve at once, and both
//! must see what an admin saved.

use super::*;
use chrono::DateTime;
use sea_orm::{ConnectionTrait, DbBackend, FromQueryResult, Statement};

/// Key of the plan limits in `app_config`.
const PLANS_KEY: &str = "plans";
/// The most storage a plan may give (100 GB).
pub(crate) const MAX_STORAGE_BYTES: i64 = 100 * 1024 * 1024 * 1024;
/// People in a voice room: calls are a P2P mesh, which does not hold more.
const ROOM_CAPACITY: std::ops::RangeInclusive<i64> = 2..=25;
const SCREEN_HEIGHTS: [i64; 3] = [360, 720, 1080];
const SCREEN_FPS: [i64; 2] = [30, 60];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanName {
    #[default]
    Free,
    Pro,
}

/// What one plan allows. Screen quality and storage follow the person who
/// shares or sends; room size and screens per room follow the owner of the
/// server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PlanLimits {
    /// Tallest screen share, in pixels (360, 720 or 1080). The app enforces
    /// it: the video travels peer to peer.
    pub screen_max_height: i64,
    /// Highest screen share frame rate (30 or 60), also enforced by the app.
    pub screen_max_fps: i64,
    /// Space for the files the person sends.
    pub storage_bytes: i64,
    /// People in a voice room of the server, counting who joins.
    pub room_capacity: i64,
    /// People sharing their screen at once in a room of the server.
    pub room_screens: i64,
}

impl PlanLimits {
    fn validate(&self, plan: &str) -> ApiResult<()> {
        let fail = |what: &str| Err(ApiError::bad(&format!("Plano {plan}: {what}")));
        if !SCREEN_HEIGHTS.contains(&self.screen_max_height) {
            return fail("a resolução da tela deve ser 360, 720 ou 1080.");
        }
        if !SCREEN_FPS.contains(&self.screen_max_fps) {
            return fail("a taxa de quadros da tela deve ser 30 ou 60.");
        }
        if self.storage_bytes <= 0 || self.storage_bytes > MAX_STORAGE_BYTES {
            return fail("o armazenamento deve ficar entre 1 byte e 100 GB.");
        }
        if !ROOM_CAPACITY.contains(&self.room_capacity) {
            return fail("cada sala deve aceitar de 2 a 25 pessoas.");
        }
        if self.room_screens < 1 || self.room_screens > self.room_capacity {
            return fail("as telas por sala devem ir de 1 até o número de pessoas da sala.");
        }
        Ok(())
    }

    /// What the voice rooms of a server owner on this plan allow.
    pub(crate) fn room(&self) -> RoomLimits {
        RoomLimits {
            capacity: self.room_capacity.max(1) as usize,
            screens: self.room_screens.max(1) as usize,
        }
    }
}

/// Limits of a voice room, from the plan of the server's owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RoomLimits {
    /// People in the room, counting who joins.
    pub capacity: usize,
    /// People sharing their screen at once.
    pub screens: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plans {
    pub free: PlanLimits,
    pub pro: PlanLimits,
}

impl Default for Plans {
    /// Used while no admin has saved the plans.
    fn default() -> Self {
        Self {
            free: PlanLimits {
                screen_max_height: 720,
                screen_max_fps: 30,
                storage_bytes: 500 * 1024 * 1024,
                room_capacity: 10,
                room_screens: 2,
            },
            pro: PlanLimits {
                screen_max_height: 1080,
                screen_max_fps: 60,
                storage_bytes: 5 * 1024 * 1024 * 1024,
                room_capacity: 20,
                room_screens: 5,
            },
        }
    }
}

impl Plans {
    pub(crate) fn validate(&self) -> ApiResult<()> {
        self.free.validate("Grátis")?;
        self.pro.validate("Pro")
    }

    pub(crate) fn limits(&self, plan: PlanName) -> PlanLimits {
        match plan {
            PlanName::Free => self.free,
            PlanName::Pro => self.pro,
        }
    }
}

/// Whether a Pro grant holds now: no end date, or one still ahead.
pub(crate) fn active(pro: bool, until: Option<DateTime<Utc>>) -> bool {
    pro && until.is_none_or(|until| until > Utc::now())
}

pub(crate) fn plan_of(user: &user::Model) -> PlanName {
    if active(user.pro, user.pro_until) {
        PlanName::Pro
    } else {
        PlanName::Free
    }
}

#[derive(FromQueryResult)]
struct ConfigRow {
    value: serde_json::Value,
    updated_at: DateTime<Utc>,
}

/// The saved plans and when they were saved; the defaults (and no date)
/// while there is no row. A row that no longer fits (saved by another
/// version) also gives the defaults, and the detail goes to the log.
pub(crate) async fn load(db: &impl ConnectionTrait) -> ApiResult<(Plans, Option<DateTime<Utc>>)> {
    let row = ConfigRow::find_by_statement(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT value, updated_at FROM app_config WHERE key = $1",
        [PLANS_KEY.into()],
    ))
    .one(db)
    .await?;
    let Some(row) = row else {
        return Ok((Plans::default(), None));
    };
    match serde_json::from_value::<Plans>(row.value) {
        Ok(plans) if plans.validate().is_ok() => Ok((plans, Some(row.updated_at))),
        Ok(_) | Err(_) => {
            tracing::error!("Configuração de planos inválida no banco; usando os padrões");
            Ok((Plans::default(), Some(row.updated_at)))
        }
    }
}

pub(crate) async fn plans(db: &impl ConnectionTrait) -> ApiResult<Plans> {
    Ok(load(db).await?.0)
}

/// Saves validated plans; returns when they were saved.
pub(crate) async fn save(
    db: &impl ConnectionTrait,
    plans: &Plans,
    by: Uuid,
) -> ApiResult<DateTime<Utc>> {
    plans.validate()?;
    let value = serde_json::to_value(plans).map_err(ApiError::internal)?;
    #[derive(FromQueryResult)]
    struct Saved {
        updated_at: DateTime<Utc>,
    }
    let saved = Saved::find_by_statement(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "INSERT INTO app_config (key, value, updated_at, updated_by) VALUES ($1, $2, now(), $3) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = EXCLUDED.updated_at, \
         updated_by = EXCLUDED.updated_by RETURNING updated_at",
        [PLANS_KEY.into(), value.into(), by.into()],
    ))
    .one(db)
    .await?
    .ok_or_else(|| ApiError::internal("app_config sem retorno"))?;
    Ok(saved.updated_at)
}

/// The limits of this person's plan.
pub(crate) async fn limits_of(db: &impl ConnectionTrait, user: &UserView) -> ApiResult<PlanLimits> {
    Ok(plans(db).await?.limits(user.plan))
}

/// What the voice rooms of this server allow: the plan of its owner.
pub(crate) async fn room_limits(
    db: &impl ConnectionTrait,
    server_id: Uuid,
) -> ApiResult<RoomLimits> {
    let owner = server::Entity::find_by_id(server_id)
        .one(db)
        .await?
        .ok_or_else(ApiError::missing)?
        .owner_id;
    // A server whose owner is gone follows the Free plan.
    let plan = user::Entity::find_by_id(owner)
        .one(db)
        .await?
        .map(|owner| plan_of(&owner))
        .unwrap_or_default();
    Ok(plans(db).await?.limits(plan).room())
}

/// Bytes for people: "500 MB", "5 GB", "1,5 GB".
pub(crate) fn format_bytes(bytes: u64) -> String {
    const UNITS: [(u64, &str); 3] = [
        (1024 * 1024 * 1024, "GB"),
        (1024 * 1024, "MB"),
        (1024, "KB"),
    ];
    for (size, unit) in UNITS {
        if bytes >= size {
            let tenths = (bytes * 10 + size / 2) / size;
            return if tenths.is_multiple_of(10) {
                format!("{} {unit}", tenths / 10)
            } else {
                format!("{},{} {unit}", tenths / 10, tenths % 10)
            };
        }
    }
    format!("{bytes} bytes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_plans_are_valid_and_match_the_product() {
        let plans = Plans::default();
        assert!(plans.validate().is_ok());
        assert_eq!(plans.free.storage_bytes, 524_288_000);
        assert_eq!(plans.pro.storage_bytes, 5_368_709_120);
        assert_eq!(
            plans.free.room(),
            RoomLimits {
                capacity: 10,
                screens: 2
            }
        );
        assert_eq!(
            plans.pro.room(),
            RoomLimits {
                capacity: 20,
                screens: 5
            }
        );
    }

    #[test]
    fn validation_rejects_values_out_of_range() {
        let base = Plans::default();
        let cases: [fn(&mut PlanLimits); 10] = [
            |l| l.screen_max_height = 480,
            |l| l.screen_max_height = 2160,
            |l| l.screen_max_fps = 120,
            |l| l.storage_bytes = 0,
            |l| l.storage_bytes = MAX_STORAGE_BYTES + 1,
            |l| l.room_capacity = 1,
            |l| l.room_capacity = 26,
            |l| l.room_screens = 0,
            |l| l.room_screens = l.room_capacity + 1,
            |l| l.storage_bytes = -1,
        ];
        for change in cases {
            let mut plans = base;
            change(&mut plans.pro);
            assert!(plans.validate().is_err(), "{:?}", plans.pro);
            let mut plans = base;
            change(&mut plans.free);
            assert!(plans.validate().is_err(), "{:?}", plans.free);
        }
        let mut edge = base;
        edge.pro.storage_bytes = MAX_STORAGE_BYTES;
        edge.pro.room_capacity = 25;
        edge.pro.room_screens = 25;
        edge.free.screen_max_height = 360;
        assert!(edge.validate().is_ok());
    }

    #[test]
    fn plans_parse_from_camel_case_and_refuse_unknown_fields() {
        let json = serde_json::to_value(Plans::default()).unwrap();
        assert_eq!(json["pro"]["screenMaxHeight"], 1080);
        assert_eq!(json["free"]["roomScreens"], 2);
        assert_eq!(
            serde_json::from_value::<Plans>(json.clone()).unwrap(),
            Plans::default()
        );
        let mut extra = json;
        extra["free"]["other"] = 1.into();
        assert!(serde_json::from_value::<Plans>(extra).is_err());
    }

    #[test]
    fn pro_is_active_until_its_end() {
        assert!(active(true, None));
        assert!(active(true, Some(Utc::now() + chrono::Duration::days(1))));
        assert!(!active(
            true,
            Some(Utc::now() - chrono::Duration::seconds(1))
        ));
        assert!(!active(false, None));
    }

    #[test]
    fn formats_sizes_for_people() {
        assert_eq!(format_bytes(524_288_000), "500 MB");
        assert_eq!(format_bytes(5_368_709_120), "5 GB");
        assert_eq!(format_bytes(1_610_612_736), "1,5 GB");
        assert_eq!(format_bytes(1024), "1 KB");
        assert_eq!(format_bytes(10), "10 bytes");
    }
}
