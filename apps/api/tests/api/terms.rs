use super::*;

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn terms_are_accepted_once_and_required_to_create() {
    let db = Database::connect(std::env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL"))
        .await
        .unwrap();
    Migrator::up(&db, None).await.unwrap();
    let state = AppState::new(
        db.clone(),
        "https://noxxie.example".into(),
        fake_google().await,
    );
    // Older apps don't have the screen: by default nothing is refused.
    let lenient = router(state.clone(), vec![]);
    let app = router(state.with_required_terms(), vec![]);
    let suffix = Uuid::new_v4();
    let code = google_code(
        &format!("ana-{suffix}"),
        &format!("ana-{suffix}@example.com"),
        "Ana",
        true,
    );
    let signed = google_desktop(&app, &code).await.1;
    let token = signed["token"].as_str().unwrap().to_owned();
    assert_eq!(signed["user"]["termsPending"], true, "{signed}");
    let version = signed["user"]["termsVersion"].as_str().unwrap().to_owned();

    let create = Some(json!({ "name": "Clube" }));
    let refused = call(&app, "POST", "/servers", Some(&token), create.clone()).await;
    assert_eq!(refused.0, StatusCode::FORBIDDEN);
    assert_eq!(refused.1["code"], "terms_required", "{}", refused.1);
    let (status, _) = call(&lenient, "POST", "/servers", Some(&token), create.clone()).await;
    assert_eq!(status, StatusCode::CREATED);
    // Reading and exporting don't wait.
    for path in ["/me", "/servers", "/me/export"] {
        assert_eq!(
            call(&app, "GET", path, Some(&token), None).await.0,
            StatusCode::OK
        );
    }

    let accept = |version: &str| Some(json!({ "version": version }));
    assert_eq!(
        call(&app, "POST", "/me/terms", None, accept(&version))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    // Not a version other than the one in force.
    assert_eq!(
        call(
            &app,
            "POST",
            "/me/terms",
            Some(&token),
            accept("2020-01-01")
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    for _ in 0..2 {
        let accepted = call(&app, "POST", "/me/terms", Some(&token), accept(&version)).await;
        assert_eq!(accepted.0, StatusCode::OK, "{}", accepted.1);
        assert_eq!(accepted.1["termsPending"], false);
    }
    assert_eq!(
        call(&app, "POST", "/servers", Some(&token), create.clone())
            .await
            .0,
        StatusCode::CREATED
    );
    // It counts on the other devices.
    let other = google_desktop(&app, &code).await.1;
    assert_eq!(other["user"]["termsPending"], false);
    let export = call(&app, "GET", "/me/export", Some(&token), None).await.1;
    assert_eq!(export["profile"]["termsVersion"], version, "{export}");
    assert!(export["profile"]["termsAcceptedAt"].is_string());

    // A new version asks again.
    db.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "UPDATE users SET terms_version = '2020-01-01' WHERE id = $1",
        [Uuid::parse_str(signed["user"]["id"].as_str().unwrap())
            .unwrap()
            .into()],
    ))
    .await
    .unwrap();
    let me = call(&app, "GET", "/me", Some(&token), None).await.1;
    assert_eq!(me["termsPending"], true);
    assert_eq!(
        call(&app, "POST", "/servers", Some(&token), create).await.0,
        StatusCode::FORBIDDEN
    );
}
