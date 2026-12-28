use super::*;

struct Club {
    app: Router,
    server: String,
}

impl Club {
    async fn send(&self, who: &str, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
        let body = (!body.is_null()).then_some(body);
        call(&self.app, method, path, Some(who), body).await
    }

    async fn category(&self, who: &str, body: Value) -> String {
        let path = format!("/servers/{}/categories", self.server);
        let (status, view) = self.send(who, "POST", &path, body).await;
        assert_eq!(status, StatusCode::CREATED, "{view}");
        view["id"].as_str().unwrap().to_owned()
    }

    async fn channel(&self, who: &str, body: Value) -> (String, Value) {
        let path = format!("/servers/{}/channels", self.server);
        let (status, view) = self.send(who, "POST", &path, body).await;
        assert_eq!(status, StatusCode::CREATED, "{view}");
        (view["id"].as_str().unwrap().to_owned(), view)
    }

    async fn categories(&self, who: &str) -> Vec<Value> {
        let path = format!("/servers/{}/categories", self.server);
        let (status, list) = self.send(who, "GET", &path, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        list.as_array().unwrap().clone()
    }

    async fn channels(&self, who: &str) -> Vec<Value> {
        let path = format!("/servers/{}/channels", self.server);
        let (status, list) = self.send(who, "GET", &path, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        list.as_array().unwrap().clone()
    }

    /// The list as shown: `canal` or `Categoria/canal`.
    async fn layout(&self, who: &str) -> Vec<String> {
        let categories = self.categories(who).await;
        self.channels(who)
            .await
            .iter()
            .map(|c| {
                let name = c["name"].as_str().unwrap();
                match c["categoryId"].as_str() {
                    Some(id) => {
                        let category = categories.iter().find(|k| k["id"] == id).unwrap();
                        format!("{}/{name}", category["name"].as_str().unwrap())
                    }
                    None => name.to_owned(),
                }
            })
            .collect()
    }

    async fn order(&self, who: &str, body: Value) -> StatusCode {
        let path = format!("/servers/{}/channels/move", self.server);
        self.send(who, "POST", &path, body).await.0
    }
}

async fn db() -> sea_orm::DatabaseConnection {
    let db = Database::connect(std::env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL"))
        .await
        .unwrap();
    Migrator::up(&db, None).await.unwrap();
    db
}

async fn server(app: &Router, owner: &str, members: &[&str]) -> String {
    let created = call(
        app,
        "POST",
        "/servers",
        Some(owner),
        Some(json!({ "name": "Clube" })),
    )
    .await
    .1;
    let code = created["code"].as_str().unwrap();
    for member in members {
        let path = format!("/invites/{code}/join");
        assert_eq!(
            call(app, "POST", &path, Some(member), None).await.0,
            StatusCode::OK
        );
    }
    created["server"]["id"].as_str().unwrap().to_owned()
}

/// A role with these permissions, given to these people.
async fn role(club: &Club, owner: &str, permissions: i64, people: &[&str]) -> String {
    let path = format!("/servers/{}/roles", club.server);
    let role = club
        .send(
            owner,
            "POST",
            &path,
            json!({ "name": "Cargo", "permissions": permissions }),
        )
        .await
        .1["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for person in people {
        let path = format!("/servers/{}/members/{person}/roles/{role}", club.server);
        assert_eq!(
            club.send(owner, "PUT", &path, Value::Null).await.0,
            StatusCode::OK
        );
    }
    role
}

const MANAGE_CHANNELS: i64 = 2;

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn organizing_channels_in_categories() {
    let app = router(
        AppState::new(
            db().await,
            "https://noxxie.example".into(),
            fake_google().await,
        ),
        vec![],
    );
    let (ana, _) = register(&app, "Ana").await;
    let (bia, bia_id) = register(&app, "Bia").await;
    let (caio, _) = register(&app, "Caio").await;
    let (fora, _) = register(&app, "Fora").await;
    let club = Club {
        server: server(&app, &ana, &[&bia, &caio]).await,
        app,
    };
    role(&club, &ana, MANAGE_CHANNELS, &[&bia_id]).await;

    // Channels made as before keep the order of creation.
    let mut ids = std::collections::HashMap::new();
    for (name, kind) in [("um", "text"), ("sala", "voice"), ("dois", "text")] {
        let (id, view) = club
            .channel(&ana, json!({ "name": name, "type": kind }))
            .await;
        assert!(view.get("categoryId").is_none(), "{view}");
        ids.insert(name, id);
    }
    assert_eq!(club.layout(&ana).await, ["um", "sala", "dois"]);

    // Only whoever has Gerenciar canais changes anything.
    let categories = format!("/servers/{}/categories", club.server);
    let input = json!({ "name": "Projetos" });
    for (who, expected) in [
        (&caio, StatusCode::FORBIDDEN),
        (&fora, StatusCode::FORBIDDEN),
    ] {
        assert_eq!(
            club.send(who, "POST", &categories, input.clone()).await.0,
            expected
        );
    }
    assert_eq!(
        club.send(&fora, "GET", &categories, Value::Null).await.0,
        StatusCode::FORBIDDEN
    );
    for name in ["", "   ", &"a".repeat(41)] {
        assert_eq!(
            club.send(&ana, "POST", &categories, json!({ "name": name }))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/api/realtime", listener.local_addr().unwrap());
    let live = club.app.clone();
    tokio::spawn(async move { axum::serve(listener, live).await.unwrap() });
    let (mut caio_ws, _) = socket(&url, &caio).await;
    emit(
        &mut caio_ws,
        json!({ "type": "server.watch", "serverId": club.server }),
    )
    .await;
    event(&mut caio_ws, "server.snapshot").await;

    // The first category keeps the list as the apps showed it without any:
    // text channels, then rooms.
    let projetos = club.category(&bia, json!({ "name": "  Projetos  " })).await;
    let changed = event(&mut caio_ws, "categories.changed").await;
    assert_eq!(
        changed,
        json!({ "type": "categories.changed", "serverId": club.server })
    );
    assert_eq!(club.layout(&caio).await, ["um", "dois", "sala"]);
    let geral = club.category(&ana, json!({ "name": "Geral" })).await;
    let listed = club.categories(&caio).await;
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0]["name"], "Projetos");
    assert_eq!(listed[0]["private"], false);
    assert_eq!(listed[0]["collapsed"], false);
    assert!(listed[0].get("people").is_none());

    // A channel is made in a category, last.
    let (tres, view) = club
        .channel(&ana, json!({ "name": "tres", "categoryId": geral }))
        .await;
    assert_eq!(view["categoryId"], geral.as_str());
    let created = event(&mut caio_ws, "channel.created").await;
    assert_eq!(created["channel"]["categoryId"], geral.as_str());
    let channels = format!("/servers/{}/channels", club.server);
    assert_eq!(
        club.send(
            &ana,
            "POST",
            &channels,
            json!({ "name": "x", "categoryId": Uuid::new_v4() })
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    // Moving.
    let into = |id: &str, category: Value, before: Value| json!({ "type": "channel", "id": id, "categoryId": category, "beforeId": before });
    let (um, dois, sala) = (&ids["um"], &ids["dois"], &ids["sala"]);
    for who in [&caio, &fora] {
        assert_eq!(
            club.order(who, into(um, json!(geral), Value::Null)).await,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        club.order(&bia, into(um, json!(geral), json!(tres))).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        club.order(&bia, into(sala, Value::Null, json!(dois))).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        club.layout(&caio).await,
        ["sala", "dois", "Geral/um", "Geral/tres"]
    );
    // A category takes its channels along.
    let first = json!({ "type": "category", "id": geral, "beforeId": projetos });
    assert_eq!(
        club.order(&caio, first.clone()).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(club.order(&bia, first).await, StatusCode::NO_CONTENT);
    assert_eq!(
        club.order(&bia, into(dois, json!(projetos), Value::Null))
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        club.layout(&caio).await,
        ["sala", "Geral/um", "Geral/tres", "Projetos/dois"]
    );
    // New channels, as the version before this one makes them, come last.
    club.channel(&ana, json!({ "name": "novo" })).await;
    assert_eq!(club.layout(&caio).await[..2], ["sala", "novo"]);

    // Ids of another server, unknown or out of place.
    let other = Club {
        server: server(&club.app, &fora, &[]).await,
        app: club.app.clone(),
    };
    let (alien, _) = other.channel(&fora, json!({ "name": "alheio" })).await;
    let alien_category = other.category(&fora, json!({ "name": "Alheia" })).await;
    for (body, expected) in [
        (
            into(&alien, Value::Null, Value::Null),
            StatusCode::NOT_FOUND,
        ),
        (
            into(um, json!(alien_category), Value::Null),
            StatusCode::NOT_FOUND,
        ),
        (into(um, json!(geral), json!(alien)), StatusCode::CONFLICT),
        (into(um, json!(geral), json!(sala)), StatusCode::CONFLICT),
        (into(um, json!(geral), json!(um)), StatusCode::CONFLICT),
        (
            json!({ "type": "category", "id": alien_category }),
            StatusCode::NOT_FOUND,
        ),
        (
            json!({ "type": "category", "id": geral, "beforeId": alien_category }),
            StatusCode::CONFLICT,
        ),
    ] {
        assert_eq!(club.order(&ana, body.clone()).await, expected, "{body}");
    }
    let alien_path = format!("/categories/{alien_category}");
    for method in ["PATCH", "DELETE"] {
        assert_eq!(
            club.send(&ana, method, &alien_path, json!({ "name": "Minha" }))
                .await
                .0,
            StatusCode::FORBIDDEN
        );
    }

    // Two people moving at once each keep what they did.
    let (a, b) = tokio::join!(
        club.order(&ana, into(&tres, json!(geral), json!(um))),
        club.order(&bia, into(sala, json!(projetos), json!(dois)))
    );
    assert_eq!((a, b), (StatusCode::NO_CONTENT, StatusCode::NO_CONTENT));
    assert_eq!(
        club.layout(&ana).await,
        [
            "novo",
            "Geral/tres",
            "Geral/um",
            "Projetos/sala",
            "Projetos/dois"
        ]
    );

    // Renaming.
    let path = format!("/categories/{geral}");
    assert_eq!(
        club.send(&caio, "PATCH", &path, json!({ "name": "Nada" }))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let renamed = club
        .send(&bia, "PATCH", &path, json!({ "name": "Conversa" }))
        .await;
    assert_eq!(renamed.0, StatusCode::OK, "{}", renamed.1);
    assert_eq!(renamed.1["name"], "Conversa");

    // Closing one is each person's, on all their devices.
    let (mut phone, _) = socket(&url, &caio).await;
    let collapse = format!("/categories/{geral}/collapse");
    assert_eq!(
        club.send(&fora, "PUT", &collapse, Value::Null).await.0,
        StatusCode::FORBIDDEN
    );
    for _ in 0..2 {
        assert_eq!(
            club.send(&caio, "PUT", &collapse, Value::Null).await.0,
            StatusCode::NO_CONTENT
        );
    }
    let closed = event(&mut phone, "category.collapsed").await;
    assert_eq!(closed["categoryId"], geral.as_str());
    assert_eq!(closed["collapsed"], true);
    assert_eq!(club.categories(&caio).await[0]["collapsed"], true);
    assert_eq!(club.categories(&ana).await[0]["collapsed"], false);
    club.send(&caio, "DELETE", &collapse, Value::Null).await;
    assert_eq!(club.categories(&caio).await[0]["collapsed"], false);

    // Deleting only the category moves its channels up, in order.
    assert_eq!(
        club.send(&caio, "DELETE", &path, Value::Null).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        club.send(
            &bia,
            "DELETE",
            &format!("{path}?channels=tudo"),
            Value::Null
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        club.send(&bia, "DELETE", &path, Value::Null).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        club.layout(&caio).await,
        ["novo", "tres", "um", "Projetos/sala", "Projetos/dois"]
    );
    // Or its channels go with it.
    let path = format!("/categories/{projetos}?channels=delete");
    assert_eq!(
        club.send(&ana, "DELETE", &path, Value::Null).await.0,
        StatusCode::NO_CONTENT
    );
    let gone = [
        event(&mut caio_ws, "channel.deleted").await["channelId"].clone(),
        event(&mut caio_ws, "channel.deleted").await["channelId"].clone(),
    ];
    assert_eq!(gone, [json!(sala), json!(dois)]);
    assert_eq!(club.layout(&caio).await, ["novo", "tres", "um"]);
    assert!(club.categories(&caio).await.is_empty());
    assert_eq!(
        club.send(&ana, "DELETE", &path, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );

    // The limit.
    for i in 0..50 {
        club.category(&ana, json!({ "name": format!("C{i}") }))
            .await;
    }
    assert_eq!(
        club.send(&ana, "POST", &categories, input).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn private_categories_hand_their_access_to_the_channels() {
    let app = router(
        AppState::new(
            db().await,
            "https://noxxie.example".into(),
            fake_google().await,
        ),
        vec![],
    );
    let (ana, _) = register(&app, "Ana").await;
    // Bia and Davi manage channels; only Bia is let in.
    let (bia, bia_id) = register(&app, "Bia").await;
    let (caio, caio_id) = register(&app, "Caio").await;
    let (davi, davi_id) = register(&app, "Davi").await;
    let club = Club {
        server: server(&app, &ana, &[&bia, &caio, &davi]).await,
        app,
    };
    role(&club, &ana, MANAGE_CHANNELS, &[&bia_id, &davi_id]).await;
    let board = role(&club, &ana, 0, &[]).await;
    let (aberto, _) = club.channel(&ana, json!({ "name": "aberto" })).await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/api/realtime", listener.local_addr().unwrap());
    let live = club.app.clone();
    tokio::spawn(async move { axum::serve(listener, live).await.unwrap() });
    let (mut davi_ws, _) = socket(&url, &davi).await;
    emit(
        &mut davi_ws,
        json!({ "type": "server.watch", "serverId": club.server }),
    )
    .await;
    event(&mut davi_ws, "server.snapshot").await;

    let categories = format!("/servers/{}/categories", club.server);
    assert_eq!(
        club.send(
            &ana,
            "POST",
            &categories,
            json!({ "name": "X", "private": true, "roles": [Uuid::new_v4()] })
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let diretoria = club
        .category(
            &ana,
            json!({ "name": "Diretoria", "private": true, "roles": [board], "members": [bia_id] }),
        )
        .await;
    let path = format!("/categories/{diretoria}");
    let seen = club.categories(&bia).await;
    assert_eq!(seen[0]["private"], true);
    assert_eq!(seen[0]["people"], 2);
    let access = club
        .send(&bia, "GET", &format!("{path}/access"), Value::Null)
        .await;
    assert_eq!(
        access.1,
        json!({ "private": true, "roles": [board], "members": [bia_id] })
    );
    // Whoever makes a private category keeps seeing it.
    let own = club
        .category(&davi, json!({ "name": "Do Davi", "private": true }))
        .await;
    assert_eq!(club.categories(&davi).await.len(), 1);

    // A channel made in it follows its access, whatever is asked.
    let (cofre, view) = club
        .channel(
            &bia,
            json!({ "name": "cofre", "categoryId": diretoria, "private": false }),
        )
        .await;
    assert_eq!(view["private"], true);
    assert_eq!(
        club.layout(&bia).await,
        ["aberto", "Diretoria/cofre"].map(String::from)
    );
    let messages = format!("/channels/{cofre}/messages");
    for who in [&caio, &davi] {
        assert_eq!(club.layout(who).await, ["aberto"]);
        assert_eq!(
            club.send(who, "GET", &messages, Value::Null).await.0,
            StatusCode::NOT_FOUND
        );
    }

    // Davi manages channels, but the category doesn't exist for him: every
    // answer is the one an unknown id gets.
    let into = |id: &str, category: Value, before: Value| json!({ "type": "channel", "id": id, "categoryId": category, "beforeId": before });
    let unknown = Uuid::new_v4().to_string();
    for id in [&diretoria, &unknown] {
        let path = format!("/categories/{id}");
        let nothing = json!({ "error": "Categoria não encontrada." });
        for (method, path, body) in [
            ("PATCH", path.clone(), json!({ "name": "Minha" })),
            (
                "PATCH",
                path.clone(),
                json!({ "access": { "private": false } }),
            ),
            ("DELETE", path.clone(), Value::Null),
            ("DELETE", format!("{path}?channels=delete"), Value::Null),
            ("GET", format!("{path}/access"), Value::Null),
            ("PUT", format!("{path}/collapse"), Value::Null),
            (
                "POST",
                format!("/servers/{}/channels", club.server),
                json!({ "name": "x", "categoryId": id }),
            ),
            (
                "POST",
                format!("/servers/{}/channels/move", club.server),
                into(&aberto, json!(id), Value::Null),
            ),
            (
                "POST",
                format!("/servers/{}/channels/move", club.server),
                json!({ "type": "category", "id": id }),
            ),
        ] {
            let answer = club.send(&davi, method, &path, body).await;
            assert_eq!(
                answer,
                (StatusCode::NOT_FOUND, nothing.clone()),
                "{method} {path}"
            );
        }
        let before = json!({ "type": "category", "id": own, "beforeId": id });
        assert_eq!(club.order(&davi, before).await, StatusCode::CONFLICT);
    }
    for id in [&cofre, &unknown] {
        assert_eq!(
            club.order(&davi, into(id, Value::Null, Value::Null)).await,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            club.order(&davi, into(&aberto, Value::Null, json!(id)))
                .await,
            StatusCode::CONFLICT
        );
    }

    // Moved in, a public channel follows the access; moved out, it stays as
    // it is.
    assert_eq!(
        club.order(&bia, into(&aberto, json!(diretoria), json!(cofre)))
            .await,
        StatusCode::NO_CONTENT
    );
    assert!(club.layout(&davi).await.is_empty());
    assert_eq!(
        club.layout(&bia).await,
        ["Diretoria/aberto", "Diretoria/cofre"]
    );
    assert_eq!(
        club.order(&bia, into(&aberto, Value::Null, Value::Null))
            .await,
        StatusCode::NO_CONTENT
    );
    assert!(club.layout(&davi).await.is_empty());
    assert_eq!(club.channels(&bia).await[0]["private"], true);

    // Everything sent to Davi so far never named what he doesn't see.
    emit(&mut davi_ws, json!({ "type": "ping" })).await;
    while let Ok(Some(Ok(frame))) =
        tokio::time::timeout(std::time::Duration::from_millis(400), davi_ws.next()).await
    {
        if let Message::Text(text) = frame {
            for secret in [&diretoria, &cofre, "Diretoria", "cofre"] {
                assert!(!text.contains(secret), "{text}");
            }
        }
    }

    // A channel seen by someone who doesn't see its category shows without
    // one, and moving it among those changes nothing.
    let channel_access = format!("/channels/{cofre}/access");
    let opened = json!({ "private": true, "members": [bia_id, davi_id] });
    assert_eq!(
        club.send(&ana, "PUT", &channel_access, opened).await.0,
        StatusCode::OK
    );
    let shown = club.channels(&davi).await;
    assert_eq!(shown.len(), 1);
    assert!(shown[0].get("categoryId").is_none(), "{shown:?}");
    assert_eq!(
        club.order(&davi, into(&cofre, Value::Null, Value::Null))
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(club.layout(&ana).await, ["aberto", "Diretoria/cofre"]);

    // Editing the category's access applies it to its channels.
    let everyone_out = json!({ "access": { "private": true, "members": [bia_id, caio_id] } });
    assert_eq!(
        club.send(&caio, "PATCH", &path, everyone_out.clone())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let updated = club.send(&bia, "PATCH", &path, everyone_out).await;
    assert_eq!(updated.0, StatusCode::OK, "{}", updated.1);
    assert_eq!(updated.1["people"], 3);
    assert_eq!(club.layout(&caio).await, ["Diretoria/cofre"]);
    assert!(club.layout(&davi).await.is_empty());
    // Renaming alone leaves the access of a channel changed on its own.
    let only_owner = json!({ "private": true });
    club.send(&ana, "PUT", &channel_access, only_owner).await;
    club.send(&bia, "PATCH", &path, json!({ "name": "Direção" }))
        .await;
    assert!(club.layout(&caio).await.is_empty());

    // Bia sees the category but no longer that channel: she neither opens it
    // to herself nor deletes it.
    let public = json!({ "access": { "private": false } });
    assert_eq!(
        club.send(&bia, "PATCH", &path, public).await.0,
        StatusCode::OK
    );
    assert_eq!(club.layout(&bia).await, ["aberto"]);
    assert_eq!(
        club.send(&bia, "GET", &messages, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
    let (plano, _) = club
        .channel(&bia, json!({ "name": "plano", "categoryId": diretoria }))
        .await;
    assert_eq!(
        club.send(
            &bia,
            "DELETE",
            &format!("{path}?channels=delete"),
            Value::Null
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(club.layout(&ana).await, ["aberto", "cofre"]);
    assert_eq!(
        club.send(
            &ana,
            "GET",
            &format!("/channels/{plano}/messages"),
            Value::Null
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        club.send(&bia, "GET", &messages, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
}
