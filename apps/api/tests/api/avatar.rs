use super::*;

/// A photo with noise, so it doesn't compress to nothing.
fn photo(side: u32, seed: u32, format: image::ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(side, side, |x, y| {
        let n = (x * 7 + y * 13 + seed * 31) ^ (x * y);
        image::Rgb([(n % 251) as u8, (x % 256) as u8, (y % 256) as u8])
    }))
    .write_to(&mut out, format)
    .unwrap();
    out.into_inner()
}

fn png(seed: u32) -> Vec<u8> {
    photo(300, seed, image::ImageFormat::Png)
}

async fn put(app: &Router, token: &str, kind: &str, bytes: Vec<u8>) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("PUT")
        .uri("/api/me/avatar")
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", kind)
        .body(Body::from(bytes))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

struct Setup {
    db: sea_orm::DatabaseConnection,
    app: Router,
    uploads: std::path::PathBuf,
}

impl Setup {
    async fn new() -> Self {
        let db =
            Database::connect(std::env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL"))
                .await
                .unwrap();
        Migrator::up(&db, None).await.unwrap();
        db.execute_unprepared("DELETE FROM app_config WHERE key = 'plans'")
            .await
            .unwrap();
        let uploads = std::env::temp_dir().join(format!("noxxie-test-{}", Uuid::new_v4()));
        let app = router(
            AppState::new(
                db.clone(),
                "https://noxxie.example".into(),
                fake_google().await,
            )
            .with_discord(fake_discord(FakeDiscord::default()).await)
            .with_uploads(uploads.clone()),
            vec![],
        );
        Self { db, app, uploads }
    }

    fn stored(&self) -> usize {
        std::fs::read_dir(&self.uploads).map_or(0, |dir| dir.count())
    }

    async fn status(&self, url: &Value) -> StatusCode {
        raw(&self.app, url.as_str().unwrap(), &[]).await.0
    }

    async fn gallery(&self, token: &str) -> Value {
        call(&self.app, "GET", "/files", Some(token), None).await.1
    }

    async fn me(&self, token: &str) -> Value {
        call(&self.app, "GET", "/me", Some(token), None).await.1
    }
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn photos_are_sent_replaced_and_removed() {
    let setup = Setup::new().await;
    let app = &setup.app;
    let suffix = Uuid::new_v4().simple().to_string();
    let code = google_code(
        &format!("sub-{suffix}"),
        &format!("foto-{suffix}@example.com"),
        "Foto",
        true,
    );
    let session = google_desktop(app, &code).await.1;
    let token = session["token"].as_str().unwrap().to_owned();
    assert_eq!(session["user"]["avatarSource"], "google");
    assert_eq!(session["user"]["avatarBytes"], Value::Null);

    for kind in [
        image::ImageFormat::Png,
        image::ImageFormat::Jpeg,
        image::ImageFormat::WebP,
    ] {
        let (status, me) = put(app, &token, kind.to_mime_type(), photo(300, 1, kind)).await;
        assert_eq!(status, StatusCode::OK, "{me}");
        assert_eq!(me["avatarSource"], "upload");
        // Each one takes the place of the last, file and space included.
        assert_eq!(setup.stored(), 1);
    }
    let first = setup.me(&token).await;
    let url = first["avatar"].as_str().unwrap();
    assert!(
        url.starts_with("/api/files/") && url.ends_with("/avatar.webp"),
        "{url}"
    );
    let (status, headers, bytes) = raw(app, url, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "image/webp");
    assert_eq!(first["avatarBytes"], bytes.len());
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::WebP).unwrap();
    assert_eq!((image.width(), image.height()), (256, 256));
    let gallery = setup.gallery(&token).await;
    assert_eq!(gallery["files"].as_array().unwrap().len(), 1);
    assert_eq!(gallery["used"], bytes.len());

    // Signing in with Google keeps the photo.
    let again = google_desktop(app, &code).await.1;
    assert_eq!(again["user"]["avatar"], first["avatar"]);
    assert_eq!(again["user"]["avatarBytes"], first["avatarBytes"]);

    let (_, second) = put(app, &token, "image/png", png(2)).await;
    assert_ne!(second["avatar"], first["avatar"]);
    assert_eq!(setup.status(&first["avatar"]).await, StatusCode::NOT_FOUND);
    assert_eq!(setup.status(&second["avatar"]).await, StatusCode::OK);

    // Another field doesn't touch the photo; a GIF takes its place.
    let (_, renamed) = call(
        app,
        "PATCH",
        "/me",
        Some(&token),
        Some(json!({ "name": "Outro nome" })),
    )
    .await;
    assert_eq!(renamed["avatar"], second["avatar"]);
    assert_eq!(renamed["avatarBytes"], second["avatarBytes"]);
    let gif = json!({ "slug": "oi", "title": "Oi", "url": "https://static.klipy.com/ii/abc/md.webp", "still": "https://static.klipy.com/ii/abc/md.jpg", "width": 320, "height": 240 });
    let (status, me) = call(
        app,
        "PATCH",
        "/me",
        Some(&token),
        Some(json!({ "avatarGif": gif })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["avatarSource"], "gif");
    assert_eq!(me["avatarBytes"], Value::Null);
    assert_eq!(setup.stored(), 0);
    assert_eq!(setup.gallery(&token).await["used"], 0);

    // A photo takes the place of the GIF, still frame included.
    let (_, me) = put(app, &token, "image/png", png(3)).await;
    assert_eq!(me["avatarSource"], "upload");
    assert_eq!(me["avatarStill"], Value::Null);

    // Removed: the initials stay, even after signing in with Google again.
    let (status, me) = call(app, "DELETE", "/me/avatar", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    for me in [me, google_desktop(app, &code).await.1["user"].clone()] {
        assert_eq!(me["avatar"], Value::Null);
        assert_eq!(me["avatarSource"], Value::Null);
        assert_eq!(me["avatarBytes"], Value::Null);
    }
    assert_eq!(setup.stored(), 0);
    let (status, export) = call(app, "GET", "/me/export", Some(&token), None).await;
    if status == StatusCode::OK {
        assert!(!export.to_string().contains("\"none\""), "{export}");
    }
    // Removing twice is fine.
    assert_eq!(
        call(app, "DELETE", "/me/avatar", Some(&token), None)
            .await
            .0,
        StatusCode::OK
    );
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn removing_a_google_photo_is_permanent() {
    let setup = Setup::new().await;
    let suffix = Uuid::new_v4().simple().to_string();
    let code = google_code(
        &format!("sub-{suffix}"),
        &format!("g-{suffix}@example.com"),
        "Google",
        true,
    );
    let session = google_desktop(&setup.app, &code).await.1;
    assert!(session["user"]["avatar"].is_string());
    let token = session["token"].as_str().unwrap();
    call(&setup.app, "DELETE", "/me/avatar", Some(token), None).await;
    let again = google_desktop(&setup.app, &code).await.1;
    assert_eq!(again["user"]["avatar"], Value::Null);
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn invalid_photos_and_missing_sessions_are_refused() {
    let setup = Setup::new().await;
    let app = &setup.app;
    for (method, body) in [("PUT", png(1)), ("DELETE", Vec::new())] {
        let request = Request::builder()
            .method(method)
            .uri("/api/me/avatar")
            .header("Content-Type", "image/png")
            .body(Body::from(body))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(request).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let (token, _) = register(app, "Inválida").await;
    let before = setup.me(&token).await;
    let mut cut = png(1);
    cut.truncate(200);
    for (bytes, expected) in [
        (
            b"GIF89a\x10\x00\x20\x00".to_vec(),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
        ),
        // Says it's a PNG, but it's text.
        (b"oi".to_vec(), StatusCode::UNSUPPORTED_MEDIA_TYPE),
        (cut, StatusCode::BAD_REQUEST),
        (vec![0; 2 * 1024 * 1024 + 1], StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        let (status, body) = put(app, &token, "image/png", bytes).await;
        assert_eq!(status, expected, "{body}");
        assert!(body["error"].is_string(), "{body}");
    }
    assert_eq!(setup.me(&token).await, before);
    assert_eq!(setup.stored(), 0);
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn photos_take_space_and_go_with_the_gallery_and_the_account() {
    let setup = Setup::new().await;
    let app = &setup.app;
    let (token, user_id) = register(app, "Cota").await;
    let owner = Uuid::parse_str(&user_id).unwrap();
    let (_, me) = put(app, &token, "image/png", png(1)).await;
    let size = me["avatarBytes"].as_i64().unwrap();

    // Full except for the current photo: the same photo fits in its place.
    let filler = Uuid::new_v4();
    setup
        .db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO files (id, name, content_type, size, created_at, owner_id) VALUES ($1, 'cheio.bin', 'application/octet-stream', $2, now(), $3)",
            [filler.into(), (500i64 * 1024 * 1024 - size).into(), owner.into()],
        ))
        .await
        .unwrap();
    let (status, me) = put(app, &token, "image/png", png(1)).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    // Without room, the photo in use stays as it was.
    setup
        .db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "UPDATE files SET size = size + 1 WHERE id = $1",
            [filler.into()],
        ))
        .await
        .unwrap();
    let (status, body) = put(app, &token, "image/png", png(1)).await;
    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
    assert!(body["error"].as_str().unwrap().contains("500 MB"), "{body}");
    assert_eq!(setup.me(&token).await["avatar"], me["avatar"]);
    assert_eq!(setup.status(&me["avatar"]).await, StatusCode::OK);
    assert_eq!(setup.stored(), 1);

    // Deleted in the gallery: the profile goes back to the initials.
    let id = me["avatar"].as_str().unwrap().split('/').nth(3).unwrap();
    let (other, _) = register(app, "Outra").await;
    call(app, "DELETE", &format!("/files/{id}"), Some(&other), None).await;
    assert_eq!(setup.me(&token).await["avatar"], me["avatar"]);
    let (status, _) = call(app, "DELETE", &format!("/files/{id}"), Some(&token), None).await;
    assert!(status.is_success(), "{status}");
    let after = setup.me(&token).await;
    assert_eq!(
        (&after["avatar"], &after["avatarSource"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(setup.stored(), 0);

    // Deleting the account erases the photo.
    call(
        app,
        "DELETE",
        &format!("/files/{filler}"),
        Some(&token),
        None,
    )
    .await;
    let (status, me) = put(app, &token, "image/png", png(4)).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    let (status, body) = call(app, "DELETE", "/me", Some(&token), None).await;
    assert!(status.is_success(), "{status} {body}");
    assert_eq!(setup.stored(), 0);
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn the_discord_photo_takes_the_place_of_a_sent_one() {
    let setup = Setup::new().await;
    let app = &setup.app;
    let suffix = Uuid::new_v4().as_u128() % 1_000_000_000;
    let discord_id = format!("33{suffix}");
    let code = format!("login:{discord_id}:eva:eva-{suffix}@example.com:true");
    let session = discord_login(app, &code).await.1;
    let token = session["token"].as_str().unwrap().to_owned();
    let use_discord = |yes: bool| {
        let token = token.clone();
        async move {
            call(
                app,
                "PATCH",
                "/discord/account",
                Some(&token),
                Some(json!({ "useAvatar": yes })),
            )
            .await
            .0
        }
    };

    let sent = put(app, &token, "image/png", png(1)).await.1;
    // Turning off a photo that isn't in use changes nothing.
    assert!(use_discord(false).await.is_success());
    assert_eq!(setup.me(&token).await["avatar"], sent["avatar"]);
    assert!(use_discord(true).await.is_success());
    let me = setup.me(&token).await;
    assert_eq!(me["avatarSource"], "discord");
    assert!(me["avatar"].as_str().unwrap().contains(&discord_id));
    assert_eq!(me["avatarBytes"], Value::Null);
    assert_eq!(setup.stored(), 0);

    // Removed: signing in with Discord doesn't bring it back; asking does.
    call(app, "DELETE", "/me/avatar", Some(&token), None).await;
    assert_eq!(
        discord_login(app, &code).await.1["user"]["avatar"],
        Value::Null
    );
    assert_eq!(setup.me(&token).await["avatar"], Value::Null);
    assert!(use_discord(true).await.is_success());
    assert_eq!(setup.me(&token).await["avatarSource"], "discord");
}
