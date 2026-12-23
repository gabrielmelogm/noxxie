use super::*;

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn blocking_works_in_both_directions() {
    let db = Database::connect(std::env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL"))
        .await
        .unwrap();
    Migrator::up(&db, None).await.unwrap();
    let (firebase, delivered) = fake_firebase().await;
    let fcm = noxxie_api::fcm::Fcm::new(noxxie_api::fcm::FcmConfig {
        service_account: service_account(format!("{firebase}/token")),
        app_id: "1:1234567890:android:abc123".into(),
        api_key: "AIza-test".into(),
        send_url: firebase,
    })
    .unwrap();
    let app = router(
        AppState::new(
            db.clone(),
            "https://noxxie.example".into(),
            fake_google().await,
        )
        .with_fcm(fcm),
        vec![],
    );
    let (ana, ana_id) = register(&app, "Ana").await;
    let (bia, bia_id) = register(&app, "Bia").await;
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
    let code = created["code"].as_str().unwrap();
    call(
        &app,
        "POST",
        &format!("/invites/{code}/join"),
        Some(&bia),
        None,
    )
    .await;
    let mut channels = Vec::new();
    for (name, kind) in [("geral", "text"), ("sala", "voice")] {
        let channel = call(
            &app,
            "POST",
            &format!("/servers/{server}/channels"),
            Some(&ana),
            Some(json!({ "name": name, "type": kind })),
        )
        .await
        .1;
        channels.push(channel["id"].as_str().unwrap().to_owned());
    }
    // Friends, with a conversation.
    call(
        &app,
        "POST",
        "/friends/requests",
        Some(&ana),
        Some(json!({ "userId": bia_id })),
    )
    .await;
    call(
        &app,
        "POST",
        &format!("/friends/requests/{ana_id}/accept"),
        Some(&bia),
        None,
    )
    .await;
    let dm = call(
        &app,
        "POST",
        "/dms",
        Some(&ana),
        Some(json!({ "userId": bia_id })),
    )
    .await
    .1["channel"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let dm = format!("/channels/{dm}/messages");
    let text = |content: &str| Some(json!({ "clientId": Uuid::new_v4(), "content": content }));
    let sent = call(&app, "POST", &dm, Some(&bia), text("oi")).await;
    assert_eq!(sent.0, StatusCode::OK, "{}", sent.1);
    let message = format!("{dm}/{}", sent.1["id"].as_str().unwrap());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/api/realtime", listener.local_addr().unwrap());
    let live_app = app.clone();
    tokio::spawn(async move { axum::serve(listener, live_app).await.unwrap() });
    let (mut ana_ws, _) = socket(&url, &ana).await;
    let (mut bia_ws, _) = socket(&url, &bia).await;

    let block = format!("/blocks/{bia_id}");
    assert_eq!(
        call(&app, "PUT", &block, None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&app, "PUT", &format!("/blocks/{ana_id}"), Some(&ana), None)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            &app,
            "PUT",
            &format!("/blocks/{}", Uuid::new_v4()),
            Some(&ana),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    // Twice is the same as once.
    for _ in 0..2 {
        assert_eq!(
            call(&app, "PUT", &block, Some(&ana), None).await.0,
            StatusCode::NO_CONTENT
        );
    }
    event(&mut ana_ws, "blocks.changed").await;
    event(&mut bia_ws, "friends.changed").await;
    let list = call(&app, "GET", "/blocks", Some(&ana), None).await.1;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["user"]["id"], bia_id);
    // Bia sees no trace of it.
    assert_eq!(
        call(&app, "GET", "/blocks", Some(&bia), None).await.1,
        json!([])
    );
    let friends = call(&app, "GET", "/friends", Some(&bia), None).await.1;
    assert_eq!(friends["friends"], json!([]));
    for (token, id, blocked) in [(&ana, &bia_id, true), (&bia, &ana_id, false)] {
        let profile = call(
            &app,
            "GET",
            &format!("/users/{id}/profile"),
            Some(token),
            None,
        )
        .await
        .1;
        assert_eq!(profile["blocked"], blocked, "{profile}");
    }

    // Neither writes in the conversation, opens it or asks for friendship.
    for (token, other) in [(&ana, &bia_id), (&bia, &ana_id)] {
        for (method, path, body) in [
            ("POST", dm.clone(), text("oi?")),
            ("POST", "/dms".into(), Some(json!({ "userId": other }))),
            (
                "POST",
                "/friends/requests".into(),
                Some(json!({ "userId": other })),
            ),
            ("PUT", format!("{message}/reactions/%F0%9F%91%8D"), None),
            ("PUT", format!("{message}/pin"), None),
        ] {
            let got = call(&app, method, &path, Some(token), body).await;
            assert_eq!(got.0, StatusCode::FORBIDDEN, "{method} {path} {}", got.1);
        }
    }
    let edit = Some(json!({ "content": "volta aqui" }));
    assert_eq!(
        call(&app, "PATCH", &message, Some(&bia), edit).await.0,
        StatusCode::FORBIDDEN
    );
    // The history stays, and one's own message can still be deleted.
    let history = call(&app, "GET", &dm, Some(&ana), None).await.1;
    assert_eq!(history["messages"].as_array().unwrap().len(), 1);
    assert_eq!(
        call(&app, "DELETE", &message, Some(&bia), None).await.0,
        StatusCode::NO_CONTENT
    );

    // Neither calls the other.
    for (ws, other) in [(&mut ana_ws, &bia_id), (&mut bia_ws, &ana_id)] {
        emit(ws, json!({ "type": "voice.join", "channelId": channels[1], "muted": false, "deafened": false })).await;
        event(ws, "voice.joined").await;
        emit(ws, json!({ "type": "voice.ring", "userId": other })).await;
        assert_eq!(event(ws, "error").await["operation"], "voice.ring");
        emit(ws, json!({ "type": "voice.leave" })).await;
    }
    drop((ana_ws, bia_ws));

    // The server goes on, but Bia's messages don't notify Ana, who still
    // notifies Bia.
    for (token, name) in [(&ana, "Ana"), (&bia, "Bia")] {
        let device = json!({ "token": format!("{name}:APA91b{}", "aZ0_-".repeat(26)), "environment": "fcm" });
        let (status, body) = call(&app, "PUT", "/push/devices", Some(token), Some(device)).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    }
    delivered.lock().unwrap().clear();
    let general = format!("/channels/{}/messages", channels[0]);
    let mention = format!("<@{ana_id}> olha isso");
    for content in ["bom dia", mention.as_str()] {
        assert_eq!(
            call(&app, "POST", &general, Some(&bia), text(content))
                .await
                .0,
            StatusCode::OK
        );
    }
    deliveries(&delivered, 0).await;
    call(&app, "POST", &general, Some(&ana), text("bom dia")).await;
    assert_eq!(deliveries(&delivered, 1).await[0].0, "Bia");

    let export = call(&app, "GET", "/me/export", Some(&ana), None).await.1;
    assert_eq!(export["blocks"][0]["userId"], bia_id);

    // Only who blocked undoes it.
    call(
        &app,
        "DELETE",
        &format!("/blocks/{ana_id}"),
        Some(&bia),
        None,
    )
    .await;
    assert_eq!(
        call(&app, "POST", &dm, Some(&bia), text("oi?")).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&app, "DELETE", &block, Some(&ana), None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&app, "POST", &dm, Some(&bia), text("oi?")).await.0,
        StatusCode::OK
    );
    // The block goes away with the account.
    call(&app, "PUT", &format!("/blocks/{ana_id}"), Some(&bia), None).await;
    assert_eq!(
        call(&app, "DELETE", "/me", Some(&bia), None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/friends/requests",
            Some(&ana),
            Some(json!({ "userId": bia_id }))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}
