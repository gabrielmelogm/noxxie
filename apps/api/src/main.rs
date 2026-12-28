use noxxie_api::{
    app_links,
    apple::{Apple, AppleConfig},
    bucket_plan::BucketPlan,
    discord::DiscordConfig,
    fcm::{Fcm, FcmConfig},
    google::GoogleConfig,
    klipy::KlipyConfig,
    migration::Migrator,
    push::{Apns, ApnsConfig},
    router,
    storage::BucketConfig,
    turn::CloudflareTurnConfig,
    AppState,
};
use sea_orm::{ConnectOptions, Database};
use sea_orm_migration::MigratorTrait;
use std::{env, path::PathBuf, time::Duration};
use tower_http::services::{ServeDir, ServeFile};

type Failure = Box<dyn std::error::Error>;

/// What this process does. In production the API runs several instances, one
/// `worker` talks to Discord and `migrate` runs once before each deploy; for
/// development a single process does it all.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    /// `noxxie-api`: everything, with the migrations.
    All,
    /// `noxxie-api serve`: requests and realtime.
    Serve,
    /// `noxxie-api worker`: the Discord gateway and imports; exactly one.
    Worker,
    /// `noxxie-api migrate`: updates the database and exits.
    Migrate,
}

fn main() -> Result<(), Failure> {
    dotenvy::dotenv().ok();
    let (role, name) = match env::args().nth(1).as_deref() {
        None => (Role::All, "all"),
        Some("serve") => (Role::Serve, "serve"),
        Some("worker") => (Role::Worker, "worker"),
        Some("migrate") => (Role::Migrate, "migrate"),
        Some("healthcheck") => return healthcheck(),
        Some(other) => {
            return Err(format!(
                "Comando desconhecido: {other}. Use serve, worker, migrate ou healthcheck."
            )
            .into())
        }
    };
    // Before the runtime, so every thread reports through it.
    let _sentry = noxxie_api::observability::start(name);
    let result = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run(role));
    if let Err(error) = &result {
        tracing::error!(%error, "A API não pôde continuar");
    }
    result
}

/// `noxxie-api healthcheck`: asks the instance in this container whether it is
/// ready (the image has no curl).
fn healthcheck() -> Result<(), Failure> {
    use std::io::{Read, Write};
    let bind = env::var("API_BIND").unwrap_or_else(|_| "127.0.0.1:3001".into());
    let port = bind.rsplit(':').next().unwrap_or("3001");
    let limit = Some(Duration::from_secs(3));
    let mut stream = std::net::TcpStream::connect(format!("127.0.0.1:{port}"))?;
    stream.set_read_timeout(limit)?;
    stream.set_write_timeout(limit)?;
    stream
        .write_all(b"GET /api/health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut status = [0; 12];
    stream.read_exact(&mut status)?;
    match status.ends_with(b"200") {
        true => Ok(()),
        false => Err("a API não está pronta".into()),
    }
}

async fn run(role: Role) -> Result<(), Failure> {
    let database_url = env::var("DATABASE_URL").map_err(|_| {
        "DATABASE_URL não está definida. Copie .env.example para .env na raiz do projeto."
    })?;
    let mut options = ConnectOptions::new(database_url);
    options
        .max_connections(10)
        .connect_timeout(Duration::from_secs(10))
        .sqlx_logging(false);
    let db = Database::connect(options).await.map_err(|error| {
        format!(
            "Não foi possível conectar ao PostgreSQL ({error}). \
             Inicie o banco com `npm run db:up` e confira se DATABASE_URL e \
             POSTGRES_PORT no .env apontam para a mesma porta."
        )
    })?;
    if matches!(role, Role::All | Role::Migrate) {
        Migrator::up(&db, None).await.map_err(|error| {
            format!("Conectou ao PostgreSQL, mas não foi possível aplicar as migrações: {error}")
        })?;
    }
    if role == Role::Migrate {
        tracing::info!("Migrações aplicadas");
        return Ok(());
    }
    let web_url = env::var("PUBLIC_WEB_URL").unwrap_or_else(|_| "http://localhost:3001".into());
    let url = axum::http::Uri::try_from(&web_url)?;
    if !matches!(url.scheme_str(), Some("http" | "https"))
        || url.authority().is_none()
        || url.path() != "/"
        || url.query().is_some()
    {
        return Err("PUBLIC_WEB_URL deve ser uma origem HTTP(S), sem caminho ou query.".into());
    }
    let web_url = web_url.trim_end_matches('/').to_owned();
    let configured = env::var("CORS_ORIGINS")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "http://localhost:1420,http://127.0.0.1:1420,https://tauri.localhost,http://tauri.localhost,tauri://localhost".into());
    // The public web origin always serves the bundled client, so it must be
    // accepted by CORS and by the realtime WebSocket origin check.
    let origins: Vec<axum::http::HeaderValue> = std::iter::once(web_url.as_str())
        .chain(configured.split(','))
        .map(|s| s.trim().trim_end_matches('/'))
        .filter(|s| !s.is_empty())
        .map(str::parse)
        .collect::<Result<_, _>>()?;
    let dist = PathBuf::from(env::var("WEB_DIST").unwrap_or_else(|_| "apps/desktop/dist".into()));
    let google = GoogleConfig::from_env();
    if google.desktop.is_none() && google.web.is_none() {
        tracing::warn!(
            "Login com Google desativado: defina GOOGLE_DESKTOP_CLIENT_ID/SECRET e GOOGLE_WEB_CLIENT_ID/SECRET."
        );
    }
    let mut state = AppState::new(db, web_url, google)
        .with_stored_secrets()
        .await
        .map_err(|error| format!("Não foi possível ler os segredos da API no banco: {error}"))?;
    match env::var("REDIS_URL") {
        Ok(url) if !url.trim().is_empty() => state = state.with_redis(url.trim()).await?,
        _ if matches!(role, Role::Serve | Role::Worker) => {
            return Err(
                "REDIS_URL não está definida: serve e worker precisam dela para trabalhar juntos."
                    .into(),
            )
        }
        _ => {}
    }
    state = state
        .with_rate_limits()
        .with_uploads(env::var("UPLOADS_DIR").unwrap_or_else(|_| "data/uploads".into()));
    match DiscordConfig::from_env() {
        Some(config) => {
            // Discord only accepts redirects registered exactly as sent.
            tracing::info!(
                redirect = %format!("{}{}", state.web_url, noxxie_api::discord::CALLBACK_PATH),
                "Integração com o Discord ativa: cadastre este redirect em OAuth2 > Redirects no Developer Portal"
            );
            state = state.with_discord(config);
            if role != Role::Serve {
                noxxie_api::discord::spawn(&state);
            }
        }
        None => tracing::warn!(
            "Integração com o Discord desativada: defina DISCORD_CLIENT_ID, DISCORD_CLIENT_SECRET e DISCORD_BOT_TOKEN."
        ),
    }
    match CloudflareTurnConfig::from_env() {
        Some(config) => {
            tracing::info!("TURN da Cloudflare ativo para chamadas de voz");
            state = state.with_cloudflare_turn(config);
        }
        None if env::var("TURN_URLS").is_ok_and(|urls| !urls.trim().is_empty()) => {}
        None => tracing::warn!(
            "Nenhum TURN configurado: a voz só conecta quando os participantes alcançam um ao outro direto. \
             Defina CLOUDFLARE_TURN_KEY_ID/CLOUDFLARE_TURN_API_TOKEN ou TURN_URLS/TURN_SECRET."
        ),
    }
    match BucketConfig::from_env() {
        Some(config) => {
            tracing::info!(bucket = %config.bucket, "Arquivos dos chats no bucket S3");
            state = state.with_bucket(config);
            match BucketPlan::from_env() {
                Some(plan) => state = state.with_bucket_plan(plan),
                None => tracing::warn!(
                    "O painel não mostra o tamanho do bucket: defina LIGHTSAIL_ACCESS_KEY_ID e LIGHTSAIL_SECRET_ACCESS_KEY."
                ),
            }
        }
        None => tracing::warn!(
            "Arquivos dos chats no disco da API: defina FILES_BUCKET, FILES_REGION, FILES_ACCESS_KEY_ID e FILES_SECRET_ACCESS_KEY para usar o bucket."
        ),
    }
    match KlipyConfig::from_env() {
        Some(config) => {
            tracing::info!("GIFs do Klipy ativos");
            state = state.with_klipy(config);
        }
        None => tracing::warn!("GIFs desativados: defina KLIPY_TOKEN com a chave da API do Klipy."),
    }
    match ApnsConfig::from_env().map(Apns::new) {
        Some(Ok(apns)) => {
            tracing::info!("Notificações push do iPhone ativas (APNs)");
            state = state.with_apns(apns);
        }
        // A bad key must not take the API down: only the pushes stop.
        Some(Err(error)) => tracing::error!(error, "Notificações push do iPhone desativadas"),
        None => tracing::warn!(
            "Notificações push do iPhone desativadas: defina APNS_KEY_ID, APNS_TEAM_ID e APNS_KEY (ou APNS_KEY_PATH) com a chave .p8 do APNs."
        ),
    }
    match AppleConfig::from_env().map(Apple::new) {
        Some(Ok(apple)) => {
            tracing::info!("Login com a Apple ativo");
            state = state.with_apple(apple);
        }
        // A bad key must not take the API down: only this login stops.
        Some(Err(error)) => tracing::error!(error, "Login com a Apple desativado"),
        None => tracing::warn!(
            "Login com a Apple desativado: defina APPLE_TEAM_ID, APPLE_KEY_ID e APPLE_KEY."
        ),
    }
    match FcmConfig::from_env().map(Fcm::new) {
        Some(Ok(fcm)) => {
            tracing::info!("Notificações push do Android ativas (Firebase)");
            state = state.with_fcm(fcm);
        }
        Some(Err(error)) => tracing::error!(error, "Notificações push do Android desativadas"),
        None => tracing::warn!(
            "Notificações push do Android desativadas: defina FCM_SERVICE_ACCOUNT (ou FCM_SERVICE_ACCOUNT_PATH), FCM_APP_ID e FCM_API_KEY com os dados do projeto no Firebase."
        ),
    }
    match env::var("ANDROID_CERT_SHA256") {
        Ok(list) if !list.trim().is_empty() => match app_links::statements(&list) {
            Some(statements) => state = state.with_app_links(statements),
            None => tracing::error!(
                "ANDROID_CERT_SHA256 inválido: use as impressões SHA-256 (AA:BB:...) separadas por vírgula"
            ),
        },
        _ => {}
    }
    match env::var("RELEASE_NOTIFY_TOKEN") {
        Ok(token) if !token.trim().is_empty() => {
            tracing::info!("Aviso de nova versão do app ativo em /api/releases/notify");
            state = state.with_release_token(token);
        }
        _ => tracing::warn!(
            "Aviso de nova versão desativado: defina RELEASE_NOTIFY_TOKEN (o mesmo secret do workflow desktop.yml)."
        ),
    }
    match env::var("ADMIN_EMAILS") {
        Ok(emails) if !emails.trim().is_empty() => {
            state = state.with_admins(&emails);
            tracing::info!("Aba de administração ativa para os e-mails de ADMIN_EMAILS");
        }
        _ => tracing::warn!(
            "Aba de administração desativada: defina ADMIN_EMAILS com os e-mails dos administradores, separados por vírgula."
        ),
    }
    // Off until every published app has the acceptance screen.
    if env::var("REQUIRE_TERMS").is_ok_and(|value| value.trim().eq_ignore_ascii_case("true")) {
        state = state.with_required_terms();
        tracing::info!("Criar conteúdo exige o aceite dos termos (REQUIRE_TERMS)");
    }
    if role != Role::Serve {
        noxxie_api::link_preview::spawn_cleanup(&state);
    }
    // Kept to close the realtime connections on shutdown.
    let shutdown_state = state.clone();
    let app = match role {
        Role::Worker => noxxie_api::worker_router(state),
        _ => router(state, origins).fallback_service(
            ServeDir::new(&dist).not_found_service(ServeFile::new(dist.join("index.html"))),
        ),
    };
    let flush_state = shutdown_state.clone();
    let listener = tokio::net::TcpListener::bind(
        env::var("API_BIND").unwrap_or_else(|_| "127.0.0.1:3001".into()),
    )
    .await?;
    tracing::info!(address = %listener.local_addr()?, "noxxie API iniciada");
    // The peer address tells the request limits whether to trust X-Forwarded-For.
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        tracing::info!("Encerrando: fechando as conexões em tempo real");
        // The apps reconnect to the next process right away (the deploy
        // already points Caddy at it); then the HTTP requests in flight end.
        shutdown_state
            .shutdown_realtime(Duration::from_secs(5))
            .await;
    })
    .await?;
    // What the last requests announced still has to reach the other instances.
    flush_state.flush().await;
    tracing::info!("noxxie API encerrada");
    Ok(())
}

/// SIGTERM (`docker stop`, the deploy) or Ctrl+C. The API runs as PID 1 in
/// its container, where a signal without a handler is ignored: without this,
/// `docker stop` waits for its timeout and kills the process.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::warn!(%error, "Não foi possível ouvir o SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}
