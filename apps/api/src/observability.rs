//! Logs and error reports. Errors logged with `tracing::error!` and panics go
//! to Sentry when `SENTRY_DSN` is set, with the warnings and messages that
//! came before them as a trail. Nothing is sent without it.

use sentry::integrations::tracing::{BreadcrumbLayer, ErrorLayer};
use std::{borrow::Cow, env, sync::Arc};
use tracing_subscriber::{
    filter::filter_fn, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter, Layer,
};

fn setting(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// Starts the logs and Sentry. Keep the guard until the process ends: it sends
/// the reports still waiting.
pub fn start(role: &str) -> Option<sentry::ClientInitGuard> {
    // Sentry's client and the rest of the API share this TLS provider.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let mut invalid = false;
    let guard = setting("SENTRY_DSN").and_then(|dsn| {
        let Ok(dsn) = dsn.parse::<sentry::types::Dsn>() else {
            invalid = true;
            return None;
        };
        let mut options = sentry::ClientOptions::default();
        options.dsn = Some(dsn);
        options.release =
            Some(Cow::Owned(setting("SENTRY_RELEASE").unwrap_or_else(|| {
                format!("noxxie-api@{}", env!("CARGO_PKG_VERSION"))
            })));
        options.environment = Some(Cow::Owned(
            setting("SENTRY_ENVIRONMENT").unwrap_or_else(|| "production".into()),
        ));
        // No addresses, cookies or request bodies: reports carry only what
        // the API logs, and what it logs is meant for operators.
        options.send_default_pii = false;
        options.before_send = Some(Arc::new(|mut event| {
            event.user = None;
            event.request = None;
            Some(event)
        }));
        let guard = sentry::init(options);
        sentry::configure_scope(|scope| scope.set_tag("role", role));
        Some(guard)
    });
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "noxxie_api=info,tower_http=info".into());
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_filter(filter))
        // Only our own messages: libraries may log what they send.
        .with(guard.as_ref().map(|_| {
            ErrorLayer::new().with_filter(filter_fn(|metadata| {
                metadata.target().starts_with("noxxie_api")
                    && *metadata.level() == tracing::Level::ERROR
            }))
        }))
        .with(guard.as_ref().map(|_| {
            BreadcrumbLayer::new().with_filter(filter_fn(|metadata| {
                metadata.target().starts_with("noxxie_api")
                    && (*metadata.level() == tracing::Level::WARN
                        || *metadata.level() == tracing::Level::INFO)
            }))
        }))
        .init();
    match (&guard, invalid) {
        (Some(_), _) => tracing::info!("Erros enviados ao Sentry"),
        (None, true) => tracing::error!("SENTRY_DSN inválido: erros só no log"),
        (None, false) => {
            tracing::info!("Sentry desativado: defina SENTRY_DSN para receber os erros")
        }
    }
    guard
}
