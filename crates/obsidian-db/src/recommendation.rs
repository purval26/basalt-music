use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::normalizer::{create_track_key, normalize_artist};

/// Track metadata used to build a recommendation profile and rank candidate tracks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecommendationTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub language: Option<String>,
    pub genre: Option<String>,
}

impl RecommendationTrack {
    pub fn new(id: impl Into<String>, title: impl Into<String>, artist: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            album: None,
            language: None,
            genre: None,
        }
    }
}

static WORDS_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{L}\p{M}]+").expect("valid WORDS_REGEX"));

static CREDITS_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*(?:,|&|;|\bfeat\.? |\bft\.? | and )\s*").expect("valid CREDITS_REGEX")
});

static LANGUAGE_SEP_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[/,;+\s]+").expect("valid LANGUAGE_SEP_REGEX"));

static DECADE_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:19|20)\d{2}\b").expect("valid DECADE_REGEX"));

static VARIANT_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(?:remix|instrumental|karaoke|slowed|reverb|sped up|remaster(?:ed)?|acoustic|cover)\b|(?:[(\[]| - )live\b",
    )
    .expect("valid VARIANT_REGEX")
});

const STYLES: &[&str] = &[
    "dance",
    "pop",
    "classical",
    "folk",
    "rock",
    "jazz",
    "soul",
    "lofi",
    "romantic",
    "sad",
    "chill",
    "relaxing",
    "rap",
    "hiphop",
    "indie",
    "party",
    "electronic",
    "devotional",
    "metal",
    "blues",
];

fn language_label(token: &str) -> Option<&'static str> {
    match token {
        "hindi" => Some("hi"),
        "gujarati" => Some("gu"),
        "punjabi" => Some("pa"),
        "tamil" => Some("ta"),
        "telugu" => Some("te"),
        "malayalam" => Some("ml"),
        "marathi" => Some("mr"),
        "bengali" => Some("bn"),
        "english" => Some("en"),
        "kannada" => Some("kn"),
        "hebrew" => Some("he"),
        "french" => Some("fr"),
        "spanish" => Some("es"),
        "korean" => Some("ko"),
        "japanese" => Some("ja"),
        _ => None,
    }
}

const TRANSLITERATION_HINTS: &[(&str, &[&str])] = &[
    (
        "hi",
        &[
            "tum", "tera", "teri", "dil", "mera", "meri", "hai", "ho", "tujhe", "pyaar", "pyar",
            "hum", "mujhe", "tumse", "kya", "zindagi",
        ],
    ),
    (
        "gu",
        &[
            "mane", "tane", "mari", "tari", "chhe", "maru", "taru", "kem", "tame",
        ],
    ),
    (
        "pa",
        &[
            "mainu", "tainu", "kudi", "munda", "jatt", "da", "di", "nu", "saanu",
        ],
    ),
    ("mr", &["majha", "majhi", "tujha", "tujhi", "ahe", "maza", "mazhi"]),
    (
        "en",
        &[
            "the", "you", "your", "with", "love", "my", "me", "and", "for", "are", "this",
        ],
    ),
];

fn detect_languages(track: &RecommendationTrack, tokens: &HashSet<String>) -> HashSet<String> {
    // Only provider recording metadata is authoritative. Legacy defaults should not be passed here.
    let lang_lower = track.language.as_deref().unwrap_or("").to_lowercase();
    let verified: HashSet<String> = LANGUAGE_SEP_REGEX
        .split(&lang_lower)
        .map(|part| {
            if let Some(code) = language_label(part) {
                code.to_string()
            } else {
                part.split(['-', '_']).next().unwrap_or("").to_string()
            }
        })
        .filter(|code| {
            (2..=3).contains(&code.len())
                && code.bytes().all(|b| b.is_ascii_lowercase())
                && !matches!(code.as_str(), "und" | "mul" | "zxx")
        })
        .collect();
    if !verified.is_empty() {
        return verified;
    }

    let named: HashSet<String> = tokens
        .iter()
        .filter_map(|t| language_label(t.as_str()).map(str::to_string))
        .collect();
    if !named.is_empty() {
        return named;
    }

    let hints: HashSet<String> = TRANSLITERATION_HINTS
        .iter()
        .filter(|(_, words)| words.iter().filter(|w| tokens.contains(**w)).count() >= 2)
        .map(|(lang, _)| (*lang).to_string())
        .collect();
    if !hints.is_empty() {
        return hints;
    }

    track
        .title
        .chars()
        .filter_map(|c| match c {
            '\u{0A80}'..='\u{0AFF}' => Some("gu"),
            '\u{0A00}'..='\u{0A7F}' => Some("pa"),
            '\u{0B80}'..='\u{0BFF}' => Some("ta"),
            '\u{0C00}'..='\u{0C7F}' => Some("te"),
            '\u{0D00}'..='\u{0D7F}' => Some("ml"),
            '\u{0C80}'..='\u{0CFF}' => Some("kn"),
            '\u{0980}'..='\u{09FF}' => Some("bn"),
            '\u{0900}'..='\u{097F}' => Some("deva"), // Shared by Hindi, Marathi and other languages.
            '\u{AC00}'..='\u{D7AF}' => Some("ko"),
            '\u{3040}'..='\u{30FF}' => Some("ja"),
            '\u{0590}'..='\u{05FF}' => Some("he"),
            _ => None,
        })
        .map(str::to_string)
        .collect()
}

struct Signals {
    id: String,
    key: String,
    artists: Vec<String>,
    album: String,
    variants: HashSet<String>,
    languages: HashSet<String>,
    tags: HashSet<String>,
}

impl Signals {
    fn from_track(track: &RecommendationTrack) -> Self {
        let id = track.id.clone();
        let key = create_track_key(&track.title, &track.artist);
        let mut seen_artists = HashSet::new();
        let artists: Vec<String> = CREDITS_REGEX
            .split(&track.artist)
            .map(normalize_artist)
            .filter(|a| !a.is_empty() && a != "unknown" && seen_artists.insert(a.clone()))
            .collect();
        let album = track.album.as_deref().unwrap_or("").trim().to_lowercase();
        let title_lower = track.title.to_lowercase();
        let variants: HashSet<String> = VARIANT_REGEX
            .find_iter(&title_lower)
            .map(|m| {
                m.as_str()
                    .trim_matches(|c: char| matches!(c, ' ' | '(' | '[' | '-'))
                    .to_string()
            })
            .collect();
        let text = format!(
            "{} {} {}",
            track.title,
            album,
            track.genre.as_deref().unwrap_or("")
        )
        .to_lowercase();
        let tokens: HashSet<String> = WORDS_REGEX
            .find_iter(&text)
            .map(|m| m.as_str().to_string())
            .collect();
        let languages = detect_languages(track, &tokens);
        let mut tags: HashSet<String> = tokens
            .iter()
            .filter(|t| STYLES.contains(&t.as_str()))
            .cloned()
            .collect();
        for m in DECADE_REGEX.find_iter(&text) {
            tags.insert(m.as_str().chars().take(3).collect());
        }
        Self {
            id,
            key,
            artists,
            album,
            variants,
            languages,
            tags,
        }
    }
}

struct Candidate {
    signal: Signals,
    score: i32,
    groups: HashSet<String>,
}

/// Built once per queue source. One vote per occurrence, split across multilingual recordings.
pub struct RecommendationProfile {
    ids: HashSet<String>,
    keys: HashSet<String>,
    artists: HashSet<String>,
    albums: HashSet<String>,
    tags: HashSet<String>,
    variants: HashSet<String>,
    weights: HashMap<String, f64>,
    strict: bool,
}

impl RecommendationProfile {
    pub fn new(source: &[RecommendationTrack]) -> Self {
        let mut ids = HashSet::new();
        let mut keys = HashSet::new();
        let mut artists = HashSet::new();
        let mut albums = HashSet::new();
        let mut tags = HashSet::new();
        let mut variants = HashSet::new();
        let mut weights: HashMap<String, f64> = HashMap::new();

        for track in source {
            let s = Signals::from_track(track);
            ids.insert(s.id);
            keys.insert(s.key);
            for a in s.artists {
                artists.insert(a);
            }
            if !s.album.is_empty() {
                albums.insert(s.album);
            }
            for t in s.tags {
                tags.insert(t);
            }
            for v in s.variants {
                variants.insert(v);
            }
            if !s.languages.is_empty() {
                let vote = 1.0 / s.languages.len() as f64;
                for lang in s.languages {
                    *weights.entry(lang).or_insert(0.0) += vote;
                }
            }
        }

        let total: f64 = weights.values().sum();
        let strict = total > 0.0 && total >= source.len() as f64 * 0.5;
        if total > 0.0 {
            for w in weights.values_mut() {
                *w /= total;
            }
        }

        Self {
            ids,
            keys,
            artists,
            albums,
            tags,
            variants,
            weights,
            strict,
        }
    }

    pub fn rank(
        &self,
        candidates: &[RecommendationTrack],
        limit: usize,
        artist_affinity: &HashMap<String, i32>,
        avoid_ids: &HashSet<String>,
        artist_cap: usize,
    ) -> Vec<String> {
        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();
        let mut pool: Vec<Candidate> = Vec::new();

        for track in candidates {
            if self.ids.contains(&track.id)
                || avoid_ids.contains(&track.id)
                || track.title.trim().is_empty()
            {
                continue;
            }
            let s = Signals::from_track(track);
            if self.keys.contains(&s.key) || !s.variants.is_subset(&self.variants) {
                continue;
            }
            let groups: HashSet<String> = s
                .languages
                .iter()
                .filter(|lang| self.weights.contains_key(*lang))
                .cloned()
                .collect();
            let same_album = !s.album.is_empty() && self.albums.contains(&s.album);
            if groups.is_empty()
                && !self.weights.is_empty()
                && (!s.languages.is_empty() || (self.strict && !same_album))
            {
                continue;
            }
            if !seen_ids.insert(s.id.clone()) || !seen_keys.insert(s.key.clone()) {
                continue;
            }
            let artist_overlap = s.artists.iter().any(|a| self.artists.contains(a));
            let tag_hits = s.tags.iter().filter(|t| self.tags.contains(*t)).count() as i32;
            let affinity: i32 = s
                .artists
                .iter()
                .map(|a| artist_affinity.get(a).copied().unwrap_or(0))
                .sum::<i32>()
                .clamp(-5, 5);
            let score = (if same_album { 5 } else { 0 })
                + (if artist_overlap { 3 } else { 0 })
                + 2 * tag_hits
                + affinity;
            pool.push(Candidate {
                signal: s,
                score,
                groups,
            });
        }

        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut served: HashMap<String, f64> = HashMap::new();
        let mut result: Vec<String> = Vec::new();
        let mut previous: Option<String> = None;

        while result.len() < limit && !pool.is_empty() {
            let mut best_idx = 0;
            let mut best_val = f64::NEG_INFINITY;
            for (idx, c) in pool.iter().enumerate() {
                let artist = c.signal.artists.first().map(String::as_str);
                let deficit = c
                    .groups
                    .iter()
                    .filter_map(|lang| {
                        self.weights.get(lang).map(|w| {
                            w * (result.len() + 1) as f64 - served.get(lang).copied().unwrap_or(0.0)
                        })
                    })
                    .fold(None::<f64>, |acc, v| Some(acc.map_or(v, |a| a.max(v))))
                    .unwrap_or(0.0);
                let artist_count = artist
                    .and_then(|a| counts.get(a).copied())
                    .unwrap_or(0) as f64;
                let repeat_penalty = if artist.is_some() && artist == previous.as_deref() {
                    6.0
                } else {
                    0.0
                };
                let val = deficit * 20.0 + c.score as f64 - artist_count * 2.0 - repeat_penalty;
                if val > best_val {
                    best_val = val;
                    best_idx = idx;
                }
            }

            let best = pool.remove(best_idx);
            let chosen_artist = best.signal.artists.first().cloned();
            result.push(best.signal.id);
            previous = chosen_artist.clone();
            if let Some(artist) = chosen_artist {
                let next_count = {
                    let entry = counts.entry(artist.clone()).or_insert(0);
                    *entry += 1;
                    *entry
                };
                if next_count >= artist_cap {
                    pool.retain(|c| c.signal.artists.first().map(String::as_str) != Some(artist.as_str()));
                }
            }
            if !best.groups.is_empty() {
                let share = 1.0 / best.groups.len() as f64;
                for lang in best.groups {
                    *served.entry(lang).or_insert(0.0) += share;
                }
            }
        }

        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(
        i: usize,
        language: Option<&str>,
        title: &str,
        artist: &str,
    ) -> RecommendationTrack {
        RecommendationTrack {
            id: format!("id{i}"),
            title: title.to_string(),
            artist: artist.to_string(),
            album: None,
            language: language.map(str::to_string),
            genre: None,
        }
    }

    fn simple_song(i: usize, language: Option<&str>) -> RecommendationTrack {
        song(i, language, &format!("song {i}"), &format!("artist {i}"))
    }

    #[test]
    fn hindi_playlist_excludes_unknown_english_and_reuploads() {
        let source: Vec<_> = (1..=100).map(|i| simple_song(i, Some("hi-IN"))).collect();
        let candidates = vec![
            simple_song(101, Some("en")),
            song(102, None, "Invisible", "artist 102"),
            song(103, Some("hi"), "song 1 (Official Video)", "artist 1"),
            song(104, Some("hi"), "Remix (Slowed + Reverb)", "artist 104"),
            song(105, None, "Tum Hi Ho", "artist 105"),
            simple_song(106, Some("hi")),
        ];
        let ranked: HashSet<_> = RecommendationProfile::new(&source)
            .rank(&candidates, 20, &HashMap::new(), &HashSet::new(), 3)
            .into_iter()
            .collect();
        let expected: HashSet<_> = ["id105".to_string(), "id106".to_string()]
            .into_iter()
            .collect();
        assert_eq!(ranked, expected);
    }

    #[test]
    fn mixed_language_uses_whole_source_and_balances_when_candidates_sorted() {
        for size in [10usize, 100, 500, 1000, 5000] {
            let source: Vec<_> = (1..=size)
                .map(|i| {
                    let lang = if i <= size * 7 / 10 { "hi" } else { "en" };
                    simple_song(i, Some(lang))
                })
                .collect();
            let candidates: Vec<_> = (6001..=6060)
                .map(|i| {
                    let lang = if i <= 6030 { "en" } else { "hi" };
                    simple_song(i, Some(lang))
                })
                .collect();
            let ids = RecommendationProfile::new(&source).rank(
                &candidates,
                20,
                &HashMap::new(),
                &HashSet::new(),
                3,
            );
            let unique: HashSet<_> = ids.iter().collect();
            assert_eq!(unique.len(), 20);
            let en_count = candidates
                .iter()
                .filter(|c| c.language.as_deref() == Some("en") && ids.contains(&c.id))
                .count();
            assert_eq!(en_count, 6);
        }
    }

    #[test]
    fn explicit_language_overrides_script_and_multilingual_receives_partial_weight() {
        for language in ["gu", "pa", "ta", "te", "ml", "mr", "bn", "he", "es", "en"] {
            let profile = RecommendationProfile::new(&[song(1, Some(language), "दिल", "artist 1")]);
            let dual = format!("{language}/hi");
            let ranked = profile.rank(
                &[simple_song(2, Some("hi")), simple_song(3, Some(&dual))],
                10,
                &HashMap::new(),
                &HashSet::new(),
                3,
            );
            assert_eq!(ranked, vec!["id3".to_string()]);
        }
    }

    #[test]
    fn avoids_skips_caps_artists_diversifies_and_rewards_listening() {
        let profile = RecommendationProfile::new(&[simple_song(1, Some("gu"))]);
        let pool: Vec<_> = (2..=10)
            .map(|i| {
                let artist = if i < 9 { "Popular" } else { "Other" };
                song(i, Some("gu"), &format!("song {i}"), artist)
            })
            .collect();
        let mut affinity = HashMap::new();
        affinity.insert("other".to_string(), 4);
        let mut avoid = HashSet::new();
        avoid.insert("id10".to_string());
        let ids = profile.rank(&pool, 10, &affinity, &avoid, 3);
        assert_eq!(ids.first().map(String::as_str), Some("id9"));
        assert!(!ids.contains(&"id10".to_string()));
        assert_eq!(ids.len(), 4);
    }

    #[test]
    fn variants_require_context_and_unknown_language_does_not_default_to_english() {
        let profile = RecommendationProfile::new(&[song(1, None, "Music (Acoustic)", "artist 1")]);
        let pool = vec![
            song(2, Some("te"), "New (Acoustic)", "artist 2"),
            song(3, Some("es"), "Another (Live)", "artist 3"),
        ];
        let ids = profile.rank(&pool, 10, &HashMap::new(), &HashSet::new(), 3);
        assert_eq!(ids, vec!["id2".to_string()]);
    }
}
