use super::*;

struct Panel {
    app: Router,
    db: sea_orm::DatabaseConnection,
    admin: String,
    admin_id: String,
}

/// The plan of a 5 GB bucket, from a fake Lightsail.
async fn bucket_plan() -> noxxie_api::bucket_plan::BucketPlan {
    let app = Router::new().route(
        "/",
        axum::routing::post(|| async {
            axum::Json(json!({
                "buckets": [{ "name": "files", "bundleId": "small_1_0" }],
                "bundles": [{ "bundleId": "small_1_0", "storagePerMonthInGb": 5 }],
            }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    noxxie_api::bucket_plan::BucketPlan::new(
        "files".into(),
        "sa-east-1".into(),
        "AKID".into(),
        "secret".into(),
        Some(url),
    )
}

/// An API with one administrator and 5 GB of storage.
async fn panel() -> Panel {
    let db = Database::connect(std::env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL"))
        .await
        .unwrap();
    Migrator::up(&db, None).await.unwrap();
    db.execute_unprepared("DELETE FROM reports").await.unwrap();
    let suffix = Uuid::new_v4().simple().to_string();
    let email = format!("chefe-{suffix}@example.com");
    let app = router(
        AppState::new(
            db.clone(),
            "https://noxxie.example".into(),
            fake_google().await,
        )
        .with_uploads(std::env::temp_dir().join(format!("noxxie-test-{}", Uuid::new_v4())))
        .with_bucket_plan(bucket_plan().await)
        .with_admins(&email),
        vec![],
    );
    let (_, body) = google_desktop(
        &app,
        &google_code(&format!("adm-{suffix}"), &email, "Chefe", true),
    )
    .await;
    Panel {
        app,
        db,
        admin: body["token"].as_str().unwrap().to_owned(),
        admin_id: body["user"]["id"].as_str().unwrap().to_owned(),
    }
}

impl Panel {
    async fn get(&self, path: &str) -> Value {
        let (status, body) = call(&self.app, "GET", path, Some(&self.admin), None).await;
        assert_eq!(status, StatusCode::OK, "{path} {body}");
        body
    }

    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        call(&self.app, "POST", path, Some(&self.admin), Some(body)).await
    }

    async fn url(&self) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/api/realtime", listener.local_addr().unwrap());
        let app = self.app.clone();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url
    }

    /// A server of `owner` that the others joined, and its invite code.
    async fn server(&self, owner: &str, name: &str, others: &[&str]) -> (String, String) {
        let (status, created) = call(
            &self.app,
            "POST",
            "/servers",
            Some(owner),
            Some(json!({ "name": name })),
        )
        .await;
        assert!(status.is_success(), "{created}");
        let code = created["code"].as_str().unwrap().to_owned();
        for token in others {
            let (status, body) = self.join(&code, token).await;
            assert!(status.is_success(), "{body}");
        }
        (created["server"]["id"].as_str().unwrap().to_owned(), code)
    }

    async fn join(&self, code: &str, token: &str) -> (StatusCode, Value) {
        call(
            &self.app,
            "POST",
            &format!("/invites/{code}/join"),
            Some(token),
            None,
        )
        .await
    }

    /// The path of the messages of a new text channel.
    async fn channel(&self, owner: &str, server: &str, name: &str) -> String {
        let (status, body) = call(
            &self.app,
            "POST",
            &format!("/servers/{server}/channels"),
            Some(owner),
            Some(json!({ "name": name })),
        )
        .await;
        assert!(status.is_success(), "{body}");
        format!("/channels/{}/messages", body["id"].as_str().unwrap())
    }

    async fn send(&self, messages: &str, token: &str, content: &str, files: Value) -> String {
        let (status, body) = call(
            &self.app,
            "POST",
            messages,
            Some(token),
            Some(json!({ "clientId": Uuid::new_v4(), "content": content, "files": files })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["moderated"], Value::Null);
        body["id"].as_str().unwrap().to_owned()
    }

    async fn report(&self, path: &str, token: &str, reason: &str, details: &str) {
        let (status, body) = call(
            &self.app,
            "POST",
            &format!("{path}/report"),
            Some(token),
            Some(json!({ "reason": reason, "details": details })),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    }
}

/// The fields of an answer are exactly these, the ones of its type in
/// `packages/shared/src/index.ts`.
fn has_fields(value: &Value, fields: &str) {
    let mut found: Vec<&str> = value
        .as_object()
        .unwrap_or_else(|| panic!("{value}"))
        .keys()
        .map(String::as_str)
        .collect();
    let mut expected: Vec<&str> = fields.split_whitespace().collect();
    found.sort_unstable();
    expected.sort_unstable();
    assert_eq!(found, expected, "{value}");
}

const PRO_USER: &str = "id name avatar plan pro proUntil proSince proSource proReason createdAt";

fn number(value: &Value) -> i64 {
    value.as_i64().unwrap_or_else(|| panic!("{value}"))
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn the_overview_only_counts() {
    let panel = panel().await;
    let app = &panel.app;
    let (ana, ana_id) = register(app, "Ana").await;
    for token in [None, Some(ana.as_str())] {
        let (status, _) = call(app, "GET", "/admin/overview", token, None).await;
        let expected = match token {
            None => StatusCode::UNAUTHORIZED,
            Some(_) => StatusCode::FORBIDDEN,
        };
        assert_eq!(status, expected);
    }

    // Other tests leave accounts and files behind: compare before and after.
    let before = panel.get("/admin/overview").await;
    let (bia, bia_id) = register(app, "Bia").await;
    let (_, caio_id) = register(app, "Caio").await;
    let set = |id: &str, sql: &str| {
        Statement::from_sql_and_values(
            DbBackend::Postgres,
            format!("UPDATE users SET {sql} WHERE id = $1"),
            [Uuid::parse_str(id).unwrap().into()],
        )
    };
    let db = &panel.db;
    db.execute(set(&ana_id, "pro = true, pro_source = 'beta'"))
        .await
        .unwrap();
    db.execute(set(&bia_id, "pro = true, pro_source = 'admin'"))
        .await
        .unwrap();
    // Past its end date, the grant counts as Free.
    db.execute(set(
        &caio_id,
        "pro = true, pro_source = 'admin', pro_until = now() - interval '1 day'",
    ))
    .await
    .unwrap();
    // One file for the chats, one that is Bia's photo, one of nobody.
    let mut ids = Vec::new();
    for size in [100, 20, 3] {
        let (status, file) = upload(app, &bia, "nota.txt", vec![b'a'; size]).await;
        assert_eq!(status, StatusCode::CREATED, "{file}");
        ids.push(Uuid::parse_str(file["id"].as_str().unwrap()).unwrap());
    }
    db.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "UPDATE users SET avatar_url = '/api/files/' || $2::text || '/foto.png' WHERE id = $1",
        [
            Uuid::parse_str(&bia_id).unwrap().into(),
            ids[1].to_string().into(),
        ],
    ))
    .await
    .unwrap();
    db.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "UPDATE files SET owner_id = NULL WHERE id = $1",
        [ids[2].into()],
    ))
    .await
    .unwrap();
    // Files of the other storage are not in this one.
    db.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "INSERT INTO files (id, name, content_type, size, storage) \
         VALUES ($1, 'x', 'text/plain', 5000, 's3')",
        [Uuid::new_v4().into()],
    ))
    .await
    .unwrap();
    // Two apps of the same person, who looks offline to the others.
    let url = panel.url().await;
    let (mut first, _) = socket(&url, &ana).await;
    let (_second, _) = socket(&url, &ana).await;
    let (server, _) = panel.server(&ana, "Clube", &[&bia]).await;
    let voice = call(
        app,
        "POST",
        &format!("/servers/{server}/channels"),
        Some(&ana),
        Some(json!({ "name": "sala", "type": "voice" })),
    )
    .await
    .1;
    emit(
        &mut first,
        json!({ "type": "voice.join", "channelId": voice["id"], "muted": false, "deafened": false }),
    )
    .await;
    event(&mut first, "voice.joined").await;
    panel
        .report(&format!("/users/{ana_id}"), &bia, "spam", "")
        .await;

    let after = panel.get("/admin/overview").await;
    let grew =
        |path: &str| number(after.pointer(path).unwrap()) - number(before.pointer(path).unwrap());
    assert_eq!(grew("/users/total"), 2);
    assert_eq!(grew("/users/pro"), 2);
    assert_eq!(grew("/users/proBeta"), 1);
    assert_eq!(grew("/users/proAdmin"), 1);
    assert_eq!(grew("/users/free"), 0);
    assert_eq!((grew("/online"), grew("/inVoice")), (1, 1));
    assert_eq!(grew("/storage/usedBytes"), 123);
    assert_eq!(grew("/storage/attachmentsBytes"), 100);
    assert_eq!(grew("/storage/avatarsBytes"), 20);
    assert_eq!(grew("/storage/otherBytes"), 3);
    assert_eq!(after["storage"]["capacityBytes"], 5_368_709_120u64);
    assert_eq!(after["reports"]["open"], 1);
    assert_eq!(after["reports"]["resolved"], 0);
    assert!(after["reports"]["oldestAt"].is_string());
    assert!(after["updatedAt"].is_string());
    assert_eq!(before["reports"]["oldestAt"], Value::Null);

    has_fields(
        &after,
        "users online inVoice signups storage reports updatedAt",
    );
    has_fields(&after["users"], "total free pro proBeta proAdmin");
    has_fields(
        &after["signups"],
        "month current previous previousToDate currentDaily previousDaily",
    );
    has_fields(
        &after["storage"],
        "usedBytes capacityBytes attachmentsBytes avatarsBytes otherBytes",
    );
    has_fields(&after["reports"], "open resolved oldestAt");
    let config = panel.get("/admin/config").await;
    has_fields(&config, "plans pricing updatedAt");
    has_fields(
        &config["pricing"],
        "priceCents currency periodDays checkoutAvailable betaFree",
    );
    for plan in ["free", "pro"] {
        has_fields(
            &config["plans"][plan],
            "screenMaxHeight screenMaxFps storageBytes roomCapacity roomScreens",
        );
    }

    // Signups follow the month and the day of São Paulo.
    let signups = &after["signups"];
    let today = (chrono::Utc::now() - chrono::Duration::hours(3)).date_naive();
    assert_eq!(signups["month"], today.format("%Y-%m").to_string());
    let daily = signups["currentDaily"].as_array().unwrap();
    assert_eq!(
        daily.len(),
        today.format("%d").to_string().parse::<usize>().unwrap()
    );
    assert!(number(daily.last().unwrap()) >= 2);
    assert_eq!(
        number(&signups["current"]),
        daily.iter().map(number).sum::<i64>()
    );
    assert!(signups["previousDaily"].as_array().unwrap().len() >= 28);
    // 23:59 of the last day of the month before, there, is the next day in UTC.
    db.execute(set(
        &caio_id,
        "created_at = date_trunc('month', now() AT TIME ZONE 'America/Sao_Paulo') \
         AT TIME ZONE 'America/Sao_Paulo' - interval '1 minute'",
    ))
    .await
    .unwrap();
    let moved = panel.get("/admin/overview").await;
    let previous = |view: &Value| {
        number(
            view["signups"]["previousDaily"]
                .as_array()
                .unwrap()
                .last()
                .unwrap(),
        )
    };
    assert_eq!(previous(&moved), previous(&after) + 1);
    assert_eq!(
        number(&moved["signups"]["current"]),
        number(&signups["current"]) - 1
    );
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn moderation_leaves_a_notice_in_place_of_the_message() {
    let panel = panel().await;
    let app = &panel.app;
    let (ana, _) = register(app, "Ana").await;
    let (bia, bia_id) = register(app, "Bia").await;
    let (caio, _) = register(app, "Caio").await;
    let (server, _) = panel.server(&ana, "Clube", &[&bia, &caio]).await;
    let messages = panel.channel(&ana, &server, "geral").await;
    let word = format!("ofensa{}", Uuid::new_v4().simple());
    let (_, file) = upload(app, &bia, "nota.txt", b"ofensa".to_vec()).await;
    let text = panel
        .send(
            &messages,
            &bia,
            &format!("{word} <@{bia_id}>"),
            json!([file["id"]]),
        )
        .await;
    let (_, photo) = upload(app, &bia, "foto.txt", b"foto".to_vec()).await;
    let media = panel.send(&messages, &bia, "", json!([photo["id"]])).await;
    let (status, answer) = call(
        app,
        "POST",
        &messages,
        Some(&ana),
        Some(json!({ "clientId": Uuid::new_v4(), "content": "que isso", "replyTo": text })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["replyTo"]["moderated"], Value::Null);
    let path = format!("{messages}/{text}");
    let emoji = urlencode("👍");
    for (method, path) in [
        ("PUT", format!("{path}/pin")),
        ("PUT", format!("{path}/reactions/{emoji}")),
    ] {
        let (status, body) = call(app, method, &path, Some(&ana), None).await;
        assert_eq!(status, StatusCode::OK, "{method} {path} {body}");
    }
    let search = format!("/search?q={word}");
    let found = call(app, "GET", &search, Some(&ana), None).await.1;
    assert_eq!(found["messages"].as_array().unwrap().len(), 1, "{found}");

    panel.report(&path, &ana, "hate", "Veja").await;
    panel
        .report(&format!("{messages}/{media}"), &ana, "sexual", "")
        .await;
    let url = panel.url().await;
    let (mut live, _) = socket(&url, &caio).await;
    emit(
        &mut live,
        json!({ "type": "server.watch", "serverId": server }),
    )
    .await;
    event(&mut live, "server.snapshot").await;

    let open = panel.get("/admin/reports").await;
    assert_eq!(open[0]["messageExists"], true);
    for item in open.as_array().unwrap() {
        let (status, body) = panel
            .post(
                &format!("/admin/reports/{}/resolve", item["id"].as_str().unwrap()),
                json!({ "removeMessage": true }),
            )
            .await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    }
    let notice = event(&mut live, "message.updated").await["message"].clone();
    assert_eq!(notice["id"], text);
    assert_eq!(notice["moderated"], "message");
    assert_eq!(notice["content"], "Mensagem excluída por burlar as regras.");
    for gone in [
        "attachments",
        "reactions",
        "mentions",
        "pinnedAt",
        "editedAt",
    ] {
        assert!(notice.get(gone).is_none(), "{gone} {notice}");
    }
    let notice = event(&mut live, "message.updated").await["message"].clone();
    assert_eq!(notice["id"], media);
    assert_eq!(notice["moderated"], "media");
    assert_eq!(notice["content"], "Mídia excluída por burlar as regras.");
    for file in [&file, &photo] {
        let url = file["url"].as_str().unwrap().trim_start_matches("/api");
        assert_eq!(
            call(app, "GET", url, None, None).await.0,
            StatusCode::NOT_FOUND
        );
    }

    // It is in the history, and above the answer, but not in the pins nor in
    // the search, whatever the words.
    let history = call(app, "GET", &messages, Some(&caio), None).await.1;
    assert_eq!(history["messages"][0]["moderated"], "message");
    assert_eq!(
        history["messages"][2]["replyTo"]["content"],
        "Mensagem excluída por burlar as regras."
    );
    assert_eq!(history["messages"][2]["replyTo"]["moderated"], "message");
    assert!(!history.to_string().contains(&word), "{history}");
    let channel = messages.trim_end_matches("/messages");
    assert_eq!(
        call(app, "GET", &format!("{channel}/pins"), Some(&ana), None)
            .await
            .1,
        json!([])
    );
    for query in [word.as_str(), "burlar"] {
        let found = call(app, "GET", &format!("/search?q={query}"), Some(&ana), None)
            .await
            .1;
        assert_eq!(found["messages"], json!([]), "{query}");
    }

    // Nobody changes it, not even its author.
    for (method, path, token, body) in [
        (
            "PATCH",
            path.clone(),
            &bia,
            Some(json!({ "content": word })),
        ),
        ("PUT", format!("{path}/pin"), &ana, None),
        ("PUT", format!("{path}/reactions/{emoji}"), &ana, None),
        (
            "POST",
            format!("{path}/report"),
            &caio,
            Some(json!({ "reason": "hate" })),
        ),
    ] {
        let (status, body) = call(app, method, &path, Some(token), body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{method} {path}");
        assert_eq!(
            body["error"], "Esta mensagem foi excluída pela moderação.",
            "{method} {path}"
        );
    }

    // The report still says what it was.
    let resolved = panel.get("/admin/reports?resolved=true").await;
    let item = resolved
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["messageId"] == text)
        .unwrap();
    assert!(item["snapshot"]["content"]
        .as_str()
        .unwrap()
        .contains(&word));
    assert_eq!(item["messageExists"], false);
    assert_eq!(item["removed"], true);
    assert_eq!(item["resolvedByName"], "Chefe");
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn reports_are_answered_by_target() {
    let panel = panel().await;
    let app = &panel.app;
    let (ana, _) = register(app, "Ana").await;
    let (bia, bia_id) = register(app, "Bia").await;
    let (caio, _) = register(app, "Caio").await;
    let (club, club_code) = panel.server(&ana, "Clube", &[&bia, &caio]).await;
    let (games, _) = panel.server(&caio, "Jogos", &[&bia]).await;
    let (hers, _) = panel.server(&bia, "Da Bia", &[]).await;
    let (strange, _) = panel.server(&ana, "Outro", &[]).await;
    let messages = panel.channel(&ana, &club, "geral").await;
    let message = panel.send(&messages, &bia, "algo", json!([])).await;
    let path = format!("{messages}/{message}");
    let person = format!("/users/{bia_id}");
    panel.report(&path, &ana, "spam", "").await;
    panel.report(&path, &caio, "hate", "Ofendeu").await;
    let (dani, _) = register(app, "Dani").await;
    panel.join(&club_code, &dani).await;
    panel.report(&path, &dani, "hate", "Também vi").await;
    panel.report(&person, &caio, "impersonation", "").await;

    let open = panel.get("/admin/reports").await;
    assert_eq!(open.as_array().unwrap().len(), 2, "{open}");
    let group = &open[0];
    has_fields(
        group,
        "id reason details snapshot messageId messageExists serverName reportedId \
         reportedName reportedSuspended reporterName createdAt resolvedAt removed suspended \
         count reasons allDetails channelName reportedCreatedAt previousReports \
         reportedServers resolvedByName bannedServers",
    );
    assert_eq!(group["count"], 3);
    assert_eq!(group["reason"], "spam");
    assert_eq!(group["reporterName"], "Ana");
    assert_eq!(
        group["reasons"],
        json!([{ "reason": "hate", "count": 2 }, { "reason": "spam", "count": 1 }])
    );
    assert_eq!(group["allDetails"], json!(["Ofendeu", "Também vi"]));
    assert_eq!(group["channelName"], "geral");
    assert_eq!(group["serverName"], "Clube");
    assert!(group["reportedCreatedAt"].is_string());
    assert_eq!(group["previousReports"], 1);
    // Not the server she owns.
    assert_eq!(
        group["reportedServers"],
        json!([
            { "id": club, "name": "Clube", "members": 4 },
            { "id": games, "name": "Jogos", "members": 2 },
        ])
    );
    assert_eq!(group["resolvedByName"], Value::Null);
    assert_eq!(group["bannedServers"], 0);
    assert_eq!(open[1]["allDetails"], json!([]));
    assert_eq!(open[1]["channelName"], Value::Null);

    let id = group["id"].as_str().unwrap().to_owned();
    let resolve = format!("/admin/reports/{id}/resolve");
    let reopen = format!("/admin/reports/{id}/reopen");
    for path in [&resolve, &reopen] {
        assert_eq!(
            call(app, "POST", path, Some(&ana), Some(json!({}))).await.0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            call(app, "POST", path, None, Some(json!({}))).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    // An open report has nothing to reopen.
    assert_eq!(
        panel.post(&reopen, json!({})).await.0,
        StatusCode::NOT_FOUND
    );

    // One bad server and nothing at all is done.
    let many: Vec<Uuid> = (0..101).map(|_| Uuid::new_v4()).collect();
    for ids in [
        json!([club, strange]),
        json!([club, hers]),
        json!([club, Uuid::new_v4()]),
        json!(many),
    ] {
        let (status, body) = panel
            .post(
                &resolve,
                json!({ "removeMessage": true, "suspend": true, "banServerIds": ids }),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
    assert_eq!(panel.get("/admin/reports").await, open);
    assert_eq!(
        call(app, "GET", "/me", Some(&bia), None).await.0,
        StatusCode::OK
    );

    // Banning: she leaves the server, its call, and can't come back.
    let voice = call(
        app,
        "POST",
        &format!("/servers/{club}/channels"),
        Some(&ana),
        Some(json!({ "name": "sala", "type": "voice" })),
    )
    .await
    .1;
    let url = panel.url().await;
    let (mut bia_ws, _) = socket(&url, &bia).await;
    emit(
        &mut bia_ws,
        json!({ "type": "voice.join", "channelId": voice["id"], "muted": false, "deafened": false }),
    )
    .await;
    event(&mut bia_ws, "voice.joined").await;
    assert_eq!(panel.get("/admin/overview").await["inVoice"], 1);
    let (status, body) = panel
        .post(&resolve, json!({ "banServerIds": [club, club] }))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert_eq!(event(&mut bia_ws, "server.banned").await["serverId"], club);
    assert_eq!(panel.get("/admin/overview").await["inVoice"], 0);
    assert_eq!(panel.join(&club_code, &bia).await.0, StatusCode::FORBIDDEN);
    let bans = call(
        app,
        "GET",
        &format!("/servers/{club}/bans"),
        Some(&ana),
        None,
    )
    .await
    .1;
    assert_eq!(bans[0]["user"]["id"], bia_id, "{bans}");
    // The message was left alone.
    let history = call(app, "GET", &messages, Some(&ana), None).await.1;
    assert_eq!(history["messages"][0]["content"], "algo");

    // The whole group is answered, the report of the person is not.
    let open = panel.get("/admin/reports").await;
    assert_eq!(open.as_array().unwrap().len(), 1, "{open}");
    assert_eq!(open[0]["messageId"], Value::Null);
    let resolved = panel.get("/admin/reports?resolved=true").await;
    assert_eq!(resolved.as_array().unwrap().len(), 1);
    assert_eq!(resolved[0]["id"], id);
    assert_eq!(resolved[0]["count"], 3);
    assert_eq!(resolved[0]["bannedServers"], 1);
    assert_eq!(resolved[0]["resolvedByName"], "Chefe");
    assert_eq!(resolved[0]["suspended"], false);

    // Reported again after the answer: a group of its own, open and answered.
    panel.report(&path, &ana, "violence", "De novo").await;
    let open = panel.get("/admin/reports").await;
    let again = open
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["messageId"] == message)
        .unwrap();
    assert_eq!(again["count"], 1);
    // Other answers to the same message are not other targets.
    assert_eq!(again["previousReports"], 1);
    let second = again["id"].as_str().unwrap().to_owned();
    assert_eq!(
        panel
            .post(&format!("/admin/reports/{second}/resolve"), json!({}))
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    let resolved = panel.get("/admin/reports?resolved=true").await;
    let counts: Vec<i64> = resolved
        .as_array()
        .unwrap()
        .iter()
        .map(|r| number(&r["count"]))
        .collect();
    assert_eq!(counts, [1, 3]);

    // Both open again. Ana had already an open report of the message: the
    // older one comes back without her name, and nothing is lost.
    for id in [&second, &id] {
        let (status, body) = panel
            .post(&format!("/admin/reports/{id}/reopen"), json!({}))
            .await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    }
    let open = panel.get("/admin/reports").await;
    let group = &open[0];
    assert_eq!(group["id"], id);
    assert_eq!(group["count"], 4);
    assert_eq!(group["reporterName"], Value::Null);
    assert_eq!(group["resolvedAt"], Value::Null);
    assert_eq!(group["bannedServers"], 1);
    assert_eq!(panel.get("/admin/reports?resolved=true").await, json!([]));
    // The ban stands.
    assert_eq!(panel.join(&club_code, &bia).await.0, StatusCode::FORBIDDEN);

    // Everything at once.
    let (status, body) = panel
        .post(
            &resolve,
            json!({ "removeMessage": true, "banServerIds": [games], "suspend": true }),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    event(&mut bia_ws, "session.expired").await;
    let resolved = panel.get("/admin/reports?resolved=true").await;
    assert_eq!(resolved[0]["bannedServers"], 2);
    assert_eq!(resolved[0]["removed"], true);
    assert_eq!(resolved[0]["suspended"], true);
    assert_eq!(resolved[0]["reportedServers"], json!([]));

    // Administrators are neither banned nor suspended.
    let (staff, _) = panel.server(&ana, "Equipe", &[&panel.admin]).await;
    panel
        .report(&format!("/users/{}", panel.admin_id), &ana, "spam", "")
        .await;
    let open = panel.get("/admin/reports").await;
    let about = open
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["reportedId"] == panel.admin_id)
        .unwrap();
    let path = format!("/admin/reports/{}/resolve", about["id"].as_str().unwrap());
    for body in [
        json!({ "suspend": true }),
        json!({ "banServerIds": [staff] }),
    ] {
        assert_eq!(panel.post(&path, body).await.0, StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn finding_people_and_noting_why_they_have_pro() {
    let panel = panel().await;
    let app = &panel.app;
    let name = format!("Zé{}", &Uuid::new_v4().simple().to_string()[..20]);
    let (ze, ze_id) = register(app, &name).await;
    let email = call(app, "GET", "/me", Some(&ze), None).await.1["email"]
        .as_str()
        .unwrap()
        .to_owned();
    let search = |q: &str| format!("/admin/users?q={}", urlencode(q));
    let found = panel.get(&search(&name[4..20].to_uppercase())).await;
    assert_eq!(found[0]["id"], ze_id, "{found}");
    has_fields(&found[0], PRO_USER);
    assert!(found[0]["createdAt"].is_string());
    assert_eq!(found[0]["proReason"], Value::Null);
    assert!(!found.to_string().contains('@'), "{found}");
    assert_eq!(
        panel.get(&search(&email.to_uppercase())).await[0]["id"],
        ze_id
    );
    // Part of the address says nothing about who has it.
    let (local, domain) = email.split_once('@').unwrap();
    for part in [domain, &email[..email.len() - 1], &format!("@{domain}")] {
        assert_eq!(panel.get(&search(part)).await, json!([]), "{part} {local}");
    }

    let pro = format!("/admin/users/{ze_id}/pro");
    let grant = |body: Value| call(app, "PUT", &pro, Some(&panel.admin), Some(body));
    let (status, _) = grant(json!({ "until": null, "reason": "a".repeat(201) })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, granted) = grant(json!({ "until": null, "reason": " Ajudou  no beta " })).await;
    assert_eq!(status, StatusCode::OK, "{granted}");
    has_fields(&granted, PRO_USER);
    assert_eq!(granted["proReason"], "Ajudou no beta");
    assert!(granted.get("email").is_none(), "{granted}");
    // Only the administrators read the note.
    let me = call(app, "GET", "/me", Some(&ze), None).await.1;
    assert!(!me.to_string().contains("Ajudou"), "{me}");
    // Apps that don't know the note keep it when they renew the plan.
    let (_, renewed) = grant(json!({ "until": null })).await;
    assert_eq!(renewed["proReason"], "Ajudou no beta");
    let (_, cleared) = grant(json!({ "until": null, "reason": "" })).await;
    assert_eq!(cleared["proReason"], Value::Null);
    grant(json!({ "until": null, "reason": "Outro" })).await;

    let has = |list: &Value| list.as_array().unwrap().iter().any(|u| u["id"] == ze_id);
    assert!(has(&panel
        .get(&format!("{}&source=admin", search(&name)))
        .await));
    assert!(!has(&panel
        .get(&format!("{}&source=beta", search(&name)))
        .await));
    let beta = panel.get("/admin/users?source=beta").await;
    assert!(beta
        .as_array()
        .unwrap()
        .iter()
        .all(|u| u["proSource"] == "beta"));
    assert_eq!(
        call(
            app,
            "GET",
            "/admin/users?source=x",
            Some(&panel.admin),
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(app, "GET", "/admin/users?source=beta", Some(&ze), None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let (_, revoked) = call(app, "DELETE", &pro, Some(&panel.admin), None).await;
    has_fields(&revoked, PRO_USER);
    assert_eq!(revoked["proReason"], Value::Null);
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn the_preview_of_a_conversation_shows_the_notice() {
    let panel = panel().await;
    let app = &panel.app;
    let (ana, _) = register(app, "Ana").await;
    let (bia, bia_id) = register(app, "Bia").await;
    panel.server(&ana, "Clube", &[&bia]).await;
    let open = json!({ "userId": bia_id });
    let (status, dm) = call(app, "POST", "/dms", Some(&ana), Some(open.clone())).await;
    assert!(status.is_success(), "{dm}");
    let messages = format!(
        "/channels/{}/messages",
        dm["channel"]["id"].as_str().unwrap()
    );
    for (kind, content, notice) in [
        (
            "message",
            "algo ofensivo",
            "Mensagem excluída por burlar as regras.",
        ),
        ("media", "", "Mídia excluída por burlar as regras."),
    ] {
        let (_, file) = upload(app, &bia, "nota.txt", b"ofensa".to_vec()).await;
        let id = panel
            .send(&messages, &bia, content, json!([file["id"]]))
            .await;
        let before = call(app, "GET", "/dms", Some(&ana), None).await.1;
        assert_eq!(before[0]["lastMessage"]["id"], id, "{before}");
        assert_eq!(before[0]["lastMessage"]["moderated"], Value::Null);
        panel
            .report(&format!("{messages}/{id}"), &ana, "hate", "")
            .await;
        let report = panel.get("/admin/reports").await[0].clone();
        // There is no channel to name in a direct conversation.
        assert_eq!(report["channelName"], Value::Null);
        let path = format!("/admin/reports/{}/resolve", report["id"].as_str().unwrap());
        let (status, body) = panel.post(&path, json!({ "removeMessage": true })).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
        // In the list, and when the conversation is opened again.
        let list = call(app, "GET", "/dms", Some(&ana), None).await.1;
        let again = call(app, "POST", "/dms", Some(&ana), Some(open.clone()))
            .await
            .1;
        for conversation in [&list[0], &again] {
            let last = &conversation["lastMessage"];
            has_fields(last, "id authorId content createdAt moderated");
            assert_eq!(last["moderated"], kind, "{last}");
            assert_eq!(last["content"], notice);
        }
    }
}
