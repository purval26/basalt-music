use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{shared_http_client, ProviderError};

const SPOTIFY_OPEN_BASE: &str = "https://open.spotify.com";
const SPOTIFY_API_BASE: &str = "https://api.spotify.com";
const SPOTIFY_PARTNER_BASE: &str = "https://api-partner.spotify.com";
const KNOWN_CANVAS_HASH: &str =
    "575138ab27cd5c1b3e54da54d0a7cc8d85485402de26340c2145f0f6bb5e7a9f";
const SPOTIFY_CANVAS_UA: &str = "Spotify/9.0.34.593 iOS/18.4 (iPhone15,3)";

/// Terminal-state reconciliation for playlist import/sync.
/// Every source position must end in exactly one explicit state so
/// `unaccounted() == 0` on a healthy import.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportReconciliation {
    pub source: usize,
    pub processed: usize,
    pub imported: usize,
    pub already_existing: usize,
    pub unavailable: usize,
    pub unresolved: usize,
    pub failed: usize,
    pub truncated: bool,
    pub final_playlist_count: Option<usize>,
    pub non_music: usize,
}

impl ImportReconciliation {
    pub fn unaccounted(&self) -> isize {
        self.processed as isize
            - (self.imported
                + self.already_existing
                + self.unavailable
                + self.unresolved
                + self.non_music
                + self.failed) as isize
    }

    pub fn fully_accounted(&self) -> bool {
        self.processed == self.source && self.unaccounted() == 0
    }

    pub fn summary_line(&self, prefix: &str) -> String {
        let mut s = format!(
            "{prefix} source={} processed={} imported={} existing={} unavailable={}",
            self.source, self.processed, self.imported, self.already_existing, self.unavailable
        );
        if self.non_music > 0 {
            s.push_str(&format!(" nonMusic={}", self.non_music));
        }
        s.push_str(&format!(
            " unresolved={} failed={}",
            self.unresolved, self.failed
        ));
        if self.truncated {
            s.push_str(" truncated=true");
        }
        s.push_str(&format!(" unaccounted={}", self.unaccounted()));
        if let Some(final_count) = self.final_playlist_count {
            s.push_str(&format!(" final={final_count}"));
        }
        s
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpotifyTargetKind {
    Playlist,
    Album,
    Track,
}

impl SpotifyTargetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Playlist => "playlist",
            Self::Album => "album",
            Self::Track => "track",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyTarget {
    pub kind: SpotifyTargetKind,
    pub id: String,
    pub canonical_url: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScrapedTrack {
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
    pub spotify_uri: Option<String>,
    pub thumbnail_url: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScrapedSpotifyResult {
    pub target_id: String,
    pub kind: String,
    pub title: String,
    pub subtitle: String,
    pub thumbnail_url: Option<String>,
    pub tracks: Vec<ScrapedTrack>,
}

fn is_valid_spotify_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Parse a Spotify URL or URI into a normalized target.
pub fn parse_spotify_target(raw: &str) -> Option<SpotifyTarget> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(rest) = trimmed.strip_prefix("spotify:") {
        let mut parts = rest.split(':');
        let kind_str = parts.next()?;
        let id = parts.next()?.split('?').next()?;
        let kind = match kind_str.to_ascii_lowercase().as_str() {
            "playlist" => SpotifyTargetKind::Playlist,
            "album" => SpotifyTargetKind::Album,
            "track" => SpotifyTargetKind::Track,
            _ => return None,
        };
        if !is_valid_spotify_id(id) {
            return None;
        }
        return Some(SpotifyTarget {
            kind,
            id: id.to_owned(),
            canonical_url: format!("{SPOTIFY_OPEN_BASE}/{}/{id}", kind.as_str()),
        });
    }

    let lower = trimmed.to_ascii_lowercase();
    for (seg, kind) in [
        ("/playlist/", SpotifyTargetKind::Playlist),
        ("/album/", SpotifyTargetKind::Album),
        ("/track/", SpotifyTargetKind::Track),
    ] {
        if let Some(pos) = lower.find(seg) {
            let after = &trimmed[pos + seg.len()..];
            let id = after
                .split(['?', '#', '/'])
                .next()
                .unwrap_or_default()
                .trim();
            if is_valid_spotify_id(id) {
                return Some(SpotifyTarget {
                    kind,
                    id: id.to_owned(),
                    canonical_url: format!("{SPOTIFY_OPEN_BASE}/{}/{id}", kind.as_str()),
                });
            }
        }
    }

    None
}

/// Extract a YouTube Music playlist browse ID from a playlist URL or raw ID.
pub fn parse_youtube_playlist_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(parsed) = url::Url::parse(trimmed) {
        if let Some((_, list_id)) = parsed.query_pairs().find(|(k, _)| k == "list") {
            let cleaned = list_id.trim();
            if !cleaned.is_empty() {
                return Some(cleaned.to_owned());
            }
        }
    }
    let id = trimmed.split(['&', '?', '#']).next()?.trim();
    if id.is_empty() || id.contains('/') || id.contains(' ') {
        return None;
    }
    Some(id.to_owned())
}

/// Extract title, metadata, and tracklist from Spotify embed HTML (__NEXT_DATA__).
pub fn parse_spotify_embed_html(
    html: &str,
    target: &SpotifyTarget,
) -> Option<ScrapedSpotifyResult> {
    let marker = "id=\"__NEXT_DATA__\"";
    let start_marker = html.find(marker)?;
    let after_tag = html[start_marker..].find('>')? + start_marker + 1;
    let end_script = html[after_tag..].find("</script>")? + after_tag;
    let json_str = html[after_tag..end_script].trim();
    let root: Value = serde_json::from_str(json_str).ok()?;

    let entity = root
        .pointer("/props/pageProps/state/data/entity")
        .or_else(|| root.pointer("/props/pageProps/state/data/defaultAudioFileObject"))?;

    let title = entity
        .get("name")
        .or_else(|| entity.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("Spotify Import")
        .trim()
        .to_owned();

    let subtitle = entity
        .get("subtitle")
        .or_else(|| entity.get("description"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();

    let thumbnail_url = entity
        .pointer("/visualIdentity/image")
        .and_then(Value::as_array)
        .and_then(|arr| arr.last())
        .and_then(|img| img.get("url"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            entity
                .get("coverArt")
                .and_then(|c| c.get("sources"))
                .and_then(Value::as_array)
                .and_then(|arr| arr.last())
                .and_then(|img| img.get("url"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        });

    let mut tracks = Vec::new();
    if let Some(items) = entity.get("trackList").and_then(Value::as_array) {
        for item in items {
            let Some(track_title) = item.get("title").and_then(Value::as_str) else {
                continue;
            };
            let track_title = track_title.trim();
            if track_title.is_empty() {
                continue;
            }
            let artist = item
                .get("subtitle")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .replace(' ', " ")
                .trim()
                .to_owned();
            let duration_ms = item
                .get("duration")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let spotify_uri = item
                .get("uri")
                .and_then(Value::as_str)
                .map(str::to_owned);
            tracks.push(ScrapedTrack {
                title: track_title.to_owned(),
                artist,
                duration_ms,
                spotify_uri,
                thumbnail_url: thumbnail_url.clone(),
            });
        }
    } else if target.kind == SpotifyTargetKind::Track {
        let artist = entity
            .get("artists")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| a.get("name").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| subtitle.clone());
        let duration_ms = entity
            .get("duration")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        tracks.push(ScrapedTrack {
            title: title.clone(),
            artist,
            duration_ms,
            spotify_uri: entity.get("uri").and_then(Value::as_str).map(str::to_owned),
            thumbnail_url: thumbnail_url.clone(),
        });
    }

    Some(ScrapedSpotifyResult {
        target_id: target.id.clone(),
        kind: target.kind.as_str().to_owned(),
        title,
        subtitle,
        thumbnail_url,
        tracks,
    })
}

/// Scrape a public Spotify playlist, album, or track via its embed page.
pub async fn scrape_spotify(target: &SpotifyTarget) -> Result<ScrapedSpotifyResult, ProviderError> {
    let url = format!(
        "{SPOTIFY_OPEN_BASE}/embed/{}/{}",
        target.kind.as_str(),
        target.id
    );
    let html = shared_http_client()
        .get(&url)
        .header(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
        )
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse_spotify_embed_html(&html, target).ok_or_else(|| {
        ProviderError::Response("Could not parse Spotify embed data (__NEXT_DATA__ missing)".into())
    })
}

/// Extract a looping Spotify Canvas `.cnvs.mp4` URL from a Pathfinder JSON response.
pub fn extract_canvas_url_from_json(value: &Value) -> Option<String> {
    if let Some(url) = value
        .pointer("/data/trackUnion/canvas/url")
        .and_then(Value::as_str)
        .filter(|u| u.contains(".cnvs.mp4"))
    {
        return Some(url.to_owned());
    }
    fn walk(v: &Value) -> Option<String> {
        match v {
            Value::String(s) if s.contains(".cnvs.mp4") && s.starts_with("https://") => Some(s.clone()),
            Value::Object(map) => map.values().find_map(walk),
            Value::Array(items) => items.iter().find_map(walk),
            _ => None,
        }
    }
    walk(value)
}

const SPOTIFY_CANVAZ_CACHE_URL: &str = "https://spclient.wg.spotify.com/canvaz-cache/v0/canvases";

/// Strip noisy YouTube suffixes ("(Official Audio)", "| ...", "- Topic") before Spotify search.
pub fn clean_spotify_search_query(title: &str, artist: &str, album: Option<&str>) -> String {
    let mut clean_title = title.split('|').next().unwrap_or(title).trim().to_owned();
    for tag in [
        "(Official Audio)",
        "(Official Video)",
        "(Official Music Video)",
        "(Official Lyric Video)",
        "(Lyric Video)",
        "(Lyrics)",
        "(Audio)",
        "(Visualizer)",
        "(Full Video)",
        "[Official Audio]",
        "[Official Video]",
        "[Official Music Video]",
        "[Lyric Video]",
        "[Lyrics]",
    ] {
        if let Some(idx) = clean_title.to_lowercase().find(&tag.to_lowercase()) {
            clean_title.replace_range(idx..idx + tag.len(), "");
        }
    }
    let clean_title = clean_title.split_whitespace().collect::<Vec<_>>().join(" ");

    let clean_artist = artist
        .split('|')
        .next()
        .unwrap_or(artist)
        .replace("- Topic", "")
        .replace("VEVO", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    let mut parts = Vec::new();
    if !clean_title.is_empty() {
        parts.push(clean_title);
    }
    if !clean_artist.is_empty()
        && !parts
            .first()
            .map(|t| t.to_lowercase().contains(&clean_artist.to_lowercase()))
            .unwrap_or(false)
    {
        parts.push(clean_artist);
    }
    if let Some(alb) = album.map(str::trim).filter(|s| !s.is_empty()) {
        if !parts.iter().any(|p| p.eq_ignore_ascii_case(alb)) {
            parts.push(alb.to_owned());
        }
    }
    parts.join(" ")
}

/// Minimal protobuf encoding for EntityCanvazRequest { repeated EntityCanvaz entities = 1; }
/// where EntityCanvaz { string entity_uri = 1; }.
pub fn encode_canvaz_request(track_uri: &str) -> Vec<u8> {
    let uri_bytes = track_uri.as_bytes();
    let mut inner = Vec::with_capacity(uri_bytes.len() + 4);
    inner.push(0x0a); // field 1, wire type 2 (length-delimited)
    push_varint(&mut inner, uri_bytes.len());
    inner.extend_from_slice(uri_bytes);

    let mut outer = Vec::with_capacity(inner.len() + 4);
    outer.push(0x0a); // field 1, wire type 2
    push_varint(&mut outer, inner.len());
    outer.extend_from_slice(&inner);
    outer
}

fn push_varint(buf: &mut Vec<u8>, mut value: usize) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if value == 0 {
            break;
        }
    }
}

/// Extract a .cnvs.mp4 URL from raw spclient protobuf bytes.
pub fn extract_canvas_url_from_bytes(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let prefix = ["http", "s://"].concat();
    let mut search_from = 0;
    while let Some(rel) = text[search_from..].find(&prefix) {
        let start = search_from + rel;
        let end = text[start..]
            .find(|c: char| c.is_control() || c.is_whitespace() || c == '"' || c == '\'')
            .map(|e| start + e)
            .unwrap_or(text.len());
        let candidate = &text[start..end];
        if candidate.contains(".cnvs.mp4") {
            return Some(candidate.to_owned());
        }
        search_from = start + prefix.len();
    }
    None
}

async fn search_spotify_track_uri(
    client: &reqwest::Client,
    q: &str,
    token: &str,
    client_token: Option<&str>,
) -> Result<Option<String>, ProviderError> {
    let mut search_req = client
        .get(format!("{SPOTIFY_API_BASE}/v1/search"))
        .query(&[("q", q), ("type", "track"), ("limit", "5")])
        .header("Authorization", format!("Bearer {token}"))
        .header("User-Agent", SPOTIFY_CANVAS_UA);
    if let Some(ct) = client_token.map(str::trim).filter(|s| !s.is_empty()) {
        search_req = search_req.header("Client-Token", ct);
    }

    let search_resp = search_req.send().await?;
    if !search_resp.status().is_success() {
        return Err(ProviderError::Response(format!(
            "Spotify search returned HTTP {}",
            search_resp.status()
        )));
    }
    let search_json: Value = search_resp.json().await?;
    Ok(search_json
        .pointer("/tracks/items/0/uri")
        .and_then(Value::as_str)
        .map(str::to_owned))
}

/// Search Spotify for the track URI and fetch its Canvas .cnvs.mp4 URL
/// via Pathfinder GraphQL with spclient/canvaz-cache protobuf fallback.
pub async fn fetch_spotify_canvas_url(
    title: &str,
    artist: &str,
    album: Option<&str>,
    access_token: &str,
    client_token: Option<&str>,
) -> Result<Option<String>, ProviderError> {
    let token = access_token.trim();
    if token.is_empty() || title.trim().is_empty() {
        return Ok(None);
    }

    let client = shared_http_client();
    let q_primary = clean_spotify_search_query(title, artist, album);
    let mut track_uri = search_spotify_track_uri(&client, &q_primary, token, client_token).await?;
    if track_uri.is_none() && album.map(|a| !a.trim().is_empty()).unwrap_or(false) {
        let q_fallback = clean_spotify_search_query(title, artist, None);
        if q_fallback != q_primary && !q_fallback.is_empty() {
            track_uri = search_spotify_track_uri(&client, &q_fallback, token, client_token).await?;
        }
    }
    let Some(track_uri) = track_uri else {
        return Ok(None);
    };

    // 1. Pathfinder GraphQL canvas query
    let body = serde_json::json!({
        "operationName": "canvas",
        "variables": { "trackUri": track_uri },
        "extensions": {
            "persistedQuery": {
                "version": 1,
                "sha256Hash": KNOWN_CANVAS_HASH
            }
        }
    });

    let mut canvas_req = client
        .post(format!("{SPOTIFY_PARTNER_BASE}/pathfinder/v2/query"))
        .header("Authorization", format!("Bearer {token}"))
        .header("User-Agent", SPOTIFY_CANVAS_UA)
        .header("Content-Type", "application/json")
        .json(&body);
    if let Some(ct) = client_token.map(str::trim).filter(|s| !s.is_empty()) {
        canvas_req = canvas_req.header("Client-Token", ct);
    }

    if let Ok(canvas_resp) = canvas_req.send().await {
        if canvas_resp.status().is_success() {
            if let Ok(canvas_json) = canvas_resp.json::<Value>().await {
                if let Some(url) = extract_canvas_url_from_json(&canvas_json) {
                    return Ok(Some(url));
                }
            }
        }
    }

    // 2. Fallback: spclient canvaz-cache protobuf endpoint
    let proto_body = encode_canvaz_request(&track_uri);
    let mut sp_req = client
        .post(SPOTIFY_CANVAZ_CACHE_URL)
        .header("Authorization", format!("Bearer {token}"))
        .header("User-Agent", SPOTIFY_CANVAS_UA)
        .header("Content-Type", "application/x-protobuf")
        .header("Accept", "application/x-protobuf")
        .body(proto_body);
    if let Some(ct) = client_token.map(str::trim).filter(|s| !s.is_empty()) {
        sp_req = sp_req.header("Client-Token", ct);
    }

    if let Ok(sp_resp) = sp_req.send().await {
        if sp_resp.status().is_success() {
            if let Ok(bytes) = sp_resp.bytes().await {
                return Ok(extract_canvas_url_from_bytes(&bytes));
            }
        }
    }

    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_spotify_urls_and_uris() {
        let from_url = parse_spotify_target(
            "https://open.spotify.com/intl-en/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc",
        )
        .expect("should parse playlist URL");
        assert_eq!(from_url.kind, SpotifyTargetKind::Playlist);
        assert_eq!(from_url.id, "37i9dQZF1DXcBWIGoYBM5M");

        let from_uri =
            parse_spotify_target("spotify:album:4yP0hdKOZPNshxUOjY0cZj").expect("should parse URI");
        assert_eq!(from_uri.kind, SpotifyTargetKind::Album);
        assert_eq!(from_uri.id, "4yP0hdKOZPNshxUOjY0cZj");

        assert!(parse_spotify_target("not a spotify link").is_none());
    }

    #[test]
    fn parses_youtube_playlist_id_from_url_or_raw() {
        assert_eq!(
            parse_youtube_playlist_id("PL123456789").as_deref(),
            Some("PL123456789")
        );
        assert_eq!(
            parse_youtube_playlist_id("VLPL123456789").as_deref(),
            Some("VLPL123456789")
        );
        assert_eq!(
            parse_youtube_playlist_id("https://www.youtube.com/playlist?list=PLabcdef&si=1").as_deref(),
            Some("PLabcdef")
        );
    }

    #[test]
    fn parses_spotify_embed_next_data_fixture() {
        let target = SpotifyTarget {
            kind: SpotifyTargetKind::Playlist,
            id: "37i9dQZF1DXcBWIGoYBM5M".into(),
            canonical_url: "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M".into(),
        };
        let html = r#"<html><head></head><body><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"name":"Today's Top Hits","subtitle":"Spotify","trackList":[{"title":"Blinding Lights","subtitle":"The Weeknd","duration":200040,"uri":"spotify:track:0VjIjW4GlUZAMYd2vXMi3b"}]}}}}}}</script></body></html>"#;
        let parsed = parse_spotify_embed_html(html, &target).expect("should parse embed JSON");
        assert_eq!(parsed.title, "Today's Top Hits");
        assert_eq!(parsed.tracks.len(), 1);
        assert_eq!(parsed.tracks[0].title, "Blinding Lights");
        assert_eq!(parsed.tracks[0].artist, "The Weeknd");
        assert_eq!(parsed.tracks[0].duration_ms, 200_040);
    }

    #[test]
    fn cleans_noisy_youtube_titles_for_spotify_canvas() {
        let q = clean_spotify_search_query(
            "Straight Up (Official Audio) Karan Aujla | Mxrci | Aujla Szn 1",
            "Karan Aujla - Topic",
            None,
        );
        assert_eq!(q, "Straight Up Karan Aujla");
    }

    #[test]
    fn encodes_canvaz_protobuf_and_extracts_url_from_bytes() {
        let req = encode_canvaz_request("spotify:track:4cOdK2wGLETKBW3PvgPWqT");
        assert!(req.len() > 20);
        let sample = ["\x0a\x3c", "http", "s://canvaz.example/upload/xyz/video/clip.cnvs.mp4", "\x12\x04done"].concat();
        assert!(extract_canvas_url_from_bytes(sample.as_bytes())
            .as_deref()
            .map(|u| u.ends_with("/clip.cnvs.mp4"))
            .unwrap_or(false));
    }

    #[test]
    fn extracts_canvas_url_from_pathfinder_json() {
        let payload = serde_json::json!({
            "data": {
                "trackUnion": {
                    "canvas": { "url": "https://canvaz.spotify.com/upload/abc/video/test.cnvs.mp4" }
                }
            }
        });
        assert_eq!(
            extract_canvas_url_from_json(&payload).as_deref(),
            Some("https://canvaz.spotify.com/upload/abc/video/test.cnvs.mp4")
        );
    }

    #[test]
    fn import_reconciliation_enforces_accounted_invariant() {
        let rec = ImportReconciliation {
            source: 5,
            processed: 5,
            imported: 3,
            already_existing: 1,
            unavailable: 0,
            unresolved: 1,
            failed: 0,
            truncated: false,
            final_playlist_count: Some(4),
            non_music: 0,
        };
        assert_eq!(rec.unaccounted(), 0);
        assert!(rec.fully_accounted());
        let line = rec.summary_line("IMPORT_SUMMARY");
        assert!(line.contains("source=5"));
        assert!(line.contains("imported=3"));
        assert!(line.contains("existing=1"));
        assert!(line.contains("unresolved=1"));
        assert!(line.contains("unaccounted=0"));
        assert!(line.contains("final=4"));
    }
}
