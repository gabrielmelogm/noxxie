use super::*;
use aws_lc_rs::{
    encoding::AsDer,
    rand::SystemRandom,
    rsa::{KeyPair, KeySize},
    signature::{EcdsaKeyPair, KeyPair as _, ECDSA_P256_SHA256_FIXED_SIGNING, RSA_PKCS1_SHA256},
};
use axum::routing::get;
use base64::engine::general_purpose::STANDARD;
use noxxie_api::apple::{Apple, AppleConfig, ISSUER};
use std::sync::{Arc, Mutex};

const NONCE: &str = "um-nonce-aleatorio-do-app";

/// An identity token signed by `key`.
fn token(key: &KeyPair, kid: &str, alg: &str, claims: &Value) -> String {
    let input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(json!({ "alg": alg, "kid": kid }).to_string()),
        URL_SAFE_NO_PAD.encode(claims.to_string())
    );
    let mut signature = vec![0; key.public_modulus_len()];
    key.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        input.as_bytes(),
        &mut signature,
    )
    .unwrap();
    format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature))
}

fn claims(sub: &str, email: &str) -> Value {
    json!({
        "iss": ISSUER, "aud": "dev.noxxie.ios", "exp": 4_102_444_800i64, "sub": sub,
        "nonce": format!("{:x}", Sha256::digest(NONCE)),
        "email": email, "email_verified": "true",
    })
}

#[tokio::test]
#[ignore = "Requires TEST_DATABASE_URL pointing to a PostgreSQL test database"]
async fn signing_in_with_apple() {
    let db = Database::connect(std::env::var("TEST_DATABASE_URL").expect("Set TEST_DATABASE_URL"))
        .await
        .unwrap();
    Migrator::up(&db, None).await.unwrap();
    let key = KeyPair::generate(KeySize::Rsa2048).unwrap();
    let public = key.public_key();
    let jwks = json!({ "keys": [{
        "kty": "RSA", "kid": "apple-1", "alg": "RS256", "use": "sig",
        "n": URL_SAFE_NO_PAD.encode(public.modulus().big_endian_without_leading_zero()),
        "e": URL_SAFE_NO_PAD.encode(public.exponent().big_endian_without_leading_zero()),
    }] });
    // Codes that start with `ok` are traded for `refresh-<code>`.
    let revoked: Arc<Mutex<Vec<HashMap<String, String>>>> = Default::default();
    let seen = revoked.clone();
    let fake = Router::new()
        .route("/auth/keys", get(move || async move { Json(jwks) }))
        .route(
            "/auth/token",
            post(|Form(form): Form<HashMap<String, String>>| async move {
                if form["client_id"] != "dev.noxxie.ios"
                    || form["client_secret"].split('.').count() != 3
                    || !form["code"].starts_with("ok")
                {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({ "error": "invalid_grant" })),
                    );
                }
                let refresh = format!("refresh-{}", form["code"]);
                (StatusCode::OK, Json(json!({ "refresh_token": refresh })))
            }),
        )
        .route(
            "/auth/revoke",
            post(
                move |Form(form): Form<HashMap<String, String>>| async move {
                    seen.lock().unwrap().push(form);
                },
            ),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });
    let secret = EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING).unwrap();
    let apple = Apple::new(AppleConfig {
        client_id: "dev.noxxie.ios".into(),
        team_id: "TEAM".into(),
        key_id: "KEY".into(),
        key: STANDARD.encode(secret.private_key().as_der().unwrap().as_ref()),
        url,
    })
    .unwrap();
    let state = AppState::new(
        db.clone(),
        "https://noxxie.example".into(),
        fake_google().await,
    );
    let off = router(state.clone(), vec![]);
    let app = router(state.with_apple(apple), vec![]);
    let config =
        |app: Router| async move { call(&app, "GET", "/auth/apple/config", None, None).await.1 };
    assert_eq!(config(app.clone()).await, json!({ "enabled": true }));
    assert_eq!(config(off.clone()).await, json!({ "enabled": false }));

    let suffix = Uuid::new_v4().simple().to_string();
    let sub = format!("001.{suffix}");
    let relay = format!("{suffix}@privaterelay.appleid.com");
    let login = |app: &Router, token: String, code: &str, nonce: &str| {
        let (app, body) = (
            app.clone(),
            json!({ "identityToken": token, "authorizationCode": code, "nonce": nonce, "name": "Ana Lima" }),
        );
        async move { call(&app, "POST", "/auth/apple", None, Some(body)).await }
    };
    let good = claims(&sub, &relay);
    let signed = token(&key, "apple-1", "RS256", &good);
    assert_eq!(
        login(&off, signed.clone(), "ok", NONCE).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );

    // Anything off about the token is refused, before the code is used.
    let forger = KeyPair::generate(KeySize::Rsa2048).unwrap();
    let mut refused = vec![
        ("chave", token(&forger, "apple-1", "RS256", &good)),
        ("kid", token(&key, "outra", "RS256", &good)),
        ("alg", token(&key, "apple-1", "none", &good)),
        ("lixo", "a.b.c".into()),
    ];
    for (field, value) in [
        ("aud", json!("com.example.outro")),
        ("iss", json!("https://evil.example")),
        ("exp", json!(1000)),
        ("nonce", json!("outro")),
        ("nonce", Value::Null),
    ] {
        let mut bad = good.clone();
        bad[field] = value;
        refused.push((field, token(&key, "apple-1", "RS256", &bad)));
    }
    let mut tampered: Vec<_> = signed.split('.').map(str::to_owned).collect();
    tampered[1] = URL_SAFE_NO_PAD.encode(claims("001.vitima", &relay).to_string());
    refused.push(("conteúdo", tampered.join(".")));
    for (what, bad) in refused {
        let got = login(&app, bad, "ok", NONCE).await;
        assert_eq!(got.0, StatusCode::UNAUTHORIZED, "{what}: {}", got.1);
    }
    assert_eq!(
        login(&app, signed.clone(), "ok", "outro-nonce-qualquer")
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        login(&app, signed.clone(), "usado", NONCE).await.0,
        StatusCode::UNAUTHORIZED
    );
    // A new account needs a verified address.
    let mut unverified = good.clone();
    unverified["email_verified"] = json!("false");
    assert_eq!(
        login(
            &app,
            token(&key, "apple-1", "RS256", &unverified),
            "ok",
            NONCE
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );

    // A new account, with the hidden address; the same person comes back to it.
    let (status, ana) = login(&app, signed.clone(), "ok-1", NONCE).await;
    assert_eq!(status, StatusCode::OK, "{ana}");
    assert_eq!(ana["user"]["name"], "Ana Lima");
    assert_eq!(ana["user"]["email"], relay);
    let mut later = good.clone();
    later.as_object_mut().unwrap().remove("email");
    let again = login(&app, token(&key, "apple-1", "RS256", &later), "ok-2", NONCE)
        .await
        .1;
    assert_eq!(again["user"]["id"], ana["user"]["id"], "{again}");
    let stored: String = db
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT refresh_token FROM apple_accounts WHERE sub = $1",
            [sub.into()],
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "refresh_token")
        .unwrap();
    assert!(!stored.contains("refresh-"), "{stored}");

    // An account made with Google is linked by the verified address, once.
    let email = format!("bia-{suffix}@example.com");
    let bia = google_desktop(
        &app,
        &google_code(&format!("bia-{suffix}"), &email, "Bia", true),
    )
    .await
    .1;
    let linked = login(
        &app,
        token(
            &key,
            "apple-1",
            "RS256",
            &claims(&format!("002.{suffix}"), &email),
        ),
        "ok-3",
        NONCE,
    )
    .await
    .1;
    assert_eq!(linked["user"]["id"], bia["user"]["id"], "{linked}");
    assert_eq!(linked["user"]["name"], "Bia");
    let other = token(
        &key,
        "apple-1",
        "RS256",
        &claims(&format!("003.{suffix}"), &email),
    );
    assert_eq!(
        login(&app, other, "ok-4", NONCE).await.0,
        StatusCode::CONFLICT
    );

    // Deleting the account revokes the newest token at Apple.
    let session = again["token"].as_str().unwrap();
    let export = call(&app, "GET", "/me/export", Some(session), None).await.1;
    assert_eq!(export["profile"]["appleLinked"], true, "{export}");
    assert_eq!(
        call(&app, "DELETE", "/me", Some(session), None).await.0,
        StatusCode::NO_CONTENT
    );
    let start = std::time::Instant::now();
    while revoked.lock().unwrap().is_empty() && start.elapsed().as_secs() < 5 {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let revoked = revoked.lock().unwrap();
    assert_eq!(revoked.len(), 1);
    assert_eq!(revoked[0]["token"], "refresh-ok-2");
    assert_eq!(revoked[0]["client_id"], "dev.noxxie.ios");
}
