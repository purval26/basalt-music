use std::sync::OnceLock;

use regex::Regex;

use crate::{
    models::{with_instrumental_gaps, LyricAlignment, LyricLine, MIN_GAP_MS},
    runs::{words_from_runs, TimedRun},
};

const TAIL_MS: i64 = 800;
const ALIGNMENT_MARKER: &str = "<R>";

fn hex_entity_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"&#x([0-9a-fA-F]+);").expect("valid regex"))
}

fn dec_entity_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"&#(\d+);").expect("valid regex"))
}

pub fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let step1 = hex_entity_re().replace_all(text, |caps: &regex::Captures<'_>| {
        u32::from_str_radix(&caps[1], 16)
            .ok()
            .and_then(char::from_u32)
            .map(|c| c.to_string())
            .unwrap_or_else(|| caps[0].to_owned())
    });
    let step2 = dec_entity_re().replace_all(&step1, |caps: &regex::Captures<'_>| {
        caps[1]
            .parse::<u32>()
            .ok()
            .and_then(char::from_u32)
            .map(|c| c.to_string())
            .unwrap_or_else(|| caps[0].to_owned())
    });
    step2
        .replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn stamp_ms(minutes: &str, seconds: &str, fraction: &str) -> i64 {
    let m = minutes.parse::<i64>().unwrap_or(0);
    let s = seconds.parse::<i64>().unwrap_or(0);
    let frac = fraction.parse::<i64>().unwrap_or(0);
    let frac_ms = match fraction.len() {
        2 => frac * 10,
        3 => frac,
        _ => 0,
    };
    m * 60_000 + s * 1_000 + frac_ms
}

/// Enhanced ("A2") LRC parser matching `EnhancedLrc.kt`.
pub fn parse_enhanced_lrc(lrc: &str) -> Vec<LyricLine> {
    static LINE_RE: OnceLock<Regex> = OnceLock::new();
    static WORD_RE: OnceLock<Regex> = OnceLock::new();
    let line_re = LINE_RE.get_or_init(|| {
        Regex::new(r"^\[(\d{1,3}):(\d{2})[.:](\d{2,3})](.*)$").expect("valid regex")
    });
    let word_re = WORD_RE.get_or_init(|| {
        Regex::new(r"<(\d{1,3}):(\d{2})[.:](\d{2,3})>([^<]*)").expect("valid regex")
    });

    struct Row<'a> {
        time_ms: i64,
        words: Vec<(i64, &'a str)>,
        plain: &'a str,
    }

    let mut rows: Vec<Row<'_>> = lrc
        .lines()
        .filter_map(|raw| {
            let caps = line_re.captures(raw.trim())?;
            let time_ms = stamp_ms(&caps[1], &caps[2], &caps[3]);
            let body = caps.get(4)?.as_str();
            let words: Vec<(i64, &str)> = word_re
                .captures_iter(body)
                .filter_map(|wc| {
                    let ms = stamp_ms(&wc[1], &wc[2], &wc[3]);
                    let txt = wc.get(4)?.as_str();
                    Some((ms, txt))
                })
                .collect();
            Some(Row {
                time_ms,
                words,
                plain: body.trim(),
            })
        })
        .collect();

    if rows.iter().all(|r| r.words.is_empty()) {
        return Vec::new();
    }
    rows.sort_by_key(|r| r.time_ms);

    let mut out = Vec::with_capacity(rows.len());
    for (idx, row) in rows.iter().enumerate() {
        if row.words.is_empty() {
            let text = decode_entities(row.plain);
            if !text.is_empty() {
                out.push(LyricLine::plain(row.time_ms, text));
            }
            continue;
        }
        let line_end = rows
            .get(idx + 1)
            .map(|next| next.time_ms)
            .unwrap_or_else(|| row.words.last().map(|w| w.0).unwrap_or(row.time_ms) + TAIL_MS);
        let runs: Vec<TimedRun> = row
            .words
            .iter()
            .enumerate()
            .map(|(i, &(w_start, w_raw))| {
                let w_end = row.words.get(i + 1).map(|n| n.0).unwrap_or(line_end);
                TimedRun {
                    start_ms: w_start,
                    end_ms: w_end,
                    raw: decode_entities(w_raw),
                }
            })
            .collect();
        let words = words_from_runs(&runs, false);
        if words.is_empty() {
            continue;
        }
        let time_ms = row.time_ms.min(words[0].start_ms);
        let text = words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        out.push(LyricLine {
            time_ms,
            text,
            words,
            sung_until_ms: None,
            background: None,
            alignment: LyricAlignment::Start,
            translation: None,
            romanization: None,
        });
    }
    with_instrumental_gaps(out)
}

/// Standard LRC parser matching `LrcLib.kt::parseLrc`.
pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    static STAMP_RE: OnceLock<Regex> = OnceLock::new();
    static WORD_STAMP_RE: OnceLock<Regex> = OnceLock::new();
    let stamp_re = STAMP_RE.get_or_init(|| {
        Regex::new(r"\[(\d{1,2}):(\d{2})[.:](\d{2,3})]").expect("valid regex")
    });
    let word_re = WORD_STAMP_RE.get_or_init(|| {
        Regex::new(r"<(\d{1,3}):(\d{2})[.:](\d{2,3})>").expect("valid regex")
    });

    let mut all: Vec<LyricLine> = lrc
        .lines()
        .filter_map(|line| {
            let mat = stamp_re.find(line)?;
            let caps = stamp_re.captures(line)?;
            let time_ms = stamp_ms(&caps[1], &caps[2], &caps[3]);
            let body = &line[mat.end()..];
            let (stripped, alignment) = if let Some(rest) = body.strip_prefix(ALIGNMENT_MARKER) {
                (rest, LyricAlignment::End)
            } else {
                (body, LyricAlignment::Start)
            };

            let marks: Vec<(usize, usize, i64)> = word_re
                .captures_iter(stripped)
                .filter_map(|wc| {
                    let full = wc.get(0)?;
                    Some((full.start(), full.end(), stamp_ms(&wc[1], &wc[2], &wc[3])))
                })
                .collect();
            let words = if marks.is_empty() {
                Vec::new()
            } else {
                let runs: Vec<TimedRun> = marks
                    .iter()
                    .enumerate()
                    .map(|(i, &(_, end, start_ms))| {
                        let until = marks.get(i + 1).map(|m| m.0).unwrap_or(stripped.len());
                        let end_ms = marks.get(i + 1).map(|m| m.2).unwrap_or(start_ms);
                        TimedRun {
                            start_ms,
                            end_ms,
                            raw: stripped[end..until].to_owned(),
                        }
                    })
                    .collect();
                words_from_runs(&runs, false)
            };

            let text = word_re.replace_all(stripped, "").trim().to_owned();
            Some(LyricLine {
                time_ms,
                text,
                words,
                sung_until_ms: None,
                background: None,
                alignment,
                translation: None,
                romanization: None,
            })
        })
        .collect();

    all.sort_by_key(|l| l.time_ms);

    let mut kept = Vec::with_capacity(all.len());
    for i in 0..all.len() {
        if all[i].is_gap() {
            if let Some(next) = all.get(i + 1) {
                if next.time_ms - all[i].time_ms < MIN_GAP_MS {
                    continue;
                }
            }
        }
        kept.push(all[i].clone());
    }

    if let Some(first) = kept.first() {
        if !first.is_gap() && first.time_ms >= MIN_GAP_MS {
            let mut with_lead = Vec::with_capacity(kept.len() + 1);
            with_lead.push(LyricLine::gap(0));
            with_lead.extend(kept);
            return with_lead;
        }
    }
    kept
}

/// QQ/QRC and NetEase YRC karaoke parser matching `ProviderLyrics.kt::KaraokeLrc`.
pub mod karaoke {
    use super::*;

    fn line_re() -> &'static Regex {
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| Regex::new(r"^\[(\d{1,8}),(\d{1,8})](.*)$").expect("valid regex"))
    }
    fn prefix_word_re() -> &'static Regex {
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| {
            Regex::new(r"\((\d{1,8}),(\d{1,8})(?:,\d{1,8})?\)([^()]*)").expect("valid regex")
        })
    }
    fn suffix_word_re() -> &'static Regex {
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| {
            Regex::new(r"([^()]*)\((\d{1,8}),(\d{1,8})(?:,\d{1,8})?\)").expect("valid regex")
        })
    }
    fn word_time_re() -> &'static Regex {
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| {
            Regex::new(r"\(\d{1,8},\d{1,8}(?:,\d{1,8})?\)").expect("valid regex")
        })
    }
    fn content_re() -> &'static Regex {
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| {
            Regex::new(r#"(?i)LyricContent\s*=\s*"([^"]*)""#).expect("valid regex")
        })
    }

    fn extract_lyric_content(raw: &str) -> String {
        if let Some(caps) = content_re().captures(raw) {
            caps[1]
                .replace("&quot;", "\"")
                .replace("&apos;", "'")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&")
        } else {
            raw.to_owned()
        }
    }

    pub fn looks_like(raw: &str) -> bool {
        let content = extract_lyric_content(raw);
        let lre = line_re();
        let pre = prefix_word_re();
        let suf = suffix_word_re();
        content.lines().any(|line| {
            lre.captures(line.trim())
                .and_then(|c| c.get(3))
                .is_some_and(|body| pre.is_match(body.as_str()) || suf.is_match(body.as_str()))
        })
    }

    pub fn parse(raw: &str) -> Vec<LyricLine> {
        let content = extract_lyric_content(raw);
        let lre = line_re();
        let pre = prefix_word_re();
        let suf = suffix_word_re();
        let wtime = word_time_re();

        let mut rows: Vec<LyricLine> = content
            .lines()
            .filter_map(|src| {
                let caps = lre.captures(src.trim())?;
                let line_start = caps[1].parse::<i64>().ok()?;
                let line_dur = caps[2].parse::<i64>().ok()?;
                let body = caps.get(3)?.as_str();

                let pre_runs: Vec<TimedRun> = pre
                    .captures_iter(body)
                    .filter_map(|wc| {
                        let s = wc[1].parse::<i64>().ok()?;
                        let d = wc[2].parse::<i64>().ok()?;
                        Some(TimedRun {
                            start_ms: s,
                            end_ms: s + d,
                            raw: decode_entities(&wc[3]),
                        })
                    })
                    .collect();
                let suf_runs: Vec<TimedRun> = suf
                    .captures_iter(body)
                    .filter_map(|wc| {
                        let s = wc[2].parse::<i64>().ok()?;
                        let d = wc[3].parse::<i64>().ok()?;
                        Some(TimedRun {
                            start_ms: s,
                            end_ms: s + d,
                            raw: decode_entities(&wc[1]),
                        })
                    })
                    .collect();
                let prefixed = words_from_runs(&pre_runs, false);
                let suffixed = words_from_runs(&suf_runs, false);
                let pre_len: usize = prefixed.iter().map(|w| w.text.len()).sum();
                let suf_len: usize = suffixed.iter().map(|w| w.text.len()).sum();
                let words = if pre_len >= suf_len {
                    prefixed
                } else {
                    suffixed
                };
                if words.is_empty() {
                    return None;
                }
                let text = decode_entities(&wtime.replace_all(body, "")).trim().to_owned();
                if text.is_empty() {
                    return None;
                }
                Some(LyricLine {
                    time_ms: line_start.min(words[0].start_ms),
                    text,
                    words,
                    sung_until_ms: (line_dur > 0).then_some(line_start + line_dur),
                    background: None,
                    alignment: LyricAlignment::Start,
                    translation: None,
                    romanization: None,
                })
            })
            .collect();
        rows.sort_by_key(|l| l.time_ms);
        with_instrumental_gaps(rows)
    }
}
