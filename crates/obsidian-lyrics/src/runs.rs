use crate::models::{LyricSyllable, LyricWord};

/// One stamped run of text as a provider wrote it, spacing untouched.
/// Mirrors `core/data/lyrics/SyllableRuns.kt::TimedRun`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimedRun {
    pub start_ms: i64,
    pub end_ms: i64,
    pub raw: String,
}

/// Scripts written without spaces between words (Han, Kana, CJK punct, Full-width, Thai).
fn is_unspaced_script(ch: char) -> bool {
    matches!(
        ch,
        '\u{3400}'..='\u{9FFF}'
            | '\u{3040}'..='\u{30FF}'
            | '\u{3000}'..='\u{303F}'
            | '\u{FF00}'..='\u{FFEF}'
            | '\u{0E00}'..='\u{0E7F}'
    )
}

/// Glues timed runs into words, preserving syllable spans.
/// Mirrors `SyllableRuns.kt::wordsFromRuns`.
pub fn words_from_runs(runs: &[TimedRun], spacing_is_explicit: bool) -> Vec<LyricWord> {
    let glue = spacing_is_explicit
        || runs.iter().any(|r| r.raw.chars().any(char::is_whitespace));

    let mut words = Vec::new();
    let mut current = String::new();
    let mut current_chars = 0usize;
    let mut parts: Vec<LyricSyllable> = Vec::new();
    let mut start = 0i64;
    let mut end = 0i64;

    let flush = |words: &mut Vec<LyricWord>,
                 current: &mut String,
                 current_chars: &mut usize,
                 parts: &mut Vec<LyricSyllable>,
                 start: i64,
                 end: i64| {
        if !current.is_empty() {
            let text = std::mem::take(current);
            let char_len = *current_chars;
            *current_chars = 0;
            let syllables = LyricSyllable::normalized(parts, char_len);
            parts.clear();
            words.push(LyricWord {
                start_ms: start,
                end_ms: end.max(start),
                text,
                syllables,
            });
        }
    };

    for run in runs {
        let content = run.raw.trim();
        if content.is_empty() {
            flush(
                &mut words,
                &mut current,
                &mut current_chars,
                &mut parts,
                start,
                end,
            );
            continue;
        }
        let first_raw_ws = run.raw.chars().next().is_some_and(char::is_whitespace);
        let last_cur_unspaced = current.chars().last().is_some_and(is_unspaced_script);
        let first_content_unspaced = content.chars().next().is_some_and(is_unspaced_script);
        let joins = glue
            && !current.is_empty()
            && !first_raw_ws
            && !last_cur_unspaced
            && !first_content_unspaced;
        if !joins {
            flush(
                &mut words,
                &mut current,
                &mut current_chars,
                &mut parts,
                start,
                end,
            );
        }
        if current.is_empty() {
            start = run.start_ms;
            end = run.start_ms;
        }
        let from = current_chars;
        current.push_str(content);
        current_chars += content.chars().count();
        let run_end = run.end_ms.max(run.start_ms);
        parts.push(LyricSyllable {
            start_ms: run.start_ms,
            end_ms: run_end,
            start_char: from,
            end_char: current_chars,
        });
        end = end.max(run_end);
        let last_raw_ws = run.raw.chars().last().is_some_and(char::is_whitespace);
        if !glue || last_raw_ws {
            flush(
                &mut words,
                &mut current,
                &mut current_chars,
                &mut parts,
                start,
                end,
            );
        }
    }
    flush(
        &mut words,
        &mut current,
        &mut current_chars,
        &mut parts,
        start,
        end,
    );
    words
}
