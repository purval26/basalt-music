use std::collections::{BTreeSet, HashSet};

use crate::TrackCandidate;

pub const DURATION_LIMIT_SEC: u64 = 40;
pub const VIDEO_DURATION_LIMIT_SEC: u64 = 75;
pub const AUDIO_DURATION_SLACK_SEC: u64 = 35;
pub const MIN_FULL_TRACK_SEC: u64 = 45;

const PREVIEW_MARKERS: &[&str] = &[
    "preview", "sample", "snippet", "teaser", "ringtone", "30s", "30sec",
];

pub fn is_preview_snippet(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    PREVIEW_MARKERS.iter().any(|m| lower.contains(m))
}

pub fn is_preview_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    lower.contains("p.scdn.co")
        || lower.contains("audio-preview")
        || lower.contains("dzcdn.net/preview")
        || lower.contains("/preview/")
        || lower.contains("preview.mp3")
        || lower.contains("preview-")
}

pub fn is_preview_duration(
    stream_duration_sec: Option<u64>,
    target_duration_sec: Option<u64>,
) -> bool {
    match stream_duration_sec {
        Some(d) if d <= MIN_FULL_TRACK_SEC => match target_duration_sec {
            None => true,
            Some(t) => t > MIN_FULL_TRACK_SEC,
        },
        _ => false,
    }
}

pub const KNOWN_DISTRIBUTOR_LABELS: &[&str] = &[
    "t-series", "tseries", "zee music", "zeemusic", "sony music", "sonymusic",
    "yrf", "yash raj", "yashraj", "tips official", "tips music", "tipsofficial", "tipsmusic",
    "speed records", "speedrecords", "saregama", "aditya music", "adityamusic",
    "lahari music", "laharimusic", "geet mp3", "geetmp3", "desire music", "white hill",
    "whitehill", "eros now", "erosnow", "shemaroo", "venus", "ishtar", "pen movies",
    "pen music", "think music", "thinkmusic", "anand audio", "anandaudio", "muzik247",
    "manorama music", "sathyam videos", "divo", "times music", "timesmusic",
    "universal music", "universalmusic", "warner music", "warnermusic", "svf",
    "junglee music", "jungleemusic", "desi music factory", "vyrl", "jjust music",
    "filmi gaane", "filmigaane", "bollywood classics", "bollywoodclassics",
    "goldmines", "ultra bollywood", "ultramusic", "rajshri", "worldwide records", "wave music",
];

pub const VERSION_KEYWORDS: &[&str] = &[
    "remix", "mix", "live", "acoustic", "instrumental", "karaoke",
    "slowed", "reverb", "speed", "sped", "edit", "unplugged",
    "orchestral", "extended", "clean", "radio", "cover", "covers",
    "tribute", "parody", "remake", "mashup", "lofi", "lo-fi",
    "flip", "rework", "session", "dance", "club", "bass boosted", "8d",
];

pub const ALTERED_RECORDING_KEYWORDS: &[&str] = &[
    "remix", "mix", "live", "acoustic", "instrumental", "karaoke",
    "slowed", "reverb", "speed", "sped", "unplugged",
    "orchestral", "cover", "covers", "tribute", "parody",
    "remake", "mashup", "lofi", "lo-fi", "flip", "rework",
    "session", "dance", "club", "bass boosted", "8d",
];

const STRIP_KEYWORDS: &[&str] = &[
    "official", "audio", "video", "music", "lyric", "lyrics", "hd", "4k", "hq", "full",
];

pub fn has_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c as u32,
            0x3040..=0x309F   // Hiragana
                | 0x30A0..=0x30FF // Katakana
                | 0x3400..=0x4DBF // CJK Unified Ext A
                | 0x4E00..=0x9FFF // CJK Unified
                | 0xAC00..=0xD7AF // Hangul Syllables
                | 0x1100..=0x11FF // Hangul Jamo
                | 0xF900..=0xFAFF // CJK Compatibility
        )
    })
}

pub fn has_cyrillic(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c as u32,
            0x0400..=0x04FF | 0x0500..=0x052F | 0x2DE0..=0x2DFF | 0xA640..=0xA69F
        )
    })
}

fn is_combining_mark(c: char) -> bool {
    matches!(
        c as u32,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    )
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}' | '\u{02BC}' | '`')
}

fn fold_diacritic_char(ch: char) -> Option<&'static str> {
    match ch {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'ǎ' | 'ȁ' | 'ȃ' | 'ȧ'
        | 'ạ' | 'ả' | 'ấ' | 'ầ' | 'ẩ' | 'ẫ' | 'ậ' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' => Some("a"),
        'æ' => Some("ae"),
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => Some("c"),
        'ď' | 'đ' | 'ḍ' | 'ḏ' => Some("d"),
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' | 'ȅ' | 'ȇ' | 'ẹ' | 'ẻ'
        | 'ẽ' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' => Some("e"),
        'ĝ' | 'ğ' | 'ġ' | 'ģ' | 'ǧ' => Some("g"),
        'ĥ' | 'ħ' | 'ḥ' | 'ḧ' => Some("h"),
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' | 'ǐ' | 'ȉ' | 'ȋ' | 'ỉ'
        | 'ị' => Some("i"),
        'ĵ' => Some("j"),
        'ķ' | 'ǩ' => Some("k"),
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => Some("l"),
        'ñ' | 'ń' | 'ņ' | 'ň' | 'ṅ' | 'ṇ' => Some("n"),
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ơ' | 'ǒ' | 'ǫ' | 'ȍ'
        | 'ȏ' | 'ọ' | 'ỏ' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ớ' | 'ờ' | 'ở' | 'ỡ'
        | 'ợ' => Some("o"),
        'œ' => Some("oe"),
        'ŕ' | 'ŗ' | 'ř' | 'ȑ' | 'ȓ' | 'ṛ' => Some("r"),
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' | 'ṣ' => Some("s"),
        'ß' => Some("ss"),
        'ţ' | 'ť' | 'ŧ' | 'ț' | 'ṭ' => Some("t"),
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ư' | 'ǔ' | 'ȕ'
        | 'ȗ' | 'ụ' | 'ủ' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' => Some("u"),
        'ŵ' | 'ẁ' | 'ẃ' | 'ẅ' => Some("w"),
        'ý' | 'ÿ' | 'ŷ' | 'ỳ' | 'ỵ' | 'ỷ' | 'ỹ' => Some("y"),
        'ź' | 'ż' | 'ž' | 'ẓ' => Some("z"),
        _ => None,
    }
}

pub fn normalize_text(input: &str) -> String {
    // First strip Unicode combining diacritical marks (NFD support) and lowercase.
    let chars: Vec<char> = input
        .trim()
        .replace('_', " ")
        .to_lowercase()
        .chars()
        .filter(|&c| !is_combining_mark(c))
        .collect();
    let mut out = String::with_capacity(input.len());
    let mut last_space = true;
    for (idx, &ch) in chars.iter().enumerate() {
        if is_apostrophe(ch) {
            // Preserve apostrophe contractions ("what's" -> "whats", "don't" -> "dont")
            // only when surrounded by alphanumeric characters; standalone quotes act as delimiters.
            let prev_alnum = idx > 0 && chars[idx - 1].is_alphanumeric();
            let next_alnum = idx + 1 < chars.len() && chars[idx + 1].is_alphanumeric();
            if prev_alnum && next_alnum {
                continue;
            }
            if !last_space {
                out.push(' ');
                last_space = true;
            }
            continue;
        }
        if let Some(folded) = fold_diacritic_char(ch) {
            out.push_str(folded);
            last_space = false;
        } else if ch.is_alphanumeric() {
            out.push(ch);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn alphanumeric_only(s: &str) -> String {
    normalize_text(s)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

pub fn is_distributor_label(artist: &str) -> bool {
    let alpha = alphanumeric_only(artist);
    if alpha.is_empty() {
        return false;
    }
    KNOWN_DISTRIBUTOR_LABELS.iter().any(|label| {
        let la: String = label.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        alpha == la || alpha.contains(&la)
    }) || alpha.ends_with("vevo")
        || alpha.ends_with("records")
        || alpha.ends_with("official")
        || alpha.ends_with("company")
}

fn strip_bracketed_video_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let open = chars[i];
        let close = match open {
            '(' => Some(')'),
            '[' => Some(']'),
            '{' => Some('}'),
            _ => None,
        };
        if let Some(close_ch) = close {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == close_ch) {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let il = inner.trim().to_ascii_lowercase();
                let is_noise = il.starts_with("official")
                    || il.starts_with("lyric")
                    || il.starts_with("full ")
                    || il.starts_with("with ")
                    || il.starts_with("feat")
                    || il.starts_with("ft.")
                    || il.starts_with("ft ")
                    || il.starts_with("from ")
                    || matches!(
                        il.as_str(),
                        "video"
                            | "audio"
                            | "hd"
                            | "4k"
                            | "hq"
                            | "visualizer"
                            | "remaster"
                            | "remastered"
                            | "extended"
                            | "deluxe"
                            | "deluxe edition"
                            | "deluxe version"
                            | "bonus track"
                            | "radio edit"
                            | "single version"
                            | "original mix"
                    );
                if is_noise {
                    out.push(' ');
                    i += rel_end + 2;
                    continue;
                }
            }
        }
        out.push(open);
        i += 1;
    }
    out
}

fn strip_trailing_remaster_dash(input: &str) -> String {
    for sep in [" - ", " – ", " — "] {
        if let Some(pos) = input.rfind(sep) {
            let tail = input[pos + sep.len()..].trim().to_ascii_lowercase();
            let is_remaster = tail.contains("remaster")
                || tail == "radio edit"
                || tail == "single version"
                || tail == "original mix"
                || (tail.ends_with(" mix") && tail.chars().take(4).all(|c| c.is_ascii_digit()));
            if is_remaster && pos > 0 {
                return input[..pos].trim().to_owned();
            }
        }
    }
    input.to_owned()
}

pub fn clean_title(title: &str, artist: &str) -> String {
    let t = strip_trailing_remaster_dash(&strip_bracketed_video_tags(&title.replace('_', " ")));
    let first_section = t
        .split(|c| matches!(c, '|' | '•' | '·' | '/'))
        .next()
        .map(str::trim)
        .unwrap_or(&t);

    let dash_parts: Vec<&str> = first_section
        .split(" - ")
        .flat_map(|p| p.split(" – "))
        .flat_map(|p| p.split(" — "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    let candidate_title = if dash_parts.len() == 2 {
        let p0 = dash_parts[0];
        let p1 = dash_parts[1];
        let a_norm = normalize_text(artist);
        let p0_norm = normalize_text(p0);
        let p1_norm = normalize_text(p1);
        if !a_norm.is_empty()
            && (p0_norm == a_norm || p0_norm.contains(&a_norm) || a_norm.contains(&p0_norm))
        {
            p1
        } else if !a_norm.is_empty()
            && (p1_norm == a_norm || p1_norm.contains(&a_norm) || a_norm.contains(&p1_norm))
        {
            p0
        } else {
            p0
        }
    } else {
        first_section
    };

    let lower = candidate_title.to_lowercase();
    let stripped = lower
        .replace("subtitulados al espanol", " ")
        .replace("subtitulados al español", " ")
        .replace("subtitulados en espanol", " ")
        .replace("subtitulados en español", " ")
        .replace("subtituladas al espanol", " ")
        .replace("subtituladas al español", " ")
        .replace("subtituladas en espanol", " ")
        .replace("subtituladas en español", " ")
        .replace("subtitulado al espanol", " ")
        .replace("subtitulado al español", " ")
        .replace("subtitulado en espanol", " ")
        .replace("subtitulado en español", " ")
        .replace("subtitulada al espanol", " ")
        .replace("subtitulada al español", " ")
        .replace("subtitulada en espanol", " ")
        .replace("subtitulada en español", " ")
        .replace("traducidos al espanol", " ")
        .replace("traducidos al español", " ")
        .replace("traducidos en espanol", " ")
        .replace("traducidos en español", " ")
        .replace("traducidas al espanol", " ")
        .replace("traducidas al español", " ")
        .replace("traducidas en espanol", " ")
        .replace("traducidas en español", " ")
        .replace("traducida al espanol", " ")
        .replace("traducida al español", " ")
        .replace("traducido al espanol", " ")
        .replace("traducido al español", " ")
        .replace("con letras", " ")
        .replace("con letra", " ")
        .replace("sub. español", " ")
        .replace("sub. espanol", " ")
        .replace("sub español", " ")
        .replace("sub espanol", " ")
        .replace("full song", " ");

    let cleaned = stripped
        .split_whitespace()
        .filter(|w| !matches!(*w, "song" | "lyrical" | "subtitulado" | "subtitulados" | "subtitulada" | "subtituladas" | "traducido" | "traducidos" | "traducida" | "traducidas"))
        .collect::<Vec<_>>()
        .join(" ");

    if cleaned.is_empty() {
        title.trim().to_owned()
    } else {
        cleaned
    }
}

/// Builds a normalized searchable title string (core words + version tags).
/// Mirrors `TrackMatcher.searchableTitle`.
pub fn searchable_title(title: &str) -> String {
    let parts = parse_title(title);
    let mut out = parts.words;
    for v in parts.versions {
        out.push(v.to_owned());
    }
    out.join(" ")
}

/// Builds prioritized, deduplicated sibling search queries for a track.
/// Mirrors `TrackMatcher.queries()` — disambiguates Artist–Title dashes,
/// suppresses distributor labels, and falls back to full title only when
/// the cleaned title has fewer than 2 words.
pub fn build_queries(title: &str, artist: &str) -> Vec<String> {
    let clean = clean_title(title, artist);
    let clean_parsed = searchable_title(&clean);
    let full_parsed = searchable_title(title);
    let artist_primary = primary_artist(artist);
    let is_label = is_distributor_label(artist) || artist.trim().eq_ignore_ascii_case("youtube");
    let has_specific_artist = !artist_primary.is_empty() && !is_label;

    let mut list = Vec::with_capacity(2);
    let mut push_unique = |q: String| {
        let trimmed = q.trim().to_owned();
        if !trimmed.is_empty()
            && !list
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&trimmed))
        {
            list.push(trimmed);
        }
    };

    if !clean_parsed.is_empty() {
        if has_specific_artist {
            push_unique(format!("{clean_parsed} {artist_primary}"));
        } else {
            push_unique(clean_parsed.clone());
        }
    }
    let clean_word_count = clean_parsed.split_whitespace().count();
    if !full_parsed.is_empty() && full_parsed != clean_parsed && clean_word_count < 2 {
        if has_specific_artist {
            push_unique(format!("{full_parsed} {artist_primary}"));
        } else {
            push_unique(full_parsed);
        }
    }
    drop(push_unique);
    if list.is_empty() && !title.trim().is_empty() {
        list.push(title.trim().to_owned());
    }
    list
}

fn is_initials_prefix(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.len() > 12 {
        return false;
    }
    let mut letter_count = 0usize;
    let mut dot_count = 0usize;
    for c in trimmed.chars() {
        if c.is_ascii_alphabetic() {
            letter_count += 1;
        } else if c == '.' {
            dot_count += 1;
        } else if !c.is_whitespace() {
            return false;
        }
    }
    dot_count >= 1 && dot_count <= 4 && letter_count >= 1 && letter_count <= 5
}

fn strip_topic_suffix(artist: &str) -> String {
    let s = artist.replace('_', " ");
    let low = s.to_ascii_lowercase();
    if let Some(pos) = low.rfind("- topic") {
        let head = s[..pos].trim();
        if !head.is_empty() {
            return head.to_owned();
        }
    }
    s
}

fn split_artists(artist: &str) -> Vec<String> {
    let cleaned = strip_topic_suffix(artist);
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut chars = cleaned.chars().peekable();
    while let Some(c) = chars.next() {
        if matches!(c, ',' | ';' | '&' | '/' | '•' | '|') {
            let p = current.trim().to_owned();
            if !p.is_empty() {
                parts.push(p);
            }
            current.clear();
        } else {
            current.push(c);
        }
    }
    let p = current.trim().to_owned();
    if !p.is_empty() {
        parts.push(p);
    }

    let mut out = Vec::new();
    for seg in parts {
        let words: Vec<&str> = seg.split_whitespace().collect();
        let mut buf = Vec::new();
        for w in words {
            let wl = w.to_ascii_lowercase();
            if matches!(wl.as_str(), "feat" | "feat." | "ft" | "ft." | "featuring" | "with" | "and" | "x") {
                if !buf.is_empty() {
                    out.push(buf.join(" "));
                    buf.clear();
                }
            } else {
                buf.push(w);
            }
        }
        if !buf.is_empty() {
            out.push(buf.join(" "));
        }
    }
    out
}

pub fn primary_artist(artist: &str) -> String {
    let parts = split_artists(artist);
    if parts.is_empty() {
        return String::new();
    }
    let merged = if parts.len() > 1 && is_initials_prefix(&parts[0]) {
        format!("{} {}", parts[0], parts[1])
    } else {
        parts[0].clone()
    };
    merged.trim().trim_end_matches('.').to_owned()
}

pub fn artist_names(artist: &str) -> HashSet<String> {
    split_artists(artist)
        .into_iter()
        .map(|s| normalize_text(&s))
        .filter(|s| !s.is_empty())
        .collect()
}

pub fn same_artist(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let aa = alphanumeric_only(a);
    let ba = alphanumeric_only(b);
    if aa.is_empty() || ba.is_empty() {
        return false;
    }
    if aa == ba {
        return true;
    }
    if aa.len() > 3 && ba.len() > 3 && (aa.contains(&ba) || ba.contains(&aa)) {
        return true;
    }
    a.len() > 3 && b.len() > 3 && (a.contains(b) || b.contains(a))
}

pub fn artist_score(wanted: &str, got: &str) -> Option<i32> {
    let want = artist_names(wanted);
    let have = artist_names(got);
    if want.is_empty() || have.is_empty() {
        return Some(0);
    }
    let overlap = want
        .iter()
        .filter(|w| have.iter().any(|h| same_artist(w, h)))
        .count();
    if overlap > 0 {
        Some((overlap as i32) * 100)
    } else {
        None
    }
}

pub struct TitleParts {
    pub words: Vec<String>,
    pub versions: BTreeSet<&'static str>,
}

impl TitleParts {
    pub fn core(&self) -> String {
        self.words.join(" ")
    }
}

pub fn parse_title(title: &str) -> TitleParts {
    let norm = normalize_text(title);
    let mut words = Vec::new();
    let mut versions = BTreeSet::new();
    for token in norm.split_whitespace() {
        if let Some(&v) = VERSION_KEYWORDS.iter().find(|&&kw| kw == token) {
            versions.insert(v);
        } else if !STRIP_KEYWORDS.contains(&token) {
            words.push(token.to_owned());
        }
    }
    let raw_low = title.to_lowercase();
    for &kw in VERSION_KEYWORDS {
        if (kw.contains(' ') || kw.contains('-'))
            && (raw_low.contains(kw) || norm.contains(&kw.replace('-', " ")))
        {
            versions.insert(kw);
        }
    }
    TitleParts { words, versions }
}

pub fn is_severe_mismatch(
    expected_sec: Option<u64>,
    actual_sec: Option<u64>,
    allow_video_drift: bool,
) -> bool {
    let (Some(exp), Some(act)) = (expected_sec, actual_sec) else {
        return false;
    };
    let limit = if allow_video_drift {
        VIDEO_DURATION_LIMIT_SEC
    } else {
        DURATION_LIMIT_SEC
    };
    act.abs_diff(exp) > limit
}

pub fn duration_score(
    wanted_sec: Option<u64>,
    got_sec: Option<u64>,
    allow_video_drift: bool,
) -> Option<i32> {
    let (Some(w), Some(g)) = (wanted_sec, got_sec) else {
        return Some(0);
    };
    if is_severe_mismatch(Some(w), Some(g), allow_video_drift) {
        return None;
    }
    let diff = w.abs_diff(g);
    let max_slack = if allow_video_drift {
        VIDEO_DURATION_LIMIT_SEC
    } else {
        AUDIO_DURATION_SLACK_SEC
    };
    if diff > max_slack {
        return None;
    }
    Some(((max_slack - diff) * 10) as i32)
}

pub fn extract_altered_versions(title: &str) -> BTreeSet<&'static str> {
    let norm = normalize_text(title);
    let tokens: HashSet<&str> = norm.split_whitespace().collect();
    let raw_low = title.to_lowercase();
    let mut found = BTreeSet::new();
    for &kw in ALTERED_RECORDING_KEYWORDS {
        if kw.contains(' ') || kw.contains('-') {
            if raw_low.contains(kw) || norm.contains(&kw.replace('-', " ")) {
                found.insert(kw);
            }
        } else if tokens.contains(kw) {
            found.insert(kw);
        }
    }
    found
}

pub fn score_candidate(candidate: &TrackCandidate, target: &TrackCandidate) -> Option<i32> {
    let t_isrc = target.isrc.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let c_isrc = candidate.isrc.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let has_both_isrc = t_isrc.is_some() && c_isrc.is_some();
    let same_isrc = has_both_isrc && t_isrc.unwrap().eq_ignore_ascii_case(c_isrc.unwrap());
    if has_both_isrc && !same_isrc {
        return None;
    }

    let clean_target = clean_title(&target.title, &target.artist);
    let clean_cand = clean_title(&candidate.title, &candidate.artist);
    let wanted = parse_title(&target.title);
    let wanted_clean = parse_title(&clean_target);
    let got = parse_title(&candidate.title);
    let got_clean = parse_title(&clean_cand);

    let wc = wanted.core();
    let wcc = wanted_clean.core();
    let gc = got.core();
    let gcc = got_clean.core();
    if (gc.is_empty() && gcc.is_empty()) || (wc.is_empty() && wcc.is_empty()) {
        return None;
    }

    let is_title_match = if wc == gc
        || wcc == gc
        || (!gcc.is_empty() && (wc == gcc || wcc == gcc))
    {
        true
    } else if wc.len() <= 3 || gc.len() <= 3 {
        false
    } else if !wcc.is_empty()
        && (wcc.contains(&gc)
            || gc.contains(&wcc)
            || (gcc.len() > 3 && (wcc.contains(&gcc) || gcc.contains(&wcc))))
    {
        true
    } else {
        wc.contains(&gc) || gc.contains(&wc)
    };
    if !is_title_match {
        return None;
    }

    if wanted.versions != got.versions
        && wanted_clean.versions != got.versions
        && wanted_clean.versions != got_clean.versions
    {
        return None;
    }

    if is_preview_snippet(&candidate.title)
        || is_preview_snippet(&candidate.provider_id)
        || is_preview_snippet(&candidate.id)
    {
        return None;
    }

    let target_sec_for_preview = (target.duration_ms > 0).then_some(target.duration_ms / 1000);
    let cand_sec_for_preview = (candidate.duration_ms > 0).then_some(candidate.duration_ms / 1000);
    if is_preview_duration(cand_sec_for_preview, target_sec_for_preview) {
        return None;
    }

    // Script isolation (CJK & Cyrillic)
    let t_cjk = has_cjk(&target.title) || has_cjk(&target.artist);
    let c_cjk = has_cjk(&candidate.title) || has_cjk(&candidate.artist);
    if t_cjk != c_cjk {
        return None;
    }
    let t_cyr = has_cyrillic(&target.title) || has_cyrillic(&target.artist);
    let c_cyr = has_cyrillic(&candidate.title) || has_cyrillic(&candidate.artist);
    if t_cyr != c_cyr {
        return None;
    }

    let target_artist_blank = target.artist.trim().is_empty()
        || target.artist.trim().eq_ignore_ascii_case("youtube");
    let cand_artist_blank = candidate.artist.trim().is_empty()
        || candidate.artist.trim().eq_ignore_ascii_case("youtube");
    let is_target_label = !target_artist_blank && is_distributor_label(&target.artist);
    let is_cand_label = !cand_artist_blank && is_distributor_label(&candidate.artist);

    let cand_artist_tokens = artist_names(&candidate.artist);
    let target_artist_tokens = artist_names(&target.artist);
    let target_title_norm = normalize_text(&target.title);
    let cand_title_norm = normalize_text(&candidate.title);
    let title_words_set: HashSet<String> = wanted
        .words
        .iter()
        .chain(wanted_clean.words.iter())
        .map(|s| s.to_lowercase())
        .collect();

    let artist_in_target_title = cand_artist_tokens.iter().any(|a| {
        a.len() >= 3
            && !title_words_set.contains(a)
            && (target_title_norm.contains(a.as_str())
                || a.split_whitespace()
                    .any(|p| p.len() >= 4 && !title_words_set.contains(p) && target_title_norm.contains(p)))
    });

    let target_artist_in_cand_title = target_artist_tokens.iter().any(|a| {
        a.len() >= 3
            && (cand_title_norm.contains(a.as_str())
                || a.split_whitespace()
                    .any(|p| p.len() >= 4 && cand_title_norm.contains(p)))
    });

    let credited = artist_score(&target.artist, &candidate.artist);
    let has_artist_match = credited.is_some() || (is_cand_label && target_artist_in_cand_title);
    let is_video_cand = candidate.title.to_ascii_lowercase().contains("video")
        || candidate.item_type.as_deref() == Some("video");
    let allow_video_drift = has_artist_match || is_video_cand;

    let target_sec = (target.duration_ms > 0).then_some(target.duration_ms / 1000);
    let cand_sec = (candidate.duration_ms > 0).then_some(candidate.duration_ms / 1000);
    if is_severe_mismatch(target_sec, cand_sec, allow_video_drift) {
        return None;
    }
    let dur_score = duration_score(target_sec, cand_sec, allow_video_drift)?;

    let artist_val = if cand_artist_blank {
        if !target_artist_blank && !is_target_label {
            return None;
        }
        0
    } else if is_target_label {
        if !artist_in_target_title {
            return None;
        }
        100
    } else if is_cand_label {
        if let Some(s) = credited {
            s
        } else if target_artist_in_cand_title {
            100
        } else {
            return None;
        }
    } else if target_artist_blank {
        if !artist_in_target_title {
            return None;
        }
        100
    } else if let Some(s) = credited {
        s
    } else if target_artist_in_cand_title {
        100
    } else {
        return None;
    };

    let isrc_bonus = if same_isrc { 500 } else { 0 };
    let atmos_bonus = if candidate.is_dolby_atmos { 25 } else { 0 };
    let lossless_bonus = if candidate.is_lossless { 15 } else { 0 };
    Some(1000 + isrc_bonus + artist_val + dur_score + atmos_bonus + lossless_bonus)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SourceKind;

    fn cand(title: &str, artist: &str, duration_sec: u64, isrc: Option<&str>) -> TrackCandidate {
        TrackCandidate {
            id: "1".into(),
            title: title.into(),
            artist: artist.into(),
            duration_ms: duration_sec * 1000,
            source_kind: SourceKind::Monochrome,
            isrc: isrc.map(str::to_owned),
            ..Default::default()
        }
    }

    #[test]
    fn isrc_mismatch_rejects_and_match_gives_500_bonus() {
        let target = cand("Kesariya", "Arijit Singh", 268, Some("INS182201234"));
        let mismatch = cand("Kesariya", "Arijit Singh", 268, Some("USXX00009999"));
        let same = cand("Kesariya", "Arijit Singh", 268, Some("INS182201234"));
        let missing = cand("Kesariya", "Arijit Singh", 268, None);

        assert_eq!(score_candidate(&mismatch, &target), None);
        let s_same = score_candidate(&same, &target).expect("same ISRC matches");
        let s_missing = score_candidate(&missing, &target).expect("missing ISRC still matches");
        assert_eq!(s_same - s_missing, 500);
    }

    #[test]
    fn severe_duration_mismatch_rejects_audio_and_allows_video_drift() {
        assert!(is_severe_mismatch(Some(200), Some(245), false));
        assert!(!is_severe_mismatch(Some(200), Some(245), true));
        assert!(is_severe_mismatch(Some(200), Some(280), true));
        assert_eq!(duration_score(Some(200), Some(200), false), Some(350));
        assert_eq!(duration_score(Some(200), Some(236), false), None);
    }

    #[test]
    fn script_isolation_rejects_cjk_and_cyrillic_cross_matches() {
        let target = cand("Star", "Test Artist", 200, None);
        let cjk = cand("Star 光", "Test Artist", 200, None);
        let cyr = cand("Star привет", "Test Artist", 200, None);
        assert_eq!(score_candidate(&cjk, &target), None);
        assert_eq!(score_candidate(&cyr, &target), None);
    }

    #[test]
    fn distributor_label_requires_real_artist_in_title() {
        let target = cand("Kesariya - Arijit Singh (Official Video)", "Sony Music India", 268, None);
        let right = cand("Kesariya", "Arijit Singh", 268, None);
        let wrong = cand("Kesariya", "Random Cover Guy", 268, None);
        assert!(score_candidate(&right, &target).is_some());
        assert_eq!(score_candidate(&wrong, &target), None);
    }

    #[test]
    fn initials_prefix_is_merged_and_clean_title_handles_dashes() {
        assert_eq!(primary_artist("K.J • Yesudas"), "K.J Yesudas");
        assert_eq!(clean_title("The Weeknd - Blinding Lights (Official Video)", "The Weeknd"), "blinding lights");
        assert_eq!(clean_title("Kesariya - Arijit Singh | Brahmastra", "Arijit Singh"), "kesariya");
    }

    #[test]
    fn preview_rejection_matches_android_and_allows_genuinely_short_tracks() {
        assert!(is_preview_snippet("Kesariya (30s Preview)"));
        assert!(!is_preview_snippet("Kesariya (Official Audio)"));
        assert!(is_preview_url("https://p.scdn.co/mp3-preview/abc123"));
        assert!(is_preview_url("https://cdn.example/preview.mp3"));
        assert!(!is_preview_url("https://cdn.example/track.flac"));

        // Reject <=45s preview when target is full-length or unknown
        assert!(is_preview_duration(Some(30), Some(200)));
        assert!(is_preview_duration(Some(45), None));
        let full_target = cand("Intro", "Artist", 200, None);
        let preview_cand = cand("Intro", "Artist", 30, None);
        assert_eq!(score_candidate(&preview_cand, &full_target), None);

        // Allow genuinely short tracks (interludes <= 45s) when target is also <= 45s
        assert!(!is_preview_duration(Some(30), Some(30)));
        let short_target = cand("Interlude", "Artist", 32, None);
        let short_cand = cand("Interlude", "Artist", 30, None);
        assert!(score_candidate(&short_cand, &short_target).is_some());
    }

    #[test]
    fn atmos_and_lossless_flags_award_scoring_bonus() {
        let target = cand("Blinding Lights", "The Weeknd", 200, None);
        let plain = cand("Blinding Lights", "The Weeknd", 200, None);
        let mut lossless = cand("Blinding Lights", "The Weeknd", 200, None);
        lossless.is_lossless = true;
        let mut atmos = cand("Blinding Lights", "The Weeknd", 200, None);
        atmos.is_dolby_atmos = true;

        let s_plain = score_candidate(&plain, &target).expect("plain matches");
        let s_lossless = score_candidate(&lossless, &target).expect("lossless matches");
        let s_atmos = score_candidate(&atmos, &target).expect("atmos matches");
        assert!(s_lossless > s_plain, "lossless candidate should outscore plain");
        assert!(s_atmos > s_plain, "dolby atmos candidate should outscore plain");
    }

    #[test]
    fn build_queries_disambiguates_artist_title_and_suppresses_distributor_labels() {
        // Artist - Title must not duplicate artist in query
        let q1 = build_queries("The Weeknd - Blinding Lights (Official Music Video)", "The Weeknd");
        assert_eq!(q1, vec!["blinding lights The Weeknd".to_owned()]);

        // Distributor label artist must be suppressed from search queries
        let q2 = build_queries("Kesariya - Arijit Singh | Brahmastra (Full Song)", "T-Series");
        assert!(
            q2.iter().all(|q| !q.to_ascii_lowercase().contains("t-series")),
            "distributor label leaked into queries: {q2:?}"
        );
        assert_eq!(q2[0], "kesariya");
        // Single-word clean title ("kesariya") should include full_parsed fallback
        assert!(q2.len() >= 2, "expected full_parsed fallback for 1-word clean title: {q2:?}");

        // Multi-word clean title should not emit redundant full_parsed query
        let q3 = build_queries("Blinding Lights (Official Video)", "The Weeknd");
        assert_eq!(q3, vec!["blinding lights The Weeknd".to_owned()]);

        // Plural Spanish subtitle noise stripped by clean_title
        assert_eq!(
            clean_title("Despacito subtitulados en español con letras", "Luis Fonsi"),
            "despacito"
        );
    }

    #[test]
    fn normalize_text_handles_nfd_combining_marks_extended_latin_and_contractions() {
        // Combining marks (NFD decomposed input)
        assert_eq!(normalize_text("Cafe\u{0301}"), "cafe");
        assert_eq!(normalize_text("Sa\u{0303}o Paulo"), "sao paulo");
        assert_eq!(normalize_text("e\u{0302}\u{0323}"), "e");

        // Extended Latin (Vietnamese, Romanian, Turkish)
        assert_eq!(normalize_text("Tiếng Việt"), "tieng viet");
        assert_eq!(normalize_text("șțăîâ"), "staia");
        assert_eq!(normalize_text("ğüşöçı"), "gusoci");

        // Apostrophe contraction preservation vs standalone quotes
        assert_eq!(normalize_text("What's Up"), "whats up");
        assert_eq!(normalize_text("Don\u{2019}t Stop"), "dont stop");
        assert_eq!(normalize_text("Rock 'n' Roll"), "rock n roll");
    }
}
