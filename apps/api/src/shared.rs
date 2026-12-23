//! Short-lived values shared by the API instances through Redis: request
//! counts and sign-ins in progress, which may start on one instance and end on
//! another. The realtime state has its own path (see `realtime/cluster.rs`).

use redis::{aio::ConnectionManager, AsyncCommands, Script};
use serde::{de::DeserializeOwned, Serialize};
use std::time::Duration;

#[derive(Clone)]
pub(crate) struct Shared(ConnectionManager);

impl Shared {
    pub(crate) async fn connect(client: &redis::Client) -> Result<Self, String> {
        let config = redis::aio::ConnectionManagerConfig::new()
            .set_number_of_retries(2)
            .set_connection_timeout(Some(Duration::from_secs(2)))
            .set_response_timeout(Some(Duration::from_secs(1)));
        ConnectionManager::new_with_config(client.clone(), config)
            .await
            .map(Self)
            .map_err(|error| format!("Não foi possível conectar ao Redis: {error}"))
    }

    fn key(name: &str) -> String {
        format!("noxxie:{name}")
    }

    /// Counts one use of `name`; returns the uses in the window and how long
    /// until it ends.
    pub(crate) async fn count(&self, name: &str, window: Duration) -> Option<(u32, Duration)> {
        let script = Script::new(
            r"local n = redis.call('INCR', KEYS[1])
              if n == 1 then redis.call('PEXPIRE', KEYS[1], ARGV[1]) end
              return {n, redis.call('PTTL', KEYS[1])}",
        );
        let counted: Result<(u32, i64), _> = script
            .key(Self::key(name))
            .arg(window.as_millis() as u64)
            .invoke_async(&mut self.0.clone())
            .await;
        match counted {
            Ok((count, left)) => Some((count, Duration::from_millis(left.max(0) as u64))),
            Err(error) => {
                tracing::warn!(%error, "Redis indisponível: contagem só nesta instância");
                None
            }
        }
    }

    pub(crate) async fn put(&self, name: &str, value: &impl Serialize, life: Duration) -> bool {
        let Ok(value) = serde_json::to_string(value) else {
            return false;
        };
        let stored: Result<(), _> = self
            .0
            .clone()
            .set_ex(Self::key(name), value, life.as_secs())
            .await;
        if let Err(error) = &stored {
            tracing::error!(%error, "Não foi possível guardar um login em andamento no Redis");
        }
        stored.is_ok()
    }

    pub(crate) async fn get<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let value: Option<String> = self.0.clone().get(Self::key(name)).await.ok()?;
        serde_json::from_str(&value?).ok()
    }

    /// Reads and removes: only one caller gets the value.
    pub(crate) async fn take<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let value: Option<String> = self.0.clone().get_del(Self::key(name)).await.ok()?;
        serde_json::from_str(&value?).ok()
    }
}
