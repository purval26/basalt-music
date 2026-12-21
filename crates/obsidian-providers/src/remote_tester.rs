use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use reqwest::Method;

use crate::providers::addon::AddonProvider;

/// Normalize a user-provided WebDAV URL (mirrors Android `RemoteLibraryTester.testWebDav`).
pub fn normalize_webdav_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Server URL cannot be empty".to_owned());
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Ok(trimmed.to_owned())
    } else {
        Ok(format!("https://{trimmed}"))
    }
}

/// Normalize an SMB host and share name (mirrors Android `RemoteLibraryTester.testSmb`).
pub fn normalize_smb_target(host: &str, share: &str) -> Result<(String, String), String> {
    let clean_host = host
        .trim()
        .trim_start_matches("\\\\")
        .trim_start_matches("//")
        .split('/')
        .next()
        .unwrap_or("")
        .trim();
    let clean_share = share
        .trim()
        .trim_start_matches("\\\\")
        .trim_start_matches("//")
        .trim_matches('/');
    if clean_host.is_empty() {
        return Err("Server Host / IP cannot be empty".to_owned());
    }
    if clean_share.is_empty() {
        return Err("Share Name cannot be empty".to_owned());
    }
    Ok((clean_host.to_owned(), clean_share.to_owned()))
}

/// Send a WebDAV `PROPFIND` with `Depth: 0` to verify reachability and auth.
pub async fn test_webdav(url: &str, username: &str, password: &str) -> Result<String, String> {
    let full_url = normalize_webdav_url(url)?;
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;
    let propfind = Method::from_bytes(b"PROPFIND").map_err(|e| e.to_string())?;
    let xml = r#"<?xml version="1.0" encoding="utf-8"?><D:propfind xmlns:D="DAV:"><D:allprop/></D:propfind>"#;
    let mut req = client
        .request(propfind, &full_url)
        .header("Depth", "0")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(xml);
    if !username.trim().is_empty() || !password.is_empty() {
        req = req.basic_auth(username.trim(), Some(password));
    }
    let resp = req.send().await.map_err(|e| format!("Connection failed: {e}"))?;
    let code = resp.status().as_u16();
    match code {
        200..=299 => Ok(format!("Connected (HTTP {code})")),
        401 => Err("Authentication failed: invalid username or password (HTTP 401)".to_owned()),
        403 => Err("Access forbidden (HTTP 403)".to_owned()),
        404 => Err("WebDAV folder not found (HTTP 404)".to_owned()),
        _ => Err(format!("Server responded with HTTP {code}")),
    }
}

/// Probe SMB reachability on port 445, falling back to NetBIOS port 139.
pub fn test_smb(host: &str, share: &str) -> Result<String, String> {
    let (clean_host, _clean_share) = normalize_smb_target(host, share)?;
    let try_port = |port: u16, timeout_ms: u64| -> Result<(), String> {
        let addrs = (clean_host.as_str(), port)
            .to_socket_addrs()
            .map_err(|e| format!("DNS lookup failed: {e}"))?;
        let mut last_err = "Connection timed out".to_owned();
        for addr in addrs {
            match TcpStream::connect_timeout(&addr, Duration::from_millis(timeout_ms)) {
                Ok(_) => return Ok(()),
                Err(e) => last_err = e.to_string(),
            }
        }
        Err(last_err)
    };
    match try_port(445, 4000) {
        Ok(()) => Ok(format!("Connected: {clean_host} is reachable on port 445")),
        Err(e445) => match try_port(139, 3000) {
            Ok(()) => Ok(format!("Connected: {clean_host} is reachable on port 139 (NetBIOS)")),
            Err(_) => Err(format!("Cannot reach '{clean_host}' on port 445 or 139: {e445}")),
        },
    }
}

/// Probe a custom Addon server URL using `AddonProvider::detect()`.
pub async fn test_addon_server(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("Addon URL cannot be empty".to_owned());
    }
    let provider = AddonProvider::new(trimmed.to_owned());
    let kind = provider.detect().await.map_err(|e| e.to_string())?;
    Ok(format!("Detected {kind} addon at {trimmed}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_webdav_and_smb_targets() {
        assert_eq!(
            normalize_webdav_url("my-server/music").unwrap(),
            "https://my-server/music"
        );
        assert_eq!(
            normalize_webdav_url("http://localhost:8080/dav").unwrap(),
            "http://localhost:8080/dav"
        );
        assert!(normalize_webdav_url("   ").is_err());

        let (h, s) = normalize_smb_target("my-host/extra", "/Music/").unwrap();
        assert_eq!(h, "my-host");
        assert_eq!(s, "Music");
        assert!(normalize_smb_target("my-host", "").is_err());
    }
}
