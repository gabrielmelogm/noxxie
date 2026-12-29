//! Table mode: who turns it on, and seats across instances and restarts.
use super::cluster::{accept, database, instance, people, voice_room};
use super::*;

fn join(room: &str, seat: Value) -> Value {
    json!({ "type": "voice.join", "channelId": room, "muted": false, "deafened": false,
        "resume": !seat.is_null(), "tables": true, "seat": seat })
}

fn seat(table: u8, chair: u8) -> Value {
    json!({ "table": table, "chair": chair })
}

fn seat_of(event: &Value, peer: &str) -> Value {
    let people = event["participants"].as_array().unwrap();
    people.iter().find(|p| p["peerId"] == peer).unwrap()["seat"].clone()
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL and TEST_REDIS_URL"]
async fn tables_need_permission_and_agree_across_instances_and_restarts() {
    let db = database().await;
    let (a, b) = (instance(&db, 6).await, instance(&db, 6).await);
    let (ana, ana_id) = register(&a.app, "Ana").await;
    let (bia, _) = register(&b.app, "Bia").await;
    let (caio, _) = register(&b.app, "Caio").await;
    let (stranger, _) = register(&b.app, "Fora").await;
    let (server, code, room) = voice_room(&a.app, &ana).await;
    accept(&b.app, &code, &bia).await;
    accept(&b.app, &code, &caio).await;
    let mode = format!("/channels/{room}/table-mode");

    // Only who manages channels, and only voice rooms.
    for method in ["PUT", "DELETE"] {
        let status = call(&b.app, method, &mode, Some(&bia), None).await.0;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let status = call(&b.app, method, &mode, Some(&stranger), None).await.0;
        assert!(status.is_client_error());
    }
    let text = call(
        &a.app,
        "POST",
        &format!("/servers/{server}/channels"),
        Some(&ana),
        Some(json!({ "name": "papo" })),
    )
    .await
    .1;
    let path = format!("/channels/{}/table-mode", text["id"].as_str().unwrap());
    let status = call(&a.app, "PUT", &path, Some(&ana), None).await.0;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (mut ana_ws, ana_peer) = socket(&a.url, &ana).await;
    let (mut bia_ws, bia_peer) = socket(&b.url, &bia).await;
    emit(&mut ana_ws, join(&room, Value::Null)).await;
    let joined = event(&mut ana_ws, "voice.joined").await;
    assert!(joined["table"].is_null());
    assert!(seat_of(&joined, &ana_peer).is_null());
    emit(&mut bia_ws, join(&room, Value::Null)).await;
    event(&mut bia_ws, "voice.joined").await;
    people(&mut ana_ws, 2).await;
    people(&mut bia_ws, 2).await;

    // Turned on through one instance, seen through the other.
    let (status, view) = call(&a.app, "PUT", &mode, Some(&ana), None).await;
    assert_eq!((status, &view["tableMode"]), (StatusCode::OK, &json!(true)));
    let on = event(&mut bia_ws, "voice.participants").await;
    assert_eq!(on["table"]["by"]["id"], ana_id.as_str());
    assert!(on["table"]["by"].get("email").is_none());
    let mut seats = [seat_of(&on, &ana_peer), seat_of(&on, &bia_peer)];
    seats.sort_by_key(|s| s["chair"].as_u64());
    assert_eq!(seats, [seat(1, 0), seat(1, 1)]);

    // Bia opens a table; Ana's instance hears it, and only about Bia.
    emit(&mut bia_ws, json!({ "type": "voice.table.new" })).await;
    let moved = event(&mut ana_ws, "voice.seat").await;
    assert_eq!(moved["peerId"], bia_peer.as_str());
    assert_eq!(moved["seat"], seat(2, 0));
    // Naming someone else changes nothing: the seat is always one's own.
    emit(
        &mut bia_ws,
        json!({ "type": "voice.seat", "table": 2, "chair": 4, "peerId": ana_peer }),
    )
    .await;
    let moved = event(&mut ana_ws, "voice.seat").await;
    assert_eq!(moved["peerId"], bia_peer.as_str());
    assert_eq!(moved["seat"], seat(2, 4));

    // Who is not in the room can't sit in it.
    let (mut caio_ws, caio_peer) = socket(&b.url, &caio).await;
    emit(
        &mut caio_ws,
        json!({ "type": "voice.seat", "table": 1, "chair": 5 }),
    )
    .await;
    let refused = event(&mut caio_ws, "error").await;
    assert_eq!(refused["operation"], "voice.seat");

    // A late arrival, on a new instance, sees everyone where they are.
    let c = instance(&db, 6).await;
    drop(caio_ws);
    let (mut caio_ws, caio_late) = socket(&c.url, &caio).await;
    assert_ne!(caio_peer, caio_late);
    emit(&mut caio_ws, join(&room, Value::Null)).await;
    let late = event(&mut caio_ws, "voice.joined").await;
    assert_eq!(seat_of(&late, &bia_peer), seat(2, 4));
    assert_eq!(seat_of(&late, &caio_late)["table"], 1);

    // A deploy of another version: no shared state, only the database and
    // what the app sends back.
    let new = instance(&db, 7).await;
    let (mut bia_ws, bia_peer) = socket(&new.url, &bia).await;
    emit(&mut bia_ws, join(&room, seat(2, 4))).await;
    let back = event(&mut bia_ws, "voice.joined").await;
    assert_eq!(back["table"]["by"]["id"], ana_id.as_str());
    assert_eq!(seat_of(&back, &bia_peer), seat(2, 4));

    // Off: nobody has a seat, and the list says so.
    let (status, view) = call(&new.app, "DELETE", &mode, Some(&ana), None).await;
    assert_eq!(
        (status, &view["tableMode"]),
        (StatusCode::OK, &json!(false))
    );
    loop {
        let off = event(&mut bia_ws, "voice.participants").await;
        if off["table"].is_null() {
            assert!(seat_of(&off, &bia_peer).is_null());
            break;
        }
    }
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL"]
async fn the_table_tip_stays_closed_and_is_private() {
    let db = database().await;
    let state = AppState::new(db, "https://noxxie.example".into(), fake_google().await);
    let app = router(state, vec![]);
    let (ana, _) = register(&app, "Ana").await;
    let me = call(&app, "GET", "/me", Some(&ana), None).await.1;
    assert_eq!(me["tableTipHidden"], false);
    let body = json!({ "tableTipHidden": true });
    let (status, me) = call(&app, "PATCH", "/me", Some(&ana), Some(body)).await;
    assert_eq!(
        (status, &me["tableTipHidden"]),
        (StatusCode::OK, &json!(true))
    );
    let me = call(&app, "GET", "/me", Some(&ana), None).await.1;
    assert_eq!(me["tableTipHidden"], true);
}
