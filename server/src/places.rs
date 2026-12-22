//! Where hosted bots run: one sandbox for everybody, or, on Kubernetes, a fresh one for each bot each match.
//!
//! The second way uses Agent Sandbox (agent-sandbox.sigs.k8s.io). It keeps a pool of sandboxes warm, a
//! `SandboxClaim` takes one out, and deleting the claim throws it away. This server may do nothing in the
//! cluster but make, look at and delete claims.

use reqwest::{Certificate, Client, Method};
use serde_json::{Value, json};
use std::{
    fs,
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::time::{Instant, sleep};

const SECRETS: &str = "/var/run/secrets/kubernetes.io/serviceaccount";
const PORT: u16 = 8789;
/// A pool that has run dry needs a few seconds to fill up again.
const PATIENCE: Duration = Duration::from_secs(30);
/// The cluster cleans up claims this old, in case this server stopped before it could.
const LONGEST: Duration = Duration::from_secs(2 * 60 * 60);

pub enum Places {
    /// This server doesn't run bots.
    None,
    Shared(String),
    Pool(Arc<Pool>),
}

pub struct Pool {
    http: Client,
    claims: String,
    name: String,
}

/// Somewhere to run a bot, until this is dropped.
pub struct Place {
    pub addr: String,
    _claim: Option<Claim>,
}

impl Places {
    pub fn from_env() -> Self {
        if let Ok(pool) = std::env::var("RALLY_SANDBOX_POOL") {
            return Places::Pool(Arc::new(Pool::new(&pool).unwrap_or_else(|e| panic!("RALLY_SANDBOX_POOL: {e}"))));
        }
        std::env::var("RALLY_SANDBOX").map_or(Places::None, Places::Shared)
    }

    pub async fn get(&self) -> Option<Place> {
        match self {
            Places::None => None,
            Places::Shared(addr) => Some(Place { addr: addr.clone(), _claim: None }),
            Places::Pool(pool) => match pool.claim().await {
                Ok(place) => Some(place),
                Err(e) => {
                    eprintln!("no sandbox: {e}");
                    None
                }
            },
        }
    }
}

type Failure = Box<dyn std::error::Error + Send + Sync>;

impl Pool {
    /// `pool` is NAMESPACE/NAME.
    fn new(pool: &str) -> Result<Self, Failure> {
        let (namespace, name) = pool.split_once('/').ok_or("it should be NAMESPACE/NAME")?;
        let host = std::env::var("KUBERNETES_SERVICE_HOST")?;
        let port = std::env::var("KUBERNETES_SERVICE_PORT")?;
        let ca = Certificate::from_pem(&fs::read(format!("{SECRETS}/ca.crt"))?)?;
        Ok(Pool {
            http: Client::builder()
                .tls_built_in_root_certs(false)
                .add_root_certificate(ca)
                .no_proxy()
                .timeout(Duration::from_secs(5))
                .build()?,
            claims: format!(
                "https://{host}:{port}/apis/extensions.agents.x-k8s.io/v1beta1/namespaces/{namespace}/sandboxclaims"
            ),
            name: name.into(),
        })
    }

    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> Result<Value, Failure> {
        let token = fs::read_to_string(format!("{SECRETS}/token"))?; // it changes every hour or so
        let mut request = self.http.request(method, format!("{}{path}", self.claims)).bearer_auth(token.trim());
        if let Some(body) = body {
            request = request.header("content-type", "application/json").body(body.to_string());
        }
        let response = request.send().await?;
        let (status, text) = (response.status(), response.text().await?);
        if !status.is_success() {
            return Err(format!("{status}: {text}").into());
        }
        Ok(serde_json::from_str(&text)?)
    }

    async fn claim(self: &Arc<Self>) -> Result<Place, Failure> {
        let ends = humantime::format_rfc3339_seconds(SystemTime::now() + LONGEST).to_string();
        let made = self.call(
            Method::POST,
            "",
            Some(json!({
                "apiVersion": "extensions.agents.x-k8s.io/v1beta1",
                "kind": "SandboxClaim",
                "metadata": {"name": format!("bot-{:016x}", rand::random::<u64>())},
                "spec": {"warmPoolRef": {"name": self.name}, "lifecycle": {"shutdownTime": ends, "shutdownPolicy": "Delete"}},
            })),
        );
        let made = made.await?;
        let name = made["metadata"]["name"].as_str().ok_or("a claim without a name")?.to_string();
        let claim = Claim { pool: self.clone(), name };
        let since = Instant::now();
        while since.elapsed() < PATIENCE {
            let now = self.call(Method::GET, &format!("/{}", claim.name), None).await?;
            if let Some(ip) = ready(&now) {
                return Ok(Place { addr: address(ip), _claim: Some(claim) });
            }
            sleep(Duration::from_millis(150)).await;
        }
        Err("the pool stayed empty".into())
    }
}

fn ready(claim: &Value) -> Option<&str> {
    let conditions = claim["status"]["conditions"].as_array()?;
    let ready = conditions.iter().any(|c| c["type"] == "Ready" && c["status"] == "True");
    ready.then(|| claim["status"]["sandbox"]["podIPs"][0].as_str()).flatten()
}

fn address(ip: &str) -> String {
    if ip.contains(':') { format!("[{ip}]:{PORT}") } else { format!("{ip}:{PORT}") }
}

struct Claim {
    pool: Arc<Pool>,
    name: String,
}

impl Drop for Claim {
    fn drop(&mut self) {
        let (pool, path) = (self.pool.clone(), format!("/{}", self.name));
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        runtime.spawn(async move {
            for wait in [1, 5, 30] {
                match pool.call(Method::DELETE, &path, None).await {
                    Ok(_) => return,
                    Err(e) => eprintln!("can't give back a sandbox: {e}"),
                }
                sleep(Duration::from_secs(wait)).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_claim_is_ready_once_it_says_so_and_has_an_address() {
        let claim = |status: &str, ips: Value| json!({"status": {"conditions": [{"type": "Ready", "status": status}], "sandbox": {"podIPs": ips}}});
        assert_eq!(ready(&claim("True", json!(["10.42.3.7"]))).map(address).as_deref(), Some("10.42.3.7:8789"));
        assert_eq!(ready(&claim("False", json!(["10.42.3.7"]))), None);
        assert_eq!(ready(&claim("True", json!([]))), None);
        assert_eq!(ready(&json!({"metadata": {}})), None);
        assert_eq!(address("fd00::1"), "[fd00::1]:8789");
    }
}
