//! The server's own word filter and the timeouts.
use super::*;
use std::time::Duration;

async fn setup() -> (Router, sea_orm::DatabaseConnection) {
    let db = Database::connect(std::env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL"))
        .await
        .unwrap();
    Migrator::up(&db, None).await.unwrap();
    let app = router(
        AppState::new(
            db.clone(),
            "https://noxxie.example".into(),
            fake_google().await,
        )
        .with_uploads(std::env::temp_dir().join(format!("noxxie-test-{}", Uuid::new_v4()))),
        vec![],
    );
    (app, db)
}

fn id(value: &Value) -> String {
    value["id"].as_str().expect("an id").to_owned()
}

fn text(content: &str) -> Option<Value> {
    Some(json!({ "clientId": Uuid::new_v4(), "content": content }))
}

/// A request that must go through.
async fn done(app: &Router, method: &str, path: &str, token: &str, body: Option<Value>) -> Value {
    let (status, value) = call(app, method, path, Some(token), body).await;
    assert!(status.is_success(), "{method} {path} {status} {value}");
    value
}

/// A server of `owner` where everyone else entered: (server, invite code).
async fn server_of(app: &Router, owner: &str, others: &[&str]) -> (String, String) {
    let created = done(
        app,
        "POST",
        "/servers",
        owner,
        Some(json!({ "name": "Clube" })),
    )
    .await;
    let code = created["code"].as_str().unwrap().to_owned();
    for token in others {
        done(app, "POST", &format!("/invites/{code}/join"), token, None).await;
    }
    (id(&created["server"]), code)
}

async fn channel(app: &Router, owner: &str, server: &str, input: Value) -> String {
    let path = format!("/servers/{server}/channels");
    id(&done(app, "POST", &path, owner, Some(input)).await)
}

/// A role just above @everyone, given to these people.
async fn role(
    app: &Router,
    owner: &str,
    server: &str,
    permissions: i64,
    people: &[&str],
) -> String {
    let role = id(&done(
        app,
        "POST",
        &format!("/servers/{server}/roles"),
        owner,
        Some(json!({ "name": "Cargo", "permissions": permissions })),
    )
    .await);
    for person in people {
        let path = format!("/servers/{server}/members/{person}/roles/{role}");
        done(app, "PUT", &path, owner, None).await;
    }
    role
}

async fn listen(app: &Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/api/realtime", listener.local_addr().unwrap());
    let app = app.clone();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

/// What arrives in the next moments.
async fn heard(socket: &mut Socket) -> Vec<Value> {
    let mut events = Vec::new();
    let end = tokio::time::Instant::now() + Duration::from_millis(400);
    while let Ok(Some(Ok(frame))) = tokio::time::timeout_at(end, socket.next()).await {
        if let Message::Text(text) = frame {
            events.push(serde_json::from_str(&text).unwrap());
        }
    }
    events
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn each_server_refuses_its_own_words_and_links() {
    let (app, _) = setup().await;
    let (ana, _) = register(&app, "Ana").await;
    let (bia, bia_id) = register(&app, "Bia").await;
    let (caio, caio_id) = register(&app, "Caio").await;
    let (fora, _) = register(&app, "Fora").await;
    let (davi, davi_id) = register(&app, "Davi").await;
    let (server, _) = server_of(&app, &ana, &[&bia, &caio, &davi]).await;
    let (other, _) = server_of(&app, &fora, &[&bia]).await;
    let general = channel(&app, &ana, &server, json!({ "name": "geral" })).await;
    let memes = channel(&app, &ana, &server, json!({ "name": "memes" })).await;
    let room = channel(
        &app,
        &ana,
        &server,
        json!({ "name": "sala", "type": "voice" }),
    )
    .await;
    let secret = channel(
        &app,
        &ana,
        &server,
        json!({ "name": "financeiro", "private": true }),
    )
    .await;
    let elsewhere = channel(&app, &fora, &other, json!({ "name": "geral" })).await;
    // Caio edits the filter but doesn't see the private channel.
    let editors = role(&app, &ana, &server, 4096, &[&caio_id]).await;
    // Davi has every other permission, Gerenciar servidor included.
    role(&app, &ana, &server, 4095, &[&davi_id]).await;
    let free = role(&app, &ana, &server, 0, &[]).await;
    let foreign = role(&app, &fora, &other, 0, &[]).await;
    let path = format!("/servers/{server}/filter");
    let trial = format!("{path}/test");

    let empty = done(&app, "GET", &path, &caio, None).await;
    assert_eq!(
        empty,
        json!({ "enabled": true, "words": [], "links": [], "roles": [], "channels": [] })
    );
    let input = |roles: &[&String], channels: &[&String]| {
        json!({
            "enabled": true,
            "words": ["Otário", "OTARIO", "cara de pau"],
            "links": ["https://www.Bit.ly/x"],
            "roles": roles, "channels": channels
        })
    };
    let trying = json!({ "content": "oi", "words": [], "links": [] });
    // Without its own permission, or from outside, nobody reads or changes it.
    for token in [&bia, &davi, &fora] {
        for (method, path, body) in [
            ("GET", &path, None),
            ("PUT", &path, Some(input(&[], &[]))),
            ("POST", &trial, Some(trying.clone())),
        ] {
            let got = call(&app, method, path, Some(token), body).await;
            assert_eq!(got.0, StatusCode::FORBIDDEN, "{method} {path} {}", got.1);
            assert!(got.1.get("words").is_none());
        }
    }
    assert_eq!(
        call(&app, "GET", &path, None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    // Roles and channels of another server, @everyone, and a channel the
    // editor doesn't see (told like one that doesn't exist).
    let mut answers = Vec::new();
    for body in [
        input(&[&foreign], &[]),
        input(&[&server], &[]),
        input(&[], &[&elsewhere]),
        input(&[], &[&secret]),
        json!({ "enabled": true, "words": ["a"], "links": [] }),
        json!({ "enabled": true, "words": [], "links": ["site"] }),
        json!({ "enabled": true, "words": vec!["ab"; 201], "links": [] }),
    ] {
        let got = call(&app, "PUT", &path, Some(&caio), Some(body)).await;
        assert_eq!(got.0, StatusCode::BAD_REQUEST, "{}", got.1);
        answers.push(got.1);
    }
    assert_eq!(answers[2], answers[3]);
    assert_eq!(done(&app, "GET", &path, &caio, None).await, empty);

    // The owner leaves the private channel out; Caio never hears of it, and
    // saving doesn't undo it.
    let saved = done(
        &app,
        "PUT",
        &path,
        &ana,
        Some(input(&[&free], &[&secret, &memes])),
    )
    .await;
    assert_eq!(saved["words"], json!(["otário", "cara de pau"]));
    assert_eq!(saved["links"], json!(["bit.ly"]));
    assert_eq!(saved["channels"].as_array().unwrap().len(), 2);
    let seen = done(&app, "GET", &path, &caio, None).await;
    assert_eq!(seen["channels"], json!([memes]));
    let saved = done(&app, "PUT", &path, &caio, Some(input(&[&free], &[&memes]))).await;
    assert_eq!(saved, seen);
    let kept = done(&app, "GET", &path, &ana, None).await;
    assert!(kept["channels"].to_string().contains(&secret), "{kept}");

    // Full lists fit in a request.
    let words: Vec<_> = (0..200).map(|i| format!("{}{i}", "á".repeat(45))).collect();
    let links: Vec<_> = (0..200)
        .map(|i| format!("{}{i}.com", "a".repeat(50)))
        .collect();
    let big = json!({ "content": "ok", "words": words, "links": links });
    done(&app, "POST", &trial, &caio, Some(big)).await;
    // The test says every term, of the lists being edited.
    let tried = done(
        &app,
        "POST",
        &trial,
        &caio,
        Some(json!({ "content": "Seu IDIOTA, entra: go.bit.ly/x", "words": ["idiota"], "links": ["bit.ly"] })),
    )
    .await;
    assert_eq!(
        tried["matches"],
        json!([{ "kind": "word", "term": "idiota" }, { "kind": "link", "term": "bit.ly" }])
    );

    // Sending and editing, in text channels and in the chat of a room.
    let messages = |channel: &str| format!("/channels/{channel}/messages");
    let sent = done(&app, "POST", &messages(&general), &bia, text("bom dia")).await;
    let message = format!("{}/{}", messages(&general), id(&sent));
    for (method, path, body, kind, term) in [
        (
            "POST",
            messages(&general),
            text("seu OTARIO"),
            "word",
            "otário",
        ),
        (
            "POST",
            messages(&room),
            text("seu otário"),
            "word",
            "otário",
        ),
        (
            "POST",
            messages(&general),
            text("[veja](https://bit.ly/x)"),
            "link",
            "bit.ly",
        ),
        (
            "PATCH",
            message.clone(),
            Some(json!({ "content": "entra em bit.ly/x" })),
            "link",
            "bit.ly",
        ),
    ] {
        let got = call(&app, method, &path, Some(&bia), body).await;
        assert_eq!(got.0, StatusCode::BAD_REQUEST, "{method} {path} {}", got.1);
        assert_eq!(got.1["code"], "server_filter");
        assert_eq!(
            (&got.1["kind"], &got.1["term"]),
            (&json!(kind), &json!(term))
        );
        assert!(got.1["error"].as_str().unwrap().contains("Clube"));
    }
    let history = done(&app, "GET", &messages(&general), &bia, None).await;
    assert_eq!(history["messages"].as_array().unwrap().len(), 1);
    assert_eq!(history["messages"][0]["content"], "bom dia");
    for ok in ["otários", "https://abit.ly/x", "bit.lyon"] {
        done(&app, "POST", &messages(&general), &bia, text(ok)).await;
    }
    // The general filter still holds, also in a channel left out.
    done(&app, "POST", &messages(&memes), &bia, text("seu otário")).await;
    let got = call(
        &app,
        "POST",
        &messages(&memes),
        Some(&bia),
        text("seu trav3co"),
    )
    .await;
    assert_eq!(got.0, StatusCode::BAD_REQUEST);
    assert!(got.1.get("code").is_none());
    // Only a file: there is no text to check.
    let (status, file) = upload(&app, &bia, "otario.txt", b"oi".to_vec()).await;
    assert!(status.is_success(), "{file}");
    done(
        &app,
        "POST",
        &messages(&general),
        &bia,
        Some(json!({ "clientId": Uuid::new_v4(), "content": "", "files": [id(&file)] })),
    )
    .await;
    // Another server and a direct conversation have nothing to do with it.
    done(&app, "POST", &messages(&elsewhere), &bia, text("otário")).await;
    done(
        &app,
        "POST",
        "/friends/requests",
        &ana,
        Some(json!({ "userId": bia_id })),
    )
    .await;
    let ana_id = id(&done(&app, "GET", "/me", &ana, None).await);
    done(
        &app,
        "POST",
        &format!("/friends/requests/{ana_id}/accept"),
        &bia,
        None,
    )
    .await;
    let dm = done(
        &app,
        "POST",
        "/dms",
        &ana,
        Some(json!({ "userId": bia_id })),
    )
    .await;
    let dm = id(&dm["channel"]);
    done(&app, "POST", &messages(&dm), &bia, text("otário bit.ly")).await;

    // A role left out, while the person has it.
    let given = format!("/servers/{server}/members/{bia_id}/roles/{free}");
    done(&app, "PUT", &given, &ana, None).await;
    done(&app, "POST", &messages(&general), &bia, text("otário")).await;
    done(&app, "DELETE", &given, &ana, None).await;
    let again = call(
        &app,
        "POST",
        &messages(&general),
        Some(&bia),
        text("otário"),
    )
    .await;
    assert_eq!(again.0, StatusCode::BAD_REQUEST);
    // Turned off, it refuses nothing and keeps the lists.
    let mut off = input(&[&editors], &[]);
    off["enabled"] = json!(false);
    let saved = done(&app, "PUT", &path, &ana, Some(off)).await;
    assert_eq!(saved["words"], json!(["otário", "cara de pau"]));
    done(&app, "POST", &messages(&general), &bia, text("otário")).await;
    // A deleted role or channel leaves the lists.
    done(
        &app,
        "DELETE",
        &format!("/servers/{server}/roles/{editors}"),
        &ana,
        None,
    )
    .await;
    assert_eq!(
        done(&app, "GET", &path, &ana, None).await["roles"],
        json!([])
    );
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn a_timeout_silences_until_it_ends() {
    let (app, db) = setup().await;
    let (ana, ana_id) = register(&app, "Ana").await;
    let (diego, diego_id) = register(&app, "Diego").await;
    let (eva, eva_id) = register(&app, "Eva").await;
    let (bia, bia_id) = register(&app, "Bia").await;
    let (caio, caio_id) = register(&app, "Caio").await;
    let (fora, fora_id) = register(&app, "Fora").await;
    let (server, code) = server_of(&app, &ana, &[&diego, &eva, &bia, &caio]).await;
    let (other, _) = server_of(&app, &fora, &[&bia]).await;
    let general = channel(&app, &ana, &server, json!({ "name": "geral" })).await;
    let elsewhere = channel(&app, &fora, &other, json!({ "name": "geral" })).await;
    let mut rooms = Vec::new();
    for name in ["sala", "outra"] {
        let input = json!({ "name": name, "type": "voice" });
        rooms.push(channel(&app, &ana, &server, input).await);
    }
    // Diego and Eva moderate (timeouts and moving people), at the same level.
    role(&app, &ana, &server, 2048 | 1024, &[&diego_id, &eva_id]).await;
    let list = format!("/servers/{server}/timeouts");
    let of = |person: &str| format!("{list}/{person}");
    let input =
        |seconds: i64, reason: &str| Some(json!({ "durationSeconds": seconds, "reason": reason }));

    // Without the permission, or from outside.
    for token in [&caio, &fora] {
        for (method, path, body) in [
            ("GET", list.clone(), None),
            ("PUT", of(&bia_id), input(60, "Spam no geral")),
            ("DELETE", of(&bia_id), None),
        ] {
            let got = call(&app, method, &path, Some(token), body).await;
            assert_eq!(got.0, StatusCode::FORBIDDEN, "{method} {path} {}", got.1);
        }
    }
    // The owner, someone at the same level and oneself.
    for person in [&ana_id, &eva_id, &diego_id] {
        for (method, body) in [("PUT", input(60, "Spam no geral")), ("DELETE", None)] {
            let got = call(&app, method, &of(person), Some(&diego), body).await;
            assert_eq!(got.0, StatusCode::FORBIDDEN, "{method} {}", got.1);
        }
    }
    let own = call(&app, "PUT", &of(&ana_id), Some(&ana), input(60, "Teste")).await;
    assert_eq!(own.0, StatusCode::FORBIDDEN);
    for (seconds, reason) in [
        (61, "Spam"),
        (0, "Spam"),
        (-60, "Spam"),
        (60, " "),
        (60, "ab"),
    ] {
        let got = call(
            &app,
            "PUT",
            &of(&bia_id),
            Some(&diego),
            input(seconds, reason),
        )
        .await;
        assert_eq!(got.0, StatusCode::BAD_REQUEST, "{seconds} {reason}");
    }
    let absent = call(&app, "PUT", &of(&fora_id), Some(&diego), input(60, "Spam")).await;
    assert_eq!(absent.0, StatusCode::NOT_FOUND);
    let nothing = call(&app, "DELETE", &of(&bia_id), Some(&diego), None).await;
    assert_eq!(nothing.0, StatusCode::NOT_FOUND);

    // Bia is in a call with Caio.
    let messages = format!("/channels/{general}/messages");
    let sent = done(&app, "POST", &messages, &bia, text("oi")).await;
    let message = format!("{messages}/{}", id(&sent));
    let reaction = format!("{message}/reactions/%F0%9F%91%8D");
    done(&app, "PUT", &reaction, &bia, None).await;
    let url = listen(&app).await;
    let (mut bia_ws, _) = socket(&url, &bia).await;
    let (mut caio_ws, _) = socket(&url, &caio).await;
    let (mut diego_ws, _) = socket(&url, &diego).await;
    let join = |room: &str| json!({ "type": "voice.join", "channelId": room, "muted": false, "deafened": false, "resume": true });
    for ws in [&mut caio_ws, &mut bia_ws] {
        emit(ws, json!({ "type": "server.watch", "serverId": server })).await;
        emit(ws, join(&rooms[0])).await;
        event(ws, "voice.joined").await;
    }
    heard(&mut caio_ws).await;

    // Two moderators at once: one timeout.
    let bia_path = of(&bia_id);
    let (one, two) = tokio::join!(
        call(
            &app,
            "PUT",
            &bia_path,
            Some(&diego),
            input(3600, "Ofensas no #geral")
        ),
        call(
            &app,
            "PUT",
            &bia_path,
            Some(&eva),
            input(3600, "Ofensas no #geral")
        ),
    );
    let mut statuses = [one.0, two.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);

    // She hears why and until when, and is out of the call.
    let told = event(&mut bia_ws, "timeout.updated").await;
    assert_eq!(told["serverId"], server.as_str());
    assert_eq!(told["timeout"]["reason"], "Ofensas no #geral");
    assert_eq!(told["timeout"]["serverName"], "Clube");
    let left = event(&mut bia_ws, "voice.left").await;
    assert_eq!(left["reason"], "disconnected");
    // Moderators hear that the list changed; the server hears nothing of it.
    let changed = event(&mut diego_ws, "timeouts.changed").await;
    assert_eq!(
        changed,
        json!({ "type": "timeouts.changed", "serverId": server })
    );
    let public = heard(&mut caio_ws).await;
    assert!(public
        .iter()
        .any(|e| e["type"] == "voice.participants"
            && e["participants"].as_array().unwrap().len() == 1));
    let public = json!(public).to_string();
    assert!(
        !public.contains("Ofensas") && !public.contains("timeout"),
        "{public}"
    );

    let mine = done(&app, "GET", "/me/timeouts", &bia, None).await;
    assert_eq!(mine[0], told["timeout"]);
    assert!(mine[0].get("by").is_none());
    assert_eq!(
        done(&app, "GET", "/me/timeouts", &caio, None).await,
        json!([])
    );
    let view = done(&app, "GET", &list, &diego, None).await;
    assert_eq!(view["active"].as_array().unwrap().len(), 1);
    assert_eq!(view["active"][0]["user"]["id"], bia_id.as_str());
    assert_eq!(view["active"][0]["durationSeconds"], 3600);
    assert_eq!(view["history"], json!([]));

    // She reads, and takes back what is hers, but doesn't write or react.
    done(&app, "GET", &messages, &bia, None).await;
    done(&app, "DELETE", &reaction, &bia, None).await;
    let file = upload(&app, &bia, "a.txt", b"oi".to_vec()).await.1;
    for (method, path, body) in [
        ("POST", messages.clone(), text("oi?")),
        (
            "POST",
            messages.clone(),
            Some(json!({ "clientId": Uuid::new_v4(), "files": [id(&file)] })),
        ),
        (
            "POST",
            format!("/channels/{}/messages", rooms[0]),
            text("oi?"),
        ),
        ("PATCH", message.clone(), Some(json!({ "content": "oi?" }))),
        ("PUT", reaction.clone(), None),
    ] {
        let got = call(&app, method, &path, Some(&bia), body).await;
        assert_eq!(got.0, StatusCode::FORBIDDEN, "{method} {path} {}", got.1);
        assert_eq!(got.1["code"], "timed_out");
        assert_eq!(got.1["expiresAt"], told["timeout"]["expiresAt"]);
        assert_eq!(got.1["reason"], "Ofensas no #geral");
    }
    // Nor enters a room, reacts in one or shows as typing.
    for command in [
        join(&rooms[0]),
        json!({ "type": "voice.react", "reaction": "party" }),
        json!({ "type": "typing.start", "channelId": general }),
    ] {
        emit(&mut bia_ws, command.clone()).await;
        let refused = event(&mut bia_ws, "error").await;
        assert_eq!(refused["operation"], command["type"]);
        if command["type"] != "voice.react" {
            assert_eq!(refused["code"], "timed_out", "{refused}");
            assert!(refused["message"].as_str().unwrap().contains("castigo"));
        }
    }
    // Moving her into a room doesn't get around it.
    let moved = call(
        &app,
        "POST",
        &format!("/channels/{}/voice/{bia_id}/move", rooms[0]),
        Some(&diego),
        Some(json!({ "channelId": rooms[1] })),
    )
    .await;
    assert_eq!(moved.0, StatusCode::NOT_FOUND);
    // Other servers are not affected.
    let there = format!("/channels/{elsewhere}/messages");
    done(&app, "POST", &there, &bia, text("oi")).await;

    // Leaving and coming back doesn't lift it.
    let leave = format!("/servers/{server}/leave");
    done(&app, "POST", &leave, &bia, Some(json!({ "silent": true }))).await;
    assert_eq!(
        done(&app, "GET", "/me/timeouts", &bia, None).await,
        json!([])
    );
    done(&app, "POST", &format!("/invites/{code}/join"), &bia, None).await;
    let back = call(&app, "POST", &messages, Some(&bia), text("voltei")).await;
    assert_eq!(back.1["code"], "timed_out");

    // Lifted before the end.
    heard(&mut bia_ws).await;
    done(&app, "DELETE", &bia_path, &eva, None).await;
    let told = event(&mut bia_ws, "timeout.updated").await;
    assert_eq!(told["timeout"], Value::Null);
    done(&app, "POST", &messages, &bia, text("oi de novo")).await;
    emit(&mut bia_ws, join(&rooms[0])).await;
    event(&mut bia_ws, "voice.joined").await;
    let view = done(&app, "GET", &list, &ana, None).await;
    assert_eq!(view["active"], json!([]));
    assert_eq!(view["history"][0]["endedBy"]["id"], eva_id.as_str());
    assert!(view["history"][0]["endedAt"].is_string());

    // Another one runs out by itself, and gives its place to the next.
    done(&app, "PUT", &bia_path, &diego, input(60, "Flood")).await;
    db.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "UPDATE server_timeouts SET expires_at = now() WHERE user_id = $1 AND ended_at IS NULL",
        [Uuid::parse_str(&bia_id).unwrap().into()],
    ))
    .await
    .unwrap();
    done(&app, "POST", &messages, &bia, text("acabou")).await;
    let late = call(&app, "DELETE", &bia_path, Some(&diego), None).await;
    assert_eq!(late.0, StatusCode::NOT_FOUND);
    done(
        &app,
        "PUT",
        &bia_path,
        &diego,
        input(604_800, "Flood outra vez"),
    )
    .await;
    let view = done(&app, "GET", &list, &ana, None).await;
    assert_eq!(view["active"].as_array().unwrap().len(), 1);
    assert_eq!(view["history"].as_array().unwrap().len(), 2);
    assert_eq!(view["history"][0]["reason"], "Flood");
    assert_eq!(view["history"][0]["endedAt"], Value::Null);
    assert_eq!(view["history"][0]["endedBy"], Value::Null);

    // The server is handed to her: nobody could release its owner.
    done(
        &app,
        "POST",
        &leave,
        &ana,
        Some(json!({ "newOwnerId": bia_id, "silent": true })),
    )
    .await;
    done(&app, "POST", &messages, &bia, text("agora mando eu")).await;
    assert_eq!(
        done(&app, "GET", "/me/timeouts", &bia, None).await,
        json!([])
    );
    // The accounts go, the history stays without them.
    done(
        &app,
        "PUT",
        &of(&caio_id),
        &diego,
        input(60, "Spam de links"),
    )
    .await;
    done(&app, "DELETE", "/me", &diego, None).await;
    let view = done(&app, "GET", &list, &bia, None).await;
    assert_eq!(view["active"][0]["user"]["id"], caio_id.as_str());
    assert_eq!(view["active"][0]["by"], Value::Null);
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL and TEST_REDIS_URL"]
async fn a_timeout_ends_a_call_held_by_another_instance() {
    let (_, db) = setup().await;
    let redis = std::env::var("TEST_REDIS_URL").expect("Set TEST_REDIS_URL");
    let mut apps = Vec::new();
    for _ in 0..2 {
        let state = AppState::new(
            db.clone(),
            "https://noxxie.example".into(),
            fake_google().await,
        )
        .with_redis(&format!("{}/6", redis.trim_end_matches('/')))
        .await
        .unwrap();
        let app = router(state.clone(), vec![]);
        tokio::time::timeout(Duration::from_secs(20), async {
            while !state.healthy() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the instance joined the others");
        apps.push(app);
    }
    let (ana, _) = register(&apps[0], "Ana").await;
    let (bia, bia_id) = register(&apps[1], "Bia").await;
    let (server, _) = server_of(&apps[0], &ana, &[&bia]).await;
    let room = channel(
        &apps[0],
        &ana,
        &server,
        json!({ "name": "sala", "type": "voice" }),
    )
    .await;
    let url = listen(&apps[1]).await;
    let (mut ws, _) = socket(&url, &bia).await;
    let join =
        json!({ "type": "voice.join", "channelId": room, "muted": false, "deafened": false });
    emit(&mut ws, join.clone()).await;
    event(&mut ws, "voice.joined").await;
    done(
        &apps[0],
        "PUT",
        &format!("/servers/{server}/timeouts/{bia_id}"),
        &ana,
        Some(json!({ "durationSeconds": 60, "reason": "Barulho" })),
    )
    .await;
    event(&mut ws, "voice.left").await;
    emit(&mut ws, join).await;
    assert_eq!(event(&mut ws, "error").await["code"], "timed_out");
}
