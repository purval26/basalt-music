use std::collections::HashMap;

use quick_xml::{events::Event, Reader};

use crate::{
    lrc::decode_entities,
    models::{
        line_alignments, with_instrumental_gaps, LyricAlignment, LyricLine, LyricSyllable,
        LyricWord, LyricsDocument,
    },
};

const SKIPPED_ROLES: &[&str] = &["x-translation", "x-roman"];
const BACKGROUND_ROLE: &str = "x-bg";

#[derive(Clone, Debug)]
struct Node {
    name: String,
    attrs: HashMap<String, String>,
    children: Vec<Child>,
}

#[derive(Clone, Debug)]
enum Child {
    Elem(Node),
    Text(String),
}

impl Node {
    fn attr(&self, name: &str) -> Option<&str> {
        if let Some(v) = self.attrs.get(name) {
            return Some(v.as_str());
        }
        let local = name.split(':').next_back().unwrap_or(name);
        self.attrs.iter().find_map(|(k, v)| {
            let k_local = k.split(':').next_back().unwrap_or(k);
            (k == name || k_local == local).then_some(v.as_str())
        })
    }

    fn text_content(&self) -> String {
        let mut out = String::new();
        self.collect_text(&mut out);
        out
    }

    fn collect_text(&self, out: &mut String) {
        for ch in &self.children {
            match ch {
                Child::Text(t) => out.push_str(t),
                Child::Elem(e) => e.collect_text(out),
            }
        }
    }

    fn has_timed_child(&self) -> bool {
        self.children.iter().any(|ch| match ch {
            Child::Elem(e) => e.attr("begin").is_some_and(|s| !s.is_empty()) || e.has_timed_child(),
            Child::Text(_) => false,
        })
    }

    fn local_name(&self) -> &str {
        self.name.split(':').next_back().unwrap_or(&self.name)
    }

    fn find_all<'a>(&'a self, local: &str, out: &mut Vec<&'a Node>) {
        if self.local_name().eq_ignore_ascii_case(local) {
            out.push(self);
        }
        for ch in &self.children {
            if let Child::Elem(e) = ch {
                e.find_all(local, out);
            }
        }
    }
}

fn parse_dom(xml: &str) -> Option<Node> {
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<Node> = Vec::new();
    let mut root: Option<Node> = None;

    let read_attrs = |e: &quick_xml::events::BytesStart<'_>| -> HashMap<String, String> {
        let mut map = HashMap::new();
        for attr in e.attributes().flatten() {
            let key = attr.key.as_ref().to_owned();
            let raw_val = attr.value.as_ref();
            map.insert(key, decode_entities(raw_val));
        }
        map
    };

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = e.name().as_ref().to_owned();
                stack.push(Node {
                    name,
                    attrs: read_attrs(&e),
                    children: Vec::new(),
                });
            }
            Ok(Event::Empty(e)) => {
                let name = e.name().as_ref().to_owned();
                let node = Node {
                    name,
                    attrs: read_attrs(&e),
                    children: Vec::new(),
                };
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(Child::Elem(node));
                } else {
                    root = Some(node);
                }
            }
            Ok(Event::End(_)) => {
                if let Some(node) = stack.pop() {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(Child::Elem(node));
                    } else {
                        root = Some(node);
                    }
                }
            }
            Ok(Event::Text(e)) => {
                let decoded = decode_entities(e.as_ref());
                if !decoded.is_empty() {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(Child::Text(decoded));
                    }
                }
            }
            Ok(Event::CData(e)) => {
                let text = e.as_ref().to_owned();
                if !text.is_empty() {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(Child::Text(text));
                    }
                }
            }
            Ok(Event::GeneralRef(e)) => {
                let raw = format!("&{};", String::from_utf8_lossy(e.as_ref()));
                let decoded = decode_entities(&raw);
                if !decoded.is_empty() {
                    if let Some(parent) = stack.last_mut() {
                        if let Some(Child::Text(prev)) = parent.children.last_mut() {
                            prev.push_str(&decoded);
                        } else {
                            parent.children.push(Child::Text(decoded));
                        }
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return None,
            _ => {}
        }
    }
    root
}

#[derive(Clone, Debug)]
enum Piece {
    Text(String),
    Timed { text: String, start: i64, end: i64 },
}

fn collect_pieces(node: &Node, out: &mut Vec<Piece>, backing: &mut Vec<Piece>, in_backing: bool) {
    for ch in &node.children {
        match ch {
            Child::Elem(child) => {
                let role = child.attr("ttm:role").unwrap_or("");
                if SKIPPED_ROLES.contains(&role) {
                    continue;
                }
                let begin = parse_time(child.attr("begin"));
                let end = parse_time(child.attr("end"));
                let is_bg = in_backing || role == BACKGROUND_ROLE;
                if let (Some(b), Some(e)) = (begin, end) {
                    if !child.has_timed_child() {
                        let piece = Piece::Timed {
                            text: child.text_content(),
                            start: b,
                            end: e,
                        };
                        if is_bg {
                            backing.push(piece);
                        } else {
                            out.push(piece);
                        }
                        continue;
                    }
                }
                collect_pieces(child, out, backing, is_bg);
            }
            Child::Text(t) => {
                if !t.is_empty() {
                    if in_backing {
                        backing.push(Piece::Text(t.clone()));
                    } else {
                        out.push(Piece::Text(t.clone()));
                    }
                }
            }
        }
    }
}

fn merge_into_words(pieces: &[Piece]) -> Vec<LyricWord> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut current_chars = 0usize;
    let mut syllables: Vec<LyricSyllable> = Vec::new();
    let mut start = 0i64;
    let mut end = 0i64;
    let mut timed = false;

    let flush = |words: &mut Vec<LyricWord>,
                 current: &mut String,
                 current_chars: &mut usize,
                 syllables: &mut Vec<LyricSyllable>,
                 start: i64,
                 end: i64,
                 timed: &mut bool| {
        let trimmed = current.trim().to_owned();
        current.clear();
        let trimmed_chars = trimmed.chars().count();
        *current_chars = 0;
        if !trimmed.is_empty() && *timed {
            words.push(LyricWord {
                start_ms: start,
                end_ms: end.max(start),
                text: trimmed,
                syllables: LyricSyllable::normalized(syllables, trimmed_chars),
            });
        }
        syllables.clear();
        *timed = false;
    };

    for piece in pieces {
        match piece {
            Piece::Text(text) => {
                if text.trim().is_empty() {
                    flush(
                        &mut words,
                        &mut current,
                        &mut current_chars,
                        &mut syllables,
                        start,
                        end,
                        &mut timed,
                    );
                } else if timed {
                    current.push_str(text);
                    current_chars += text.chars().count();
                }
            }
            Piece::Timed {
                text,
                start: ps,
                end: pe,
            } => {
                if text.trim().is_empty() {
                    continue;
                }
                if text.chars().next().is_some_and(char::is_whitespace) {
                    flush(
                        &mut words,
                        &mut current,
                        &mut current_chars,
                        &mut syllables,
                        start,
                        end,
                        &mut timed,
                    );
                }
                if current.is_empty() {
                    start = *ps;
                }
                let trimmed = text.trim();
                let from = current_chars;
                current.push_str(trimmed);
                current_chars += trimmed.chars().count();
                syllables.push(LyricSyllable {
                    start_ms: *ps,
                    end_ms: *pe,
                    start_char: from,
                    end_char: current_chars,
                });
                end = *pe;
                timed = true;
                if text.chars().last().is_some_and(char::is_whitespace) {
                    flush(
                        &mut words,
                        &mut current,
                        &mut current_chars,
                        &mut syllables,
                        start,
                        end,
                        &mut timed,
                    );
                }
            }
        }
    }
    flush(
        &mut words,
        &mut current,
        &mut current_chars,
        &mut syllables,
        start,
        end,
        &mut timed,
    );
    words
}

fn is_latin_lang(lang: &str) -> bool {
    let lower = lang.to_ascii_lowercase();
    lower.contains("-latn") || lower.contains("_latn") || lower.ends_with("romaji")
}

/// Parses TTML clock time strings (`"123ms"`, `"4.5s"`, `"1:23.45"`, `"01:02:03.456"`).
pub fn parse_time(value: Option<&str>) -> Option<i64> {
    let raw = value?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(ms_str) = raw.strip_suffix("ms") {
        return ms_str.parse::<f64>().ok().map(|v| v as i64);
    }
    let stripped = raw.strip_suffix('s').unwrap_or(raw);
    let parts: Vec<&str> = stripped.split(':').collect();
    let seconds = match parts.as_slice() {
        [s] => s.parse::<f64>().ok()?,
        [m, s] => m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?,
        [h, m, s] => {
            h.parse::<f64>().ok()? * 3600.0
                + m.parse::<f64>().ok()? * 60.0
                + s.parse::<f64>().ok()?
        }
        _ => return None,
    };
    Some((seconds * 1_000.0) as i64)
}

/// Unified TTML parser combining `TtmlLyrics.kt` with metadata tags harvested from
/// `TtmlLyricsParser.kt` (`itunes:timing`, `<songwriter>`, `<translation>`, `<transliteration>`).
pub fn parse_document(ttml: &str) -> LyricsDocument {
    let Some(root) = parse_dom(ttml) else {
        return LyricsDocument::default();
    };
    let declared_timing = root
        .attr("itunes:timing")
        .or_else(|| root.attr("timing"))
        .map(str::to_owned);

    let mut songwriter_nodes = Vec::new();
    root.find_all("songwriter", &mut songwriter_nodes);
    let songwriters: Vec<String> = songwriter_nodes
        .into_iter()
        .map(|n| n.text_content().trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();

    // Collect translations & romanizations keyed by owning `<p>` key (`itunes:key` / `for`).
    let mut translations: HashMap<String, String> = HashMap::new();
    let mut romanizations: HashMap<String, String> = HashMap::new();

    let mut translation_nodes = Vec::new();
    root.find_all("translation", &mut translation_nodes);
    for tnode in translation_nodes {
        let lang = tnode
            .attr("xml:lang")
            .or_else(|| tnode.attr("lang"))
            .unwrap_or("");
        let target = if is_latin_lang(lang) {
            &mut romanizations
        } else {
            &mut translations
        };
        let mut text_nodes = Vec::new();
        tnode.find_all("text", &mut text_nodes);
        for item in text_nodes {
            if let Some(key) = item.attr("for").or_else(|| item.attr("itunes:key")) {
                let txt = item.text_content().trim().to_owned();
                if !txt.is_empty() {
                    target.entry(key.to_owned()).or_insert(txt);
                }
            }
        }
    }

    let mut translit_nodes = Vec::new();
    root.find_all("transliteration", &mut translit_nodes);
    for tnode in translit_nodes {
        let mut text_nodes = Vec::new();
        tnode.find_all("text", &mut text_nodes);
        for item in text_nodes {
            if let Some(key) = item.attr("for").or_else(|| item.attr("itunes:key")) {
                let txt = item.text_content().trim().to_owned();
                if !txt.is_empty() {
                    romanizations.entry(key.to_owned()).or_insert(txt);
                }
            }
        }
    }

    // Collect agent types for Start/End alignment.
    let mut agent_nodes = Vec::new();
    root.find_all("agent", &mut agent_nodes);
    let mut agent_types: HashMap<String, String> = HashMap::new();
    for agent in agent_nodes {
        if let (Some(id), Some(kind)) = (agent.attr("xml:id"), agent.attr("type")) {
            if !id.is_empty() && !kind.is_empty() {
                agent_types.insert(id.to_owned(), kind.to_owned());
            }
        }
    }

    // Parse sung `<p>` paragraphs.
    let mut paragraphs = Vec::new();
    root.find_all("p", &mut paragraphs);
    let mut sung: Vec<(LyricLine, Option<String>)> = Vec::with_capacity(paragraphs.len());
    for p in paragraphs {
        let mut pieces = Vec::new();
        let mut backing_pieces = Vec::new();
        collect_pieces(p, &mut pieces, &mut backing_pieces, false);
        let words = merge_into_words(&pieces);
        let backing_words = merge_into_words(&backing_pieces);
        let background = (!backing_words.is_empty()).then(|| {
            let start = backing_words[0].start_ms;
            let text = backing_words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            Box::new(LyricLine {
                time_ms: start,
                text,
                words: backing_words,
                sung_until_ms: None,
                background: None,
                alignment: LyricAlignment::Start,
                translation: None,
                romanization: None,
            })
        });

        let key = p.attr("itunes:key").or_else(|| p.attr("xml:id"));
        let translation = key.and_then(|k| translations.get(k).cloned());
        let romanization = key.and_then(|k| romanizations.get(k).cloned());

        let line = if words.is_empty() {
            let text = p.text_content().trim().to_owned();
            let Some(begin) = parse_time(p.attr("begin")) else {
                continue;
            };
            if text.is_empty() {
                continue;
            }
            let end = parse_time(p.attr("end")).filter(|&e| e > begin);
            LyricLine {
                time_ms: begin,
                text,
                words: Vec::new(),
                sung_until_ms: end,
                background: None,
                alignment: LyricAlignment::Start,
                translation,
                romanization,
            }
        } else {
            let begin = parse_time(p.attr("begin")).unwrap_or(words[0].start_ms);
            let text = words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            LyricLine {
                time_ms: begin.min(words[0].start_ms),
                text,
                words,
                sung_until_ms: None,
                background,
                alignment: LyricAlignment::Start,
                translation,
                romanization,
            }
        };
        let agent = p
            .attr("ttm:agent")
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        sung.push((line, agent));
    }

    sung.sort_by_key(|(line, _)| line.time_ms);
    let singers: Vec<Option<&str>> = sung.iter().map(|(_, a)| a.as_deref()).collect();
    let sides = line_alignments(&singers, &agent_types);
    let aligned: Vec<LyricLine> = sung
        .into_iter()
        .zip(sides)
        .map(|((mut line, _), side)| {
            line.alignment = side;
            line
        })
        .collect();

    LyricsDocument {
        lines: with_instrumental_gaps(aligned),
        songwriters,
        declared_timing,
    }
}

pub fn parse(ttml: &str) -> Vec<LyricLine> {
    parse_document(ttml).lines
}
