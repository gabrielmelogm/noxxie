//! The size of the bucket's plan, asked from Lightsail: S3 itself has no
//! limit and doesn't know it. The bucket's own key only works on S3, so this
//! uses another one, which can only read the buckets and the plans (created
//! as described in the noxxie-infra repository).

use aws_sdk_lightsail::{
    config::{timeout::TimeoutConfig, BehaviorVersion, Credentials, Region},
    error::DisplayErrorContext,
    Client, Config,
};
use std::time::Duration;
use tokio::{sync::Mutex, time::Instant};

/// How long an answer is good for: a plan changes at most once a month.
const FRESH: Duration = Duration::from_secs(600);
/// Wait before asking again after a failure.
const RETRY: Duration = Duration::from_secs(60);
/// The admin tab doesn't wait longer than this for a call, retries included.
const TIMEOUT: Duration = Duration::from_secs(5);

pub struct BucketPlan {
    client: Client,
    bucket: String,
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    bytes: Option<u64>,
    /// When to ask Lightsail again; `None` before the first time.
    ask_at: Option<Instant>,
}

impl BucketPlan {
    /// `FILES_BUCKET` and `FILES_REGION`, with `LIGHTSAIL_ACCESS_KEY_ID` and
    /// `LIGHTSAIL_SECRET_ACCESS_KEY`; `None` unless all are set.
    pub fn from_env() -> Option<Self> {
        let var = |name| {
            std::env::var(name)
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        };
        Some(Self::new(
            var("FILES_BUCKET")?,
            var("FILES_REGION")?,
            var("LIGHTSAIL_ACCESS_KEY_ID")?,
            var("LIGHTSAIL_SECRET_ACCESS_KEY")?,
            None,
        ))
    }

    /// `endpoint` replaces the address of Lightsail, for tests.
    pub fn new(
        bucket: String,
        region: String,
        access_key_id: String,
        secret_access_key: String,
        endpoint: Option<String>,
    ) -> Self {
        let mut config = Config::builder()
            .behavior_version(BehaviorVersion::latest())
            .region(Region::new(region))
            .credentials_provider(Credentials::new(
                access_key_id,
                secret_access_key,
                None,
                None,
                "noxxie",
            ))
            .timeout_config(TimeoutConfig::builder().operation_timeout(TIMEOUT).build());
        config.set_endpoint_url(endpoint);
        Self {
            client: Client::from_conf(config.build()),
            bucket,
            known: Mutex::default(),
        }
    }

    /// Bytes the plan holds. When Lightsail doesn't answer, the last size it
    /// gave; `None` if it never did.
    pub(crate) async fn capacity(&self) -> Option<u64> {
        // Held while asking, so that simultaneous requests ask once.
        let mut known = self.known.lock().await;
        if known.ask_at.is_some_and(|at| Instant::now() < at) {
            return known.bytes;
        }
        let wait = match self.ask().await {
            Ok(bytes) => {
                known.bytes = Some(bytes);
                FRESH
            }
            Err(error) => {
                tracing::warn!(%error, "Não foi possível ler o tamanho do plano do bucket no Lightsail");
                RETRY
            }
        };
        known.ask_at = Some(Instant::now() + wait);
        known.bytes
    }

    async fn ask(&self) -> Result<u64, String> {
        let buckets = self
            .client
            .get_buckets()
            .bucket_name(&self.bucket)
            .send()
            .await
            .map_err(|e| format!("GetBuckets: {}", DisplayErrorContext(e)))?;
        let plan = buckets
            .buckets()
            .iter()
            .find(|b| b.name() == Some(self.bucket.as_str()))
            .and_then(|b| b.bundle_id())
            .ok_or("GetBuckets: bucket sem plano")?;
        // A bucket may stay on a plan that is no longer sold.
        let plans = self
            .client
            .get_bucket_bundles()
            .include_inactive(true)
            .send()
            .await
            .map_err(|e| format!("GetBucketBundles: {}", DisplayErrorContext(e)))?;
        plans
            .bundles()
            .iter()
            .find(|b| b.bundle_id() == Some(plan))
            .and_then(|b| b.storage_per_month_in_gb())
            .and_then(|gb| u64::try_from(gb).ok())
            .filter(|gb| *gb > 0)
            .map(|gb| gb << 30)
            .ok_or_else(|| format!("GetBucketBundles: plano {plan} sem tamanho"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::State, http::HeaderMap, http::StatusCode, routing::post, Json, Router};
    use serde_json::{json, Value};
    use std::sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    };

    #[derive(Default)]
    struct Lightsail {
        down: AtomicBool,
        large: AtomicBool,
        calls: AtomicUsize,
    }

    async fn answer(
        State(fake): State<Arc<Lightsail>>,
        headers: HeaderMap,
        input: String,
    ) -> (StatusCode, Json<Value>) {
        fake.calls.fetch_add(1, Ordering::SeqCst);
        if fake.down.load(Ordering::SeqCst) {
            let body = json!({ "__type": "AccessDeniedException", "message": "no" });
            return (StatusCode::BAD_REQUEST, Json(body));
        }
        assert!(headers["authorization"]
            .to_str()
            .unwrap()
            .contains("/sa-east-1/lightsail/aws4_request"));
        let plan = if fake.large.load(Ordering::SeqCst) {
            "medium_1_0"
        } else {
            "small_1_0"
        };
        let body = match headers["x-amz-target"].to_str().unwrap() {
            "Lightsail_20161128.GetBuckets" => {
                let input: Value = serde_json::from_str(&input).unwrap();
                assert_eq!(input["bucketName"], "files");
                json!({ "buckets": [{ "name": "files", "bundleId": plan }] })
            }
            "Lightsail_20161128.GetBucketBundles" => json!({ "bundles": [
                { "bundleId": "small_1_0", "storagePerMonthInGb": 5 },
                { "bundleId": "medium_1_0", "storagePerMonthInGb": 100 },
            ] }),
            other => panic!("{other}"),
        };
        (StatusCode::OK, Json(body))
    }

    async fn lightsail() -> (Arc<Lightsail>, BucketPlan) {
        let fake = Arc::new(Lightsail::default());
        let app = Router::new()
            .route("/", post(answer))
            .with_state(fake.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let plan = BucketPlan::new(
            "files".into(),
            "sa-east-1".into(),
            "AKID".into(),
            "secret".into(),
            Some(url),
        );
        (fake, plan)
    }

    async fn expire(plan: &BucketPlan) {
        plan.known.lock().await.ask_at = None;
    }

    #[tokio::test]
    async fn the_size_follows_the_plan_and_is_kept_for_a_while() {
        let (fake, plan) = lightsail().await;
        assert_eq!(plan.capacity().await, Some(5 << 30));
        fake.large.store(true, Ordering::SeqCst);
        assert_eq!(plan.capacity().await, Some(5 << 30));
        assert_eq!(fake.calls.load(Ordering::SeqCst), 2);
        expire(&plan).await;
        assert_eq!(plan.capacity().await, Some(100 << 30));
    }

    #[tokio::test]
    async fn a_failure_keeps_the_last_size_and_never_makes_one_up() {
        let (fake, plan) = lightsail().await;
        fake.down.store(true, Ordering::SeqCst);
        assert_eq!(plan.capacity().await, None);
        let calls = fake.calls.load(Ordering::SeqCst);
        assert_eq!(plan.capacity().await, None);
        assert_eq!(fake.calls.load(Ordering::SeqCst), calls);
        fake.down.store(false, Ordering::SeqCst);
        expire(&plan).await;
        assert_eq!(plan.capacity().await, Some(5 << 30));
        fake.down.store(true, Ordering::SeqCst);
        expire(&plan).await;
        assert_eq!(plan.capacity().await, Some(5 << 30));
    }
}
