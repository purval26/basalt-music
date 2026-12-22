use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::OnceLock;
use std::time::Duration;

use futures_util::future::join_all;
use regex::Regex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;

use crate::models::{LyricLine, LyricWord};

const ENDPOINT: &str = "https://translate.googleapis.com/translate_a/single";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)";
const MAX_BATCH_CHARS: usize = 3_200;
const MAX_PARALLEL_REQUESTS: usize = 2;
const MAX_CACHE_ENTRIES: usize = 48;

fn marker(index: usize) -> String {
    format!("\u{E000}{index:04}\u{E001}")
}

fn marker_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\u{E000}[^\u{E001}]*\u{E001}").expect("valid marker regex"))
}

/// Outcome of translating a lyric sheet.
/// Mirrors `LyricsTranslation.Result`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum TranslationResult {
    Translated {
        lines: Vec<LyricLine>,
        #[serde(rename = "sourceLanguage")]
        source_language: String,
        #[serde(rename = "fromCache")]
        from_cache: bool,
    },
    SameLanguage {
        language: String,
    },
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LineSlot {
    original_index: usize,
    text: String,
    is_header: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TranslationBatch {
    slots: Vec<LineSlot>,
    payload: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BatchAnswer {
    translations: Vec<String>,
    source_language: String,
}

/// Resilient, chunked on-demand lyric translation service.
/// Mirrors `LyricsTranslation.kt`: batches lines under 3,200 chars, uses the
/// `dict-chrome-ex` endpoint, preserves `[Header]` tags, falls back to original
/// line text on missing slots, synthesizes weighted word timings, and maintains
/// a 48-entry LRU memory cache.
pub struct LyricsTranslator {
    client: Client,
    cache: Mutex<VecDeque<(String, TranslationResult)>>,
}

impl Default for LyricsTranslator {
    fn default() -> Self {
        Self::new()
    }
}

impl LyricsTranslator {
    pub fn new() -> Self {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(6))
            .read_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self::with_client(client)
    }

    pub fn with_client(client: Client) -> Self {
        Self {
            client,
            cache: Mutex::new(VecDeque::with_capacity(MAX_CACHE_ENTRIES)),
        }
    }

    pub async fn translate(
        &self,
        lines: &[LyricLine],
        target_language: &str,
    ) -> TranslationResult {
        if lines.is_empty() || target_language.trim().is_empty() {
            return TranslationResult::Unavailable;
        }

        let target = target_language.trim().to_ascii_lowercase();
        let slots = build_slots(lines);
        if slots.is_empty() {
            return TranslationResult::Unavailable;
        }

        let cache_key = format!("{target}:{}", hash_lines(lines));
        if let Some(cached) = self.cache_get(&cache_key).await {
            return match cached {
                TranslationResult::Translated {
                    lines,
                    source_language,
                    ..
                } => TranslationResult::Translated {
                    lines,
                    source_language,
                    from_cache: true,
                },
                other => other,
            };
        }

        let batches = create_batches(&slots);
        let mut completed = Vec::with_capacity(batches.len());
        for group in batches.chunks(MAX_PARALLEL_REQUESTS) {
            let group_results =
                join_all(group.iter().map(|batch| self.request_batch(batch, &target))).await;
            for maybe_answer in group_results {
                match maybe_answer {
                    Some(answer) => completed.push(answer),
                    None => return TranslationResult::Unavailable,
                }
            }
        }

        let detected_source = completed
            .first()
            .map(|a| a.source_language.as_str())
            .unwrap_or("");
        if detected_source.eq_ignore_ascii_case(&target) {
            return TranslationResult::SameLanguage {
                language: detected_source.to_owned(),
            };
        }

        let all_translations: Vec<String> = completed
            .into_iter()
            .flat_map(|a| a.translations)
            .collect();

        let translated_lines = apply_translations(lines, &slots, &all_translations);
        let result = TranslationResult::Translated {
            lines: translated_lines,
            source_language: detected_source.to_owned(),
            from_cache: false,
        };

        self.cache_put(cache_key, result.clone()).await;
        result
    }

    async fn cache_get(&self, key: &str) -> Option<TranslationResult> {
        let mut cache = self.cache.lock().await;
        let pos = cache.iter().position(|(k, _)| k == key)?;
        let entry = cache.remove(pos)?;
        let value = entry.1.clone();
        cache.push_back(entry);
        Some(value)
    }

    async fn cache_put(&self, key: String, value: TranslationResult) {
        let mut cache = self.cache.lock().await;
        if let Some(pos) = cache.iter().position(|(k, _)| k == &key) {
            cache.remove(pos);
        } else if cache.len() >= MAX_CACHE_ENTRIES {
            cache.pop_front();
        }
        cache.push_back((key, value));
    }

    async fn request_batch(&self, batch: &TranslationBatch, target: &str) -> Option<BatchAnswer> {
        let response = self
            .client
            .post(ENDPOINT)
            .header("User-Agent", USER_AGENT)
            .header("Accept", "application/json")
            .form(&[
                ("client", "dict-chrome-ex"),
                ("sl", "auto"),
                ("tl", target),
                ("dt", "t"),
                ("q", batch.payload.as_str()),
            ])
            .send()
            .await
            .ok()?;

        if !response.status().is_success() {
            return None;
        }
        let body = response.text().await.ok()?;
        parse_batch_response(&body, &batch.slots)
    }
}

fn build_slots(lines: &[LyricLine]) -> Vec<LineSlot> {
    let mut slots = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let txt = line.text.trim();
        if txt.is_empty() {
            continue;
        }
        let is_header = txt.starts_with('[') && txt.ends_with(']') && txt.len() >= 2;
        let clean_text = if is_header {
            txt[1..txt.len() - 1].trim().to_owned()
        } else {
            txt.to_owned()
        };
        slots.push(LineSlot {
            original_index: index,
            text: clean_text,
            is_header,
        });
    }
    slots
}

fn create_batches(slots: &[LineSlot]) -> Vec<TranslationBatch> {
    let mut result = Vec::new();
    let mut current: Vec<LineSlot> = Vec::new();
    let mut length = 0usize;

    let flush = |result: &mut Vec<TranslationBatch>,
                 current: &mut Vec<LineSlot>,
                 length: &mut usize| {
        if current.is_empty() {
            return;
        }
        let mut payload = String::new();
        for (index, slot) in current.iter().enumerate() {
            if index > 0 {
                payload.push('\n');
                payload.push_str(&marker(index));
                payload.push('\n');
            }
            payload.push_str(&slot.text);
        }
        result.push(TranslationBatch {
            slots: std::mem::take(current),
            payload,
        });
        *length = 0;
    };

    for slot in slots {
        let added = slot.text.chars().count() + 10;
        if !current.is_empty() && length + added > MAX_BATCH_CHARS {
            flush(&mut result, &mut current, &mut length);
        }
        current.push(slot.clone());
        length += added;
    }
    flush(&mut result, &mut current, &mut length);
    result
}

fn parse_batch_response(body: &str, slots: &[LineSlot]) -> Option<BatchAnswer> {
    let root: Value = serde_json::from_str(body).ok()?;
    let arr = root.as_array()?;
    let sentences = arr.first()?.as_array()?;
    let detected_source = arr
        .get(2)
        .and_then(|v| v.as_str())
        .unwrap_or("auto")
        .to_owned();

    let mut full_translated = String::new();
    for sentence in sentences {
        if let Some(seg) = sentence.as_array().and_then(|s| s.first()).and_then(|v| v.as_str()) {
            full_translated.push_str(seg);
        }
    }

    let pieces: Vec<&str> = marker_regex()
        .split(&full_translated)
        .map(str::trim)
        .collect();

    let translations = slots
        .iter()
        .enumerate()
        .map(|(idx, slot)| match pieces.get(idx) {
            Some(piece) if !piece.is_empty() => (*piece).to_owned(),
            _ => slot.text.clone(),
        })
        .collect();

    Some(BatchAnswer {
        translations,
        source_language: detected_source,
    })
}

fn apply_translations(
    lines: &[LyricLine],
    slots: &[LineSlot],
    all_translations: &[String],
) -> Vec<LyricLine> {
    lines
        .iter()
        .enumerate()
        .map(|(index, original)| {
            let slot_index = slots.iter().position(|s| s.original_index == index);
            let raw_trans = slot_index
                .and_then(|si| all_translations.get(si))
                .map(String::as_str)
                .unwrap_or(&original.text);
            let trans_text = if !raw_trans.trim().is_empty() {
                let is_header = slot_index
                    .and_then(|si| slots.get(si))
                    .is_some_and(|s| s.is_header);
                if is_header {
                    format!("[{raw_trans}]")
                } else {
                    raw_trans.to_owned()
                }
            } else {
                original.text.clone()
            };

            let words = build_synthetic_words(&trans_text, original.time_ms, original.end_ms());
            LyricLine {
                text: trans_text,
                words,
                ..original.clone()
            }
        })
        .collect()
}

fn build_synthetic_words(text: &str, line_start: i64, line_end: i64) -> Vec<LyricWord> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() || line_end <= line_start {
        return Vec::new();
    }
    let total_duration = (line_end - line_start).max(tokens.len() as i64 * 180);
    let weights: Vec<f32> = tokens
        .iter()
        .map(|t| t.chars().count().max(1) as f32 + 1.8)
        .collect();
    let total_weight: f32 = weights.iter().sum();

    let mut cur_start = line_start;
    let last_idx = tokens.len() - 1;
    tokens
        .into_iter()
        .enumerate()
        .map(|(idx, token)| {
            let dur = if idx == last_idx {
                line_end - cur_start
            } else {
                ((total_duration as f32 * weights[idx]) / total_weight) as i64
            }
            .max(120);
            let final_end = if idx == last_idx {
                line_end
            } else {
                (cur_start + dur).min(line_end)
            };
            let word = LyricWord {
                start_ms: cur_start,
                end_ms: final_end,
                text: token.to_owned(),
                syllables: Vec::new(),
            };
            cur_start = final_end;
            word
        })
        .collect()
}

fn hash_lines(lines: &[LyricLine]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for line in lines {
        line.time_ms.hash(&mut hasher);
        line.text.hash(&mut hasher);
        line.sung_until_ms.hash(&mut hasher);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_slots_strips_and_flags_headers_and_skips_gaps() {
        let lines = vec![
            LyricLine::gap(0),
            LyricLine::plain(1_000, "[Chorus]"),
            LyricLine::plain(2_000, "Hello world"),
        ];
        let slots = build_slots(&lines);
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].original_index, 1);
        assert_eq!(slots[0].text, "Chorus");
        assert!(slots[0].is_header);
        assert_eq!(slots[1].original_index, 2);
        assert_eq!(slots[1].text, "Hello world");
        assert!(!slots[1].is_header);
    }

    #[test]
    fn create_batches_splits_under_max_batch_chars_with_markers() {
        let long_line = "a".repeat(2_000);
        let slots = vec![
            LineSlot {
                original_index: 0,
                text: long_line.clone(),
                is_header: false,
            },
            LineSlot {
                original_index: 1,
                text: long_line,
                is_header: false,
            },
            LineSlot {
                original_index: 2,
                text: "short".to_owned(),
                is_header: false,
            },
        ];
        let batches = create_batches(&slots);
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0].slots.len(), 1);
        assert_eq!(batches[1].slots.len(), 2);
        assert!(batches[1].payload.contains(&format!("\n{}\n", marker(1))));
    }

    #[test]
    fn parse_batch_response_extracts_sentences_source_and_falls_back_on_blank() {
        let slots = vec![
            LineSlot {
                original_index: 0,
                text: "Hello".to_owned(),
                is_header: false,
            },
            LineSlot {
                original_index: 1,
                text: "World".to_owned(),
                is_header: false,
            },
        ];
        let body = format!(
            r#"[[["Hola\n{m1}\n",null,null,null,10],["Mundo",null,null,null,10]],null,"en"]"#,
            m1 = marker(1)
        );
        let ans = parse_batch_response(&body, &slots).expect("valid response");
        assert_eq!(ans.source_language, "en");
        assert_eq!(ans.translations, vec!["Hola", "Mundo"]);

        let missing_second = format!(
            r#"[[["Hola\n{m1}\n   ",null,null,null,10]],null,"en"]"#,
            m1 = marker(1)
        );
        let ans2 = parse_batch_response(&missing_second, &slots).expect("valid fallback");
        assert_eq!(ans2.translations, vec!["Hola", "World"]);
    }

    #[test]
    fn apply_translations_restores_headers_and_builds_weighted_words() {
        let mut line = LyricLine::plain(1_000, "Hello world");
        line.sung_until_ms = Some(3_000);
        let lines = vec![LyricLine::plain(0, "[Chorus]"), line];
        let slots = build_slots(&lines);
        let translated = apply_translations(&lines, &slots, &["Coro".to_owned(), "Hola mundo".to_owned()]);
        assert_eq!(translated[0].text, "[Coro]");
        assert_eq!(translated[1].text, "Hola mundo");
        assert_eq!(translated[1].words.len(), 2);
        assert_eq!(translated[1].words[0].start_ms, 1_000);
        assert_eq!(translated[1].words[1].end_ms, 3_000);
        assert!(translated[1].words[0].end_ms < translated[1].words[1].end_ms);
    }
}
