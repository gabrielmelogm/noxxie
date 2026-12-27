//! The admin tab: the limits of each plan and the price of Pro (remote
//! configuration, see [`crate::plans`]) and who has the Pro plan. Only the accounts whose e-mail
//! address is in `ADMIN_EMAILS` may use it.

use super::*;
use crate::plans::{self, PlanName, Plans, Pricing};
use axum::extract::Query;
use chrono::DateTime;
use sea_orm::{sea_query::Expr, QuerySelect};
use serde_json::json;

/// Results of a search for people.
const SEARCH_LIMIT: u64 = 20;
/// People listed as Pro without a search.
const PRO_LIST_LIMIT: u64 = 100;
/// Longest note about a Pro grant.
const MAX_REASON: usize = 200;
/// Furthest end date of a Pro grant.
const MAX_GRANT: Duration = Duration::days(3653);

pub(crate) fn require_admin(state: &AppState, user: &UserView) -> ApiResult<()> {
    if !state.is_admin(&user.email) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Apenas administradores podem fazer isso.".into(),
        ));
    }
    Ok(())
}

#[derive(Serialize)]
pub(crate) struct ConfigView {
    plans: Plans,
    pricing: Pricing,
}

/// The plans, their limits and the price of Pro, for every signed-in app
/// (the Pro labels on the options the person's plan does not reach, the
/// subscription screens).
/// `GET /config` for the apps and the public `GET /plans` for the site: the
/// limits and the price hold nothing private.
pub(crate) async fn config(State(state): State<AppState>) -> ApiResult<Json<ConfigView>> {
    Ok(Json(ConfigView {
        plans: plans::plans(&state.db).await?,
        pricing: plans::load_pricing(&state.db).await?.0,
    }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AdminConfigView {
    plans: Plans,
    pricing: Pricing,
    /// When an admin last saved the plans or the price, the latest of the
    /// two; null while the defaults apply.
    updated_at: Option<DateTime<Utc>>,
}

impl AdminConfigView {
    async fn load(state: &AppState) -> ApiResult<Self> {
        let (plans, plans_at) = plans::load(&state.db).await?;
        let (pricing, pricing_at) = plans::load_pricing(&state.db).await?;
        Ok(Self {
            plans,
            pricing,
            updated_at: plans_at.max(pricing_at),
        })
    }
}

pub(crate) async fn get_config(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
) -> ApiResult<Json<AdminConfigView>> {
    require_admin(&state, &user)?;
    Ok(Json(AdminConfigView::load(&state).await?))
}

/// Saves the limits of both plans; every open app reloads them.
pub(crate) async fn save_plans(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Json(input): Json<Plans>,
) -> ApiResult<Json<AdminConfigView>> {
    require_admin(&state, &user)?;
    input.validate()?;
    plans::save(&state.db, &input, user.id).await?;
    tracing::info!(admin = %user.id, "Limites dos planos atualizados");
    state
        .realtime
        .publish_all(json!({ "type": "config.updated" }));
    Ok(Json(AdminConfigView::load(&state).await?))
}

/// Saves the price of the Pro plan; every open app reloads it.
pub(crate) async fn save_pricing(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Json(input): Json<Pricing>,
) -> ApiResult<Json<AdminConfigView>> {
    require_admin(&state, &user)?;
    input.validate()?;
    plans::save_pricing(&state.db, &input, user.id).await?;
    tracing::info!(admin = %user.id, "Preço do plano Pro atualizado");
    state
        .realtime
        .publish_all(json!({ "type": "config.updated" }));
    Ok(Json(AdminConfigView::load(&state).await?))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProUser {
    id: Uuid,
    name: String,
    avatar: Option<String>,
    /// The plan in effect, counting the end date.
    plan: PlanName,
    /// The stored grant, even past its end date.
    pro: bool,
    pro_until: Option<DateTime<Utc>>,
    /// When the plan was granted; null without it.
    pro_since: Option<DateTime<Utc>>,
    /// `beta` or `admin`; null without the plan.
    pro_source: Option<plans::ProSource>,
    /// The admin's note about the grant.
    pro_reason: Option<String>,
    created_at: DateTime<Utc>,
}

impl From<user::Model> for ProUser {
    fn from(user: user::Model) -> Self {
        Self {
            plan: plans::plan_of(&user),
            id: user.id,
            name: user.name,
            avatar: user.avatar_url,
            pro: user.pro,
            pro_until: user.pro_until,
            pro_since: user.pro_since,
            pro_source: plans::ProSource::from_stored(user.pro_source.as_deref()),
            pro_reason: user.pro_reason,
            created_at: user.created_at,
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct UsersQuery {
    q: Option<String>,
    /// Only who has Pro from this source.
    source: Option<plans::ProSource>,
}

/// `%` and `_` stand for themselves in a search, not for wildcards.
fn like_pattern(query: &str) -> String {
    let mut pattern = String::from("%");
    for c in query.chars() {
        if matches!(c, '\\' | '%' | '_') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

/// Finds people by part of the name or by the whole e-mail address; without a
/// search, lists who has Pro. The answer never has e-mail addresses, and part
/// of one finds nothing: the search can't be used to discover them.
pub(crate) async fn users(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Query(input): Query<UsersQuery>,
) -> ApiResult<Json<Vec<ProUser>>> {
    require_admin(&state, &user)?;
    let source = |query: sea_orm::Select<user::Entity>| match input.source {
        None => query,
        Some(source) => query
            .filter(user::Column::Pro.eq(true))
            .filter(user::Column::ProSource.eq(source.as_str())),
    };
    let rows = match input.q.as_deref().map(str::trim) {
        Some(query) if !query.is_empty() => {
            if query.chars().count() > 100 {
                return Err(ApiError::bad("A busca deve ter até 100 caracteres."));
            }
            source(user::Entity::find())
                .filter(Expr::cust_with_values(
                    "(name ILIKE $1 OR lower(email) = lower($2))",
                    [like_pattern(query), query.to_owned()],
                ))
                .order_by_asc(user::Column::Name)
                .order_by_asc(user::Column::Id)
                .limit(SEARCH_LIMIT)
                .all(&state.db)
                .await?
        }
        _ => {
            source(user::Entity::find())
                .filter(user::Column::Pro.eq(true))
                .order_by_asc(user::Column::Name)
                .order_by_asc(user::Column::Id)
                .limit(PRO_LIST_LIMIT)
                .all(&state.db)
                .await?
        }
    };
    Ok(Json(rows.into_iter().map(ProUser::from).collect()))
}

#[derive(Deserialize)]
pub(crate) struct GrantInput {
    /// When the plan ends; null for no end date.
    until: Option<DateTime<Utc>>,
    /// Why, for the other admins. Left out, a renewal keeps the note there
    /// was; null or empty erases it.
    #[serde(default, deserialize_with = "profile::present")]
    reason: Option<Option<String>>,
}

fn grant_reason(value: &str) -> ApiResult<Option<String>> {
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if value.chars().count() > MAX_REASON || value.chars().any(char::is_control) {
        return Err(ApiError::bad("O motivo deve ter até 200 caracteres."));
    }
    Ok((!value.is_empty()).then_some(value))
}

pub(crate) async fn grant_pro(
    State(state): State<AppState>,
    Extension(admin): Extension<UserView>,
    Path(id): Path<Uuid>,
    Json(input): Json<GrantInput>,
) -> ApiResult<Json<ProUser>> {
    require_admin(&state, &admin)?;
    if let Some(until) = input.until {
        let now = Utc::now();
        if until <= now || until > now + MAX_GRANT {
            return Err(ApiError::bad(
                "A validade deve estar no futuro e em até 10 anos.",
            ));
        }
    }
    let reason = match input.reason {
        None => None,
        Some(reason) => Some(grant_reason(reason.as_deref().unwrap_or_default())?),
    };
    let source = Some(plans::ProSource::Admin);
    let user = set_pro(&state, id, source, input.until, reason)
        .await?
        .into();
    tracing::info!(admin = %admin.id, user = %id, until = ?input.until, "Plano Pro concedido");
    Ok(Json(user))
}

/// "Experimente grátis": while the app is in beta (`pricing.betaFree`) anyone
/// may turn the Pro plan on for themselves, with no end date.
pub(crate) async fn start_trial(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
) -> ApiResult<Json<OwnUserView>> {
    if user.plan == PlanName::Pro {
        return Ok(Json(OwnUserView::load(&state, user).await?));
    }
    let (pricing, _) = plans::load_pricing(&state.db).await?;
    if !pricing.beta_free {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "O Pro grátis da versão beta terminou.".into(),
        ));
    }
    let row = set_pro(
        &state,
        user.id,
        Some(plans::ProSource::Beta),
        None,
        Some(None),
    )
    .await?;
    tracing::info!(user = %user.id, "Plano Pro grátis do beta ativado");
    Ok(Json(OwnUserView::load(&state, row.into()).await?))
}

pub(crate) async fn revoke_pro(
    State(state): State<AppState>,
    Extension(admin): Extension<UserView>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ProUser>> {
    require_admin(&state, &admin)?;
    let user = set_pro(&state, id, None, None, Some(None)).await?.into();
    tracing::info!(admin = %admin.id, user = %id, "Plano Pro retirado");
    Ok(Json(user))
}

/// Stores the grant and tells the person's apps (their limits change) and
/// their servers (the badge may appear or go away).
/// `source` is how the plan comes (`None` takes it away); `reason` is the
/// admin's note (`None` keeps the one of the current grant).
pub(crate) async fn set_pro(
    state: &AppState,
    id: Uuid,
    source: Option<plans::ProSource>,
    until: Option<DateTime<Utc>>,
    reason: Option<Option<String>>,
) -> ApiResult<user::Model> {
    let pro = source.is_some();
    let Some(current) = user::Entity::find_by_id(id).one(&state.db).await? else {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "Usuário não encontrado.".into(),
        ));
    };
    // A renewal keeps the date the plan started; a new grant starts now.
    let since = match (pro, plans::plan_of(&current)) {
        (false, _) => None,
        (true, PlanName::Pro) => current.pro_since.or_else(|| Some(Utc::now())),
        (true, PlanName::Free) => Some(Utc::now()),
    };
    let row = user::ActiveModel {
        id: Set(id),
        pro: Set(pro),
        pro_until: Set(until),
        pro_since: Set(since),
        pro_source: Set(source.map(|s| s.as_str().to_owned())),
        pro_reason: Set(reason.unwrap_or(current.pro_reason)),
        ..Default::default()
    }
    .update(&state.db)
    .await?;
    state.realtime.publish_users(
        &std::collections::HashSet::from([id]),
        json!({ "type": "plan.updated" }),
    );
    profile::broadcast(state, &UserView::from(row.clone())).await?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_escapes_wildcards() {
        assert_eq!(like_pattern("ana"), "%ana%");
        assert_eq!(like_pattern("50%_a\\b"), "%50\\%\\_a\\\\b%");
    }

    #[test]
    fn grant_reasons_are_one_short_line() {
        let reason = |text: &str| grant_reason(text).ok().unwrap();
        assert_eq!(
            reason(" Ajudou \n no  beta "),
            Some("Ajudou no beta".into())
        );
        assert_eq!(reason("  "), None);
        assert!(grant_reason(&"ç".repeat(200)).is_ok());
        assert!(grant_reason(&"ç".repeat(201)).is_err());
        assert!(grant_reason("a\0b").is_err());
    }
}
