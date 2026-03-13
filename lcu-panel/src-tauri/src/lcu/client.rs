use super::lockfile::Lockfile;
use reqwest::{Client, StatusCode};
use base64::{engine::general_purpose::STANDARD, Engine as _};

#[derive(Clone)]
pub struct LcuClient {
    http: Client,
    base: String,
    auth: String,
}

impl LcuClient {
    /// Build HTTPS client from LCU credentials.
    /// Input: lock with port and password/token.
    /// Output: LcuClient on success, error on failure.
    pub fn new(lock: &Lockfile) -> anyhow::Result<Self> {
        // LCU uses self-signed cert on localhost.
        let http = Client::builder()
            .danger_accept_invalid_certs(true)
            .build()?;

        let base = format!("https://127.0.0.1:{}", lock.port);
        let auth = STANDARD.encode(format!("riot:{}", lock.password));

        Ok(Self { http, base, auth })
    }

    /// Send GET request to an LCU path and parse JSON.
    /// Input: path (LCU API route).
    /// Output: JSON on success; error on 401 or other HTTP/network failures.
    pub async fn get_json(&self, path: &str) -> anyhow::Result<serde_json::Value> {
        let url = format!("{}{}", self.base, path);
        let resp = self.http
            .get(url)
            .header("Authorization", format!("Basic {}", self.auth))
            .send()
            .await?;

        if resp.status() == StatusCode::UNAUTHORIZED {
            anyhow::bail!("Unauthorized (lockfile may be stale)");
        }
        if !resp.status().is_success() {
            anyhow::bail!("LCU HTTP error: {}", resp.status());
        }
        Ok(resp.json::<serde_json::Value>().await?)
    }
}
