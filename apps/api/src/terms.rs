//! Acceptance of the terms of service, kept in the account so that accepting on
//! one device counts on all of them.
//!
//! The apps show the acceptance screen while `termsPending` is true. With
//! `REQUIRE_TERMS=true` the API also refuses to create content until then;
//! turn it on only when every published app has the screen, or people on the
//! older ones are left without a way to write.

use super::*;
use axum::extract::MatchedPath;

/// The version in force: the date on the site (`TERMS_UPDATED` in
/// `apps/website/src/i18n/dictionaries/terms.tsx`). Changing it asks everyone
/// to accept again; keep it when the change is only of wording.
pub(crate) const VERSION: &str = "2026-12-22";

#[derive(Deserialize)]
pub(crate) struct AcceptInput {
    /// The version the person read.
    version: String,
}

/// Records that the signed-in person accepted the terms.
pub(crate) async fn accept(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    Json(input): Json<AcceptInput>,
) -> ApiResult<Json<OwnUserView>> {
    if input.version != VERSION {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Os termos mudaram. Abra a versão atual e aceite de novo.".into(),
        ));
    }
    let mut row = user::Entity::find_by_id(user.id)
        .one(&state.db)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    // Accepting again keeps the first date.
    if row.terms_version.as_deref() != Some(VERSION) {
        row = user::ActiveModel {
            id: Set(row.id),
            terms_version: Set(Some(VERSION.into())),
            terms_accepted_at: Set(Some(Utc::now())),
            ..Default::default()
        }
        .update(&state.db)
        .await?;
    }
    Ok(Json(OwnUserView::load(&state, row.into()).await?))
}

/// Routes that create or change what other people see. Reading, leaving,
/// deleting and exporting never wait for the terms.
fn creates_content(method: &Method, path: &str) -> bool {
    let path = path.strip_prefix("/api").unwrap_or(path);
    matches!(
        (method.as_str(), path),
        (
            "POST",
            "/servers"
                | "/servers/{id}/channels"
                | "/servers/{id}/invites"
                | "/servers/{id}/roles"
                | "/servers/{id}/discord/imports"
                | "/discord/guilds/{guild}/import"
                | "/invites/{code}/join"
                | "/channels/{id}/messages"
                | "/channels/{id}/messages/{message}/forward"
                | "/files"
                | "/dms"
                | "/friends/requests"
                | "/friends/requests/{id}/accept"
        ) | (
            "PATCH",
            "/me"
                | "/servers/{id}"
                | "/servers/{id}/roles/{role}"
                | "/channels/{id}"
                | "/channels/{id}/messages/{message}"
        ) | (
            "PUT",
            "/channels/{id}/messages/{message}/reactions/{emoji}"
                | "/channels/{id}/messages/{message}/pin"
        )
    )
}

/// With `REQUIRE_TERMS`, answers 403 with the code `terms_required`, which
/// tells the apps to show the acceptance screen.
pub(crate) async fn require(
    State(state): State<AppState>,
    Extension(user): Extension<UserView>,
    path: MatchedPath,
    request: Request,
    next: Next,
) -> Response {
    if state.require_terms
        && user.terms_pending()
        && creates_content(request.method(), path.as_str())
    {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": "Aceite os Termos de Serviço para continuar.",
                "code": "terms_required",
            })),
        )
            .into_response();
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_creating_waits_for_the_terms() {
        for (method, path) in [
            (Method::POST, "/api/channels/{id}/messages"),
            (
                Method::POST,
                "/api/channels/{id}/messages/{message}/forward",
            ),
            (Method::POST, "/api/files"),
            (Method::PATCH, "/api/me"),
        ] {
            assert!(creates_content(&method, path), "{method} {path}");
        }
        for (method, path) in [
            (Method::GET, "/api/channels/{id}/messages"),
            (Method::POST, "/api/me/terms"),
            (Method::POST, "/api/auth/logout"),
            (Method::DELETE, "/api/me"),
            (Method::GET, "/api/me/export"),
            (Method::DELETE, "/api/channels/{id}/messages/{message}"),
            (Method::POST, "/api/servers/{id}/leave"),
        ] {
            assert!(!creates_content(&method, path), "{method} {path}");
        }
    }
}
