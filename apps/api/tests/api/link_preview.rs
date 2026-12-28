use super::*;
use axum::{
    extract::Request as Incoming,
    response::{IntoResponse, Redirect, Response},
};
use noxxie_api::link_preview::{clean, LinkPreviews};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

const VIDEO: &str = "dQw4w9WgXcQ";

/// Every host the fake web answers for; other names are checked as usual.
const HOSTS: &[&str] = &[
    "noticias.example",
    "lento.example",
    "interno.example",
    "voltas.example",
    "www.youtube.com",
    "i.ytimg.com",
    "publish.twitter.com",
    "x.com",
    "www.instagram.com",
];

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(width, height)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

fn page(html: &str) -> Response {
    (
        [("content-type", "text/html; charset=utf-8")],
        html.to_owned(),
    )
        .into_response()
}

fn picture(width: u32, height: u32) -> Response {
    ([("content-type", "image/png")], png(width, height)).into_response()
}

async fn answer(request: Incoming) -> Response {
    let host = request.headers()["host"].to_str().unwrap().to_owned();
    let path = request.uri().path().to_owned();
    match (host.as_str(), path.as_str()) {
        ("noticias.example", "/favicon.ico" | "/capa.png") => picture(1200, 630),
        ("noticias.example", "/sem-titulo") => page("<p>nada</p>"),
        ("noticias.example", "/ofensa") => page("<title>boiola</title>"),
        ("noticias.example", "/movida") => Redirect::to("/materia").into_response(),
        ("noticias.example", _) => page(
            r#"<head><title>x</title>
            <meta property="og:title" content="Not&iacute;cia &amp; tal">
            <meta property="og:description" content="Um resumo">
            <meta property="og:image" content="/capa.png">
            <meta property="article:published_time" content="2026-12-20T09:00:00-03:00"></head>"#,
        ),
        ("lento.example", _) => {
            tokio::time::sleep(std::time::Duration::from_secs(20)).await;
            page("<title>tarde</title>")
        }
        // The API must not follow these.
        ("interno.example", "/ip") => Redirect::to("http://169.254.169.254/").into_response(),
        ("interno.example", "/nome") => Redirect::to("http://localhost/").into_response(),
        ("interno.example", "/porta") => {
            Redirect::to("http://noticias.example:8080/").into_response()
        }
        ("voltas.example", _) => Redirect::to("/outra").into_response(),
        ("www.youtube.com", "/oembed") => Json(json!({
            "title": "Um vídeo", "author_name": "Canal", "author_url": "https://www.youtube.com/@canal",
            "thumbnail_url": "https://i.ytimg.com/vi/x/hqdefault.jpg"
        }))
        .into_response(),
        ("www.youtube.com", "/watch") => page(
            r#"<meta property="og:description" content="Sobre o vídeo">
            <meta itemprop="duration" content="PT3M34S">"#,
        ),
        ("i.ytimg.com", _) if path.ends_with("/hqdefault.jpg") => picture(480, 360),
        ("publish.twitter.com", _) => Json(json!({
            "author_name": "Ana", "author_url": "https://x.com/ana",
            "html": "<blockquote><p lang=\"pt\">Olá <a href=\"#\">@bia</a></p>&mdash; Ana (@ana) <a href=\"#\">March 21, 2006</a></blockquote>"
        }))
        .into_response(),
        // The sign-in page servers usually get.
        ("www.instagram.com", _) => page("<title>Instagram</title>"),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

struct Setup {
    db: sea_orm::DatabaseConnection,
    state: AppState,
    app: Router,
    uploads: std::path::PathBuf,
    /// Requests the fake web received.
    hits: Arc<AtomicUsize>,
    /// Makes each test's links its own: answers are kept in the database.
    tag: String,
    admin: String,
}

impl Setup {
    async fn new() -> Self {
        let db =
            Database::connect(std::env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL"))
                .await
                .unwrap();
        Migrator::up(&db, None).await.unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let counter = hits.clone();
        tokio::spawn(async move {
            let web = Router::new().fallback(move |request: Incoming| {
                counter.fetch_add(1, Ordering::SeqCst);
                answer(request)
            });
            axum::serve(listener, web).await.unwrap();
        });
        let tag = Uuid::new_v4().simple().to_string();
        let uploads = std::env::temp_dir().join(format!("noxxie-test-{tag}"));
        let email = format!("adm-{tag}@example.com");
        let hosts = HOSTS.iter().map(|host| ((*host).to_owned(), address));
        let state = AppState::new(
            db.clone(),
            "https://noxxie.example".into(),
            fake_google().await,
        )
        .with_uploads(uploads.clone())
        .with_admins(&email)
        .with_link_previews(LinkPreviews::with_hosts(hosts.collect()));
        let app = router(state.clone(), vec![]);
        let code = google_code(&format!("adm-{tag}"), &email, "Chefe", true);
        let admin = google_desktop(&app, &code).await.1["token"]
            .as_str()
            .unwrap()
            .to_owned();
        Self {
            db,
            state,
            app,
            uploads,
            hits,
            tag,
            admin,
        }
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    fn stored(&self) -> usize {
        std::fs::read_dir(&self.uploads).map_or(0, |dir| dir.count())
    }

    fn link(&self, path: &str) -> String {
        format!("https://noticias.example/{path}?t={}", self.tag)
    }

    async fn draft(&self, url: &str) -> (StatusCode, Value) {
        let query = reqwest_query(url);
        call(
            &self.app,
            "GET",
            &format!("/link-preview?url={query}"),
            Some(&self.admin),
            None,
        )
        .await
    }

    /// A server of `owner` with a text channel: the channel, the invite and
    /// the server.
    async fn channel(&self, owner: &str) -> (String, String, String) {
        let created = call(
            &self.app,
            "POST",
            "/servers",
            Some(owner),
            Some(json!({ "name": "Clube" })),
        )
        .await
        .1;
        let server = created["server"]["id"].as_str().unwrap();
        let channel = call(
            &self.app,
            "POST",
            &format!("/servers/{server}/channels"),
            Some(owner),
            Some(json!({ "name": "geral" })),
        )
        .await
        .1;
        (
            channel["id"].as_str().unwrap().to_owned(),
            created["code"].as_str().unwrap().to_owned(),
            server.to_owned(),
        )
    }

    async fn send(&self, token: &str, channel: &str, mut body: Value) -> (StatusCode, Value) {
        body["clientId"] = json!(Uuid::new_v4());
        let path = format!("/channels/{channel}/messages");
        call(&self.app, "POST", &path, Some(token), Some(body)).await
    }

    async fn message(&self, token: &str, channel: &str, id: &Value) -> Value {
        let path = format!("/channels/{channel}/messages");
        let page = call(&self.app, "GET", &path, Some(token), None).await.1;
        page["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == *id)
            .unwrap()
            .clone()
    }

    /// The message once its preview is ready.
    async fn ready(&self, token: &str, channel: &str, id: &Value) -> Value {
        for _ in 0..100 {
            let message = self.message(token, channel, id).await;
            if message["linkPreview"]["kind"] != "loading" {
                return message;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("the preview never came");
    }
}

/// Encodes everything but letters and digits.
fn reqwest_query(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b.is_ascii_alphanumeric() {
            true => (b as char).to_string(),
            false => format!("%{b:02X}"),
        })
        .collect()
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn drafts_show_each_kind_of_link() {
    let setup = Setup::new().await;
    let tag = &setup.tag;
    let (status, _) = call(&setup.app, "GET", "/link-preview?url=x", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    for bad in [
        "",
        "texto",
        "ftp://a.com/",
        "http://127.0.0.1/",
        "http://a.com:8080/",
    ] {
        let (status, body) = setup.draft(bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        assert!(body["error"].as_str().unwrap().starts_with("Informe"));
    }

    let link = setup.link("materia");
    let (status, article) = setup.draft(&format!("{link}#parte")).await;
    assert_eq!(status, StatusCode::OK, "{article}");
    assert_eq!(article["kind"], "article");
    assert_eq!(article["url"], format!("{link}#parte"));
    assert_eq!(article["site"], "noticias.example");
    assert_eq!(article["title"], "Notícia & tal");
    assert_eq!(article["description"], "Um resumo");
    assert_eq!(article["publishedAt"], "2026-12-20T12:00:00Z");
    assert_eq!(
        (&article["image"]["width"], &article["image"]["height"]),
        (&json!(960), &json!(504))
    );
    for absent in ["player", "author", "duration"] {
        assert!(article.get(absent).is_none(), "{absent}");
    }
    for url in [&article["image"]["url"], &article["icon"]] {
        let (status, headers, _) = raw(&setup.app, url.as_str().unwrap(), &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["content-type"], "image/webp");
    }
    // Asking again doesn't bother the site.
    let hits = setup.hits();
    assert_eq!(setup.draft(&link).await.1["title"], "Notícia & tal");
    assert_eq!(setup.hits(), hits);
    // One redirect on the same site is fine.
    assert_eq!(
        setup.draft(&setup.link("movida")).await.1["kind"],
        "article"
    );

    let image = setup.draft(&setup.link("capa.png")).await.1;
    assert_eq!(image["kind"], "article");
    assert_eq!(image["image"]["width"], 960);
    assert!(image.get("title").is_none());

    let video = setup
        .draft(&format!("https://www.youtube.com/watch?v={VIDEO}&t={tag}"))
        .await
        .1;
    assert_eq!(video["kind"], "video");
    assert_eq!(video["site"], "youtube.com");
    assert_eq!(video["title"], "Um vídeo");
    assert_eq!(video["description"], "Sobre o vídeo");
    assert_eq!(video["duration"], 214);
    assert_eq!(
        video["author"],
        json!({ "name": "Canal", "handle": "canal" })
    );
    assert_eq!(video["player"], format!("/api/embed/youtube/{VIDEO}"));
    // The larger image doesn't exist: the one from oEmbed.
    assert_eq!(video["image"]["width"], 480);
    let short = setup
        .draft(&format!("https://www.youtube.com/shorts/{VIDEO}?t={tag}"))
        .await
        .1;
    assert_eq!(short["kind"], "reel");

    let post = setup
        .draft(&format!("https://x.com/ana/status/20?t={tag}"))
        .await
        .1;
    assert_eq!(post["kind"], "post");
    assert_eq!(post["description"], "Olá @bia");
    assert_eq!(post["author"], json!({ "name": "Ana", "handle": "ana" }));
    assert_eq!(post["publishedAt"], "2006-03-21T12:00:00Z");

    let reel = setup
        .draft(&format!(
            "https://www.instagram.com/reel/CUbHfhpswxt/?t={tag}"
        ))
        .await
        .1;
    assert_eq!(reel["kind"], "reel");
    assert_eq!(reel["player"], "/api/embed/instagram/CUbHfhpswxt");
    assert!(reel.get("title").is_none() && reel.get("image").is_none());
    let photo = setup
        .draft(&format!("https://www.instagram.com/p/CUbHfhpswxt/?t={tag}"))
        .await
        .1;
    assert_eq!(photo["kind"], "none");

    let empty = setup.draft(&setup.link("sem-titulo")).await.1;
    assert_eq!(empty["kind"], "none");
    assert!(empty["icon"].is_string());
    let offensive = setup.draft(&setup.link("ofensa")).await.1;
    assert_eq!(offensive["kind"], "none");
    assert!(offensive.get("title").is_none());
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn private_addresses_and_slow_sites_give_nothing() {
    let setup = Setup::new().await;
    let tag = &setup.tag;
    // By redirect to an address, a private name or another port; and a name
    // that resolves to this machine.
    for url in [
        format!("https://interno.example/ip?t={tag}"),
        format!("https://interno.example/nome?t={tag}"),
        format!("https://interno.example/porta?t={tag}"),
        format!("http://localhost/?t={tag}"),
    ] {
        let (status, body) = setup.draft(&url).await;
        assert_eq!(status, StatusCode::OK, "{url}");
        assert_eq!(body["kind"], "none", "{url}");
        assert!(body.get("title").is_none() && body.get("icon").is_none());
    }
    let before = setup.hits();
    let looped = setup
        .draft(&format!("https://voltas.example/?t={tag}"))
        .await
        .1;
    assert_eq!(looped["kind"], "none");
    // The page and the icon, each with three redirects at most.
    assert_eq!(setup.hits() - before, 8);

    let start = std::time::Instant::now();
    let slow = setup
        .draft(&format!("https://lento.example/?t={tag}"))
        .await
        .1;
    assert_eq!(slow["kind"], "none");
    assert_eq!(slow["site"], "lento.example");
    let took = start.elapsed().as_secs_f32();
    assert!((2.5..4.5).contains(&took), "{took}");
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn messages_get_their_preview() {
    let setup = Setup::new().await;
    let app = &setup.app;
    let (ana, _) = register(app, "Ana").await;
    let (bia, _) = register(app, "Bia").await;
    let (caio, _) = register(app, "Caio").await;
    let (channel, code, server) = setup.channel(&ana).await;
    call(
        app,
        "POST",
        &format!("/invites/{code}/join"),
        Some(&bia),
        None,
    )
    .await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let served = app.clone();
    tokio::spawn(async move { axum::serve(listener, served).await.unwrap() });
    let (mut live, _) = socket(&format!("ws://{address}/api/realtime"), &bia).await;

    emit(
        &mut live,
        json!({ "type": "server.watch", "serverId": server }),
    )
    .await;
    event(&mut live, "server.snapshot").await;

    // Sent at once, still without the preview; then everyone hears about it.
    let text = format!("veja {}", setup.link("a"));
    let (status, sent) = setup.send(&ana, &channel, json!({ "content": text })).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert_eq!(
        sent["linkPreview"],
        json!({ "url": setup.link("a"), "site": "noticias.example", "kind": "loading" })
    );
    let updated = event(&mut live, "message.updated").await;
    assert_eq!(updated["message"]["id"], sent["id"]);
    assert_eq!(updated["message"]["linkPreview"]["kind"], "article");
    assert!(updated["message"].get("editedAt").is_none());

    // The same link again is ready from the start.
    let again = setup
        .send(&bia, &channel, json!({ "content": text }))
        .await
        .1;
    assert_eq!(again["linkPreview"]["title"], "Notícia & tal");

    // Someone outside the channel doesn't read or send.
    let (status, _) = setup
        .send(&caio, &channel, json!({ "content": text }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let path = format!("/channels/{channel}/messages");
    let (status, _) = call(app, "GET", &path, Some(&caio), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Without a preview, by choice, in code or in an invite.
    let hits = setup.hits();
    let hidden = setup.link("oculto");
    let hidden = setup
        .send(
            &ana,
            &channel,
            json!({ "content": hidden, "linkPreview": false }),
        )
        .await
        .1;
    assert!(hidden.get("linkPreview").is_none());
    for text in [
        "sem link".to_owned(),
        format!("`{}`", setup.link("codigo")),
        format!("https://noxxie.example/?invite={code}"),
    ] {
        let sent = setup
            .send(&ana, &channel, json!({ "content": text }))
            .await
            .1;
        assert!(sent.get("linkPreview").is_none(), "{text}");
    }
    // The same request again doesn't ask twice.
    let body = json!({ "content": setup.link("repetida"), "clientId": Uuid::new_v4() });
    let first = call(app, "POST", &path, Some(&ana), Some(body.clone()))
        .await
        .1;
    setup.ready(&ana, &channel, &first["id"]).await;
    let (status, second) = call(app, "POST", &path, Some(&ana), Some(body)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second["id"], first["id"]);
    assert_eq!(second["linkPreview"]["kind"], "article");
    // Its page, image and icon.
    assert_eq!(setup.hits() - hits, 3);

    // Editing: the same link keeps the preview, another gets its own, none
    // takes it away; and a hidden one stays hidden.
    let edit = |id: &Value, content: String| {
        let path = format!("{path}/{}", id.as_str().unwrap());
        let ana = ana.clone();
        async move {
            call(
                app,
                "PATCH",
                &path,
                Some(&ana),
                Some(json!({ "content": content })),
            )
            .await
            .1
        }
    };
    let same = edit(&sent["id"], format!("olhe {}", setup.link("a"))).await;
    assert_eq!(same["linkPreview"], updated["message"]["linkPreview"]);
    let other = edit(&sent["id"], setup.link("sem-titulo")).await;
    assert_eq!(other["linkPreview"]["kind"], "loading");
    let other = setup.ready(&ana, &channel, &sent["id"]).await;
    assert_eq!(other["linkPreview"]["kind"], "none");
    assert_eq!(other["linkPreview"]["url"], setup.link("sem-titulo"));
    let gone = edit(&sent["id"], "nada".into()).await;
    assert!(gone.get("linkPreview").is_none());
    let back = edit(&sent["id"], setup.link("a")).await;
    assert_eq!(back["linkPreview"]["kind"], "article");
    let hidden = edit(&hidden["id"], setup.link("oculto2")).await;
    assert!(hidden.get("linkPreview").is_none());

    // The moderation takes the preview with the text.
    let report = format!("{path}/{}/report", again["id"].as_str().unwrap());
    let (status, body) = call(
        app,
        "POST",
        &report,
        Some(&ana),
        Some(json!({ "reason": "spam" })),
    )
    .await;
    assert!(status.is_success(), "{body}");
    let row = setup
        .db
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT id FROM reports WHERE message_id = $1",
            [again["id"].as_str().unwrap().parse::<i64>().unwrap().into()],
        ))
        .await
        .unwrap()
        .unwrap();
    let report: Uuid = row.try_get("", "id").unwrap();
    let (status, body) = call(
        app,
        "POST",
        &format!("/admin/reports/{report}/resolve"),
        Some(&setup.admin),
        Some(json!({ "removeMessage": true })),
    )
    .await;
    assert!(status.is_success(), "{body}");
    let moderated = setup.message(&bia, &channel, &again["id"]).await;
    assert_eq!(moderated["moderated"], "message");
    assert!(moderated.get("linkPreview").is_none());
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn unused_previews_are_erased() {
    let setup = Setup::new().await;
    let (ana, _) = register(&setup.app, "Ana").await;
    let (channel, _, _) = setup.channel(&ana).await;
    let sent = setup
        .send(&ana, &channel, json!({ "content": setup.link("usada") }))
        .await
        .1;
    let used = setup.ready(&ana, &channel, &sent["id"]).await;
    let unused = setup.draft(&setup.link("rascunho")).await.1;
    assert_eq!(setup.stored(), 4);
    let age = |hours: i32| {
        let db = setup.db.clone();
        let like = format!("%{}%", setup.tag);
        async move {
            db.execute(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "UPDATE link_previews SET fetched_at = now() - make_interval(hours => $1) WHERE url LIKE $2",
                [hours.into(), like.into()],
            ))
            .await
            .unwrap();
        }
    };
    age(24).await;
    clean(&setup.state).await.unwrap();
    assert_eq!(setup.stored(), 4);
    age(26).await;
    assert!(clean(&setup.state).await.unwrap() >= 1);
    assert_eq!(setup.stored(), 2);
    let status = |url: Value| {
        let app = setup.app.clone();
        async move { raw(&app, url.as_str().unwrap(), &[]).await.0 }
    };
    assert_eq!(status(unused["icon"].clone()).await, StatusCode::NOT_FOUND);
    assert_eq!(
        status(used["linkPreview"]["icon"].clone()).await,
        StatusCode::OK
    );
    // The message keeps its preview, but a new one asks the site again.
    let kept = setup.message(&ana, &channel, &sent["id"]).await;
    assert_eq!(kept["linkPreview"], used["linkPreview"]);
    let sent = setup
        .send(&ana, &channel, json!({ "content": setup.link("usada") }))
        .await
        .1;
    assert_eq!(sent["linkPreview"]["kind"], "loading");
    setup.ready(&ana, &channel, &sent["id"]).await;
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn the_player_page_is_public_and_framed_only_by_the_apps() {
    let setup = Setup::new().await;
    let app = router(
        setup.state.clone(),
        vec!["https://noxxie.example".parse().unwrap()],
    );
    let (status, headers, body) = raw(&app, &format!("/api/embed/youtube/{VIDEO}"), &[]).await;
    assert_eq!(status, StatusCode::OK);
    let policy = headers["content-security-policy"].to_str().unwrap();
    assert!(policy.contains("frame-ancestors 'self' https://noxxie.example tauri://localhost "));
    assert_eq!(
        headers["referrer-policy"],
        "strict-origin-when-cross-origin"
    );
    let body = String::from_utf8(body).unwrap();
    assert!(body.contains(&format!("https://www.youtube-nocookie.com/embed/{VIDEO}?")));
    for path in ["/api/embed/youtube/curto", "/api/embed/outro/dQw4w9WgXcQ"] {
        assert_eq!(raw(&app, path, &[]).await.0, StatusCode::NOT_FOUND);
    }
}
