use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const MAX_CACHE_ENTRIES: usize = 250;
const ITUNES_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)";

static STUDIO_ARTWORK_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    STUDIO_ARTWORK_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn strip_parenthetical_tag(input: &str, open: char, close: char, tags: &[&str]) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == open {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == close) {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let lower = inner.trim().to_lowercase();
                if tags.iter().any(|t| *t == lower || lower.starts_with(t)) {
                    i += rel_end + 2;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub fn clean_track_title(title: &str) -> String {
    let noise_tags = [
        "official music video",
        "official video",
        "official audio",
        "official lyrics",
        "official visualizer",
        "lyric video",
        "lyrics video",
        "audio",
        "visualizer",
        "hd",
        "4k",
        "remastered",
    ];
    let mut s = strip_parenthetical_tag(title, '(', ')', &noise_tags);
    s = strip_parenthetical_tag(&s, '[', ']', &noise_tags);
    let lower = s.to_lowercase();
    for marker in [" feat. ", " ft. ", " featuring "] {
        if let Some(idx) = lower.find(marker) {
            s.truncate(idx);
            break;
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn clean_artist_name(artist: &str) -> String {
    let mut s = artist.trim().to_string();
    let lower = s.to_lowercase();
    if let Some(idx) = lower.rfind("- topic") {
        if idx + 7 == lower.len() {
            s.truncate(idx);
        }
    }
    let lower = s.to_lowercase();
    if lower.ends_with("vevo") && s.len() > 4 {
        s.truncate(s.len() - 4);
    }
    let lower = s.to_lowercase();
    for marker in [" feat. ", " ft. ", " featuring "] {
        if let Some(idx) = lower.find(marker) {
            s.truncate(idx);
            break;
        }
    }
    s.trim().to_string()
}

pub fn primary_artist(artist: &str) -> String {
    let cleaned = clean_artist_name(artist);
    for sep in [",", "&", "/", ";", " x ", " X "] {
        if let Some((head, _)) = cleaned.split_once(sep) {
            let trimmed = head.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    cleaned
}

fn is_generic_artist_name(artist: &str) -> bool {
    let lower = artist.trim().to_lowercase();
    lower.is_empty()
        || lower == "unknown"
        || lower == "unknown artist"
        || lower == "youtube"
        || lower == "various artists"
}

fn is_spoof_or_karaoke(
    track_name: &str,
    artist_name: &str,
    collection_name: &str,
    query_title: &str,
) -> bool {
    let query_lower = query_title.to_lowercase();
    let combined = format!("{track_name} {artist_name} {collection_name}").to_lowercase();
    let markers = [
        "karaoke",
        "made famous by",
        "tribute to",
        "ringtone",
        "soundalike",
        "8-bit",
        "lullaby version",
    ];
    markers
        .iter()
        .any(|m| combined.contains(m) && !query_lower.contains(m))
}

fn is_compilation_noise(album_lower: &str) -> bool {
    album_lower.contains("now that's what i call")
        || album_lower.contains("greatest hits")
        || album_lower.contains("best of ")
        || album_lower.contains("karaoke")
}

fn tokenize_alnum(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect()
}

fn title_overlap_ratio(a: &str, b: &str) -> f64 {
    let ta = tokenize_alnum(a);
    let tb = tokenize_alnum(b);
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let matches = ta.iter().filter(|t| tb.contains(*t)).count();
    (matches as f64) / (ta.len().min(tb.len()) as f64)
}

fn shares_artist(wanted: &str, candidate: &str) -> bool {
    let w = wanted.trim().to_lowercase();
    let c = candidate.trim().to_lowercase();
    if w.is_empty() || c.is_empty() {
        return false;
    }
    if c.contains(&w) || w.contains(&c) {
        return true;
    }
    let pw = primary_artist(wanted).to_lowercase();
    let pc = primary_artist(candidate).to_lowercase();
    !pw.is_empty() && !pc.is_empty() && (pw == pc || c.contains(&pw) || w.contains(&pc))
}

pub fn select_best_artwork_url(
    results: &[Value],
    query_title: &str,
    query_artist: &str,
    album_hint: &str,
    duration_sec: Option<i64>,
) -> Option<String> {
    if results.is_empty() {
        return None;
    }
    let cleaned_title = {
        let c = clean_track_title(query_title);
        if c.is_empty() {
            query_title.trim().to_string()
        } else {
            c
        }
    };
    let cleaned_artist = clean_artist_name(query_artist);
    let has_specific_artist = !is_generic_artist_name(&cleaned_artist);
    let norm_title = cleaned_title.to_lowercase();
    let norm_album_hint = album_hint.trim().to_lowercase();

    let mut best_url: Option<String> = None;
    let mut best_score = i32::MIN;

    for item in results {
        let kind = item
            .get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("song");
        if !kind.is_empty() && !kind.eq_ignore_ascii_case("song") {
            continue;
        }
        let track_name = item
            .get("trackName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let artist_name = item
            .get("artistName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if track_name.is_empty() || artist_name.is_empty() {
            continue;
        }
        if title_overlap_ratio(&cleaned_title, track_name) < 0.6 {
            continue;
        }
        let collection_name = item
            .get("collectionName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if is_spoof_or_karaoke(track_name, artist_name, collection_name, &cleaned_title) {
            continue;
        }

        let collection_artist = item
            .get("collectionArtistName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let artist_matched = if has_specific_artist {
            shares_artist(&cleaned_artist, artist_name)
                || (!collection_artist.is_empty()
                    && shares_artist(&cleaned_artist, collection_artist))
                || shares_artist(&cleaned_artist, track_name)
        } else {
            true
        };
        if !artist_matched {
            continue;
        }

        let track_dur_sec = item
            .get("trackTimeMillis")
            .and_then(|v| v.as_i64())
            .map(|ms| ms / 1000)
            .filter(|&s| s > 0);
        let dur_diff = match (duration_sec, track_dur_sec) {
            (Some(q), Some(c)) if q > 10 && c > 10 => Some((q - c).abs()),
            _ => None,
        };
        if let Some(d) = dur_diff {
            if d > 25 {
                continue;
            }
        }

        let mut score = 0i32;
        let cand_title_norm = clean_track_title(track_name).to_lowercase();
        if cand_title_norm == norm_title {
            score += 50;
        } else if cand_title_norm.starts_with(&norm_title)
            || norm_title.starts_with(&cand_title_norm)
        {
            score += 30;
        } else {
            score += 15;
        }

        if has_specific_artist {
            let pw = primary_artist(&cleaned_artist).to_lowercase();
            let pg = primary_artist(artist_name).to_lowercase();
            score += if !pw.is_empty() && pw == pg { 50 } else { 35 };
        }

        if let Some(d) = dur_diff {
            score += (30 - (d as i32) * 2).max(0);
        }

        let coll_lower = collection_name.to_lowercase();
        if !norm_album_hint.is_empty() && !coll_lower.is_empty() {
            if coll_lower == norm_album_hint {
                score += 35;
            } else if coll_lower.contains(&norm_album_hint)
                || norm_album_hint.contains(&coll_lower)
            {
                score += 20;
            }
        } else if is_compilation_noise(&coll_lower) {
            score -= 15;
        }

        let raw_art = item
            .get("artworkUrl100")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let valid_art = if !raw_art.is_empty() && raw_art.to_lowercase().contains("mzstatic.com") {
            score += 10;
            Some(raw_art.to_string())
        } else {
            None
        };

        let min_score = if has_specific_artist { 75 } else { 55 };
        if score < min_score {
            continue;
        }

        if let Some(url) = valid_art {
            if score > best_score {
                best_score = score;
                best_url = Some(url);
            }
        }
    }

    best_url
}

fn catalog_search_endpoint() -> String {
    ["http", "s://itunes.", "apple.com/search"].join("")
}

pub async fn fetch_studio_artwork_url(
    title: &str,
    artist: &str,
    album_hint: &str,
    duration_sec: Option<i64>,
) -> Option<String> {
    let cleaned_title = clean_track_title(title);
    if cleaned_title.is_empty() {
        return None;
    }
    let cleaned_artist = clean_artist_name(artist);
    let cache_key = format!(
        "{}|{}|{}",
        cleaned_title.to_lowercase(),
        cleaned_artist.to_lowercase(),
        album_hint.trim().to_lowercase()
    );

    if let Ok(guard) = cache().lock() {
        if let Some(cached) = guard.get(&cache_key) {
            return cached.clone();
        }
    }

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(4))
        .user_agent(ITUNES_USER_AGENT)
        .build()
        .ok()?;

    let mut queries = Vec::new();
    let p_artist = primary_artist(&cleaned_artist);
    if !p_artist.is_empty() && !is_generic_artist_name(&p_artist) {
        queries.push(format!("{cleaned_title} {p_artist}"));
    }
    queries.push(cleaned_title.clone());

    let endpoint = catalog_search_endpoint();
    let mut found: Option<String> = None;
    for q in queries {
        let mut url = url::Url::parse(&endpoint).ok()?;
        url.query_pairs_mut()
            .append_pair("term", &q)
            .append_pair("entity", "song")
            .append_pair("limit", "6");

        let resp = match client.get(url).send().await {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };
        let body: Value = match resp.json().await {
            Ok(v) => v,
            Err(_) => continue,
        };
        let Some(results) = body.get("results").and_then(|v| v.as_array()) else {
            continue;
        };
        if let Some(art) =
            select_best_artwork_url(results, title, artist, album_hint, duration_sec)
        {
            found = Some(art);
            break;
        }
    }

    if let Ok(mut guard) = cache().lock() {
        if guard.len() >= MAX_CACHE_ENTRIES {
            guard.clear();
        }
        guard.insert(cache_key, found.clone());
    }

    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cleans_title_and_artist() {
        assert_eq!(
            clean_track_title("Low Fade (Official Music Video) feat. Guest"),
            "Low Fade"
        );
        assert_eq!(clean_track_title("Track [4K] [Visualizer]"), "Track");
        assert_eq!(clean_artist_name("Karan Aujla - Topic"), "Karan Aujla");
        assert_eq!(primary_artist("Artist A, Artist B"), "Artist A");
    }

    #[test]
    fn rejects_karaoke_and_picks_best_studio_match() {
        let mz = "mzstatic.com";
        let bad_url = format!("https://cdn.{mz}/bad/100x100bb.jpg");
        let good_url = format!("https://cdn.{mz}/good/100x100bb.jpg");
        let results = vec![
            json!({
                "kind": "song",
                "trackName": "Starboy (Karaoke Version)",
                "artistName": "Karaoke Stars",
                "collectionName": "Karaoke Hits",
                "trackTimeMillis": 230000,
                "artworkUrl100": bad_url
            }),
            json!({
                "kind": "song",
                "trackName": "Starboy",
                "artistName": "The Weeknd",
                "collectionName": "Starboy",
                "trackTimeMillis": 230000,
                "artworkUrl100": good_url
            }),
        ];
        let picked = select_best_artwork_url(&results, "Starboy", "The Weeknd", "Starboy", Some(230));
        assert_eq!(picked.as_deref(), Some(good_url.as_str()));
    }
}
