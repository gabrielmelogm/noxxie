use super::*;

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn reporting_and_suspending() {
    let db = Database::connect(std::env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL"))
        .await
        .unwrap();
    Migrator::up(&db, None).await.unwrap();
    db.execute_unprepared("DELETE FROM reports").await.unwrap();
    let suffix = Uuid::new_v4().simple().to_string();
    let admin_email = format!("chefe-{suffix}@example.com");
    let app = router(
        AppState::new(
            db.clone(),
            "https://noxxie.example".into(),
            fake_google().await,
        )
        .with_uploads(std::env::temp_dir().join(format!("noxxie-test-{}", Uuid::new_v4())))
        .with_admins(&admin_email),
        vec![],
    );
    let admin = google_desktop(
        &app,
        &google_code(&format!("adm-{suffix}"), &admin_email, "Chefe", true),
    )
    .await
    .1;
    let (admin, admin_id) = (
        admin["token"].as_str().unwrap().to_owned(),
        admin["user"]["id"].as_str().unwrap().to_owned(),
    );
    let (ana, ana_id) = register(&app, "Ana").await;
    let (caio, caio_id) = register(&app, "Caio").await;
    let (dani, _) = register(&app, "Dani").await;
    // Bia signs in twice, to check that the account can't come back.
    let bia_code = google_code(
        &format!("bia-{suffix}"),
        &format!("bia-{suffix}@example.com"),
        "Bia",
        true,
    );
    let bia = google_desktop(&app, &bia_code).await.1;
    let (bia, bia_id) = (
        bia["token"].as_str().unwrap().to_owned(),
        bia["user"]["id"].as_str().unwrap().to_owned(),
    );
    let created = call(
        &app,
        "POST",
        "/servers",
        Some(&ana),
        Some(json!({ "name": "Clube" })),
    )
    .await
    .1;
    let server = created["server"]["id"].as_str().unwrap().to_owned();
    let code = created["code"].as_str().unwrap().to_owned();
    for token in [&bia, &caio] {
        call(
            &app,
            "POST",
            &format!("/invites/{code}/join"),
            Some(token),
            None,
        )
        .await;
    }
    let channel = call(
        &app,
        "POST",
        &format!("/servers/{server}/channels"),
        Some(&ana),
        Some(json!({ "name": "geral" })),
    )
    .await
    .1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let messages = format!("/channels/{channel}/messages");
    let (_, file) = upload(&app, &bia, "nota.txt", b"ofensa".to_vec()).await;
    let sent = call(
        &app,
        "POST",
        &messages,
        Some(&bia),
        Some(json!({ "clientId": Uuid::new_v4(), "content": "algo ofensivo", "files": [file["id"]] })),
    )
    .await;
    assert_eq!(sent.0, StatusCode::OK, "{}", sent.1);
    let message = sent.1["id"].as_str().unwrap().to_owned();
    let report = format!("{messages}/{message}/report");
    let reason = |reason: &str| Some(json!({ "reason": reason, "details": " Veja isso " }));

    // Who can't read the channel can't report in it, nor find it.
    assert_eq!(
        call(&app, "POST", &report, Some(&dani), reason("hate"))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&app, "POST", &report, None, reason("hate")).await.0,
        StatusCode::UNAUTHORIZED
    );
    // Not one's own message, nor an unknown reason or endless text.
    assert_eq!(
        call(&app, "POST", &report, Some(&bia), reason("hate"))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, "POST", &report, Some(&ana), reason("tédio"))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(
            &app,
            "POST",
            &report,
            Some(&ana),
            Some(json!({ "reason": "hate", "details": "a".repeat(1001) }))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    // Twice from the same person is one report; someone else's is another.
    for token in [&ana, &ana, &caio] {
        assert_eq!(
            call(&app, "POST", &report, Some(token), reason("hate"))
                .await
                .0,
            StatusCode::NO_CONTENT
        );
    }
    // People: only someone the user is connected to.
    let person = format!("/users/{bia_id}/report");
    assert_eq!(
        call(&app, "POST", &person, Some(&dani), reason("spam"))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &app,
            "POST",
            &format!("/users/{ana_id}/report"),
            Some(&ana),
            reason("spam")
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, "POST", &person, Some(&caio), reason("spam"))
            .await
            .0,
        StatusCode::NO_CONTENT
    );

    // The text reported stays even when the author changes it.
    call(
        &app,
        "PATCH",
        &format!("{messages}/{message}"),
        Some(&bia),
        Some(json!({ "content": "nada demais" })),
    )
    .await;

    // Only administrators see and answer reports.
    let suspension = format!("/admin/users/{bia_id}/suspension");
    let list = call(&app, "GET", "/admin/reports", Some(&admin), None)
        .await
        .1;
    let list = list.as_array().unwrap();
    // The two reports of the message come as one.
    assert_eq!(list.len(), 2, "{list:?}");
    assert_eq!(list[0]["count"], 2);
    assert_eq!(list[1]["count"], 1);
    assert_eq!(list[0]["snapshot"]["content"], "algo ofensivo");
    assert_eq!(list[0]["details"], "Veja isso");
    assert_eq!(list[0]["messageId"], message);
    assert_eq!(list[0]["reportedId"], bia_id);
    assert_eq!(list[0]["reporterName"], "Ana");
    assert_eq!(list[0]["serverName"], "Clube");
    assert_eq!(list[1]["messageId"], Value::Null);
    let first = format!("/admin/reports/{}/resolve", list[0]["id"].as_str().unwrap());
    let third = format!("/admin/reports/{}/resolve", list[1]["id"].as_str().unwrap());
    for (method, path, body) in [
        ("GET", "/admin/reports", None),
        ("POST", first.as_str(), Some(json!({}))),
        ("PUT", suspension.as_str(), None),
        ("DELETE", suspension.as_str(), None),
    ] {
        assert_eq!(
            call(&app, method, path, Some(&ana), body).await.0,
            StatusCode::FORBIDDEN,
            "{method} {path}"
        );
    }

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/api/realtime", listener.local_addr().unwrap());
    let live_app = app.clone();
    tokio::spawn(async move { axum::serve(listener, live_app).await.unwrap() });
    let (mut bia_ws, _) = socket(&url, &bia).await;
    emit(
        &mut bia_ws,
        json!({ "type": "server.watch", "serverId": server }),
    )
    .await;
    event(&mut bia_ws, "server.snapshot").await;

    // Removing the message erases its file and settles both reports of it.
    let done = call(
        &app,
        "POST",
        &first,
        Some(&admin),
        Some(json!({ "removeMessage": true })),
    )
    .await;
    assert_eq!(done.0, StatusCode::NO_CONTENT, "{}", done.1);
    assert_eq!(
        event(&mut bia_ws, "message.updated").await["message"]["id"],
        message
    );
    let url_path = file["url"].as_str().unwrap().trim_start_matches("/api");
    assert_eq!(
        call(&app, "GET", url_path, None, None).await.0,
        StatusCode::NOT_FOUND
    );
    let open = call(&app, "GET", "/admin/reports", Some(&admin), None)
        .await
        .1;
    assert_eq!(open.as_array().unwrap().len(), 1, "{open}");
    assert_eq!(
        call(&app, "POST", &first, Some(&admin), Some(json!({})))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    // A report of a person has no message to remove.
    assert_eq!(
        call(
            &app,
            "POST",
            &third,
            Some(&admin),
            Some(json!({ "removeMessage": true }))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );

    // Suspending ends the session, live connections included, for good.
    let done = call(
        &app,
        "POST",
        &third,
        Some(&admin),
        Some(json!({ "suspend": true })),
    )
    .await;
    assert_eq!(done.0, StatusCode::NO_CONTENT, "{}", done.1);
    event(&mut bia_ws, "session.expired").await;
    assert_eq!(
        call(&app, "GET", "/me", Some(&bia), None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        google_desktop(&app, &bia_code).await.0,
        StatusCode::FORBIDDEN
    );
    let resolved = call(
        &app,
        "GET",
        "/admin/reports?resolved=true",
        Some(&admin),
        None,
    )
    .await
    .1;
    let resolved = resolved.as_array().unwrap();
    assert_eq!(resolved.len(), 2);
    assert_eq!(resolved[0]["suspended"], true);
    assert_eq!(resolved[0]["reportedSuspended"], true);

    // Administrators can't be suspended; others can, and come back.
    assert_eq!(
        call(
            &app,
            "PUT",
            &format!("/admin/users/{admin_id}/suspension"),
            Some(&admin),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&app, "DELETE", &suspension, Some(&admin), None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(google_desktop(&app, &bia_code).await.0, StatusCode::OK);

    // The export carries what the person reported; deleting the account
    // keeps the report without the name.
    let export = call(&app, "GET", "/me/export", Some(&caio), None).await.1;
    assert_eq!(export["reports"].as_array().unwrap().len(), 2, "{export}");
    call(
        &app,
        "POST",
        &format!("/users/{caio_id}/report"),
        Some(&ana),
        reason("spam"),
    )
    .await;
    assert_eq!(
        call(&app, "DELETE", "/me", Some(&caio), None).await.0,
        StatusCode::NO_CONTENT
    );
    let open = call(&app, "GET", "/admin/reports", Some(&admin), None)
        .await
        .1;
    assert_eq!(open[0]["reportedId"], Value::Null);
    assert_eq!(open[0]["snapshot"]["name"], "Caio");
}
