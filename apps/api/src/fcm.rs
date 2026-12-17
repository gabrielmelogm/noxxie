//! Firebase Cloud Messaging: delivers push notifications to the Android app.
//!
//! Who gets what is decided in [`push`](crate::push); this is only the
//! transport. The API signs in with a Firebase service account (a JWT signed
//! with its RSA key, traded for an OAuth token) and sends *data* messages:
//! the app builds the notification itself, in the phone's language, and
//! stays quiet when the conversation is already on screen.

use super::*;
use aws_lc_rs::{rand::SystemRandom, rsa::KeyPair as RsaKeyPair, signature::RSA_PKCS1_SHA256};
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use serde_json::{json, Value};
use std::time::{Duration as Wait, Instant};

const SEND_URL: &str = "https://fcm.googleapis.com";
const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
/// Access tokens last an hour; renewed a little before.
const TOKEN_TTL: Wait = Wait::from_secs(50 * 60);

/// The service account's JSON, as the Firebase console hands it out.
#[derive(Deserialize)]
struct ServiceAccount {
    project_id: String,
    client_email: String,
    private_key: String,
    token_uri: String,
}

pub struct FcmConfig {
    /// The service account: the JSON itself, or the JSON in base64.
    pub service_account: String,
    /// The Android app in the Firebase project (`1:<sender>:android:<hash>`).
    pub app_id: String,
    /// The project's Web API key. Not a secret: it ships inside Android apps.
    pub api_key: String,
    pub send_url: String,
}

impl FcmConfig {
    /// `FCM_SERVICE_ACCOUNT` (or the file at `FCM_SERVICE_ACCOUNT_PATH`),
    /// `FCM_APP_ID` and `FCM_API_KEY`.
    pub fn from_env() -> Option<Self> {
        let var = |name: &str| {
            std::env::var(name)
                .ok()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let service_account = match var("FCM_SERVICE_ACCOUNT") {
            Some(account) => account,
            None => std::fs::read_to_string(var("FCM_SERVICE_ACCOUNT_PATH")?).ok()?,
        };
        Some(Self {
            service_account,
            app_id: var("FCM_APP_ID")?,
            api_key: var("FCM_API_KEY")?,
            send_url: SEND_URL.into(),
        })
    }
}

/// What the Android app needs to register with Firebase. It comes from the
/// API, not from the app's build, so one build works with any instance.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ClientConfig {
    project_id: String,
    app_id: String,
    api_key: String,
    sender_id: String,
}

pub struct Fcm {
    account: ServiceAccount,
    key: RsaKeyPair,
    client: ClientConfig,
    send_url: String,
    http: reqwest::Client,
    /// The OAuth token and when it was issued. Held while renewing, so a
    /// burst of notifications asks for a single one.
    token: tokio::sync::Mutex<Option<(String, Instant)>>,
}

/// How a delivery ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Delivery {
    Done,
    /// The app was removed, or the token belongs to another project.
    Gone,
    Failed,
}

impl Fcm {
    pub fn new(config: FcmConfig) -> Result<Self, &'static str> {
        let text = config.service_account.trim();
        let json = if text.starts_with('{') {
            text.as_bytes().to_vec()
        } else {
            STANDARD
                .decode(text)
                .map_err(|_| "FCM_SERVICE_ACCOUNT não é um JSON nem base64")?
        };
        let account: ServiceAccount = serde_json::from_slice(&json)
            .map_err(|_| "FCM_SERVICE_ACCOUNT não é o JSON de uma conta de serviço")?;
        let body: String = account
            .private_key
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with("-----"))
            .collect();
        let der = STANDARD
            .decode(body)
            .map_err(|_| "a chave da conta de serviço do Firebase não é um PEM válido")?;
        let key = RsaKeyPair::from_pkcs8(&der)
            .map_err(|_| "a chave da conta de serviço do Firebase não é uma chave RSA")?;
        let sender_id = match config.app_id.split(':').collect::<Vec<_>>()[..] {
            [_, sender, "android", _] if !sender.is_empty() => sender.to_owned(),
            _ => return Err("FCM_APP_ID deve ter o formato 1:<número>:android:<id>"),
        };
        let http = reqwest::Client::builder()
            .timeout(Wait::from_secs(10))
            .build()
            .map_err(|_| "não foi possível criar o cliente HTTP do Firebase")?;
        Ok(Self {
            client: ClientConfig {
                project_id: account.project_id.clone(),
                app_id: config.app_id,
                api_key: config.api_key,
                sender_id,
            },
            account,
            key,
            send_url: config.send_url,
            http,
            token: tokio::sync::Mutex::new(None),
        })
    }

    pub(crate) fn client_config(&self) -> ClientConfig {
        self.client.clone()
    }

    /// The signed request for an OAuth token (RFC 7523).
    fn assertion(&self) -> Result<String, &'static str> {
        let now = Utc::now().timestamp();
        let header = json!({ "alg": "RS256", "typ": "JWT" });
        let claims = json!({
            "iss": self.account.client_email, "scope": SCOPE, "aud": self.account.token_uri,
            "iat": now, "exp": now + 3600
        });
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        let mut signature = vec![0; self.key.public_modulus_len()];
        self.key
            .sign(
                &RSA_PKCS1_SHA256,
                &SystemRandom::new(),
                input.as_bytes(),
                &mut signature,
            )
            .map_err(|_| "não foi possível assinar o pedido de token do Firebase")?;
        Ok(format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature)))
    }

    async fn bearer(&self) -> Option<String> {
        let mut cached = self.token.lock().await;
        if let Some((token, issued)) = cached.as_ref() {
            if issued.elapsed() < TOKEN_TTL {
                return Some(token.clone());
            }
        }
        #[derive(Deserialize)]
        struct Granted {
            access_token: String,
        }
        let assertion = match self.assertion() {
            Ok(assertion) => assertion,
            Err(error) => {
                tracing::error!(error, "Notificação push não enviada");
                return None;
            }
        };
        let response = self
            .http
            .post(&self.account.token_uri)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", &assertion),
            ])
            .send()
            .await
            .and_then(|response| response.error_for_status());
        let granted = match response {
            Ok(response) => response.json::<Granted>().await,
            Err(error) => Err(error),
        };
        match granted {
            Ok(granted) => {
                *cached = Some((granted.access_token.clone(), Instant::now()));
                Some(granted.access_token)
            }
            Err(error) => {
                tracing::error!(%error, "O Google recusou a conta de serviço do Firebase");
                None
            }
        }
    }

    /// Sends one data message, which Firebase drops after `ttl` without
    /// reaching the phone. `data` is an object of strings. High priority: it
    /// wakes the phone, and each one shows (or removes) a notification.
    pub(crate) async fn send(&self, token: &str, data: &Value, ttl: Wait) -> Delivery {
        let Some(bearer) = self.bearer().await else {
            return Delivery::Failed;
        };
        let response = self
            .http
            .post(format!(
                "{}/v1/projects/{}/messages:send",
                self.send_url, self.account.project_id
            ))
            .bearer_auth(&bearer)
            .json(&json!({
                "message": {
                    "token": token,
                    "data": data,
                    "android": { "priority": "HIGH", "ttl": format!("{}s", ttl.as_secs()) }
                }
            }))
            .send()
            .await;
        let response = match response {
            Ok(response) => response,
            Err(error) => {
                tracing::warn!(%error, "Não foi possível falar com o Firebase");
                return Delivery::Failed;
            }
        };
        let status = response.status();
        if status.is_success() {
            return Delivery::Done;
        }
        let body = response.json::<Value>().await.unwrap_or_default();
        let reason = body["error"]["details"]
            .as_array()
            .and_then(|details| details.iter().find_map(|d| d["errorCode"].as_str()))
            .or(body["error"]["status"].as_str())
            .unwrap_or_default();
        if matches!(reason, "UNREGISTERED" | "SENDER_ID_MISMATCH") {
            return Delivery::Gone;
        }
        if status == StatusCode::UNAUTHORIZED {
            let mut cached = self.token.lock().await;
            // Unless another delivery already renewed it.
            if cached.as_ref().is_some_and(|(token, _)| *token == bearer) {
                *cached = None;
            }
        }
        tracing::warn!(%status, reason, "O Firebase recusou a notificação push");
        Delivery::Failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::{
        encoding::AsDer,
        rsa::KeySize,
        signature::{KeyPair, UnparsedPublicKey, RSA_PKCS1_2048_8192_SHA256},
    };

    fn account() -> String {
        let key = RsaKeyPair::generate(KeySize::Rsa2048).unwrap();
        let der = key.as_der().unwrap();
        json!({
            "type": "service_account", "project_id": "noxxie-test",
            "client_email": "push@noxxie-test.iam.gserviceaccount.com",
            "private_key": format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n", STANDARD.encode(der.as_ref())),
            "token_uri": "https://oauth2.example/token"
        })
        .to_string()
    }

    fn config(service_account: String) -> FcmConfig {
        FcmConfig {
            service_account,
            app_id: "1:1234567890:android:abc123".into(),
            api_key: "AIza-test".into(),
            send_url: SEND_URL.into(),
        }
    }

    #[test]
    fn signs_a_token_request_google_can_verify() {
        let account = account();
        // The JSON itself or in base64 (one line, for `.env` files).
        Fcm::new(config(STANDARD.encode(&account))).unwrap();
        let fcm = Fcm::new(config(account)).unwrap();
        let assertion = fcm.assertion().unwrap();
        let parts: Vec<_> = assertion.split('.').collect();
        assert_eq!(parts.len(), 3);
        let claims: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(claims["iss"], "push@noxxie-test.iam.gserviceaccount.com");
        assert_eq!(claims["aud"], "https://oauth2.example/token");
        assert_eq!(claims["scope"], SCOPE);
        UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, fcm.key.public_key().as_ref())
            .verify(
                format!("{}.{}", parts[0], parts[1]).as_bytes(),
                &URL_SAFE_NO_PAD.decode(parts[2]).unwrap(),
            )
            .unwrap();
        assert_eq!(fcm.client_config().sender_id, "1234567890");
    }

    #[test]
    fn rejects_a_bad_configuration() {
        assert!(Fcm::new(config("não é json".into())).is_err());
        assert!(Fcm::new(config("{}".into())).is_err());
        let mut wrong_app = config(account());
        wrong_app.app_id = "dev.noxxie.android".into();
        assert!(Fcm::new(wrong_app).is_err());
    }
}
