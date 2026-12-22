//! Sign in with Apple, for the iPhone app.
//!
//! The app hands over what iOS gave it: the identity token, which came through
//! the phone and so has its signature checked against Apple's keys, and the
//! authorization code, traded here (with a client secret signed by our key)
//! for the refresh token that revokes the access when the account is deleted.

use super::*;
use crate::entities::apple_account;
use aes_gcm::{
    aead::{Aead, AeadCore, KeyInit, OsRng},
    Aes256Gcm, Nonce,
};
use aws_lc_rs::{
    rand::SystemRandom,
    rsa::PublicKeyComponents,
    signature::{EcdsaKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING, RSA_PKCS1_2048_8192_SHA256},
};
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use serde_json::{json, Value};
use std::time::Instant;
use tokio::sync::Mutex;

pub const ISSUER: &str = "https://appleid.apple.com";
/// The iPhone app's bundle id, which is its client id at Apple.
const DEFAULT_CLIENT_ID: &str = "dev.noxxie.ios";
/// Apple changes its keys rarely; an unknown key id fetches them again, but
/// no more often than this, so forged tokens don't make us hammer Apple.
const KEYS_REFRESH: std::time::Duration = std::time::Duration::from_secs(60);
const KEYS_TTL: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);
const REVOKE_ATTEMPTS: u32 = 3;

pub struct AppleConfig {
    pub client_id: String,
    pub team_id: String,
    pub key_id: String,
    /// The `.p8` private key, as PEM.
    pub key: String,
    /// Apple's address (overridden in tests).
    pub url: String,
}

impl AppleConfig {
    /// Reads `APPLE_TEAM_ID`, `APPLE_KEY_ID` and `APPLE_KEY` (the PEM, with
    /// line breaks or `\n`); `APPLE_CLIENT_ID` defaults to the published app.
    pub fn from_env() -> Option<Self> {
        let var = |name: &str| {
            std::env::var(name)
                .ok()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        Some(Self {
            client_id: var("APPLE_CLIENT_ID").unwrap_or_else(|| DEFAULT_CLIENT_ID.into()),
            team_id: var("APPLE_TEAM_ID")?,
            key_id: var("APPLE_KEY_ID")?,
            key: var("APPLE_KEY")?.replace("\\n", "\n"),
            url: ISSUER.into(),
        })
    }
}

#[derive(Clone, Deserialize)]
struct Jwk {
    kid: String,
    kty: String,
    n: String,
    e: String,
}

#[derive(Default)]
struct Keys {
    fetched: Option<Instant>,
    list: Vec<Jwk>,
}

// Not `Debug`: the key must not end up in logs.
pub struct Apple {
    config: AppleConfig,
    key: EcdsaKeyPair,
    /// Encrypts the refresh tokens in the database.
    seal: Aes256Gcm,
    keys: Mutex<Keys>,
}

/// What an identity token says about the person.
#[derive(Debug)]
struct Claims {
    sub: String,
    /// Verified by Apple; may be a private relay address.
    email: Option<String>,
    private: bool,
}

#[derive(Deserialize)]
struct RawClaims {
    iss: String,
    aud: String,
    exp: i64,
    sub: String,
    #[serde(default)]
    nonce: Option<String>,
    #[serde(default)]
    email: Option<String>,
    // Apple sends these as booleans or as the strings "true" and "false".
    #[serde(default)]
    email_verified: Value,
    #[serde(default)]
    is_private_email: Value,
}

fn truthy(value: &Value) -> bool {
    value == &Value::Bool(true) || value.as_str() == Some("true")
}

fn rejected() -> ApiError {
    ApiError(
        StatusCode::UNAUTHORIZED,
        "Não foi possível entrar com a Apple. Tente novamente.".into(),
    )
}

fn part<T: serde::de::DeserializeOwned>(encoded: &str) -> Option<T> {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded).ok()?).ok()
}

impl Apple {
    pub fn new(config: AppleConfig) -> Result<Self, &'static str> {
        let body: String = config
            .key
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with("-----"))
            .collect();
        let der = STANDARD
            .decode(&body)
            .map_err(|_| "a chave do login com a Apple não é um PEM válido")?;
        let key = EcdsaKeyPair::from_private_key_der(&ECDSA_P256_SHA256_FIXED_SIGNING, &der)
            .map_err(|_| "a chave do login com a Apple não é uma chave P-256")?;
        let digest = Sha256::digest([b"noxxie:apple-refresh-token:".as_slice(), &der].concat());
        Ok(Self {
            seal: Aes256Gcm::new(&digest),
            config,
            key,
            keys: Default::default(),
        })
    }

    /// The JWT Apple takes as the client secret, good for five minutes.
    fn client_secret(&self) -> ApiResult<String> {
        let now = Utc::now().timestamp();
        let header = json!({ "alg": "ES256", "kid": self.config.key_id });
        let claims = json!({
            "iss": self.config.team_id, "iat": now, "exp": now + 300,
            "aud": ISSUER, "sub": self.config.client_id,
        });
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        let signature = self
            .key
            .sign(&SystemRandom::new(), input.as_bytes())
            .map_err(|_| ApiError::internal("não foi possível assinar o segredo da Apple"))?;
        Ok(format!(
            "{input}.{}",
            URL_SAFE_NO_PAD.encode(signature.as_ref())
        ))
    }

    /// Apple's public key with this id.
    async fn public_key(&self, http: &reqwest::Client, kid: &str) -> ApiResult<Jwk> {
        let mut keys = self.keys.lock().await;
        let find = |list: &[Jwk]| list.iter().find(|key| key.kid == kid).cloned();
        let age = keys.fetched.map(|at| at.elapsed());
        let known = find(&keys.list);
        if let (Some(key), Some(age)) = (&known, age) {
            if age < KEYS_TTL {
                return Ok(key.clone());
            }
        }
        if age.is_some_and(|age| age < KEYS_REFRESH) {
            return known.ok_or_else(rejected);
        }
        #[derive(Deserialize)]
        struct Set {
            keys: Vec<Jwk>,
        }
        let response = http
            .get(format!("{}/auth/keys", self.config.url))
            .send()
            .await
            .and_then(|response| response.error_for_status());
        let set: Set = match response {
            Ok(response) => response.json().await.map_err(ApiError::internal)?,
            Err(error) => return Err(ApiError::internal(error)),
        };
        *keys = Keys {
            fetched: Some(Instant::now()),
            list: set.keys,
        };
        find(&keys.list).ok_or_else(rejected)
    }

    /// Checks an identity token: Apple's signature, issuer, audience, expiry
    /// and the nonce this sign-in was started with.
    async fn verify(
        &self,
        http: &reqwest::Client,
        token: &str,
        nonce: &str,
        now: i64,
    ) -> ApiResult<Claims> {
        #[derive(Deserialize)]
        struct Header {
            alg: String,
            kid: String,
        }
        let (signed, signature) = token.rsplit_once('.').ok_or_else(rejected)?;
        let (header, payload) = signed.split_once('.').ok_or_else(rejected)?;
        let header: Header = part(header).ok_or_else(rejected)?;
        let signature = URL_SAFE_NO_PAD.decode(signature).map_err(|_| rejected())?;
        if header.alg != "RS256" {
            return Err(rejected());
        }
        let key = self.public_key(http, &header.kid).await?;
        let (Ok(n), Ok(e)) = (
            URL_SAFE_NO_PAD.decode(&key.n),
            URL_SAFE_NO_PAD.decode(&key.e),
        ) else {
            return Err(ApiError::internal("chave pública da Apple inválida"));
        };
        if key.kty != "RSA" {
            return Err(rejected());
        }
        PublicKeyComponents { n, e }
            .verify(&RSA_PKCS1_2048_8192_SHA256, signed.as_bytes(), &signature)
            .map_err(|_| rejected())?;
        let raw: RawClaims = part(payload).ok_or_else(rejected)?;
        // The app sent Apple the SHA-256 of the nonce, in hex.
        let expected = format!("{:x}", Sha256::digest(nonce.as_bytes()));
        if raw.iss != ISSUER
            || raw.aud != self.config.client_id
            || raw.exp <= now
            || raw.nonce.as_deref() != Some(expected.as_str())
            || raw.sub.is_empty()
            || raw.sub.len() > 255
        {
            return Err(rejected());
        }
        Ok(Claims {
            sub: raw.sub,
            email: raw
                .email
                .filter(|_| truthy(&raw.email_verified))
                .map(|email| email.trim().to_lowercase())
                .filter(|email| !email.is_empty()),
            private: truthy(&raw.is_private_email),
        })
    }

    /// Trades the authorization code, which works once, for a refresh token.
    async fn exchange(&self, http: &reqwest::Client, code: &str) -> ApiResult<String> {
        #[derive(Deserialize)]
        struct Tokens {
            refresh_token: String,
        }
        let secret = self.client_secret()?;
        let response = http
            .post(format!("{}/auth/token", self.config.url))
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("client_id", &self.config.client_id),
                ("client_secret", &secret),
            ])
            .send()
            .await
            .map_err(ApiError::internal)?;
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            tracing::warn!(%status, %body, "A Apple recusou o código de autorização");
            return Err(rejected());
        }
        let tokens: Tokens = response.json().await.map_err(ApiError::internal)?;
        Ok(tokens.refresh_token)
    }

    fn seal(&self, token: &str) -> ApiResult<String> {
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let sealed = self
            .seal
            .encrypt(&nonce, token.as_bytes())
            .map_err(|_| ApiError::internal("não foi possível cifrar o token da Apple"))?;
        Ok(STANDARD.encode([nonce.as_slice(), &sealed].concat()))
    }

    /// `None` when the key changed since the token was kept.
    fn open(&self, stored: &str) -> Option<String> {
        let bytes = STANDARD.decode(stored).ok()?;
        let (nonce, sealed) = bytes.split_at_checked(12)?;
        let plain = self.seal.decrypt(Nonce::from_slice(nonce), sealed).ok()?;
        String::from_utf8(plain).ok()
    }

    async fn revoke(&self, http: &reqwest::Client, token: &str) -> Result<(), String> {
        let secret = self.client_secret().map_err(|error| error.1)?;
        let response = http
            .post(format!("{}/auth/revoke", self.config.url))
            .form(&[
                ("client_id", self.config.client_id.as_str()),
                ("client_secret", &secret),
                ("token", token),
                ("token_type_hint", "refresh_token"),
            ])
            .send()
            .await
            .map_err(|error| error.to_string())?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(format!("a Apple respondeu {}", response.status()))
        }
    }
}

/// Ends the app's access at Apple after the account was deleted, in the
/// background: the deletion doesn't depend on Apple being up.
pub(crate) fn revoke_later(state: &AppState, account: apple_account::Model) {
    let Some(apple) = state.apple.clone() else {
        tracing::warn!("Conta excluída sem revogar o acesso na Apple: login não configurado");
        return;
    };
    let Some(token) = apple.open(&account.refresh_token) else {
        tracing::warn!("Conta excluída sem revogar o acesso na Apple: a chave mudou");
        return;
    };
    let http = state.http.clone();
    tokio::spawn(async move {
        for attempt in 1..=REVOKE_ATTEMPTS {
            match apple.revoke(&http, &token).await {
                Ok(()) => return,
                Err(error) => {
                    tracing::warn!(%error, attempt, "Não foi possível revogar o acesso na Apple")
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(5 * u64::from(attempt))).await;
        }
        tracing::error!("O acesso de uma conta excluída ficou sem revogar na Apple");
    });
}

/// Whether the iPhone app offers the button.
pub(crate) async fn config(State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "enabled": state.apple.is_some() }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LoginInput {
    identity_token: String,
    authorization_code: String,
    /// The original nonce; Apple got its SHA-256.
    nonce: String,
    /// Apple tells the name to the app only, and only the first time.
    #[serde(default)]
    name: Option<String>,
}

/// Name of a new account: what the app got from Apple, or the e-mail's local
/// part, unless it is a relay address (random letters).
fn display_name(name: Option<&str>, claims: &Claims) -> String {
    let local = claims
        .email
        .as_deref()
        .filter(|_| !claims.private)
        .and_then(|email| email.split('@').next());
    [name, local]
        .into_iter()
        .flatten()
        .map(|name| name.chars().take(32).collect::<String>())
        .find_map(|name| user_name(&name).ok())
        .unwrap_or_else(|| "Usuário".into())
}

pub(crate) async fn login(
    State(state): State<AppState>,
    Json(input): Json<LoginInput>,
) -> ApiResult<Json<AuthView>> {
    let apple = state.apple.clone().ok_or_else(|| {
        ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "O login com a Apple não está configurado neste servidor.".into(),
        )
    })?;
    if input.identity_token.len() > 4096
        || input.authorization_code.is_empty()
        || input.authorization_code.len() > 2048
        || !(16..=128).contains(&input.nonce.len())
        || input.name.as_ref().is_some_and(|name| name.len() > 1024)
    {
        return Err(ApiError::bad("Requisição de login inválida."));
    }
    let claims = apple
        .verify(
            &state.http,
            &input.identity_token,
            &input.nonce,
            Utc::now().timestamp(),
        )
        .await?;
    let refresh_token = apple.seal(
        &apple
            .exchange(&state.http, &input.authorization_code)
            .await?,
    )?;

    let linked = apple_account::Entity::find()
        .filter(apple_account::Column::Sub.eq(&claims.sub))
        .one(&state.db)
        .await?;
    if let Some(account) = linked {
        let id = account.user_id;
        let mut active: apple_account::ActiveModel = account.into();
        active.refresh_token = Set(refresh_token);
        active.update(&state.db).await?;
        let user = user::Entity::find_by_id(id)
            .one(&state.db)
            .await?
            .ok_or_else(ApiError::unauthorized)?;
        return new_session(&state, user.into()).await;
    }

    let email = claims.email.clone().ok_or_else(|| {
        ApiError::bad("Sua conta da Apple precisa compartilhar um e-mail verificado, que pode ser o e-mail oculto.")
    })?;
    let tx = state.db.begin().await?;
    // Like with Google: an account with the same verified address is the same
    // person. A relay address never matches one from another provider.
    let user = match user::Entity::find()
        .filter(user::Column::Email.eq(&email))
        .one(&tx)
        .await?
    {
        Some(user) => {
            if apple_account::Entity::find_by_id(user.id)
                .one(&tx)
                .await?
                .is_some()
            {
                return Err(ApiError(
                    StatusCode::CONFLICT,
                    "Este e-mail já está ligado a outra conta da Apple.".into(),
                ));
            }
            user
        }
        None => {
            user::ActiveModel {
                id: Set(Uuid::new_v4()),
                email: Set(email),
                name: Set(display_name(input.name.as_deref(), &claims)),
                pronouns: Set(String::new()),
                bio: Set(String::new()),
                banner: Set(profile::DEFAULT_BANNER.into()),
                password_hash: Set(None),
                created_at: Set(Utc::now()),
                ..Default::default()
            }
            .insert(&tx)
            .await?
        }
    };
    apple_account::ActiveModel {
        user_id: Set(user.id),
        sub: Set(claims.sub),
        refresh_token: Set(refresh_token),
        linked_at: Set(Utc::now()),
    }
    .insert(&tx)
    .await?;
    tx.commit().await?;
    new_session(&state, user.into()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apple() -> Apple {
        use aws_lc_rs::encoding::AsDer;
        let key = EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING).unwrap();
        let der = key.private_key().as_der().unwrap();
        Apple::new(AppleConfig {
            client_id: "dev.noxxie.ios".into(),
            team_id: "TEAM".into(),
            key_id: "KEY".into(),
            key: STANDARD.encode(der.as_ref()),
            url: "http://127.0.0.1:1".into(),
        })
        .unwrap()
    }

    #[test]
    fn seals_refresh_tokens() {
        let apple = apple();
        let sealed = apple.seal("r.token").unwrap();
        assert!(!sealed.contains("r.token"));
        assert_ne!(sealed, apple.seal("r.token").unwrap());
        assert_eq!(apple.open(&sealed).as_deref(), Some("r.token"));
        assert_eq!(super::tests::apple().open(&sealed), None);
        assert_eq!(apple.open("curto"), None);
    }

    #[test]
    fn client_secret_names_the_team_and_the_app() {
        let secret = apple().client_secret().unwrap();
        let mut parts = secret.split('.');
        let header: Value = part(parts.next().unwrap()).unwrap();
        let claims: Value = part(parts.next().unwrap()).unwrap();
        assert_eq!(header, json!({ "alg": "ES256", "kid": "KEY" }));
        assert_eq!(
            (&claims["iss"], &claims["sub"], &claims["aud"]),
            (&json!("TEAM"), &json!("dev.noxxie.ios"), &json!(ISSUER))
        );
    }

    #[test]
    fn names() {
        let claims = |email: &str, private| Claims {
            sub: "1".into(),
            email: Some(email.into()),
            private,
        };
        let ana = claims("ana@example.com", false);
        assert_eq!(display_name(Some(" Ana  Lima "), &ana), "Ana Lima");
        assert_eq!(display_name(Some("  "), &ana), "ana");
        let hidden = claims("x7f9q@privaterelay.appleid.com", true);
        assert_eq!(display_name(None, &hidden), "Usuário");
    }
}
