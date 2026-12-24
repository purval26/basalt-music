use std::collections::{HashMap, HashSet};

use crate::{fold_match_text, source_rank, TrackCandidate};

const FILLER_TOKENS: &[&str] = &[
    "song", "songs", "music", "track", "tracks", "audio", "video", "latest", "new", "recent",
    "trending", "top", "best", "all", "hit", "hits", "full", "official", "playlist", "mix",
];

const SONG_EXPLICIT_TOKENS: &[&str] = &["song", "songs", "track", "tracks", "music", "audio"];
const RECENCY_TOKENS: &[&str] = &["latest", "new", "recent", "trending", "2025", "2026"];

const EDITORIAL_HINTS: &[&str] = &[
    "hindi", "english", "punjabi", "tamil", "telugu", "bollywood", "hollywood", "haryanvi",
    "bhojpuri", "marathi", "bengali", "pop", "hip", "rap", "rock", "indie", "edm", "lofi",
    "movie", "film", "ost", "bgm", "soundtrack", "trailer", "theme", "game", "gta",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryIntent {
    pub raw_query: String,
    pub core_tokens: Vec<String>,
    pub core_query: String,
    pub prefer_latest: bool,
    pub wants_editorial_or_soundtrack: bool,
    pub wants_songs_explicitly: bool,
    pub wants_remix: bool,
    pub wants_cover: bool,
    pub wants_slowed: bool,
    pub wants_lofi: bool,
    pub wants_instrumental: bool,
    pub wants_live: bool,
}

fn is_video_noise_tag(inner: &str) -> bool {
    let t = inner.trim().to_ascii_lowercase();
    matches!(
        t.as_str(),
        "official music video"
            | "official video"
            | "official audio"
            | "audio"
            | "visualizer"
            | "visualiser"
            | "lyric video"
            | "lyrics"
            | "4k"
            | "hd"
            | "hq"
            | "remastered"
            | "video clip"
    ) || t.starts_with("feat.")
        || t.starts_with("feat ")
        || t.starts_with("ft.")
        || t.starts_with("ft ")
        || t.starts_with("featuring ")
}

fn strip_bracket_noise(input: &str) -> String {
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
                let end = i + 1 + rel_end;
                let inner: String = chars[i + 1..end].iter().collect();
                if is_video_noise_tag(&inner) {
                    out.push(' ');
                    i = end + 1;
                    continue;
                }
            }
        }
        out.push(open);
        i += 1;
    }
    out
}

fn strip_inline_feat(input: &str) -> String {
    let lower = input.to_lowercase();
    for marker in [" feat.", " feat ", " ft.", " ft ", " featuring "] {
        if let Some(idx) = lower.find(marker) {
            return input[..idx].to_string();
        }
    }
    input.to_string()
}

pub fn normalize_title(title: &str) -> String {
    let stripped = strip_inline_feat(&strip_bracket_noise(title));
    fold_match_text(&stripped)
}

pub fn normalize_artist(artist: &str) -> String {
    let mut s = artist.to_string();
    let lower = s.to_lowercase();
    if let Some(idx) = lower.rfind("- topic") {
        s.truncate(idx);
    }
    let stripped = strip_inline_feat(&strip_bracket_noise(&s));
    let folded = fold_match_text(&stripped);
    folded
        .split_whitespace()
        .filter(|w| *w != "vevo")
        .collect::<Vec<_>>()
        .join(" ")
}

fn canonical_key(item: &TrackCandidate) -> String {
    let t = normalize_title(&item.title);
    let a = normalize_artist(&item.artist);
    format!(
        "{}::{}",
        if t.is_empty() {
            item.title.trim().to_lowercase()
        } else {
            t
        },
        if a.is_empty() {
            item.artist.trim().to_lowercase()
        } else {
            a
        }
    )
}

pub fn is_topic_or_album(item: &TrackCandidate) -> bool {
    item.artist.trim_end().to_lowercase().ends_with("- topic")
        || item.album_id.as_deref().is_some_and(|s| !s.is_empty())
}

fn effective_type(item: &TrackCandidate) -> &str {
    item.item_type.as_deref().unwrap_or("song")
}

pub fn analyze_query(query: &str) -> QueryIntent {
    let normalized = normalize_title(query);
    let tokens: Vec<String> = normalized
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let lower = query.to_lowercase();
    let prefer_latest = tokens.iter().any(|t| RECENCY_TOKENS.contains(&t.as_str()))
        || lower.contains("latest")
        || lower.contains("new");
    let mut core_tokens: Vec<String> = tokens
        .iter()
        .filter(|t| !FILLER_TOKENS.contains(&t.as_str()))
        .cloned()
        .collect();
    if core_tokens.is_empty() {
        core_tokens = tokens.clone();
    }
    let wants_songs_explicitly = tokens
        .iter()
        .any(|t| SONG_EXPLICIT_TOKENS.contains(&t.as_str()));
    let has_editorial_hint = tokens
        .iter()
        .any(|t| EDITORIAL_HINTS.contains(&t.as_str()));
    let has_filler = tokens.iter().any(|t| FILLER_TOKENS.contains(&t.as_str()));
    let wants_editorial_or_soundtrack = (has_editorial_hint && (has_filler || core_tokens.len() >= 2))
        || lower.contains("movie")
        || lower.contains("ost")
        || lower.contains("soundtrack")
        || lower.contains("trailer")
        || lower.contains("gta");
    let core_query = if core_tokens.is_empty() {
        query.trim().to_string()
    } else {
        core_tokens.join(" ")
    };

    QueryIntent {
        raw_query: query.trim().to_string(),
        core_tokens,
        core_query,
        prefer_latest,
        wants_editorial_or_soundtrack,
        wants_songs_explicitly,
        wants_remix: lower.contains("remix") || lower.contains("dj") || lower.contains("mashup"),
        wants_cover: lower.contains("cover") || lower.contains("karaoke") || lower.contains("tribute"),
        wants_slowed: lower.contains("slowed") || lower.contains("reverb") || lower.contains("sped up"),
        wants_lofi: lower.contains("lofi") || lower.contains("lo-fi"),
        wants_instrumental: lower.contains("instrumental")
            || lower.contains("piano")
            || lower.contains("acoustic")
            || lower.contains("karaoke")
            || lower.contains("ringtone"),
        wants_live: lower.contains("live") || lower.contains("unplugged") || lower.contains("concert"),
    }
}

fn matched_token_ratio(item: &TrackCandidate, tokens: &[String]) -> f64 {
    if tokens.is_empty() {
        return 1.0;
    }
    let haystack = format!(
        "{} {} {}",
        normalize_title(&item.title),
        normalize_artist(&item.artist),
        item.album.to_lowercase()
    );
    let matched = tokens
        .iter()
        .filter(|tok| haystack.contains(tok.as_str()))
        .count();
    matched as f64 / tokens.len() as f64
}

fn matches_requested_variant(raw_lower: &str, intent: &QueryIntent) -> bool {
    (intent.wants_remix
        && (raw_lower.contains("remix") || raw_lower.contains("mashup") || raw_lower.contains("dj")))
        || (intent.wants_cover
            && (raw_lower.contains("cover")
                || raw_lower.contains("karaoke")
                || raw_lower.contains("tribute")))
        || (intent.wants_slowed
            && (raw_lower.contains("slowed")
                || raw_lower.contains("reverb")
                || raw_lower.contains("sped up")))
        || (intent.wants_lofi && (raw_lower.contains("lofi") || raw_lower.contains("lo-fi")))
        || (intent.wants_instrumental
            && (raw_lower.contains("instrumental")
                || raw_lower.contains("acoustic")
                || raw_lower.contains("piano")))
        || (intent.wants_live
            && (raw_lower.contains("live")
                || raw_lower.contains("unplugged")
                || raw_lower.contains("concert")))
}

fn is_unsolicited_derivative(raw_lower: &str, intent: &QueryIntent) -> bool {
    (!intent.wants_remix
        && (raw_lower.contains("remix")
            || raw_lower.contains("mashup")
            || raw_lower.contains("nonstop")
            || raw_lower.contains("dj mix")
            || raw_lower.contains("club mix")
            || raw_lower.contains("bass boosted")
            || raw_lower.contains("8d")))
        || (!intent.wants_cover
            && (raw_lower.contains("cover")
                || raw_lower.contains("karaoke")
                || raw_lower.contains("tribute")
                || raw_lower.contains("parody")))
        || (!intent.wants_slowed
            && (raw_lower.contains("slowed")
                || raw_lower.contains("reverb")
                || raw_lower.contains("sped up")))
        || (!intent.wants_lofi && (raw_lower.contains("lofi") || raw_lower.contains("lo-fi")))
        || (!intent.wants_instrumental
            && (raw_lower.contains("instrumental")
                || raw_lower.contains("acoustic")
                || raw_lower.contains("piano")
                || raw_lower.contains("ringtone")))
        || (!intent.wants_live
            && (raw_lower.contains("(live")
                || raw_lower.contains("[live")
                || raw_lower.contains("live at")
                || raw_lower.contains("unplugged")
                || raw_lower.contains("concert")))
}

/// Returns true if at least `min_count` playable results match core subject tokens cleanly.
pub fn has_strong_matches(results: &[TrackCandidate], query: &str, min_count: usize) -> bool {
    let intent = analyze_query(query);
    if intent.core_tokens.is_empty() {
        return results.len() >= min_count;
    }
    let strong = results
        .iter()
        .filter(|item| {
            let t = effective_type(item);
            (t == "song" || t == "video")
                && matched_token_ratio(item, &intent.core_tokens) >= 0.5
                && !is_unsolicited_derivative(&item.title.to_lowercase(), &intent)
        })
        .count();
    strong >= min_count
}

fn merge_candidate(existing: &mut TrackCandidate, incoming: TrackCandidate) {
    let keep_incoming_source = source_rank(incoming.source_kind) < source_rank(existing.source_kind);
    let existing_is_song = effective_type(existing) == "song";
    let incoming_is_song = effective_type(&incoming) == "song";
    if existing_is_song || incoming_is_song {
        existing.item_type = Some("song".into());
    }
    if existing.artist.trim().is_empty() || existing.artist.eq_ignore_ascii_case("youtube") {
        if !incoming.artist.trim().is_empty() && !incoming.artist.eq_ignore_ascii_case("youtube") {
            existing.artist = incoming.artist.clone();
        }
    }
    if existing.album.trim().is_empty() && !incoming.album.trim().is_empty() {
        existing.album = incoming.album.clone();
    }
    if existing.thumbnail_url.as_deref().unwrap_or("").is_empty()
        && incoming.thumbnail_url.as_deref().is_some_and(|s| !s.is_empty())
    {
        existing.thumbnail_url = incoming.thumbnail_url.clone();
    }
    existing.views = existing.views.max(incoming.views);
    existing.recency_score = existing.recency_score.max(incoming.recency_score);
    if existing.duration_ms == 0 && incoming.duration_ms > 0 {
        existing.duration_ms = incoming.duration_ms;
    }
    if existing.album_id.is_none() {
        existing.album_id = incoming.album_id.clone();
    }
    if existing.artist_id.is_none() {
        existing.artist_id = incoming.artist_id.clone();
    }
    if existing.video_id.is_none() {
        existing.video_id = incoming.video_id.clone();
    }
    if keep_incoming_source {
        existing.source_kind = incoming.source_kind;
        existing.provider_id = incoming.provider_id;
        existing.id = incoming.id;
    }
}

fn score_result(
    item: &TrackCandidate,
    original_idx: usize,
    intent: &QueryIntent,
    suggested_ids: &HashSet<String>,
) -> f64 {
    let norm_title = normalize_title(&item.title);
    let norm_artist = normalize_artist(&item.artist);
    let raw_lower = item.title.to_lowercase();
    let derivative = is_unsolicited_derivative(&raw_lower, intent);
    let mut score = 0.0;

    // 1. Subject relevance (suggestion IDs rescue synonyms/movies without distorting fame order).
    let base_ratio = matched_token_ratio(item, &intent.core_tokens);
    let effective_ratio = if base_ratio < 0.5
        && !derivative
        && (suggested_ids.contains(&item.id) || suggested_ids.contains(&item.provider_id))
    {
        1.0
    } else {
        base_ratio
    };
    score += effective_ratio * 24.0;

    if !intent.core_query.is_empty() {
        if norm_title == intent.core_query {
            score += 18.0;
        } else if norm_title.contains(&intent.core_query) {
            score += 8.0;
        }
        if norm_artist == intent.core_query || norm_artist.contains(&intent.core_query) {
            score += 10.0;
        }
    }

    // Prefer studio audio tracks over video uploads or unsolicited derivatives.
    if effective_type(item) == "song" {
        score += 4.0;
    }
    if is_topic_or_album(item) {
        score += 4.0;
    }

    if derivative {
        score -= 42.0;
    } else if matches_requested_variant(&raw_lower, intent) {
        score += 28.0;
    }

    // 2. Popularity / fame (+14 pts per 10x views).
    let fame = if item.views > 0 {
        ((item.views + 1) as f64).log10() * 14.0
    } else if effective_type(item) == "song" && is_topic_or_album(item) {
        28.0
    } else {
        0.0
    };
    score += fame;

    // 3. Recency / release year.
    let recency_weight = if intent.prefer_latest { 12.0 } else { 4.0 };
    score += (item.recency_score.clamp(0.0, 1.0) as f64) * recency_weight;

    // 4. Tiny tiebreak preserving upstream order when relevance & fame match identically.
    score += (3.0 - original_idx as f64 * 0.12).max(0.0);
    score
}

/// Deduplicates (by ID and canonical title::artist key) and ranks search results
/// matching `SearchRanking.kt`.
pub fn rank_results(
    results: Vec<TrackCandidate>,
    query: &str,
    suggested_ids: &HashSet<String>,
) -> Vec<TrackCandidate> {
    if results.len() <= 1 {
        return results;
    }
    let intent = analyze_query(query);

    // Pass 1: dedupe by exact provider_id / id.
    let mut by_id: Vec<TrackCandidate> = Vec::with_capacity(results.len());
    let mut id_index: HashMap<String, usize> = HashMap::new();
    for item in results {
        let key = if !item.provider_id.is_empty() {
            item.provider_id.clone()
        } else {
            item.id.clone()
        };
        if let Some(&idx) = id_index.get(&key) {
            merge_candidate(&mut by_id[idx], item);
        } else {
            id_index.insert(key, by_id.len());
            by_id.push(item);
        }
    }

    // Pass 2: collapse cross-provider identical songs (only when artist is non-generic
    // and the two entries come from different providers).
    let mut deduped: Vec<TrackCandidate> = Vec::with_capacity(by_id.len());
    let mut canon_index: HashMap<String, Vec<usize>> = HashMap::new();
    for item in by_id {
        let artist_norm = normalize_artist(&item.artist);
        let can_merge = !artist_norm.is_empty() && artist_norm != "youtube";
        if can_merge {
            let ck = canonical_key(&item);
            if let Some(existing_indices) = canon_index.get(&ck) {
                if let Some(&idx) = existing_indices
                    .iter()
                    .find(|&&i| deduped[i].source_kind != item.source_kind)
                {
                    merge_candidate(&mut deduped[idx], item);
                    continue;
                }
            }
            let new_idx = deduped.len();
            canon_index.entry(ck).or_default().push(new_idx);
        }
        deduped.push(item);
    }

    let mut scored: Vec<(f64, TrackCandidate)> = deduped
        .into_iter()
        .enumerate()
        .map(|(idx, item)| (score_result(&item, idx, &intent, suggested_ids), item))
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.into_iter().map(|(_, item)| item).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SourceKind;

    fn song(
        id: &str,
        title: &str,
        artist: &str,
        views: u64,
        recency: f32,
        item_type: &str,
        album_id: Option<&str>,
    ) -> TrackCandidate {
        TrackCandidate {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration_ms: 0,
            source_kind: SourceKind::YouTube,
            provider_id: id.into(),
            video_id: Some(id.into()),
            thumbnail_url: Some(format!("https://example.com/{id}.jpg")),
            views,
            recency_score: recency,
            item_type: Some(item_type.into()),
            album_id: album_id.map(str::to_string),
            artist_id: None,
            isrc: None,
            ..Default::default()
        }
    }

    #[test]
    fn analyze_query_strips_filler_and_detects_intent() {
        let hindi_latest = analyze_query("hindi latest songs");
        assert!(hindi_latest.prefer_latest);
        assert!(hindi_latest.wants_editorial_or_soundtrack);
        assert_eq!(hindi_latest.core_query, "hindi");

        let movie = analyze_query("dhurandhar songs");
        assert!(!movie.prefer_latest);
        assert_eq!(movie.core_tokens, vec!["dhurandhar"]);
        assert_eq!(movie.core_query, "dhurandhar");

        let gta = analyze_query("gta 6 songs");
        assert!(gta.wants_editorial_or_soundtrack);
        assert_eq!(gta.core_tokens, vec!["gta", "6"]);
        assert_eq!(gta.core_query, "gta 6");

        let artist = analyze_query("karan aujla songs");
        assert_eq!(artist.core_tokens, vec!["karan", "aujla"]);
        assert_eq!(artist.core_query, "karan aujla");
    }

    #[test]
    fn has_strong_matches_detects_sparse_vs_relevant() {
        let unrelated = vec![
            song("1", "Random Track A", "Someone", 500_000, 0.0, "song", None),
            song("2", "Random Track B", "Someone", 200_000, 0.0, "song", None),
        ];
        assert!(!has_strong_matches(&unrelated, "dhurandhar songs", 3));

        let relevant = vec![
            song("1", "Dhurandhar Title Track", "Artist A", 0, 0.0, "song", None),
            song("2", "Dhurandhar Anthem", "Artist B", 0, 0.0, "song", None),
            song("3", "Dhurandhar Theme", "Artist C", 0, 0.0, "song", None),
        ];
        assert!(has_strong_matches(&relevant, "dhurandhar songs", 3));
    }

    #[test]
    fn prioritizes_famous_official_hits_over_derivatives() {
        let obscure_cover = song(
            "cover",
            "Blinding Lights (Acoustic Cover)",
            "Random Bedroom Singer",
            12_000,
            0.2,
            "song",
            None,
        );
        let older = song("older", "Blinding Lights", "The Weeknd", 5_000_000, 0.3, "song", None);
        let hit = song(
            "hit",
            "Blinding Lights",
            "The Weeknd",
            1_200_000_000,
            0.85,
            "song",
            Some("MPRE123"),
        );
        let remix = song(
            "lesser",
            "Blinding Lights Remix",
            "DJ Nobody",
            80_000,
            0.9,
            "song",
            None,
        );
        let ranked = rank_results(
            vec![obscure_cover, older, remix, hit],
            "blinding lights",
            &HashSet::new(),
        );
        assert_eq!(ranked[0].id, "hit");
        let older_pos = ranked.iter().position(|r| r.id == "older").unwrap();
        let cover_pos = ranked.iter().position(|r| r.id == "cover").unwrap();
        let remix_pos = ranked.iter().position(|r| r.id == "lesser").unwrap();
        assert!(older_pos < cover_pos);
        assert!(older_pos < remix_pos);
    }

    #[test]
    fn favors_newer_tracks_on_latest_and_deduplicates_ids() {
        let old = song("old", "Softly", "Karan Aujla", 25_000_000, 0.1, "song", None);
        let dup_low = song(
            "new_hit",
            "Winning Speech",
            "Karan Aujla",
            10_000,
            1.0,
            "video",
            None,
        );
        let dup_high = song(
            "new_hit",
            "Winning Speech",
            "Karan Aujla",
            85_000_000,
            1.0,
            "song",
            None,
        );
        let ranked = rank_results(
            vec![old, dup_low, dup_high],
            "karan aujla latest songs",
            &HashSet::new(),
        );
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].id, "new_hit");
        assert_eq!(ranked[0].item_type.as_deref(), Some("song"));
        assert_eq!(ranked[0].views, 85_000_000);
    }

    #[test]
    fn respects_explicit_remix_intent() {
        let official = song("orig", "Tum Hi Ho", "Arijit Singh", 200_000_000, 0.5, "song", None);
        let remix = song(
            "rmx",
            "Tum Hi Ho (DJ Remix)",
            "DJ Shadow",
            18_000_000,
            0.8,
            "song",
            None,
        );
        let ranked = rank_results(vec![official, remix], "tum hi ho remix", &HashSet::new());
        assert_eq!(ranked[0].id, "rmx");
    }

    #[test]
    fn orders_strictly_by_views_and_demotes_instrumental_live() {
        let starboy = song("starboy", "Starboy", "The Weeknd", 4_100_000_000, 0.0, "song", None);
        let blinding = song(
            "blinding",
            "Blinding Lights",
            "The Weeknd",
            3_700_000_000,
            0.0,
            "song",
            None,
        );
        let hills = song("hills", "The Hills", "The Weeknd", 2_800_000_000, 0.0, "song", None);
        let ranked = rank_results(vec![hills, blinding, starboy], "the weeknd", &HashSet::new());
        assert_eq!(
            ranked.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["starboy", "blinding", "hills"]
        );

        let inst = song(
            "inst",
            "Blinding Lights (Instrumental)",
            "The Weeknd",
            7_900_000,
            0.0,
            "song",
            None,
        );
        let cov = song(
            "cov",
            "Blinding Lights",
            "Random Cover Band",
            1_100_000,
            0.0,
            "song",
            None,
        );
        let orig = song(
            "orig",
            "Blinding Lights",
            "The Weeknd",
            3_700_000_000,
            0.0,
            "song",
            None,
        );
        let demoted = rank_results(vec![inst, cov, orig], "blinding lights", &HashSet::new());
        assert_eq!(demoted[0].id, "orig");
        assert!(
            demoted.iter().position(|r| r.id == "cov").unwrap()
                < demoted.iter().position(|r| r.id == "inst").unwrap()
        );
    }

    #[test]
    fn cross_provider_dedup_prefers_higher_ranked_source_and_merges_views() {
        let mut yt = song("yt123456789", "Starboy", "The Weeknd", 4_000_000_000, 0.5, "video", None);
        yt.source_kind = SourceKind::YouTube;
        let mut mono = song("mono42", "Starboy", "The Weeknd", 0, 0.0, "song", Some("MPRE1"));
        mono.source_kind = SourceKind::Monochrome;
        let ranked = rank_results(vec![yt, mono], "starboy", &HashSet::new());
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].source_kind, SourceKind::Monochrome);
        assert_eq!(ranked[0].views, 4_000_000_000);
        assert_eq!(ranked[0].album_id.as_deref(), Some("MPRE1"));
    }
}
