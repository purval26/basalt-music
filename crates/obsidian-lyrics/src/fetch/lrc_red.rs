use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::fetch::http::{lyrics_get, SharedDocuments};
use crate::models::LyricLine;
use crate::ttml;

const BASE: &str = "https://lrc.red/";
const DURATION_TOLERANCE_SECONDS: f64 = 3.0;

static ISRC_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Z]{2}[A-Z0-9]{3}\d{7}$").expect("valid regex"));
static BRACKETED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[(\[][^)\]]*[)\]]").expect("valid regex"));
static WHITESPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid regex"));
static ARTIST_SEPARATORS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*(?:,|&|;|/|\s+and\s+|\s+x\s+|\s+with\s+|\s+feat\.?\s+|\s+ft\.?\s+)\s*")
        .expect("valid regex")
});

const VERSION_WORDS: &[&str] = &[
    "live",
    "remix",
    "remixed",
    "mix",
    "acoustic",
    "unplugged",
    "instrumental",
    "karaoke",
    "cappella",
    "acapella",
    "demo",
    "edit",
    "version",
    "cover",
    "sped",
    "slowed",
    "reverb",
    "nightcore",
    "lofi",
    "orchestral",
    "extended",
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Response {
    pub hits: Option<Vec<Hit>>,
    pub next: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Hit {
    pub isrc: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<i32>,
    pub duration: Option<f64>,
}

/// Per-syllable TTML lyrics lookup filed by ISRC.
pub struct LrcRed;

impl LrcRed {
    pub fn document_url(isrc: &str) -> Option<String> {
        let code = isrc.trim().to_ascii_uppercase();
        if ISRC_REGEX.is_match(&code) {
            Some(format!("{BASE}s/{code}.ttml"))
        } else {
            None
        }
    }

    pub async fn lyrics(
        title: &str,
        artist: &str,
        duration_ms: i64,
        isrc: Option<&str>,
        docs: &SharedDocuments,
    ) -> Option<Vec<LyricLine>> {
        let known = isrc.and_then(Self::document_url);
        if let Some(ref url) = known {
            if let Some(lines) = fetch_document(url, docs).await {
                return Some(lines);
            }
        }

        let hit = search(title, artist, duration_ms).await?;
        let found = hit.isrc.as_deref().and_then(Self::document_url)?;
        if Some(&found) == known.as_ref() {
            return None;
        }
        fetch_document(&found, docs).await
    }

    pub fn best<'a>(
        hits: &'a [Hit],
        title: &str,
        artist: &str,
        duration_ms: i64,
    ) -> Option<&'a Hit> {
        let wanted_title = core_of(title);
        let wanted_version = version_of(title);
        let wanted_artists = artists_of(artist);
        let seconds = duration_ms as f64 / 1000.0;

        let distance = |hit: &Hit| -> f64 {
            if duration_ms > 0 {
                hit.duration.map(|d| (d - seconds).abs()).unwrap_or(0.0)
            } else {
                0.0
            }
        };

        hits.iter()
            .filter(|hit| {
                let Some(name) = hit.title.as_deref() else {
                    return false;
                };
                if hit.isrc.as_deref().and_then(Self::document_url).is_none() {
                    return false;
                }
                if core_of(name) != wanted_title || version_of(name) != wanted_version {
                    return false;
                }
                if !wanted_artists.is_empty() {
                    let hit_artists = artists_of(hit.artist.as_deref().unwrap_or(""));
                    if !hit_artists.iter().any(|a| wanted_artists.contains(a)) {
                        return false;
                    }
                }
                distance(hit) <= DURATION_TOLERANCE_SECONDS
            })
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }
}

async fn fetch_document(url: &str, docs: &SharedDocuments) -> Option<Vec<LyricLine>> {
    let body = docs.get(url).await?;
    let lines = ttml::parse(&body);
    if lines.is_empty() {
        None
    } else {
        Some(lines)
    }
}

async fn search(title: &str, artist: &str, duration_ms: i64) -> Option<Hit> {
    let mut url = Url::parse(&format!("{BASE}search.json")).ok()?;
    let query = format!("{title} {artist}");
    url.query_pairs_mut().append_pair("q", query.trim());
    let body = lyrics_get(url.as_str()).await?;
    let response: Response = serde_json::from_str(&body).ok()?;
    let hits = response.hits?;
    LrcRed::best(&hits, title, artist, duration_ms).cloned()
}

fn core_of(title: &str) -> String {
    let stripped = BRACKETED.replace_all(title, " ");
    let before_dash = stripped.split(" - ").next().unwrap_or(&stripped);
    let core = normalized(before_dash);
    if core.is_empty() {
        normalized(title)
    } else {
        core
    }
}

fn version_of(title: &str) -> HashSet<String> {
    let mut extras = String::new();
    for m in BRACKETED.find_iter(title) {
        extras.push_str(m.as_str());
        extras.push(' ');
    }
    if let Some((_, suffix)) = title.split_once(" - ") {
        extras.push_str(suffix);
    }
    normalized(&extras)
        .split(' ')
        .filter(|w| VERSION_WORDS.contains(w))
        .map(str::to_string)
        .collect()
}

fn artists_of(artist: &str) -> HashSet<String> {
    ARTIST_SEPARATORS
        .split(artist)
        .map(normalized)
        .filter(|s| !s.is_empty())
        .collect()
}

fn fold_latin_diacritic(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'a',
        'ç' | 'ć' | 'č' | 'Ç' | 'Ć' | 'Č' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' | 'È' | 'É' | 'Ê' | 'Ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'į' | 'Ì' | 'Í' | 'Î' | 'Ï' => 'i',
        'ñ' | 'ń' | 'ň' | 'Ñ' | 'Ń' | 'Ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ů' | 'ű' | 'Ù' | 'Ú' | 'Û' | 'Ü' => 'u',
        'ý' | 'ÿ' | 'Ý' | 'Ÿ' => 'y',
        'ś' | 'š' | 'ş' | 'Ś' | 'Š' | 'Ş' => 's',
        'ź' | 'ż' | 'ž' | 'Ź' | 'Ż' | 'Ž' => 'z',
        // Drop standalone combining marks (Unicode block Mn common ranges)
        '\u{0300}'..='\u{036F}' => '\0',
        other => other,
    }
}

fn normalized(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for raw in value.chars() {
        let folded = fold_latin_diacritic(raw);
        if folded == '\0' {
            continue;
        }
        for lower in folded.to_lowercase() {
            if lower.is_alphanumeric() {
                out.push(lower);
            } else {
                out.push(' ');
            }
        }
    }
    WHITESPACE.replace_all(&out, " ").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_isrc_and_builds_ttml_url() {
        assert_eq!(
            LrcRed::document_url(" usug11904206 "),
            Some("https://lrc.red/s/USUG11904206.ttml".into())
        );
        assert_eq!(LrcRed::document_url("invalid"), None);
    }

    #[test]
    fn best_matches_core_title_version_artist_and_tolerance() {
        let hits = vec![
            Hit {
                isrc: Some("USUG11900001".into()),
                title: Some("São Paulo (Live)".into()),
                artist: Some("The Weeknd".into()),
                duration: Some(301.0),
                ..Default::default()
            },
            Hit {
                isrc: Some("USUG11900002".into()),
                title: Some("Sao Paulo".into()),
                artist: Some("The Weeknd & Anitta".into()),
                duration: Some(305.0), // outside 3s tolerance
                ..Default::default()
            },
            Hit {
                isrc: Some("USUG11900003".into()),
                title: Some("Sao Paulo".into()),
                artist: Some("The Weeknd, Anitta".into()),
                duration: Some(302.5),
                ..Default::default()
            },
        ];
        let best = LrcRed::best(&hits, "São Paulo", "The Weeknd", 301_600).expect("match");
        assert_eq!(best.isrc.as_deref(), Some("USUG11900003"));
    }
}
