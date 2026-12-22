use super::*;

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn refuses_slurs_everywhere_people_write() {
    let db = Database::connect(std::env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL"))
        .await
        .unwrap();
    Migrator::up(&db, None).await.unwrap();
    let app = router(
        AppState::new(
            db.clone(),
            "https://noxxie.example".into(),
            fake_google().await,
        ),
        vec![],
    );
    let (ana, _) = register(&app, "Ana").await;
    let created = call(
        &app,
        "POST",
        "/servers",
        Some(&ana),
        Some(json!({ "name": "Clube" })),
    )
    .await
    .1;
    let server = created["server"]["id"].as_str().unwrap();
    let channels = format!("/servers/{server}/channels");
    let channel = call(
        &app,
        "POST",
        &channels,
        Some(&ana),
        Some(json!({ "name": "geral" })),
    )
    .await
    .1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let messages = format!("/channels/{channel}/messages");
    let text = |content: &str| json!({ "clientId": Uuid::new_v4(), "content": content });
    let sent = call(
        &app,
        "POST",
        &messages,
        Some(&ana),
        Some(text("um gato preto")),
    )
    .await;
    assert_eq!(sent.0, StatusCode::OK, "{}", sent.1);
    let message = format!("{messages}/{}", sent.1["id"].as_str().unwrap());
    for (method, path, body) in [
        ("POST", messages.clone(), text("seu trav3co")),
        (
            "PATCH",
            message.clone(),
            json!({ "content": "seu trav3co" }),
        ),
        ("PATCH", "/me".into(), json!({ "name": "Traveco" })),
        ("PATCH", "/me".into(), json!({ "bio": "odeio sudacas" })),
        (
            "PATCH",
            "/me".into(),
            json!({ "pronouns": "maricón / marica" }),
        ),
        ("POST", "/servers".into(), json!({ "name": "Só sudaca" })),
        (
            "PATCH",
            format!("/servers/{server}"),
            json!({ "description": "Sem boiolas" }),
        ),
        ("POST", channels.clone(), json!({ "name": "sem-boiolas" })),
        (
            "PATCH",
            format!("/channels/{channel}"),
            json!({ "name": "sudacas" }),
        ),
        (
            "POST",
            format!("/servers/{server}/roles"),
            json!({ "name": "Travecos" }),
        ),
    ] {
        let got = call(&app, method, &path, Some(&ana), Some(body)).await;
        assert_eq!(got.0, StatusCode::BAD_REQUEST, "{method} {path} {}", got.1);
        assert!(
            got.1["error"]
                .as_str()
                .unwrap()
                .contains("não é permitido no Noxxie"),
            "{}",
            got.1
        );
    }
    let history = call(&app, "GET", &messages, Some(&ana), None).await.1;
    assert_eq!(history["messages"].as_array().unwrap().len(), 1);
    assert_eq!(history["messages"][0]["content"], "um gato preto");
}
