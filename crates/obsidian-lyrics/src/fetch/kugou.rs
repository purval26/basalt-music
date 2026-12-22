use std::sync::LazyLock;

use base64::Engine as _;
use regex::Regex;
use serde::Deserialize;
use url::Url;

use crate::fetch::http::lyrics_get;
use crate::lrc::parse_lrc;
use crate::models::LyricLine;

const DURATION_TOLERANCE_SECONDS: i64 = 8;

static PARENTHETICAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[(（].*?[)）]").expect("valid regex"));
static STAMPED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[\d{2}:\d{2}\.\d{2,3}].*$").expect("valid regex"));
static CREDIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^.+][^\[]+[:：].+$").expect("valid regex"));

#[derive(Debug, Deserialize)]
struct SearchSongResponse {
    data: Option<SearchSongData>,
}

#[derive(Debug, Deserialize)]
struct SearchSongData {
    #[serde(default)]
    info: Vec<SongInfo>,
}

#[derive(Debug, Deserialize)]
struct SongInfo {
    hash: String,
    #[serde(default = "default_neg_one")]
    duration: i64,
}

#[derive(Debug, Deserialize)]
struct SearchLyricsResponse {
    #[serde(default)]
    candidates: Vec<Candidate>,
}

#[derive(Debug, Deserialize)]
struct Candidate {
    id: String,
    accesskey: String,
}

#[derive(Debug, Deserialize)]
struct DownloadResponse {
    #[serde(default)]
    content: String,
}

fn default_neg_one() -> i64 {
    -1
}

/// KuGou LRC lyrics provider (1:1 port of `KuGou.kt`).
pub struct KuGou;

impl KuGou {
    pub async fn lyrics(
        title: &str,
        artist: &str,
        duration_ms: i64,
        album: Option<&str>,
    ) -> Option<Vec<LyricLine>> {
        let keyword = build_keyword(title, artist, album);
        let seconds = duration_ms / 1000;

        let mut candidate: Option<Candidate> = None;
        if let Some(hashes) = search_songs(&keyword, seconds).await {
            for hash in hashes {
                if let Some(found) = search_lyrics(Some(&hash), None, -1).await {
                    if let Some(first) = found.into_iter().next() {
                        candidate = Some(first);
                        break;
                    }
                }
            }
        }
        if candidate.is_none() {
            candidate = search_lyrics(None, Some(&keyword), seconds)
                .await
                .and_then(|c| c.into_iter().next());
        }
        let chosen = candidate?;
        let lrc = download(&chosen.id, &chosen.accesskey).await?;
        let lines = parse_lrc(&lrc);
        if lines.is_empty() {
            None
        } else {
            Some(lines)
        }
    }
}

async fn search_songs(keyword: &str, seconds: i64) -> Option<Vec<String>> {
    let mut url = Url::parse("https://mobileservice.kugou.com/api/v3/search/song").ok()?;
    url.query_pairs_mut()
        .append_pair("version", "9108")
        .append_pair("plat", "0")
        .append_pair("pagesize", "8")
        .append_pair("showtype", "0")
        .append_pair("keyword", keyword);
    let body = lyrics_get(url.as_str()).await?;
    let parsed: SearchSongResponse = serde_json::from_str(&body).ok()?;
    let mut infos = parsed.data?.info;
    if seconds > 0 {
        infos.retain(|it| (it.duration - seconds).abs() <= DURATION_TOLERANCE_SECONDS);
    }
    infos.sort_by_key(|it| (it.duration - seconds).abs());
    Some(infos.into_iter().map(|it| it.hash).collect())
}

async fn search_lyrics(
    hash: Option<&str>,
    keyword: Option<&str>,
    seconds: i64,
) -> Option<Vec<Candidate>> {
    let mut url = Url::parse("https://lyrics.kugou.com/search").ok()?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("ver", "1")
            .append_pair("man", "yes")
            .append_pair("client", "pc");
        if let Some(h) = hash {
            pairs.append_pair("hash", h);
        } else if let Some(kw) = keyword {
            pairs.append_pair("keyword", kw);
            if seconds > 0 {
                pairs.append_pair("duration", &(seconds * 1000).to_string());
            }
        } else {
            return None;
        }
    }
    let body = lyrics_get(url.as_str()).await?;
    let parsed: SearchLyricsResponse = serde_json::from_str(&body).ok()?;
    Some(parsed.candidates)
}

async fn download(id: &str, access_key: &str) -> Option<String> {
    let mut url = Url::parse("https://lyrics.kugou.com/download").ok()?;
    url.query_pairs_mut()
        .append_pair("fmt", "lrc")
        .append_pair("charset", "utf8")
        .append_pair("client", "pc")
        .append_pair("ver", "1")
        .append_pair("id", id)
        .append_pair("accesskey", access_key);
    let body = lyrics_get(url.as_str()).await?;
    let parsed: DownloadResponse = serde_json::from_str(&body).ok()?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(parsed.content.trim())
        .ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let stripped = strip_credits(&text);
    if stripped.is_empty() {
        None
    } else {
        Some(stripped)
    }
}

fn strip_parenthetical(value: &str) -> String {
    let out = PARENTHETICAL.replace_all(value, "");
    let trimmed = out.trim();
    if trimmed.is_empty() {
        value.to_string()
    } else {
        trimmed.to_string()
    }
}

fn build_keyword(title: &str, artist: &str, album: Option<&str>) -> String {
    let mut out = format!(
        "{} - {}",
        strip_parenthetical(title),
        strip_parenthetical(artist)
    );
    if let Some(alb) = album.filter(|a| !a.trim().is_empty()) {
        out.push(' ');
        out.push_str(alb.trim());
    }
    out
}

pub fn strip_credits(raw: &str) -> String {
    let lines: Vec<&str> = raw.lines().filter(|l| STAMPED.is_match(l)).collect();
    if lines.is_empty() {
        return String::new();
    }
    let head_cut = lines
        .iter()
        .take(30)
        .take_while(|l| CREDIT.is_match(l))
        .count();
    let body = &lines[head_cut..];
    if body.is_empty() {
        return String::new();
    }
    let tail_cut = body
        .iter()
        .rev()
        .take(30)
        .take_while(|l| CREDIT.is_match(l))
        .count();
    let end = body.len().saturating_sub(tail_cut);
    body[..end].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_credits_removes_leading_and_trailing_metadata_lines() {
        let raw = "[00:00.00]作词：Test Writer\n[00:05.00]Hello world\n[00:10.00]Second line\n[03:20.00]制作人：Producer\n";
        assert_eq!(
            strip_credits(raw),
            "[00:05.00]Hello world\n[00:10.00]Second line"
        );
    }

    #[test]
    fn keyword_strips_parentheticals_and_appends_album() {
        assert_eq!(
            build_keyword("Blinding Lights (Official)", "The Weeknd (US)", Some("After Hours")),
            "Blinding Lights - The Weeknd After Hours"
        );
    }
}
