use std::sync::LazyLock;

use regex::Regex;

static VIDEO_TAG_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s*[\(\[\{]\s*(?:official\s+(?:music\s+)?video|official\s+audio|audio|visualizer|lyric\s+video|lyrics|4k|hd|remastered|video\s+clip)\s*[\)\]\}]",
    )
    .expect("valid VIDEO_TAG_REGEX")
});

static FEAT_BRACKET_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*[\(\[\{]\s*(?:feat|ft|featuring)\.?\s+[^)\]\}]+[\)\]\}]")
        .expect("valid FEAT_BRACKET_REGEX")
});

static FEAT_INLINE_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s+(?:feat|ft|featuring)\.?\s+.*$").expect("valid FEAT_INLINE_REGEX"));

static TOPIC_SUFFIX_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s*-\s*topic\b").expect("valid TOPIC_SUFFIX_REGEX"));

static VEVO_SUFFIX_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bvevo\b").expect("valid VEVO_SUFFIX_REGEX"));

static CLEAN_PUNCTUATION_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}\s]").expect("valid CLEAN_PUNCTUATION_REGEX"));

static WHITESPACE_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s+").expect("valid WHITESPACE_REGEX"));

static DURATION_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{1,2}:\d{2}(?::\d{2})?$").expect("valid DURATION_REGEX"));

static YEAR_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:19|20)\d{2}$").expect("valid YEAR_REGEX"));

static NUMERIC_COUNT_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^[\d,.]+\s*[kmb]?$").expect("valid NUMERIC_COUNT_REGEX"));

static DIGITS_MULTIPLIER_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)([\d,.]+)\s*([kmb])?").expect("valid DIGITS_MULTIPLIER_REGEX"));

static SUBTITLE_SEP_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\s*[\u{2022}\u{00B7}\u{30FB}|]\s*|\s+[.\-\u{2013}\u{2014}]\s*")
        .expect("valid SUBTITLE_SEP_REGEX")
});

const TYPE_KEYWORDS: &[&str] = &[
    "song", "video", "artist", "album", "single", "ep", "playlist", "live",
];

/// Normalizes a song title by stripping video tags, bracketed/inline features, punctuation, and extra whitespace.
pub fn normalize_title(title: &str) -> String {
    if title.trim().is_empty() {
        return String::new();
    }
    let cleaned = VIDEO_TAG_REGEX.replace_all(title, "");
    let cleaned = FEAT_BRACKET_REGEX.replace_all(&cleaned, "");
    let cleaned = FEAT_INLINE_REGEX.replace_all(&cleaned, "");
    let cleaned = CLEAN_PUNCTUATION_REGEX.replace_all(&cleaned, " ");
    let cleaned = WHITESPACE_REGEX.replace_all(&cleaned, " ");
    cleaned.trim().to_lowercase()
}

/// Normalizes an artist name by stripping "- Topic", "VEVO", feat variations, punctuation, and whitespace.
pub fn normalize_artist(artist: &str) -> String {
    if artist.trim().is_empty() {
        return String::new();
    }
    let cleaned = TOPIC_SUFFIX_REGEX.replace_all(artist, "");
    let cleaned = VEVO_SUFFIX_REGEX.replace_all(&cleaned, "");
    let cleaned = FEAT_BRACKET_REGEX.replace_all(&cleaned, "");
    let cleaned = FEAT_INLINE_REGEX.replace_all(&cleaned, "");
    let cleaned = CLEAN_PUNCTUATION_REGEX.replace_all(&cleaned, " ");
    let cleaned = WHITESPACE_REGEX.replace_all(&cleaned, " ");
    cleaned.trim().to_lowercase()
}

/// Creates a composite deduplication key for a track.
pub fn create_track_key(title: &str, artist: &str) -> String {
    let norm_title = normalize_title(title);
    let t = if norm_title.trim().is_empty() {
        title.trim().to_lowercase()
    } else {
        norm_title
    };
    let norm_artist = normalize_artist(artist);
    let a = if norm_artist.trim().is_empty() {
        artist.trim().to_lowercase()
    } else {
        norm_artist
    };
    format!("{t}::{a}")
}

/// Flags views, durations, years, and media-type labels as metadata noise rather than artist names.
pub fn is_metadata_noise_token(token: &str) -> bool {
    let lower = token.trim().to_lowercase();
    if lower.is_empty() {
        return true;
    }
    if TYPE_KEYWORDS.contains(&lower.as_str()) {
        return true;
    }
    if lower.contains("view")
        || lower.contains("play")
        || lower.contains("subscriber")
        || lower.contains("audience")
        || lower.contains("listener")
    {
        return true;
    }
    if lower.ends_with("ago") || lower.contains(" ago") {
        return true;
    }
    if DURATION_REGEX.is_match(&lower) || YEAR_REGEX.is_match(&lower) {
        return true;
    }
    NUMERIC_COUNT_REGEX.is_match(&lower)
}

/// Splits a subtitle on bullet/pipe/dash separators and also on `(?<=\w)\s*\.\s+` without lookbehind.
fn split_subtitle(subtitle: &str) -> Vec<String> {
    let mut out = Vec::new();
    for chunk in SUBTITLE_SEP_REGEX.split(subtitle) {
        let mut start = 0;
        let bytes = chunk.as_bytes();
        let mut i = 0;
        while i < chunk.len() {
            if let Some(ch) = chunk[i..].chars().next() {
                let next = i + ch.len_utf8();
                if ch.is_alphanumeric() || ch == '_' {
                    // Skip optional whitespace after word char
                    let mut j = next;
                    while j < chunk.len() {
                        let ws = chunk[j..].chars().next().unwrap();
                        if ws.is_whitespace() {
                            j += ws.len_utf8();
                        } else {
                            break;
                        }
                    }
                    if j < bytes.len() && bytes[j] == b'.' {
                        let after_dot = j + 1;
                        if let Some(ws) = chunk[after_dot..].chars().next() {
                            if ws.is_whitespace() {
                                let mut k = after_dot + ws.len_utf8();
                                while k < chunk.len() {
                                    let ws2 = chunk[k..].chars().next().unwrap();
                                    if ws2.is_whitespace() {
                                        k += ws2.len_utf8();
                                    } else {
                                        break;
                                    }
                                }
                                let seg = chunk[start..next].trim().trim_end_matches('.');
                                if !seg.is_empty() {
                                    out.push(seg.to_string());
                                }
                                start = k;
                                i = k;
                                continue;
                            }
                        }
                    }
                }
                i = next;
            } else {
                break;
            }
        }
        let seg = chunk[start..].trim().trim_end_matches('.');
        if !seg.is_empty() {
            out.push(seg.to_string());
        }
    }
    out
}

/// Extracts clean artist name and views count from a raw subtitle string such as:
/// `"Song • 1.2M views • The Weeknd"` -> `("The Weeknd", 1_200_000)`.
pub fn parse_subtitle_artist_and_views(subtitle: &str) -> (String, i64) {
    if subtitle.trim().is_empty() {
        return (String::new(), 0);
    }
    let parts = split_subtitle(subtitle);
    let mut clean_artist = String::new();
    let mut parsed_views: i64 = 0;

    for part in parts {
        let lower = part.to_lowercase();
        if TYPE_KEYWORDS.contains(&lower.as_str()) {
            continue;
        }
        if lower.contains("view")
            || lower.contains("play")
            || lower.contains("subscriber")
            || NUMERIC_COUNT_REGEX.is_match(&lower)
        {
            if let Some(caps) = DIGITS_MULTIPLIER_REGEX.captures(&part) {
                if !YEAR_REGEX.is_match(part.trim()) {
                    let num_str = caps
                        .get(1)
                        .map(|m| m.as_str().replace(',', ""))
                        .unwrap_or_default();
                    let multiplier = caps.get(2).map(|m| m.as_str().to_lowercase());
                    let base_num = num_str.parse::<f64>().unwrap_or(0.0);
                    let value = match multiplier.as_deref() {
                        Some("k") => (base_num * 1_000.0) as i64,
                        Some("m") => (base_num * 1_000_000.0) as i64,
                        Some("b") => (base_num * 1_000_000_000.0) as i64,
                        _ => base_num as i64,
                    };
                    if value > parsed_views
                        && (lower.contains("view") || lower.contains("play") || multiplier.is_some())
                    {
                        parsed_views = value;
                    }
                }
            }
            continue;
        }
        if is_metadata_noise_token(&part) {
            continue;
        }
        if clean_artist.trim().is_empty() {
            clean_artist = part;
        }
    }

    // Never leak raw view-count/metadata subtitles back as artist names outside Search.
    if clean_artist.trim().is_empty()
        && !is_metadata_noise_token(subtitle)
        && !subtitle.contains('\u{2022}')
        && !subtitle.contains('\u{00B7}')
    {
        clean_artist = subtitle.to_string();
    }
    (clean_artist, parsed_views)
}

/// Formats a raw view count into a concise human-readable string (e.g. `"1.2M views"`).
pub fn format_views(views: i64) -> String {
    if views <= 0 {
        return String::new();
    }
    if views >= 1_000_000_000 {
        format!("{:.1}B views", views as f64 / 1e9)
    } else if views >= 1_000_000 {
        format!("{:.1}M views", views as f64 / 1e6)
    } else if views >= 1_000 {
        format!("{:.1}K views", views as f64 / 1e3)
    } else {
        format!("{views} views")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_title_strips_video_and_feature_tags() {
        assert_eq!(
            normalize_title("Blinding Lights (Official Music Video)"),
            "blinding lights"
        );
        assert_eq!(
            normalize_title("Blinding Lights [Official Video]"),
            "blinding lights"
        );
        assert_eq!(
            normalize_title("Blinding Lights (Official Audio)"),
            "blinding lights"
        );
        assert_eq!(normalize_title("Blinding Lights (Audio)"), "blinding lights");
        assert_eq!(
            normalize_title("Blinding Lights (Lyrics)"),
            "blinding lights"
        );
        assert_eq!(normalize_title("STAY (feat. Justin Bieber)"), "stay");
        assert_eq!(normalize_title("STAY [ft. Justin Bieber]"), "stay");
        assert_eq!(
            normalize_title("INDUSTRY BABY feat. Jack Harlow"),
            "industry baby"
        );
    }

    #[test]
    fn normalize_artist_strips_topic_vevo_and_feature_tags() {
        assert_eq!(normalize_artist("The Weeknd - Topic"), "the weeknd");
        assert_eq!(normalize_artist("The Weeknd - topic"), "the weeknd");
        assert_eq!(normalize_artist("The Weeknd VEVO"), "the weeknd");
        assert_eq!(normalize_artist("The Weeknd feat. Daft Punk"), "the weeknd");
        assert_eq!(normalize_artist("the weeknd"), "the weeknd");
    }

    #[test]
    fn create_track_key_matches_identical_songs_across_sources() {
        let audio_key = create_track_key("Blinding Lights (Audio)", "The Weeknd - Topic");
        let video_key =
            create_track_key("Blinding Lights (Official Music Video)", "The Weeknd");
        let clean_key = create_track_key("Blinding Lights", "The Weeknd");
        assert_eq!(clean_key, audio_key);
        assert_eq!(clean_key, video_key);
    }

    #[test]
    fn parse_subtitle_extracts_clean_artist_and_views() {
        assert_eq!(
            parse_subtitle_artist_and_views("Song • 1.2M views • The Weeknd"),
            ("The Weeknd".into(), 1_200_000)
        );
        assert_eq!(
            parse_subtitle_artist_and_views("Video • 45M views • Ed Sheeran"),
            ("Ed Sheeran".into(), 45_000_000)
        );
        assert_eq!(
            parse_subtitle_artist_and_views("Song • Taylor Swift"),
            ("Taylor Swift".into(), 0)
        );
        assert_eq!(
            parse_subtitle_artist_and_views("The Weeknd • 2.5B views"),
            ("The Weeknd".into(), 2_500_000_000)
        );
        assert_eq!(
            parse_subtitle_artist_and_views("song . Artist name . plays"),
            ("Artist name".into(), 0)
        );
        assert_eq!(
            parse_subtitle_artist_and_views("Song • The Weeknd • 120M plays"),
            ("The Weeknd".into(), 120_000_000)
        );
        assert_eq!(
            parse_subtitle_artist_and_views("Song - Drake - 50M views"),
            ("Drake".into(), 50_000_000)
        );
        assert_eq!(
            parse_subtitle_artist_and_views("Song • 142M views • 3:21"),
            ("".into(), 142_000_000)
        );
        assert_eq!(
            parse_subtitle_artist_and_views("3 years ago • 900K plays"),
            ("".into(), 900_000)
        );
    }

    #[test]
    fn is_metadata_noise_token_flags_expected_tokens() {
        assert!(is_metadata_noise_token("142M views"));
        assert!(is_metadata_noise_token("12K plays"));
        assert!(is_metadata_noise_token("Song"));
        assert!(is_metadata_noise_token("2025"));
        assert!(is_metadata_noise_token("3:45"));
        assert!(!is_metadata_noise_token("Karan Aujla"));
    }

    #[test]
    fn format_views_produces_concise_representation() {
        assert_eq!(format_views(1_200_000), "1.2M views");
        assert_eq!(format_views(45_000_000), "45.0M views");
        assert_eq!(format_views(2_500_000_000), "2.5B views");
        assert_eq!(format_views(850), "850 views");
        assert_eq!(format_views(0), "");
    }
}
