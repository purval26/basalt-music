use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

use crate::{
    lrc::{decode_entities, karaoke, parse_enhanced_lrc, parse_lrc},
    models::{LyricLine, LyricsDocument},
    ttml,
};

const CONTENT_KEYS: &[&str] = &[
    "ttml",
    "ttmlContent",
    "lyrics",
    "lrc",
    "content",
    "text",
    "plainLyrics",
    "syncedLyrics",
    "line",
    "lines",
    "lyric",
    "data",
    "result",
    "response",
];

fn tt_tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)<tt(?:\s|>)").expect("valid regex"))
}

fn error_text_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(?:lyrics? (?:not found|unavailable)|error)\b").expect("valid regex")
    })
}

fn meta_bracket_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\[[A-Za-z]+:.*]$").expect("valid regex"))
}

pub fn unwrap_payload(raw: &str) -> Option<String> {
    let mut value = raw.replace('\u{FEFF}', "").trim().to_owned();
    if value.starts_with("```") {
        let mut lines: Vec<&str> = value.lines().skip(1).collect();
        if lines.last().is_some_and(|l| l.trim() == "```") {
            lines.pop();
        }
        value = lines.join("\n").trim().to_owned();
    }
    if value.trim().is_empty() {
        return None;
    }
    let Ok(json) = serde_json::from_str::<Value>(&value) else {
        return Some(value);
    };
    extract_json(&json)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn extract_json(value: &Value) -> Option<String> {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => None,
        Value::String(text) => {
            let trimmed = text.trim();
            if let Ok(nested) = serde_json::from_str::<Value>(trimmed) {
                if !nested.is_string() && !nested.is_number() && !nested.is_boolean() && !nested.is_null() {
                    return extract_json(&nested);
                }
            }
            Some(trimmed.to_owned())
        }
        Value::Array(items) => {
            let joined = items
                .iter()
                .filter_map(extract_json)
                .collect::<Vec<_>>()
                .join("\n");
            (!joined.trim().is_empty()).then_some(joined)
        }
        Value::Object(map) => {
            if map.get("isError").and_then(Value::as_bool) == Some(true)
                || map.get("ok").and_then(Value::as_bool) == Some(false)
            {
                return None;
            }
            if let Some(err) = map.get("error") {
                match err {
                    Value::Null | Value::Bool(false) => {}
                    Value::String(s) if s.is_empty() => {}
                    _ => return None,
                }
            }
            CONTENT_KEYS
                .iter()
                .find_map(|key| map.get(*key).and_then(extract_json))
                .or_else(|| {
                    map.get("metadata")
                        .filter(|v| v.is_object())
                        .and_then(extract_json)
                })
                .or_else(|| map.get("words").and_then(extract_json))
        }
    }
}

fn unescape_ttml(value: &str) -> String {
    if value.to_ascii_lowercase().contains("&lt;tt") {
        decode_entities(value)
    } else {
        value.to_owned()
    }
}

fn parse_plain(content: &str) -> Vec<LyricLine> {
    if error_text_re().is_match(content) {
        return Vec::new();
    }
    let meta = meta_bracket_re();
    content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !meta.is_match(l))
        .map(|l| LyricLine::plain(0, l))
        .collect()
}

/// Parses any supported provider payload (JSON-wrapped, fenced, TTML, QRC/YRC, eLRC, LRC, plain).
pub fn parse_document(raw: &str) -> Option<LyricsDocument> {
    let content = unescape_ttml(&unwrap_payload(raw)?);
    let doc = if tt_tag_re().is_match(&content)
        || content
            .to_ascii_lowercase()
            .contains("http://www.w3.org/ns/ttml")
    {
        ttml::parse_document(&content)
    } else if karaoke::looks_like(&content) {
        LyricsDocument {
            lines: karaoke::parse(&content),
            ..LyricsDocument::default()
        }
    } else if content.trim_start().starts_with('<') {
        LyricsDocument::default()
    } else {
        let mut lines = parse_enhanced_lrc(&content);
        if lines.is_empty() {
            lines = parse_lrc(&content);
        }
        if lines.is_empty() {
            lines = parse_plain(&content);
        }
        LyricsDocument {
            lines,
            ..LyricsDocument::default()
        }
    };
    doc.lines
        .iter()
        .any(|l| !l.text.trim().is_empty())
        .then_some(doc)
}

pub fn parse(raw: &str) -> Option<Vec<LyricLine>> {
    parse_document(raw).map(|d| d.lines)
}
