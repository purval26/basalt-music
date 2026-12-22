use serde::{Deserialize, Serialize};

pub const MIN_GAP_MS: i64 = 4_000;

const PERSON: &str = "person";
const GROUP: &str = "group";
const OTHER: &str = "other";
const GROUP_AGENT: &str = "v1000";
const OTHER_AGENT: &str = "v2000";
const MOSTLY_RIGHT: f32 = 0.85;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricSyllable {
    pub start_ms: i64,
    pub end_ms: i64,
    /// Character offset (in UTF-16/Unicode scalar indices of `word.text` — kept in chars).
    pub start_char: usize,
    pub end_char: usize,
}

impl LyricSyllable {
    /// Mirrors `LyricSyllable.normalized(parts, length)`.
    pub fn normalized(parts: &[LyricSyllable], length: usize) -> Vec<LyricSyllable> {
        let mut usable: Vec<LyricSyllable> = parts
            .iter()
            .filter(|p| p.end_char > p.start_char && p.start_char < length)
            .cloned()
            .collect();
        usable.sort_by_key(|p| p.start_char);
        if usable.len() < 2 {
            return Vec::new();
        }
        let len = usable.len();
        (0..len)
            .map(|i| {
                let part = &usable[i];
                let end_char = if i + 1 < len {
                    usable[i + 1].start_char
                } else {
                    length
                };
                LyricSyllable {
                    start_ms: part.start_ms,
                    end_ms: part.end_ms.max(part.start_ms),
                    start_char: if i == 0 { 0 } else { part.start_char },
                    end_char,
                }
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricWord {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    #[serde(default)]
    pub syllables: Vec<LyricSyllable>,
}

impl LyricWord {
    pub fn chars_sung_at(&self, position_ms: i64) -> f32 {
        let char_len = self.text.chars().count();
        if position_ms <= self.start_ms {
            return 0.0;
        }
        if position_ms >= self.end_ms {
            return char_len as f32;
        }
        if self.syllables.is_empty() {
            let span = (self.end_ms - self.start_ms).max(1) as f32;
            return (position_ms - self.start_ms) as f32 / span * char_len as f32;
        }
        for syl in &self.syllables {
            if position_ms < syl.start_ms {
                return syl.start_char as f32;
            }
            if position_ms < syl.end_ms {
                let span = (syl.end_ms - syl.start_ms).max(1) as f32;
                let through = (position_ms - syl.start_ms) as f32 / span;
                return syl.start_char as f32
                    + through * (syl.end_char.saturating_sub(syl.start_char)) as f32;
            }
        }
        char_len as f32
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LyricAlignment {
    #[default]
    Start,
    End,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub time_ms: i64,
    pub text: String,
    #[serde(default)]
    pub words: Vec<LyricWord>,
    #[serde(default)]
    pub sung_until_ms: Option<i64>,
    #[serde(default)]
    pub background: Option<Box<LyricLine>>,
    #[serde(default)]
    pub alignment: LyricAlignment,
    #[serde(default)]
    pub translation: Option<String>,
    #[serde(default)]
    pub romanization: Option<String>,
}

impl LyricLine {
    pub fn plain(time_ms: i64, text: impl Into<String>) -> Self {
        Self {
            time_ms,
            text: text.into(),
            words: Vec::new(),
            sung_until_ms: None,
            background: None,
            alignment: LyricAlignment::Start,
            translation: None,
            romanization: None,
        }
    }

    pub fn gap(time_ms: i64) -> Self {
        Self::plain(time_ms, "")
    }

    pub fn is_gap(&self) -> bool {
        self.text.is_empty()
    }

    pub fn is_word_synced(&self) -> bool {
        !self.words.is_empty()
    }

    pub fn has_known_end(&self) -> bool {
        !self.words.is_empty() || self.sung_until_ms.is_some()
    }

    pub fn end_ms(&self) -> i64 {
        let lead = self
            .words
            .last()
            .map(|w| w.end_ms)
            .or(self.sung_until_ms)
            .unwrap_or(self.time_ms);
        self.background
            .as_deref()
            .map(|bg| lead.max(bg.end_ms()))
            .unwrap_or(lead)
    }

    pub fn revealed_chars(&self, position_ms: i64) -> f32 {
        let total_chars = self.text.chars().count();
        if self.words.is_empty() {
            return if position_ms >= self.time_ms {
                total_chars as f32
            } else {
                0.0
            };
        }
        let mut char_offset = 0usize;
        let mut byte_offset = 0usize;
        for (idx, word) in self.words.iter().enumerate() {
            let found_byte = self.text[byte_offset..]
                .find(&word.text)
                .map(|rel| byte_offset + rel);
            let (start_byte, start_char) = match found_byte {
                Some(b) => {
                    let advance = self.text[byte_offset..b].chars().count();
                    (b, char_offset + advance)
                }
                None => (byte_offset, char_offset),
            };
            let word_chars = word.text.chars().count();
            let end_char = start_char + word_chars;
            let end_byte = self.text[start_byte..]
                .char_indices()
                .nth(word_chars)
                .map(|(rel, _)| start_byte + rel)
                .unwrap_or(self.text.len());
            if position_ms < word.start_ms {
                return start_char as f32;
            }
            if position_ms < word.end_ms {
                return start_char as f32 + word.chars_sung_at(position_ms);
            }
            if let Some(next) = self.words.get(idx + 1) {
                if position_ms < next.start_ms {
                    let gap_char = self.text[end_byte..]
                        .find(&next.text)
                        .map(|rel| end_char + self.text[end_byte..end_byte + rel].chars().count())
                        .unwrap_or(end_char);
                    let pause = (next.start_ms - word.end_ms).max(1) as f32;
                    let through = (position_ms - word.end_ms) as f32 / pause;
                    return end_char as f32 + through * gap_char.saturating_sub(end_char) as f32;
                }
            }
            byte_offset = end_byte;
            char_offset = end_char;
        }
        total_chars as f32
    }
}

/// Unified lyric payload returned by the unified TTML / LRC parsers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsDocument {
    pub lines: Vec<LyricLine>,
    #[serde(default)]
    pub songwriters: Vec<String>,
    #[serde(default)]
    pub declared_timing: Option<String>,
}

/// Pulls trailing `(answering vocal)` out of a line into `LyricLine.background`.
/// Mirrors `BackgroundVocals.kt::withBackgroundVocals`.
pub fn with_background_vocals(lines: Vec<LyricLine>) -> Vec<LyricLine> {
    lines.into_iter().map(split_trailing_bracket).collect()
}

fn split_trailing_bracket(line: LyricLine) -> LyricLine {
    if line.background.is_some() || line.is_gap() {
        return line;
    }
    let Some(open) = trailing_bracket_start(&line.text) else {
        return line;
    };
    let lead = line.text[..open].trim_end().to_owned();
    let backing = line.text[open..].trim().to_owned();
    if lead.is_empty() || !backing.chars().any(|c| c.is_alphanumeric()) {
        return line;
    }
    if line.words.is_empty() {
        let time_ms = line.time_ms;
        let sung_until_ms = line.sung_until_ms;
        return LyricLine {
            text: lead,
            background: Some(Box::new(LyricLine {
                time_ms,
                text: backing,
                words: Vec::new(),
                sung_until_ms,
                background: None,
                alignment: LyricAlignment::Start,
                translation: None,
                romanization: None,
            })),
            ..line
        };
    }
    let open_chars = line.text[..open].chars().count();
    let mut at = 0usize;
    let mut split = None;
    for (idx, word) in line.words.iter().enumerate() {
        if at == open_chars {
            split = Some(idx);
            break;
        }
        if at > open_chars {
            break;
        }
        at += word.text.chars().count() + 1;
    }
    let Some(split_idx) = split.filter(|&i| i > 0) else {
        return line;
    };
    let mut words = line.words;
    let backing_words = words.split_off(split_idx);
    let bg_time = backing_words[0].time_ms_or(line.time_ms);
    LyricLine {
        text: lead,
        words,
        background: Some(Box::new(LyricLine {
            time_ms: bg_time,
            text: backing,
            words: backing_words,
            sung_until_ms: None,
            background: None,
            alignment: LyricAlignment::Start,
            translation: None,
            romanization: None,
        })),
        ..line
    }
}

trait WordStartMs {
    fn time_ms_or(&self, fallback: i64) -> i64;
}
impl WordStartMs for LyricWord {
    fn time_ms_or(&self, _fallback: i64) -> i64 {
        self.start_ms
    }
}

fn trailing_bracket_start(text: &str) -> Option<usize> {
    if !text.ends_with(')') {
        return None;
    }
    let mut depth = 0usize;
    for (byte_idx, ch) in text.char_indices().rev() {
        match ch {
            ')' => depth += 1,
            '(' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return (byte_idx > 0).then_some(byte_idx);
                }
            }
            _ => {}
        }
    }
    None
}

/// Inserts blank gap lines for instrumental stretches `>= 4_000 ms`.
/// Mirrors `LyricGaps.kt::withInstrumentalGaps`.
pub fn with_instrumental_gaps(lines: Vec<LyricLine>) -> Vec<LyricLine> {
    if lines.is_empty() {
        return lines;
    }
    let mut out = Vec::with_capacity(lines.len() + 4);
    if lines[0].time_ms >= MIN_GAP_MS {
        out.push(LyricLine::gap(0));
    }
    for i in 0..lines.len() {
        let end = lines[i].end_ms();
        let has_known = lines[i].has_known_end();
        let time = lines[i].time_ms;
        out.push(lines[i].clone());
        if let Some(next) = lines.get(i + 1) {
            if has_known && end > time && next.time_ms - end >= MIN_GAP_MS {
                out.push(LyricLine::gap(end));
            }
        }
    }
    out
}

/// Determines per-line Start/End alignment from `ttm:agent` IDs and declared agent types.
/// Mirrors `LyricAlignments.kt::lineAlignments`.
pub fn line_alignments(
    singers: &[Option<&str>],
    types: &std::collections::HashMap<String, String>,
) -> Vec<LyricAlignment> {
    let mut left = true;
    let mut last_voice: Option<&str> = None;
    let mut rightward = 0usize;
    let mut placed = 0usize;

    let sides: Vec<LyricAlignment> = singers
        .iter()
        .map(|singer_opt| {
            let Some(singer) = singer_opt.filter(|s| !s.is_empty()) else {
                return LyricAlignment::Start;
            };
            let agent_type = types
                .get(singer)
                .map(String::as_str)
                .unwrap_or(match singer {
                    GROUP_AGENT => GROUP,
                    OTHER_AGENT => OTHER,
                    _ => PERSON,
                });
            placed += 1;
            if agent_type == GROUP {
                return LyricAlignment::Start;
            }
            match last_voice {
                None => left = agent_type != OTHER,
                Some(prev) if prev != singer => left = !left,
                _ => {}
            }
            last_voice = Some(singer);
            if !left {
                rightward += 1;
            }
            if left {
                LyricAlignment::Start
            } else {
                LyricAlignment::End
            }
        })
        .collect();

    if placed == 0 || (rightward as f32 / placed as f32) < MOSTLY_RIGHT {
        sides
    } else {
        sides
            .into_iter()
            .map(|side| match side {
                LyricAlignment::Start => LyricAlignment::End,
                LyricAlignment::End => LyricAlignment::Start,
            })
            .collect()
    }
}

/// Unified lyrics source catalog (mirrors `LyricsSource.kt`).
/// Fixes Android's `wordSynced = false` bug on `Musixmatch` and `PaxSenixSpotify`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LyricsSource {
    LrcRed,
    BiniLyrics,
    BetterLyrics,
    BetterLyricsPortato,
    Paxsenix,
    PaxsenixSpotify,
    PaxsenixMusixmatch,
    LyricsPlus,
    Unison,
    YoutubeTranscript,
    YoutubeMusic,
    Megalobiz,
    Kugou,
    Lrclib,
    Musixmatch,
    Genius,
}

impl LyricsSource {
    pub const ALL: &'static [Self] = &[
        Self::LrcRed,
        Self::BiniLyrics,
        Self::BetterLyrics,
        Self::BetterLyricsPortato,
        Self::Paxsenix,
        Self::PaxsenixSpotify,
        Self::PaxsenixMusixmatch,
        Self::LyricsPlus,
        Self::Unison,
        Self::YoutubeTranscript,
        Self::YoutubeMusic,
        Self::Megalobiz,
        Self::Kugou,
        Self::Lrclib,
        Self::Musixmatch,
        Self::Genius,
    ];

    pub const fn hidden(self) -> bool {
        matches!(self, Self::Megalobiz)
    }

    pub const fn word_synced(self) -> bool {
        matches!(
            self,
            Self::LrcRed
                | Self::BiniLyrics
                | Self::BetterLyrics
                | Self::BetterLyricsPortato
                | Self::Paxsenix
                | Self::PaxsenixSpotify
                | Self::PaxsenixMusixmatch
                | Self::LyricsPlus
                | Self::Unison
                | Self::Musixmatch
        )
    }

    pub fn offered() -> Vec<Self> {
        Self::ALL.iter().copied().filter(|s| !s.hidden()).collect()
    }

    /// Reconciles a saved preference order with currently offered sources.
    pub fn ordered(saved: &[Self]) -> Vec<Self> {
        let offered = Self::offered();
        let mut result = Vec::with_capacity(offered.len());
        for &src in saved {
            if !src.hidden() && !result.contains(&src) {
                result.push(src);
            }
        }
        for (idx, &src) in offered.iter().enumerate() {
            if result.contains(&src) {
                continue;
            }
            let insert_at = offered[..idx]
                .iter()
                .rev()
                .find_map(|prev| result.iter().position(|r| r == prev).map(|p| p + 1))
                .unwrap_or(0);
            result.insert(insert_at, src);
        }
        result
    }
}
