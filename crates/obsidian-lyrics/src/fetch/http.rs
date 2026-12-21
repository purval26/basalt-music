use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use tokio::sync::{Mutex, OnceCell};

pub const LYRICS_AGENT: &str = "Obsidian/1.0";
const LYRICS_TIMEOUT: Duration = Duration::from_secs(6);
const LYRICS_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const AUTH_TIMEOUT: Duration = Duration::from_secs(15);
const AUTH_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .connect_timeout(LYRICS_CONNECT_TIMEOUT)
        .timeout(LYRICS_TIMEOUT)
        .read_timeout(LYRICS_TIMEOUT)
        .user_agent(LYRICS_AGENT)
        .build()
        .expect("failed to build lyrics HTTP client")
});

static AUTH_CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .connect_timeout(AUTH_CONNECT_TIMEOUT)
        .timeout(AUTH_TIMEOUT)
        .read_timeout(AUTH_TIMEOUT)
        .user_agent(LYRICS_AGENT)
        .build()
        .expect("failed to build authenticated lyrics HTTP client")
});

pub fn shared_client() -> &'static reqwest::Client {
    &CLIENT
}

/// Body of a successful GET, or `None` for any failure.
pub async fn lyrics_get(url: &str) -> Option<String> {
    let resp = CLIENT
        .get(url)
        .header(
            reqwest::header::ACCEPT,
            "application/json, application/xml, text/xml, text/plain, */*",
        )
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.text().await.ok()
}

/// Body of an authenticated provider GET without service-specific browser headers.
pub async fn lyrics_get_bearer(url: &str, bearer: &str) -> Option<String> {
    if bearer.trim().is_empty() {
        return None;
    }
    let resp = AUTH_CLIENT
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json, text/plain, */*")
        .bearer_auth(bearer)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.text().await.ok()
}

/// Coalesces duplicate in-flight GET requests for the same URL within one resolution pass.
#[derive(Clone, Default)]
pub struct SharedDocuments {
    in_flight: Arc<Mutex<HashMap<String, Arc<OnceCell<Option<String>>>>>>,
}

impl SharedDocuments {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn get(&self, url: &str) -> Option<String> {
        let cell = {
            let mut map = self.in_flight.lock().await;
            Arc::clone(
                map.entry(url.to_string())
                    .or_insert_with(|| Arc::new(OnceCell::new())),
            )
        };
        let url_owned = url.to_string();
        cell.get_or_init(|| async move { lyrics_get(&url_owned).await })
            .await
            .clone()
    }
}
