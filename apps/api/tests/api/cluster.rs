//! Two instances of the API sharing the realtime state through Redis.
use super::*;
use std::time::Duration;

pub(super) struct Instance {
    pub(super) state: AppState,
    pub(super) app: Router,
    pub(super) url: String,
    server: tokio::task::JoinHandle<()>,
}

/// Starts an instance in the group kept in Redis database `group`.
pub(super) async fn instance(db: &sea_orm::DatabaseConnection, group: u8) -> Instance {
    let redis = std::env::var("TEST_REDIS_URL").expect("Set TEST_REDIS_URL");
    let state = AppState::new(
        db.clone(),
        "https://noxxie.example".into(),
        fake_google().await,
    )
    .with_redis(&format!("{}/{group}", redis.trim_end_matches('/')))
    .await
    .unwrap();
    let app = router(state.clone(), vec![]);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/api/realtime", listener.local_addr().unwrap());
    let live = app.clone();
    let server = tokio::spawn(async move { axum::serve(listener, live).await.unwrap() });
    tokio::time::timeout(Duration::from_secs(20), async {
        while !state.healthy() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the instance joined the others");
    Instance {
        state,
        app,
        url,
        server,
    }
}

pub(super) async fn database() -> sea_orm::DatabaseConnection {
    let db = Database::connect(std::env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL"))
        .await
        .unwrap();
    Migrator::up(&db, None).await.unwrap();
    db
}

/// A server with a voice room: (server, invite, room).
pub(super) async fn voice_room(app: &Router, owner: &str) -> (String, String, String) {
    let created = call(
        app,
        "POST",
        "/servers",
        Some(owner),
        Some(json!({ "name": "Clube" })),
    )
    .await
    .1;
    let server = created["server"]["id"].as_str().unwrap().to_owned();
    let room = call(
        app,
        "POST",
        &format!("/servers/{server}/channels"),
        Some(owner),
        Some(json!({ "name": "sala", "type": "voice" })),
    )
    .await
    .1;
    (
        server,
        created["code"].as_str().unwrap().to_owned(),
        room["id"].as_str().unwrap().to_owned(),
    )
}

pub(super) async fn accept(app: &Router, code: &str, token: &str) {
    let path = format!("/invites/{code}/join");
    let (status, body) = call(app, "POST", &path, Some(token), None).await;
    assert!(status.is_success(), "{body}");
}

fn join(room: &str, resume: bool) -> Value {
    json!({ "type": "voice.join", "channelId": room, "muted": false, "deafened": false, "resume": resume })
}

/// Waits until the room is told to have this many people.
pub(super) async fn people(socket: &mut Socket, count: usize) -> Value {
    loop {
        let event = event(socket, "voice.participants").await;
        if event["participants"].as_array().unwrap().len() == count {
            return event;
        }
    }
}

/// Every event that arrives within `wait`.
async fn heard(socket: &mut Socket, wait: Duration) -> Vec<Value> {
    let mut events = Vec::new();
    let end = tokio::time::Instant::now() + wait;
    while let Ok(Some(Ok(frame))) = tokio::time::timeout_at(end, socket.next()).await {
        if let Message::Text(text) = frame {
            events.push(serde_json::from_str(&text).unwrap());
        }
    }
    events
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL and TEST_REDIS_URL"]
async fn calls_and_events_cross_instances() {
    let db = database().await;
    let (a, b) = (instance(&db, 1).await, instance(&db, 1).await);
    let (ana, ana_id) = register(&a.app, "Ana").await;
    let (bia, _) = register(&b.app, "Bia").await;
    let (server, code, room) = voice_room(&a.app, &ana).await;
    accept(&b.app, &code, &bia).await;
    let (mut ana_ws, ana_peer) = socket(&a.url, &ana).await;
    let (mut bia_ws, bia_peer) = socket(&b.url, &bia).await;

    // Presence set on one instance is read on the other.
    emit(
        &mut ana_ws,
        json!({ "type": "presence.set", "status": "dnd" }),
    )
    .await;
    // Her own arrival is announced, too.
    while {
        let seen = event(&mut bia_ws, "presence.updated").await;
        seen["userId"] != ana_id.as_str() || seen["status"] != "dnd"
    } {}
    let members = call(
        &b.app,
        "GET",
        &format!("/servers/{server}/members"),
        Some(&bia),
        None,
    )
    .await
    .1;
    assert!(members.to_string().contains("\"dnd\""), "{members}");

    emit(&mut ana_ws, join(&room, false)).await;
    event(&mut ana_ws, "voice.joined").await;
    emit(&mut bia_ws, join(&room, false)).await;
    let joined = event(&mut bia_ws, "voice.joined").await;
    assert_eq!(joined["participants"].as_array().unwrap().len(), 2);
    people(&mut ana_ws, 2).await;
    // Whichever instance answers, the admin tab counts everyone.
    let me = call(&a.app, "GET", "/me", Some(&ana), None).await.1;
    for instance in [&a, &b] {
        let state = instance.state.clone();
        let app = router(state.with_admins(me["email"].as_str().unwrap()), vec![]);
        let overview = call(&app, "GET", "/admin/overview", Some(&ana), None)
            .await
            .1;
        assert_eq!(
            (&overview["online"], &overview["inVoice"]),
            (&json!(2), &json!(2)),
            "{overview}"
        );
    }
    emit(
        &mut ana_ws,
        json!({ "type": "voice.signal", "peerId": bia_peer, "data": { "sdp": "oferta" } }),
    )
    .await;
    let signal = event(&mut bia_ws, "voice.signal").await;
    assert_eq!(signal["peerId"], ana_peer.as_str());
    assert_eq!(signal["data"]["sdp"], "oferta");

    // Banned through the other instance: out of the call, and stays out.
    let (_, me) = call(&b.app, "GET", "/me", Some(&bia), None).await;
    let ban = format!("/servers/{server}/bans/{}", me["id"].as_str().unwrap());
    let (status, body) = call(&a.app, "PUT", &ban, Some(&ana), Some(json!({}))).await;
    assert!(status.is_success(), "{status} {body}");
    assert_eq!(event(&mut bia_ws, "voice.left").await["reason"], "removed");
    people(&mut ana_ws, 1).await;
    emit(&mut bia_ws, join(&room, false)).await;
    assert_eq!(event(&mut bia_ws, "error").await["operation"], "voice.join");
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL and TEST_REDIS_URL"]
async fn the_last_place_goes_to_one_person() {
    let db = database().await;
    let instances = [instance(&db, 2).await, instance(&db, 2).await];
    let (owner, _) = register(&instances[0].app, "Dono").await;
    let (_, code, room) = voice_room(&instances[0].app, &owner).await;
    let mut sockets = Vec::new();
    for i in 0..14 {
        let at = &instances[i % 2];
        let (person, _) = register(&at.app, &format!("Pessoa{i}")).await;
        accept(&at.app, &code, &person).await;
        sockets.push(socket(&at.url, &person).await.0);
    }
    let attempts = sockets.iter_mut().map(|socket| {
        let command = join(&room, false);
        async move {
            emit(socket, command).await;
            loop {
                let frame = tokio::time::timeout(Duration::from_secs(5), socket.next())
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap();
                if let Message::Text(text) = frame {
                    let value: Value = serde_json::from_str(&text).unwrap();
                    match value["type"].as_str() {
                        Some("voice.joined") => return true,
                        Some("error") => return false,
                        _ => {}
                    }
                }
            }
        }
    });
    let entered = futures_util::future::join_all(attempts).await;
    // The free plan holds 10 people.
    assert_eq!(entered.iter().filter(|e| **e).count(), 10);
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL and TEST_REDIS_URL"]
async fn a_call_survives_the_restart_of_an_instance() {
    let db = database().await;
    let (a, b) = (instance(&db, 3).await, instance(&db, 3).await);
    let (ana, ana_id) = register(&a.app, "Ana").await;
    let (bia, _) = register(&b.app, "Bia").await;
    let (_, code, room) = voice_room(&a.app, &ana).await;
    accept(&b.app, &code, &bia).await;
    let (mut ana_ws, _) = connect_async(&a.url).await.unwrap();
    emit(&mut ana_ws, json!({ "type": "authenticate", "token": ana })).await;
    let ready = event(&mut ana_ws, "ready").await;
    let (mut bia_ws, _) = socket(&b.url, &bia).await;
    emit(&mut ana_ws, join(&room, false)).await;
    event(&mut ana_ws, "voice.joined").await;
    emit(
        &mut ana_ws,
        json!({ "type": "voice.state", "muted": false, "deafened": false, "screen": true }),
    )
    .await;
    emit(&mut bia_ws, join(&room, false)).await;
    event(&mut bia_ws, "voice.joined").await;
    people(&mut ana_ws, 2).await;
    heard(&mut bia_ws, Duration::from_millis(300)).await;

    // The deploy stops the first instance.
    a.state.shutdown_realtime(Duration::from_secs(5)).await;
    assert!(!a.state.healthy());
    a.server.abort();
    let closed = loop {
        match ana_ws.next().await {
            Some(Ok(Message::Close(frame))) => break frame.unwrap().code,
            Some(Ok(_)) => {}
            other => panic!("closed without a reason: {other:?}"),
        }
    };
    assert_eq!(u16::from(closed), 1012);

    // The app comes back through the other one, with the same connection.
    let (mut ana_ws, _) = connect_async(&b.url).await.unwrap();
    emit(
        &mut ana_ws,
        json!({
            "type": "authenticate", "token": ana,
            "resume": { "peerId": ready["peerId"], "proof": ready["resume"] }
        }),
    )
    .await;
    let again = event(&mut ana_ws, "ready").await;
    assert_eq!(again["peerId"], ready["peerId"]);
    emit(&mut ana_ws, join(&room, true)).await;
    let joined = event(&mut ana_ws, "voice.joined").await;
    assert_eq!(joined["participants"].as_array().unwrap().len(), 2);

    // Nobody saw her leave, arrive, stop sharing or go offline.
    for event in heard(&mut bia_ws, Duration::from_secs(1)).await {
        match event["type"].as_str().unwrap() {
            "voice.participants" => {
                let people = event["participants"].as_array().unwrap();
                assert_eq!(people.len(), 2, "{event}");
                assert!(people
                    .iter()
                    .any(|p| p["user"]["id"] == ana_id.as_str() && p["screen"] == true));
            }
            kind => assert!(
                !["voice.member.joined", "presence.updated"].contains(&kind),
                "{event}"
            ),
        }
    }

    // A third instance starts with the state of the one that is left.
    let c = instance(&db, 3).await;
    let (mut other, _) = socket(&c.url, &bia).await;
    emit(&mut other, join(&room, false)).await;
    let joined = event(&mut other, "voice.joined").await;
    assert_eq!(joined["participants"].as_array().unwrap().len(), 2);
    assert_eq!(event(&mut bia_ws, "voice.left").await["reason"], "replaced");
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL and TEST_REDIS_URL"]
async fn whoever_does_not_come_back_leaves_the_call() {
    let db = database().await;
    let (a, b) = (instance(&db, 4).await, instance(&db, 4).await);
    let (ana, ana_id) = register(&a.app, "Ana").await;
    let (bia, _) = register(&b.app, "Bia").await;
    let (_, code, room) = voice_room(&a.app, &ana).await;
    accept(&b.app, &code, &bia).await;
    let (mut ana_ws, _) = socket(&a.url, &ana).await;
    let (mut bia_ws, _) = socket(&b.url, &bia).await;
    emit(&mut ana_ws, join(&room, false)).await;
    event(&mut ana_ws, "voice.joined").await;
    emit(&mut bia_ws, join(&room, false)).await;
    event(&mut bia_ws, "voice.joined").await;
    a.state.shutdown_realtime(Duration::from_secs(5)).await;
    a.server.abort();
    // The lease (15 s) ends without her.
    let left = heard(&mut bia_ws, Duration::from_secs(21)).await;
    assert!(left
        .iter()
        .any(|e| e["type"] == "voice.participants"
            && e["participants"].as_array().unwrap().len() == 1));
    assert!(left.iter().any(|e| e["type"] == "presence.updated"
        && e["userId"] == ana_id.as_str()
        && e["status"] == "offline"));
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL and TEST_REDIS_URL"]
async fn big_signals_do_not_fill_redis() {
    let db = database().await;
    let (a, b) = (instance(&db, 5).await, instance(&db, 5).await);
    let (ana, _) = register(&a.app, "Ana").await;
    let (bia, _) = register(&b.app, "Bia").await;
    let (_, code, room) = voice_room(&a.app, &ana).await;
    accept(&b.app, &code, &bia).await;
    let (mut ana_ws, ana_peer) = socket(&a.url, &ana).await;
    let (mut bia_ws, bia_peer) = socket(&b.url, &bia).await;
    emit(&mut ana_ws, join(&room, false)).await;
    event(&mut ana_ws, "voice.joined").await;
    emit(&mut bia_ws, join(&room, false)).await;
    event(&mut bia_ws, "voice.joined").await;
    let big = "x".repeat(60_000);
    // Each connection may send 300 commands every 10 s.
    for i in 0..280 {
        for ana_sends in [true, false] {
            let (from, to, peer) = match ana_sends {
                true => (&mut ana_ws, &mut bia_ws, &bia_peer),
                false => (&mut bia_ws, &mut ana_ws, &ana_peer),
            };
            let data = json!({ "n": i, "sdp": big });
            emit(
                from,
                json!({ "type": "voice.signal", "peerId": peer, "data": data }),
            )
            .await;
            // In order, and none is lost.
            assert_eq!(event(to, "voice.signal").await["data"]["n"], i);
        }
    }
    let url = std::env::var("TEST_REDIS_URL").unwrap();
    let client = redis::Client::open(format!("{}/5", url.trim_end_matches('/'))).unwrap();
    let mut connection = client.get_multiplexed_async_connection().await.unwrap();
    let keys: Vec<String> = redis::cmd("KEYS")
        .arg("noxxie:rt:*:ops")
        .query_async(&mut connection)
        .await
        .unwrap();
    let used: usize = redis::cmd("MEMORY")
        .arg("USAGE")
        .arg(&keys[0])
        .arg("SAMPLES")
        .arg(0)
        .query_async(&mut connection)
        .await
        .unwrap();
    assert!(used < 32 * 1024 * 1024, "{used}");
}
