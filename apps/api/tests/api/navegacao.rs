//! Direct messages in the global search: apart from the servers' results, each
//! group with its own cursor, and only for who takes part in the conversation.
use super::*;

/// The ids of one group of a search.
fn ids(found: &Value, group: &str) -> Vec<String> {
    found[group]
        .as_array()
        .unwrap_or_else(|| panic!("{group} missing: {found}"))
        .iter()
        .map(|hit| hit["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn search_finds_direct_messages_only_for_their_participants() {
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
    let tag = format!("nav{}", &Uuid::new_v4().simple().to_string()[..10]);
    let (ana, ana_id) = register(&app, "Ana Busca").await;
    let (bruno, bruno_id) = register(&app, "Bruno Busca").await;
    let (carla, carla_id) = register(&app, "Carla Busca").await;
    let (stranger, _) = register(&app, "Fora Busca").await;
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
    for person in [&bruno, &carla] {
        call(
            &app,
            "POST",
            &format!("/invites/{code}/join"),
            Some(person),
            None,
        )
        .await;
    }
    let text = call(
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
    let dm = |token: &str, user: &str| {
        let (app, token, user) = (app.clone(), token.to_owned(), user.to_owned());
        async move {
            let (status, opened) = call(
                &app,
                "POST",
                "/dms",
                Some(&token),
                Some(json!({ "userId": user })),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{opened}");
            opened["channel"]["id"].as_str().unwrap().to_owned()
        }
    };
    let ana_bruno = dm(&ana, &bruno_id).await;
    // Carla has conversations too, just not this one.
    let ana_carla = dm(&ana, &carla_id).await;

    // More than one page in each group, interleaved so the ids overlap.
    let write = |channel: String, author: String, content: String| {
        let db = db.clone();
        async move {
            db.query_one(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "INSERT INTO messages (channel_id, client_id, author_id, content)
                 VALUES ($1, $2, $3, $4) RETURNING id",
                [
                    Uuid::parse_str(&channel).unwrap().into(),
                    Uuid::new_v4().into(),
                    Uuid::parse_str(&author).unwrap().into(),
                    content.into(),
                ],
            ))
            .await
            .unwrap()
            .unwrap()
            .try_get::<i64>("", "id")
            .unwrap()
        }
    };
    let (mut private, mut public) = (Vec::new(), Vec::new());
    for n in 0..25 {
        let author = if n % 2 == 0 { &ana_id } else { &bruno_id };
        private.push(
            write(
                ana_bruno.clone(),
                author.clone(),
                format!("Orçamento {tag} {n}"),
            )
            .await
            .to_string(),
        );
        public.push(
            write(text.clone(), ana_id.clone(), format!("Orçamento {tag} {n}"))
                .await
                .to_string(),
        );
    }
    private.reverse();
    public.reverse();
    let removed = write(
        ana_bruno.clone(),
        bruno_id.clone(),
        format!("Orçamento {tag} moderado"),
    )
    .await;
    db.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "UPDATE messages SET moderated = 'message' WHERE id = $1",
        [removed.into()],
    ))
    .await
    .unwrap();

    let search = |token: &str, extra: String| {
        let (app, token, path) = (
            app.clone(),
            token.to_owned(),
            format!("/search?q=or%C3%A7amento%20{tag}{extra}"),
        );
        async move {
            let (status, found) = call(&app, "GET", &path, Some(&token), None).await;
            assert_eq!(status, StatusCode::OK, "{found}");
            found
        }
    };

    // First page: both groups, the direct one apart from the servers' results.
    let first = search(&ana, String::new()).await;
    assert_eq!(ids(&first, "messages"), public[..20]);
    assert_eq!(ids(&first, "directMessages"), private[..20]);
    assert!(
        first["messages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|hit| hit["serverId"] == json!(server) && hit["serverName"] == "Clube"),
        "older clients expect a server in every one of these: {first}"
    );
    // Each result says who the conversation is with, whoever wrote it.
    for hit in first["directMessages"].as_array().unwrap() {
        assert_eq!(hit["user"]["id"], json!(bruno_id));
        assert_eq!(hit["channelId"], json!(ana_bruno));
        assert!(hit.get("serverId").is_none());
    }
    assert_eq!(first["directMessages"][0]["author"]["id"], json!(ana_id));
    assert_eq!(first["directMessages"][1]["author"]["id"], json!(bruno_id));

    // Loading more of one group brings nothing of the other again.
    let cursor = first["nextCursor"].as_str().unwrap();
    let direct = first["nextDirectCursor"].as_str().unwrap();
    let more = search(&ana, format!("&before={cursor}")).await;
    assert_eq!(ids(&more, "messages"), public[20..]);
    assert!(ids(&more, "directMessages").is_empty());
    assert_eq!(more["nextCursor"], Value::Null);
    assert_eq!(more["nextDirectCursor"], Value::Null);
    let more = search(&ana, format!("&beforeDirect={direct}")).await;
    assert_eq!(ids(&more, "directMessages"), private[20..]);
    assert!(ids(&more, "messages").is_empty());
    assert!(ids(&more, "channels").is_empty());
    assert_eq!(more["nextCursor"], Value::Null);
    assert_eq!(more["nextDirectCursor"], Value::Null);
    let both = search(&ana, format!("&before={cursor}&beforeDirect={direct}")).await;
    assert_eq!(ids(&both, "messages"), public[20..]);
    assert_eq!(ids(&both, "directMessages"), private[20..]);

    // The other participant finds them too, named after who they talk to.
    let theirs = search(&bruno, String::new()).await;
    assert_eq!(ids(&theirs, "directMessages"), private[..20]);
    assert_eq!(theirs["directMessages"][0]["user"]["id"], json!(ana_id));

    // Nobody else does, with or without a cursor: neither a member of the same
    // server who talks to one of the two, nor someone from outside.
    for person in [&carla, &stranger] {
        for extra in [
            String::new(),
            format!("&beforeDirect={direct}"),
            format!("&beforeDirect={}", i64::MAX),
            format!("&before={cursor}&beforeDirect={direct}"),
        ] {
            let found = search(person, extra.clone()).await;
            assert!(ids(&found, "directMessages").is_empty(), "{extra}: {found}");
            assert_eq!(found["nextDirectCursor"], Value::Null);
        }
    }
    // Each person's own conversations still work.
    let own = write(
        ana_carla.clone(),
        ana_id.clone(),
        format!("Orçamento {tag} só da Carla"),
    )
    .await
    .to_string();
    let found = search(&carla, String::new()).await;
    assert_eq!(ids(&found, "directMessages"), std::slice::from_ref(&own));
    let found = search(&bruno, String::new()).await;
    assert!(!ids(&found, "directMessages").contains(&own));

    // A malformed cursor is refused without details.
    let (status, _) = call(
        &app,
        "GET",
        &format!("/search?q={tag}&beforeDirect=abc"),
        Some(&ana),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn reads_say_where_the_unread_messages_start() {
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
    let (ana, _) = register(&app, "Ana Leitura").await;
    let (bruno, _) = register(&app, "Bruno Leitura").await;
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
    let text = call(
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
    let send = |content: &str| {
        let (app, ana, path) = (
            app.clone(),
            ana.clone(),
            format!("/channels/{text}/messages"),
        );
        let body = json!({ "clientId": Uuid::new_v4(), "content": content });
        async move {
            let (status, sent) = call(&app, "POST", &path, Some(&ana), Some(body)).await;
            assert_eq!(status, StatusCode::OK, "{sent}");
            sent["id"].as_str().unwrap().to_owned()
        }
    };
    let read = |token: &str| {
        let (app, token, text) = (app.clone(), token.to_owned(), text.clone());
        async move {
            call(&app, "GET", "/reads", Some(&token), None)
                .await
                .1
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["channelId"] == json!(text))
                .unwrap()
                .clone()
        }
    };
    send("antes de entrar").await;
    call(
        &app,
        "POST",
        &format!("/invites/{code}/join"),
        Some(&bruno),
        None,
    )
    .await;
    assert_eq!(read(&bruno).await["firstUnreadId"], Value::Null);

    // Never opened: without a marker, what came before joining is not unread.
    let first = send("primeira").await;
    let second = send("segunda").await;
    let state = read(&bruno).await;
    assert_eq!(state["lastReadId"], "0");
    assert_eq!(state["unread"], 2);
    assert_eq!(state["firstUnreadId"], json!(first));
    // One's own messages are never unread.
    assert_eq!(read(&ana).await["firstUnreadId"], Value::Null);

    let marked = call(
        &app,
        "POST",
        &format!("/channels/{text}/read"),
        Some(&bruno),
        Some(json!({ "messageId": first })),
    )
    .await;
    assert_eq!(marked.0, StatusCode::OK, "{}", marked.1);
    // Halfway: the other devices keep a badge for what is left.
    assert_eq!(marked.1["unread"], 1);
    assert_eq!(read(&bruno).await["firstUnreadId"], json!(second));
}
