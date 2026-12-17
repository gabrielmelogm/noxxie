//! `/.well-known/assetlinks.json`: tells Android that links to this site
//! (invites) may open in the noxxie app, if it is signed with one of these
//! certificates. Android fetches it when the app is installed.

use super::*;
use serde_json::{json, Value};

/// The Android app's package name.
const PACKAGE: &str = "dev.noxxie.android";

/// The file's content for these SHA-256 certificate fingerprints
/// (`AA:BB:...`, separated by commas); none if any is malformed.
pub fn statements(fingerprints: &str) -> Option<Value> {
    let fingerprints: Vec<String> = fingerprints
        .split(',')
        .map(|text| text.trim().to_ascii_uppercase())
        .filter(|text| !text.is_empty())
        .collect();
    let valid = |text: &String| {
        let parts: Vec<_> = text.split(':').collect();
        parts.len() == 32
            && parts
                .iter()
                .all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    (!fingerprints.is_empty() && fingerprints.iter().all(valid)).then(|| {
        json!([{
            "relation": ["delegate_permission/common.handle_all_urls"],
            "target": {
                "namespace": "android_app",
                "package_name": PACKAGE,
                "sha256_cert_fingerprints": fingerprints,
            }
        }])
    })
}

/// Without the setting it is a 404, not the web client's page.
pub(crate) async fn serve(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    match &state.app_links {
        Some(statements) => Ok(Json(statements.as_ref().clone())),
        None => Err(ApiError(
            StatusCode::NOT_FOUND,
            "Página não encontrada.".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_valid_fingerprints() {
        let print = ["ab"; 32].join(":");
        let made = statements(&format!("{print}, {print},")).unwrap();
        assert_eq!(made[0]["target"]["package_name"], PACKAGE);
        let listed = &made[0]["target"]["sha256_cert_fingerprints"];
        assert_eq!(listed.as_array().unwrap().len(), 2);
        assert_eq!(listed[0], print.to_uppercase());
        for bad in [
            "",
            "ab:cd",
            &print.replace("ab", "zz"),
            &format!("{print},x"),
        ] {
            assert!(statements(bad).is_none(), "{bad}");
        }
    }
}
