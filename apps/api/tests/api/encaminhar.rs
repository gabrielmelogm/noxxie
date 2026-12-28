use super::*;

struct World {
    db: sea_orm::DatabaseConnection,
    app: Router,
    url: String,
}

async fn world(change: impl FnOnce(AppState) -> AppState) -> World {
    let db = Database::connect(std::env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL"))
        .await
        .unwrap();
    Migrator::up(&db, None).await.unwrap();
    let uploads = std::env::temp_dir().join(format!("noxxie-forward-{}", Uuid::new_v4()));
    let state = AppState::new(
        db.clone(),
        "https://noxxie.example".into(),
        fake_google().await,
    )
    .with_uploads(uploads);
    let app = router(change(state), vec![]);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/api/realtime", listener.local_addr().unwrap());
    let live = app.clone();
    tokio::spawn(async move { axum::serve(listener, live).await.unwrap() });
    World { db, app, url }
}

impl World {
    async fn ok(&self, method: &str, path: &str, token: &str, body: Option<Value>) -> Value {
        let (status, value) = call(&self.app, method, path, Some(token), body).await;
        assert!(status.is_success(), "{method} {path}: {status} {value}");
        value
    }

    /// A server of `owner`, joined by the others.
    async fn server(&self, name: &str, owner: &str, others: &[&str]) -> String {
        let created = self
            .ok("POST", "/servers", owner, Some(json!({ "name": name })))
            .await;
        for token in others {
            let join = format!("/invites/{}/join", created["code"].as_str().unwrap());
            self.ok("POST", &join, token, None).await;
        }
        created["server"]["id"].as_str().unwrap().into()
    }

    async fn channel(&self, server: &str, owner: &str, name: &str) -> String {
        let path = format!("/servers/{server}/channels");
        let body = json!({ "name": name, "type": "text" });
        self.ok("POST", &path, owner, Some(body)).await["id"]
            .as_str()
            .unwrap()
            .into()
    }

    async fn close(&self, channel: &str, owner: &str) {
        let body = json!({ "private": true, "roles": [], "members": [] });
        self.ok(
            "PUT",
            &format!("/channels/{channel}/access"),
            owner,
            Some(body),
        )
        .await;
    }

    async fn dm(&self, token: &str, other: &str) -> String {
        self.ok("POST", "/dms", token, Some(json!({ "userId": other })))
            .await["channel"]["id"]
            .as_str()
            .unwrap()
            .into()
    }

    async fn say(&self, token: &str, channel: &str, content: &str, files: &[&Value]) -> String {
        let files: Vec<_> = files.iter().map(|f| f["id"].clone()).collect();
        let body = json!({ "clientId": Uuid::new_v4(), "content": content, "files": files });
        self.ok(
            "POST",
            &format!("/channels/{channel}/messages"),
            token,
            Some(body),
        )
        .await["id"]
            .as_str()
            .unwrap()
            .into()
    }

    async fn forward(
        &self,
        token: &str,
        (channel, message): (&str, &str),
        to: &[&str],
        comment: &str,
    ) -> (StatusCode, Value) {
        let destinations: Vec<_> = to
            .iter()
            .map(|id| json!({ "channelId": id, "clientId": Uuid::new_v4() }))
            .collect();
        call(
            &self.app,
            "POST",
            &format!("/channels/{channel}/messages/{message}/forward"),
            Some(token),
            Some(json!({ "destinations": destinations, "comment": comment })),
        )
        .await
    }

    /// Forwards to one place and returns the message there.
    async fn one(&self, token: &str, from: (&str, &str), to: &str, comment: &str) -> Value {
        let (status, body) = self.forward(token, from, &[to], comment).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let message = body["results"][0]["message"].clone();
        assert!(message.is_object(), "{body}");
        message
    }

    async fn read(&self, token: &str, channel: &str, id: &Value) -> Value {
        let page = self
            .ok("GET", &format!("/channels/{channel}/messages"), token, None)
            .await;
        page["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == *id)
            .unwrap_or_else(|| panic!("{page}"))
            .clone()
    }

    async fn count(&self, channel: &str) -> i64 {
        self.db
            .query_one(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "SELECT count(*) AS n FROM messages WHERE channel_id = $1::uuid",
                [channel.into()],
            ))
            .await
            .unwrap()
            .unwrap()
            .try_get("", "n")
            .unwrap()
    }
}

fn png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    bytes.extend([0, 0, 0, 4, 0, 0, 0, 4, 8, 6, 0, 0, 0]);
    bytes
}

/// Nothing in what someone got names these.
fn hides(value: &Value, secrets: &[&str]) {
    let text = value.to_string();
    for secret in secrets {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn the_origin_is_only_for_who_can_open_it() {
    let w = world(|s| s).await;
    let (ana, ana_id) = register(&w.app, "Ana").await;
    let (bia, bia_id) = register(&w.app, "Beatriz").await;
    let (caio, _) = register(&w.app, "Caio").await;
    let club = w.server("Clube Fechado", &ana, &[&bia]).await;
    let plaza = w.server("Praça", &ana, &[&bia, &caio]).await;
    let general = w.channel(&club, &ana, "conversa-aberta").await;
    let secret = w.channel(&club, &ana, "cofre-secreto").await;
    w.close(&secret, &ana).await;
    let square = w.channel(&plaza, &ana, "largo").await;
    let dm = w.dm(&ana, &bia_id).await;

    let (mut ana_ws, _) = socket(&w.url, &ana).await;
    let (mut bia_ws, _) = socket(&w.url, &bia).await;
    let (mut caio_ws, _) = socket(&w.url, &caio).await;
    for ws in [&mut ana_ws, &mut bia_ws, &mut caio_ws] {
        emit(ws, json!({ "type": "server.watch", "serverId": plaza })).await;
    }

    // From a private channel only Ana sees.
    let source = w.say(&ana, &secret, "reunião às 14h", &[]).await;
    for ws in [&mut ana_ws, &mut bia_ws, &mut caio_ws] {
        drain(ws).await;
    }
    let hidden = ["cofre-secreto", secret.as_str(), "Clube Fechado", &club];
    let sent = w.one(&ana, (&secret, &source), &square, "olhem").await;
    assert_eq!(sent["forwarded"]["origin"]["type"], "channel");
    assert_eq!(sent["forwarded"]["origin"]["channelName"], "cofre-secreto");
    assert_eq!(sent["forwarded"]["origin"]["serverName"], "Clube Fechado");
    assert_eq!(sent["forwarded"]["origin"]["messageId"], source);
    assert_eq!(sent["forwarded"]["comment"], "olhem");
    assert_eq!(sent["forwarded"]["content"], "reunião às 14h");
    assert_eq!(sent["forwarded"]["author"]["id"], ana_id);
    // Older apps show the text itself.
    assert_eq!(
        sent["content"],
        "olhem\n\n↪ Mensagem encaminhada:\nreunião às 14h"
    );
    let live = event(&mut ana_ws, "message.created").await;
    assert_eq!(live["message"]["forwarded"]["origin"]["channelId"], secret);
    for (token, ws) in [(&bia, &mut bia_ws), (&caio, &mut caio_ws)] {
        let live = event(ws, "message.created").await;
        assert_eq!(live["message"]["id"], sent["id"]);
        let read = w.read(token, &square, &sent["id"]).await;
        for got in [&live["message"], &read] {
            assert_eq!(got["forwarded"]["origin"], json!({ "type": "private" }));
            assert_eq!(got["forwarded"]["content"], "reunião às 14h");
        }
        hides(&live, &hidden);
        hides(&read, &hidden);
    }

    // Changes are split the same way, and so are pins, replies and search.
    let path = format!(
        "/channels/{square}/messages/{}",
        sent["id"].as_str().unwrap()
    );
    let pinned = w.ok("PUT", &format!("{path}/pin"), &ana, None).await;
    assert_eq!(pinned["forwarded"]["origin"]["type"], "channel");
    let live = event(&mut ana_ws, "message.updated").await;
    assert_eq!(live["message"]["forwarded"]["origin"]["type"], "channel");
    for (token, ws) in [(&bia, &mut bia_ws), (&caio, &mut caio_ws)] {
        let live = event(ws, "message.updated").await;
        assert_eq!(live["message"]["forwarded"]["origin"]["type"], "private");
        hides(&live, &hidden);
        let pins = w
            .ok("GET", &format!("/channels/{square}/pins"), token, None)
            .await;
        assert_eq!(pins[0]["forwarded"]["origin"]["type"], "private");
        hides(&pins, &hidden);
        let found = w.ok("GET", "/search?q=reuni%C3%A3o", token, None).await;
        assert_eq!(found["messages"].as_array().unwrap().len(), 1, "{found}");
        hides(&found["messages"], &hidden);
    }
    let reply = json!({ "clientId": Uuid::new_v4(), "content": "vou", "replyTo": sent["id"] });
    let answered = w
        .ok(
            "POST",
            &format!("/channels/{square}/messages"),
            &caio,
            Some(reply),
        )
        .await;
    assert!(answered["replyTo"]["content"]
        .as_str()
        .unwrap()
        .contains("reunião às 14h"));
    hides(&answered, &hidden);

    // Bia gets access: she now sees where it came from.
    let access = json!({ "private": true, "roles": [], "members": [bia_id] });
    w.ok(
        "PUT",
        &format!("/channels/{secret}/access"),
        &ana,
        Some(access),
    )
    .await;
    let read = w.read(&bia, &square, &sent["id"]).await;
    assert_eq!(read["forwarded"]["origin"]["channelId"], secret);
    // Leaving the server closes even its public channels.
    let source = w.say(&ana, &general, "de fora", &[]).await;
    let open = w.one(&ana, (&general, &source), &square, "").await;
    let read = w.read(&bia, &square, &open["id"]).await;
    assert_eq!(
        read["forwarded"]["origin"]["channelName"],
        "conversa-aberta"
    );
    let read = w.read(&caio, &square, &open["id"]).await;
    assert_eq!(read["forwarded"]["origin"], json!({ "type": "server" }));
    hides(
        &read,
        &["conversa-aberta", &general, &club, "Clube Fechado"],
    );
    w.ok("POST", &format!("/servers/{club}/leave"), &bia, None)
        .await;
    for (message, kind) in [(&sent, "private"), (&open, "server")] {
        let read = w.read(&bia, &square, &message["id"]).await;
        assert_eq!(read["forwarded"]["origin"], json!({ "type": kind }));
    }

    // From a direct conversation: nobody learns whom it was with.
    let text = format!("combinado <@{ana_id}>");
    let source = w.say(&bia, &dm, &text, &[]).await;
    for ws in [&mut ana_ws, &mut bia_ws, &mut caio_ws] {
        drain(ws).await;
    }
    let sent = w.one(&ana, (&dm, &source), &square, "").await;
    assert_eq!(sent["forwarded"]["author"]["id"], bia_id);
    let live = event(&mut bia_ws, "message.created").await;
    assert_eq!(live["message"]["forwarded"]["origin"]["channelId"], dm);
    let live = event(&mut caio_ws, "message.created").await;
    let read = w.read(&caio, &square, &sent["id"]).await;
    for got in [&live["message"], &read] {
        assert_eq!(got["forwarded"]["origin"], json!({ "type": "direct" }));
        assert_eq!(got["forwarded"]["author"], Value::Null);
        assert_eq!(got["forwarded"]["content"], "combinado @alguém");
        hides(got, &[&bia_id, "Beatriz", &dm]);
    }
    // Neither does who gets it forwarded again, by someone who doesn't know.
    let again = w
        .one(
            &caio,
            (&square, sent["id"].as_str().unwrap()),
            &square,
            "de novo",
        )
        .await;
    assert_eq!(again["forwarded"]["comment"], "de novo");
    hides(&again, &[&bia_id, "Beatriz", &dm]);

    // Without the channel there is no name to show.
    w.ok("DELETE", &format!("/channels/{general}"), &ana, None)
        .await;
    let read = w.read(&ana, &square, &open["id"]).await;
    assert_eq!(read["forwarded"]["origin"], json!({ "type": "unknown" }));
    assert_eq!(read["forwarded"]["content"], "de fora");
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn forwarding_passes_the_checks_of_each_destination() {
    let w = world(|s| s).await;
    let (ana, ana_id) = register(&w.app, "Ana").await;
    let (bia, bia_id) = register(&w.app, "Bia").await;
    let (caio, caio_id) = register(&w.app, "Caio").await;
    let club = w.server("Clube", &ana, &[&bia]).await;
    let plaza = w.server("Praça", &ana, &[&bia, &caio]).await;
    let general = w.channel(&club, &ana, "geral").await;
    let secret = w.channel(&club, &ana, "cofre").await;
    w.close(&secret, &ana).await;
    let square = w.channel(&plaza, &ana, "largo").await;
    let dm = w.dm(&bia, &caio_id).await;
    let theirs = w.dm(&ana, &caio_id).await;

    let text = format!("<@everyone> e <@{ana_id}>: aviso");
    let source = w.say(&ana, &general, &text, &[]).await;
    let private = w.say(&ana, &secret, "segredo", &[]).await;
    let from = (general.as_str(), source.as_str());

    // Only what the person can read.
    let path = format!("/channels/{general}/messages/{source}/forward");
    assert_eq!(
        call(&w.app, "POST", &path, None, Some(json!({}))).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        w.forward(&caio, from, &[&square], "").await.0,
        StatusCode::FORBIDDEN
    );
    for (channel, message) in [(&secret, &private), (&general, &private)] {
        assert_eq!(
            w.forward(&bia, (channel, message), &[&square], "").await.0,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(w.count(&square).await, 0);

    // Up to five places, once each, with a short comment.
    let many: Vec<String> = (0..6).map(|_| Uuid::new_v4().to_string()).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    for to in [&[][..], &many[..], &[square.as_str(), square.as_str()][..]] {
        assert_eq!(
            w.forward(&bia, from, to, "").await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        w.forward(&bia, from, &[&square], &"é".repeat(501)).await.0,
        StatusCode::BAD_REQUEST
    );

    // Each destination answers for itself.
    w.ok("PUT", &format!("/blocks/{bia_id}"), &caio, None).await;
    let (status, body) = w
        .forward(&bia, from, &[&secret, &theirs, &dm, &square], "")
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let results = body["results"].as_array().unwrap();
    for (index, (channel, status)) in [(&secret, 404), (&theirs, 403), (&dm, 403)]
        .iter()
        .enumerate()
    {
        assert_eq!(results[index]["channelId"], **channel);
        assert_eq!(results[index]["status"], *status, "{body}");
        assert!(results[index]["error"].is_string());
        assert!(results[index].get("message").is_none());
        assert_eq!(w.count(channel).await, i64::from(*channel == &secret));
    }
    // The copied mentions reach nobody, though Bia can't use @everyone.
    let sent = &results[3]["message"];
    assert_eq!(sent["forwarded"]["content"], text);
    assert_eq!(sent["forwarded"]["mentions"][0]["id"], ana_id);
    assert!(sent.get("mentions").is_none(), "{sent}");
    assert!(!sent["content"].as_str().unwrap().contains("<@"), "{sent}");
    // The comment is an ordinary message: its mentions are checked.
    let everyone = w.forward(&bia, from, &[&square], "<@everyone>").await.1;
    assert_eq!(everyone["results"][0]["status"], 403, "{everyone}");
    let stranger = format!("<@{}>", Uuid::new_v4());
    let stranger = w.forward(&bia, from, &[&square], &stranger).await.1;
    assert_eq!(stranger["results"][0]["status"], 400, "{stranger}");

    // Sending again with the same id is sending once.
    let destination = json!({ "channelId": square, "clientId": Uuid::new_v4() });
    let body = json!({ "destinations": [destination], "comment": "oi" });
    let first = w.ok("POST", &path, &bia, Some(body.clone())).await;
    let before = w.count(&square).await;
    let second = w.ok("POST", &path, &bia, Some(body)).await;
    assert_eq!(
        first["results"][0]["message"]["id"],
        second["results"][0]["message"]["id"]
    );
    assert_eq!(w.count(&square).await, before);
    let other = json!({ "destinations": [destination], "comment": "outra" });
    let other = w.ok("POST", &path, &bia, Some(other)).await;
    assert_eq!(other["results"][0]["status"], 409, "{other}");

    // What the filter refuses in a message can't come in by forwarding: a
    // text from before the filter, even past where the rendition is cut.
    let bad = format!("{} seu trav3co", "a ".repeat(1900));
    let refused = call(
        &w.app,
        "POST",
        &format!("/channels/{general}/messages"),
        Some(&ana),
        Some(json!({ "clientId": Uuid::new_v4(), "content": bad })),
    )
    .await;
    assert_ne!(refused.0, StatusCode::OK, "the filter accepts the sample");
    w.db.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "UPDATE messages SET content = $2 WHERE id = $1",
        [private.parse::<i64>().unwrap().into(), bad.into()],
    ))
    .await
    .unwrap();
    let got = w.forward(&ana, (&secret, &private), &[&square], "").await.1;
    assert_eq!(got["results"][0]["status"], refused.0.as_u16(), "{got}");

    // System notices are not forwarded.
    w.ok("POST", &format!("/servers/{club}/leave"), &bia, None)
        .await;
    let notice: i64 =
        w.db.query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT m.id FROM messages m JOIN channels c ON c.id = m.channel_id
             WHERE c.server_id = $1::uuid AND m.kind = 'member_left'",
            [club.clone().into()],
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "id")
        .unwrap();
    let got = w
        .forward(&ana, (&general, &notice.to_string()), &[&square], "")
        .await;
    assert_eq!(got.0, StatusCode::BAD_REQUEST, "{}", got.1);
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn only_the_comment_of_a_forwarded_message_changes() {
    let w = world(|s| s).await;
    let (ana, _) = register(&w.app, "Ana").await;
    let (bia, _) = register(&w.app, "Bia").await;
    let club = w.server("Clube", &ana, &[&bia]).await;
    let general = w.channel(&club, &ana, "geral").await;
    let long = "ã".repeat(4000);
    let source = w.say(&ana, &general, &long, &[]).await;
    let sent = w
        .one(&bia, (&general, &source), &general, &"é".repeat(500))
        .await;
    assert_eq!(sent["forwarded"]["content"], long);
    assert!(sent["content"].as_str().unwrap().chars().count() <= 4000);
    let path = format!(
        "/channels/{general}/messages/{}",
        sent["id"].as_str().unwrap()
    );
    let edit = |content: &str| Some(json!({ "content": content }));
    assert_eq!(
        call(&w.app, "PATCH", &path, Some(&ana), edit("x")).await.0,
        StatusCode::FORBIDDEN
    );
    let edited = w.ok("PATCH", &path, &bia, edit("agora sim")).await;
    assert_eq!(edited["forwarded"]["comment"], "agora sim");
    assert_eq!(edited["forwarded"]["content"], long);
    assert!(edited["editedAt"].is_string());
    // An older app sends the whole text back.
    let whole = edited["content"]
        .as_str()
        .unwrap()
        .replacen("agora", "e", 1);
    let edited = w.ok("PATCH", &path, &bia, edit(&whole)).await;
    assert_eq!(edited["forwarded"]["comment"], "e sim");
    assert_eq!(edited["content"], whole);
    // The comment can go away: the message still has something.
    let edited = w.ok("PATCH", &path, &bia, edit("  ")).await;
    assert_eq!(edited["forwarded"]["comment"], "");
    assert_eq!(edited["forwarded"]["content"], long);
    assert_eq!(
        call(&w.app, "PATCH", &path, Some(&bia), edit("<@everyone>"))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    // Editing the original changes nothing in the copy.
    let original = format!("/channels/{general}/messages/{source}");
    w.ok("PATCH", &original, &ana, edit("outra coisa")).await;
    let read = w.read(&ana, &general, &sent["id"]).await;
    assert_eq!(read["forwarded"]["content"], long);
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn forwarded_media_lasts_as_long_as_the_original() {
    let admin = format!("admin-{}@example.com", Uuid::new_v4().simple());
    let w = world(|s| s.with_admins(&admin)).await;
    let (ana, _) = register(&w.app, "Ana").await;
    let (bia, _) = register(&w.app, "Bia").await;
    let club = w.server("Clube", &ana, &[&bia]).await;
    let general = w.channel(&club, &ana, "geral").await;
    let other = w.channel(&club, &ana, "outro").await;
    let mut files = Vec::new();
    for name in ["a.png", "b.png", "c.png"] {
        let (status, file) = upload(&w.app, &ana, name, png()).await;
        assert_eq!(status, StatusCode::CREATED, "{file}");
        files.push(file);
    }

    // The same file, at no cost for who forwards.
    let source = w
        .say(&ana, &general, "fotos", &[&files[0], &files[1]])
        .await;
    let sent = w.one(&bia, (&general, &source), &other, "").await;
    let shown = &sent["forwarded"]["attachments"];
    assert_eq!(shown[0]["url"], files[0]["url"]);
    assert_eq!(sent["attachments"], *shown);
    let gallery = w.ok("GET", "/files", &bia, None).await;
    assert_eq!(gallery["used"], 0);
    assert_eq!(gallery["files"], json!([]));
    // Nor does forwarding give any right over it.
    let file = format!("/files/{}", files[0]["id"].as_str().unwrap());
    assert_eq!(
        call(&w.app, "DELETE", &file, Some(&bia), None).await.0,
        StatusCode::NOT_FOUND
    );
    let again = w
        .one(&bia, (&other, sent["id"].as_str().unwrap()), &general, "")
        .await;
    assert_eq!(again["forwarded"]["origin"]["messageId"], source);
    assert_eq!(again["forwarded"]["attachments"], *shown);

    // Ana deletes one file: only the notice is left of it, everywhere.
    w.ok("DELETE", &file, &ana, None).await;
    for (channel, message) in [(&other, &sent), (&general, &again)] {
        let read = w.read(&bia, channel, &message["id"]).await;
        let shown = &read["forwarded"]["attachments"];
        assert_eq!(shown[0]["deleted"], true, "{read}");
        assert_eq!(shown[0]["url"], "");
        assert!(shown[1].get("deleted").is_none(), "{read}");
        assert_eq!(read["attachments"], *shown);
    }

    // Then the message: the file is still hers, but not shown any more, and
    // who has the forwarded one open sees it change.
    let (mut ws, _) = socket(&w.url, &bia).await;
    emit(&mut ws, json!({ "type": "server.watch", "serverId": club })).await;
    event(&mut ws, "server.snapshot").await;
    let url = files[1]["url"].as_str().unwrap();
    w.ok(
        "DELETE",
        &format!("/channels/{general}/messages/{source}"),
        &ana,
        None,
    )
    .await;
    let live = event(&mut ws, "message.updated").await;
    let read = w.read(&bia, &other, &sent["id"]).await;
    for got in [&live["message"], &read] {
        assert_eq!(got["forwarded"]["attachments"][1]["deleted"], true);
        assert_eq!(got["forwarded"]["content"], "fotos");
        assert!(got["forwarded"]["origin"].get("messageId").is_none());
        hides(got, &[url]);
    }
    let export = w.ok("GET", "/me/export", &bia, None).await;
    hides(&export, &[url]);
    // Nothing brings the file back.
    let copy = w
        .one(&bia, (&other, sent["id"].as_str().unwrap()), &general, "")
        .await;
    hides(&copy, &[url]);
    let alone = w.say(&ana, &general, "", &[&files[1]]).await;
    let sent = w.one(&bia, (&general, &alone), &other, "").await;
    assert_eq!(sent["content"], "↪ Mensagem encaminhada");
    w.ok(
        "DELETE",
        &format!("/channels/{general}/messages/{alone}"),
        &ana,
        None,
    )
    .await;
    let got = w
        .forward(
            &bia,
            (&other, sent["id"].as_str().unwrap()),
            &[&general],
            "",
        )
        .await;
    assert_eq!(got.0, StatusCode::BAD_REQUEST, "{}", got.1);

    // The moderation removes the original: its text and media go from the
    // forwarded ones too, which keep the comment.
    let source = w.say(&ana, &general, "proibido", &[&files[2]]).await;
    let sent = w.one(&bia, (&general, &source), &other, "vejam").await;
    let (status, login) = google_desktop(
        &w.app,
        &google_code(&format!("sub-{admin}"), &admin, "Admin", true),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{login}");
    let boss = login["token"].as_str().unwrap();
    // Bia's comment, edited at any time, never brings it back.
    for (reporter, channel, message, ours) in [
        (&bia, &general, source.as_str(), false),
        (&ana, &other, sent["id"].as_str().unwrap(), true),
    ] {
        w.ok(
            "POST",
            &format!("/channels/{channel}/messages/{message}/report"),
            reporter,
            Some(json!({ "reason": "spam" })),
        )
        .await;
        let id: Uuid =
            w.db.query_one(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "SELECT id FROM reports WHERE message_id = $1 AND resolved_at IS NULL",
                [message.parse::<i64>().unwrap().into()],
            ))
            .await
            .unwrap()
            .unwrap()
            .try_get("", "id")
            .unwrap();
        w.ok(
            "POST",
            &format!("/admin/reports/{id}/resolve"),
            boss,
            Some(json!({ "removeMessage": true })),
        )
        .await;
        let read = w.read(&bia, &other, &sent["id"]).await;
        hides(&read, &["proibido", files[2]["url"].as_str().unwrap()]);
        if ours {
            // The forwarded message itself was removed.
            assert_eq!(read["moderated"], "message");
            assert!(read.get("forwarded").is_none(), "{read}");
        } else {
            assert_eq!(read["moderated"], Value::Null);
            assert_eq!(read["forwarded"]["moderated"], "message");
            assert_eq!(read["forwarded"]["comment"], "vejam");
            let path = format!(
                "/channels/{other}/messages/{}",
                sent["id"].as_str().unwrap()
            );
            let edit = json!({ "content": "vejam só" });
            let edited = w.ok("PATCH", &path, &bia, Some(edit)).await;
            assert_eq!(edited["forwarded"]["comment"], "vejam só");
            hides(&edited, &["proibido"]);
        }
        let got = w.forward(&bia, (channel, message), &[&general], "").await;
        assert_eq!(got.0, StatusCode::BAD_REQUEST, "{}", got.1);
    }
    let found = w.ok("GET", "/search?q=proibido", &bia, None).await;
    assert_eq!(found["messages"], json!([]));
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn removing_a_reported_forward_deletes_its_file() {
    let admin = format!("admin-{}@example.com", Uuid::new_v4().simple());
    let w = world(|s| s.with_admins(&admin)).await;
    let (ana, _) = register(&w.app, "Ana").await;
    let (bia, _) = register(&w.app, "Bia").await;
    let club = w.server("Clube", &ana, &[&bia]).await;
    let general = w.channel(&club, &ana, "geral").await;
    let file = upload(&w.app, &ana, "a.png", png()).await.1;
    let source = w.say(&ana, &general, "", &[&file]).await;
    let sent = w.one(&bia, (&general, &source), &general, "").await;
    let message = sent["id"].as_str().unwrap();
    w.ok(
        "POST",
        &format!("/channels/{general}/messages/{message}/report"),
        &ana,
        Some(json!({ "reason": "spam" })),
    )
    .await;
    let boss = google_desktop(
        &w.app,
        &google_code(&format!("sub-{admin}"), &admin, "Admin", true),
    )
    .await
    .1["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let id: Uuid =
        w.db.query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT id FROM reports WHERE message_id = $1",
            [message.parse::<i64>().unwrap().into()],
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "id")
        .unwrap();
    w.ok(
        "POST",
        &format!("/admin/reports/{id}/resolve"),
        &boss,
        Some(json!({ "removeMessage": true })),
    )
    .await;
    let read = w.read(&bia, &general, &json!(source)).await;
    assert_eq!(read["attachments"][0]["deleted"], true, "{read}");
    assert_eq!(w.ok("GET", "/files", &ana, None).await["files"], json!([]));
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn each_forward_counts_as_a_message_sent() {
    let w = world(AppState::with_rate_limits).await;
    let (ana, _) = register(&w.app, "Ana").await;
    let club = w.server("Clube", &ana, &[]).await;
    let mut channels = Vec::new();
    for index in 0..5 {
        channels.push(w.channel(&club, &ana, &format!("canal-{index}")).await);
    }
    let to: Vec<&str> = channels.iter().map(String::as_str).collect();
    let source = w.say(&ana, &channels[0], "oi", &[]).await;
    let from = (to[0], source.as_str());
    // One message and five more: there is room for four.
    assert_eq!(w.forward(&ana, from, &to, "").await.0, StatusCode::OK);
    let (status, body) = w.forward(&ana, from, &to, "").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!(body["error"].is_string());
    // And the ordinary route shares the count.
    let sent = call(
        &w.app,
        "POST",
        &format!("/channels/{}/messages", to[0]),
        Some(&ana),
        Some(json!({ "clientId": Uuid::new_v4(), "content": "oi" })),
    )
    .await;
    assert_eq!(sent.0, StatusCode::TOO_MANY_REQUESTS);
}

/// Forwarding is one more way of writing: the server's own moderation holds
/// in each destination, for the comment and for what is forwarded.
#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn the_moderation_of_the_destination_holds() {
    let w = world(|s| s).await;
    let (ana, _) = register(&w.app, "Ana").await;
    let (bia, bia_id) = register(&w.app, "Beatriz").await;
    let strict = w.server("Rigoroso", &ana, &[&bia]).await;
    let loose = w.server("Livre", &ana, &[&bia]).await;
    let guarded = w.channel(&strict, &ana, "geral").await;
    let open = w.channel(&loose, &ana, "geral").await;
    let filter = json!({ "enabled": true, "words": ["otário"], "links": ["bit.ly"] });
    w.ok(
        "PUT",
        &format!("/servers/{strict}/filter"),
        &ana,
        Some(filter),
    )
    .await;

    let refused = |body: &Value, status: u16, says: &str| {
        let result = &body["results"][0];
        assert!(result["message"].is_null(), "{body}");
        assert_eq!(result["status"], status, "{body}");
        assert!(result["error"].as_str().unwrap().contains(says), "{body}");
    };
    // In the text, in a link, and in the comment; the other place gets it.
    for (text, comment, says) in [
        ("que OTARIO", "", "otário"),
        ("veja https://go.bit.ly/x", "", "bit.ly"),
        ("bom dia", "seu otário", "otário"),
    ] {
        let source = w.say(&bia, &open, text, &[]).await;
        let (status, body) = w
            .forward(&bia, (&open, &source), &[&guarded, &open], comment)
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        refused(&body, 400, says);
        assert!(body["results"][1]["message"].is_object(), "{body}");
    }
    assert_eq!(w.count(&guarded).await, 0);

    // Editing the comment goes through the same filter.
    let source = w.say(&bia, &open, "bom dia", &[]).await;
    let sent = w.one(&bia, (&open, &source), &guarded, "oi").await;
    let path = format!(
        "/channels/{guarded}/messages/{}",
        sent["id"].as_str().unwrap()
    );
    let edited = json!({ "content": "seu otário" });
    let got = call(&w.app, "PATCH", &path, Some(&bia), Some(edited)).await;
    assert_eq!(got.0, StatusCode::BAD_REQUEST, "{}", got.1);
    assert_eq!(got.1["code"], "server_filter");

    // In a timeout: refused there, also forwarding from it, free elsewhere.
    let timeout = json!({ "durationSeconds": 60, "reason": "Spam no geral" });
    w.ok(
        "PUT",
        &format!("/servers/{strict}/timeouts/{bia_id}"),
        &ana,
        Some(timeout),
    )
    .await;
    let (_, body) = w.forward(&bia, (&open, &source), &[&guarded], "").await;
    refused(&body, 403, "castigo");
    assert_eq!(w.count(&guarded).await, 1);
    let copy = sent["id"].as_str().unwrap();
    w.one(&bia, (&guarded, copy), &open, "").await;
}
