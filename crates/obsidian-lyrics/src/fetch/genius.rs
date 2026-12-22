use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use url::Url;

use crate::fetch::http::lyrics_get;
use crate::lrc::decode_entities;
use crate::models::LyricLine;

static TITLE_SEPARATOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*[-–—:]\s*").expect("valid regex"));
static DECORATIVE_CHARS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[♪♫★☆【】《》「」~_]").expect("valid regex"));
static PRODUCER_TAGS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:prod(?:uced)?\.?(?:\s+by)?)\s+.*$").expect("valid regex"));
static NOISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s*[(\[]\s*(?:from|feat\.?|ft\.?|featuring|with|prod\.?|produced by|official|lyrical|video|audio|remix|music video|visualizer|mv|hd|4k|hq|full song)[^)\]]*[)\]]|\s*\b(?:official\s+(?:music\s+)?(?:video|audio)|lyrical(?:\s+video)?|full\s+song|4k\s+video|hd\s+video|music\s+video)\b",
    )
    .expect("valid regex")
});
static BRACKETED_CONTENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*[(\[].*?[)\]]").expect("valid regex"));
static NON_ALPHANUMERIC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}\s]").expect("valid regex"));
static WHITESPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid regex"));
static YOU_MIGHT_ALSO_LIKE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\d*You might also like").expect("valid regex"));
static TRAILING_EMBED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\d*Embed\s*$").expect("valid regex"));
static CONTAINER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<div[^>]*data-lyrics-container=["']?true["']?[^>]*>(.*?)</div>"#)
        .expect("valid regex")
});
static BR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>").expect("valid regex"));
static TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").expect("valid regex"));
static STRIP_BLOCKS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<(script|style|button)[^>]*>.*?</(script|style|button)>").expect("valid regex")
});

/// Genius.com plain-text lyrics scraper (1:1 port of `Genius.kt`).
pub struct Genius;

impl Genius {
    pub async fn lyrics(title: &str, artist: &str) -> Option<Vec<LyricLine>> {
        let clean_title = clean_query(title);
        let clean_artist = clean_query(artist);

        let title_parts: Vec<&str> = TITLE_SEPARATOR.splitn(&clean_title, 2).collect();
        let (extracted_title, extracted_artist) = if title_parts.len() == 2 {
            let p0 = title_parts[0].trim();
            let p1 = title_parts[1].trim();
            if p0.eq_ignore_ascii_case(&clean_artist) {
                (p1.to_string(), clean_artist.clone())
            } else if p1.eq_ignore_ascii_case(&clean_artist) {
                (p0.to_string(), clean_artist.clone())
            } else if !p0.is_empty() && !p1.is_empty() {
                (
                    p1.to_string(),
                    if clean_artist.is_empty() {
                        p0.to_string()
                    } else {
                        clean_artist.clone()
                    },
                )
            } else {
                (clean_title.clone(), clean_artist.clone())
            }
        } else {
            (clean_title.clone(), clean_artist.clone())
        };

        let no_brackets = WHITESPACE
            .replace_all(
                &NON_ALPHANUMERIC.replace_all(&BRACKETED_CONTENT.replace_all(&extracted_title, " "), " "),
                " ",
            )
            .trim()
            .to_string();

        let mut attempts: Vec<(String, String, String)> = Vec::new();
        let mut push_unique = |q: String, t: String, a: String| {
            let trimmed = q.trim().to_string();
            if !trimmed.is_empty() && !attempts.iter().any(|(existing, _, _)| existing == &trimmed) {
                attempts.push((trimmed, t, a));
            }
        };

        if !extracted_artist.is_empty() && !extracted_title.is_empty() {
            push_unique(
                format!("{extracted_artist} {extracted_title}"),
                extracted_title.clone(),
                extracted_artist.clone(),
            );
        }
        if !extracted_artist.is_empty() && !no_brackets.is_empty() && no_brackets != extracted_title {
            push_unique(
                format!("{extracted_artist} {no_brackets}"),
                no_brackets.clone(),
                extracted_artist.clone(),
            );
        }
        if clean_title != extracted_title {
            push_unique(
                format!("{clean_artist} {clean_title}"),
                extracted_title.clone(),
                extracted_artist.clone(),
            );
            push_unique(clean_title.clone(), extracted_title.clone(), extracted_artist.clone());
        }
        if !no_brackets.is_empty() {
            push_unique(no_brackets.clone(), no_brackets, extracted_artist);
        } else if !extracted_title.is_empty() {
            push_unique(extracted_title.clone(), extracted_title, extracted_artist);
        }

        let mut song_url: Option<String> = None;
        for (query, target_title, target_artist) in attempts {
            if let Some(url) = search_song_url(&query, &target_title, &target_artist).await {
                song_url = Some(url);
                break;
            }
        }
        let html = lyrics_get(&song_url?).await?;
        parse_html(&html)
    }
}

async fn search_song_url(query: &str, target_title: &str, target_artist: &str) -> Option<String> {
    let mut url = Url::parse("https://genius.com/api/search/multi").ok()?;
    url.query_pairs_mut().append_pair("q", query);
    let body = lyrics_get(url.as_str()).await?;
    let root: Value = serde_json::from_str(&body).ok()?;
    let sections = root.get("response")?.get("sections")?.as_array()?;
    let song_section = sections
        .iter()
        .find(|s| s.get("type").and_then(Value::as_str) == Some("song"))?;
    let hits = song_section.get("hits")?.as_array()?;
    let candidates: Vec<&Value> = hits.iter().filter_map(|h| h.get("result")).collect();
    best_match(&candidates, target_title, target_artist)?
        .get("url")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn best_match<'a>(candidates: &[&'a Value], target_title: &str, target_artist: &str) -> Option<&'a Value> {
    let norm_title = target_title.to_lowercase();
    let norm_artist = target_artist.to_lowercase();
    let mut best: Option<(&Value, i32)> = None;

    for &item in candidates {
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        let artist = item
            .get("artist_names")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();

        let title_matches = !norm_title.is_empty()
            && (title == norm_title || title.contains(&norm_title) || norm_title.contains(&title));
        let artist_matches = !norm_artist.is_empty()
            && (artist == norm_artist || artist.contains(&norm_artist) || norm_artist.contains(&artist));

        if !title_matches && !artist_matches {
            continue;
        }

        let mut score = 0;
        if title == norm_title {
            score += 50;
        } else if title_matches {
            score += 25;
        }
        if artist_matches {
            score += if artist == norm_artist { 40 } else { 20 };
        }
        let path = item
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        if path.contains("translation") && !norm_title.contains("translation") {
            score -= 30;
        }
        if path.contains("türkçe") || path.contains("polskie-tlumaczenie") {
            score -= 40;
        }
        if path.contains("tracklist") || path.contains("album-art") {
            score -= 50;
        }
        if score <= 0 {
            continue;
        }
        if best.is_none_or(|(_, s)| score > s) {
            best = Some((item, score));
        }
    }
    best.map(|(item, _)| item)
}

pub fn parse_html(html: &str) -> Option<Vec<LyricLine>> {
    let mut combined = String::new();
    for cap in CONTAINER_RE.captures_iter(html) {
        let Some(inner) = cap.get(1).map(|m| m.as_str()) else {
            continue;
        };
        let without_blocks = STRIP_BLOCKS_RE.replace_all(inner, "");
        let with_nl = BR_RE.replace_all(&without_blocks, "\n");
        let text = decode_entities(&TAG_RE.replace_all(&with_nl, ""));
        if !text.trim().is_empty() {
            combined.push_str(&text);
            combined.push('\n');
        }
    }
    if combined.trim().is_empty() {
        return None;
    }
    let cleaned = strip_artifacts(&combined);
    let lines = text_to_lyric_lines(&cleaned);
    if lines.is_empty() {
        None
    } else {
        Some(lines)
    }
}

pub fn strip_artifacts(raw: &str) -> String {
    let s = raw
        .replace('\u{00A0}', " ")
        .replace('\u{200B}', " ")
        .replace('\u{FEFF}', " ");
    let s = YOU_MIGHT_ALSO_LIKE.replace_all(&s, "");
    let s = TRAILING_EMBED.replace_all(s.trim(), "");
    s.trim().to_string()
}

pub fn text_to_lyric_lines(text: &str) -> Vec<LyricLine> {
    let mut result: Vec<LyricLine> = Vec::new();
    let mut last_was_gap = false;
    for raw_line in text.lines() {
        let line = TRAILING_EMBED.replace_all(raw_line.trim(), "");
        let line = line.trim();
        if line.is_empty() {
            if !last_was_gap && !result.is_empty() {
                result.push(LyricLine::plain(0, ""));
                last_was_gap = true;
            }
        } else {
            result.push(LyricLine::plain(0, line));
            last_was_gap = false;
        }
    }
    while result.first().is_some_and(LyricLine::is_gap) {
        result.remove(0);
    }
    while result.last().is_some_and(LyricLine::is_gap) {
        result.pop();
    }
    result
}

fn clean_query(text: &str) -> String {
    let s = DECORATIVE_CHARS.replace_all(text, " ");
    let s = NOISE.replace_all(&s, " ");
    let s = PRODUCER_TAGS.replace_all(&s, " ");
    let before_pipe = s.split(" | ").next().unwrap_or(&s);
    let collapsed = WHITESPACE.replace_all(before_pipe, " ");
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        text.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_genius_container_and_strips_artifacts() {
        let html = r#"
            <div data-lyrics-container="true">[Verse 1]<br/>Hello &amp; welcome<br/>Line two<br/><br/>See You might also like12Embed</div>
        "#;
        let lines = parse_html(html).expect("lines");
        assert_eq!(lines[0].text, "[Verse 1]");
        assert_eq!(lines[1].text, "Hello & welcome");
        assert_eq!(lines[2].text, "Line two");
        assert_eq!(lines.last().unwrap().text, "See");
    }
}
