use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use futures_util::stream::{FuturesUnordered, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::fetch::http::lyrics_get;
use crate::models::{line_alignments, with_instrumental_gaps, LyricAlignment, LyricLine, LyricWord};
use crate::runs::{words_from_runs, TimedRun};

const MIRRORS: &[&str] = &[
    "https://lyricsplus.prjktla.my.id",
    "https://lyricsplus.atomix.one",
    "https://lyricsplus.binimum.org",
    "https://lyricsplus.prjktla.workers.dev",
    "https://lyricsplus-seven.vercel.app",
    "https://lyrics-plus-backend.vercel.app",
];

static LAST_GOOD: LazyLock<Mutex<Option<&'static str>>> = LazyLock::new(|| Mutex::new(None));

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Response {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub lyrics: Option<Vec<Line>>,
    pub metadata: Option<Metadata>,
}

impl Response {
    pub fn agent_types(&self) -> HashMap<String, String> {
        let mut map = HashMap::new();
        if let Some(meta) = &self.metadata {
            if let Some(agents) = &meta.agents {
                for (id, agent) in agents {
                    if let Some(kind) = &agent.kind {
                        let key = agent.alias.as_deref().unwrap_or(id);
                        map.insert(key.to_string(), kind.clone());
                    }
                }
            }
        }
        map
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Metadata {
    pub agents: Option<HashMap<String, Agent>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Agent {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub alias: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Line {
    pub time: Option<i64>,
    pub duration: Option<i64>,
    pub text: Option<String>,
    #[serde(rename = "syllabus")]
    pub syllabus: Option<Vec<Syllable>>,
    pub element: Option<Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Syllable {
    pub time: Option<i64>,
    pub duration: Option<i64>,
    pub text: Option<String>,
}

/// Syllable-timed lyrics from the LyricsPlus multi-mirror race.
pub struct LyricsPlus;

impl LyricsPlus {
    pub async fn lyrics(
        title: &str,
        artist: &str,
        duration_ms: i64,
        album: Option<&str>,
        isrc: Option<&str>,
    ) -> Option<Vec<LyricLine>> {
        let last = LAST_GOOD.lock().ok().and_then(|g| *g);
        let mut hosts: Vec<&'static str> = Vec::with_capacity(MIRRORS.len());
        if let Some(good) = last {
            hosts.push(good);
            for &m in MIRRORS {
                if m != good {
                    hosts.push(m);
                }
            }
        } else {
            hosts.extend_from_slice(MIRRORS);
        }

        let mut pending = FuturesUnordered::new();
        for host in hosts {
            let title = title.to_string();
            let artist = artist.to_string();
            let album = album.map(str::to_string);
            let isrc = isrc.map(str::to_string);
            pending.push(async move {
                let res = fetch(
                    host,
                    &title,
                    &artist,
                    duration_ms,
                    album.as_deref(),
                    isrc.as_deref(),
                )
                .await;
                (host, res)
            });
        }

        while let Some((host, lines)) = pending.next().await {
            if let Some(found) = lines.filter(|l| !l.is_empty()) {
                if let Ok(mut guard) = LAST_GOOD.lock() {
                    *guard = Some(host);
                }
                return Some(found);
            }
        }
        None
    }

    pub fn parse(response: &Response) -> Vec<LyricLine> {
        let mut sung: Vec<(LyricLine, Option<&Value>)> = response
            .lyrics
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter_map(|line| {
                let start = line.time?;
                let words = merge_syllables(line.syllabus.as_deref().unwrap_or(&[]));
                let built = if !words.is_empty() {
                    let time_ms = start.min(words[0].start_ms);
                    let text = words
                        .iter()
                        .map(|w| w.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    LyricLine {
                        time_ms,
                        text,
                        words,
                        sung_until_ms: None,
                        background: None,
                        alignment: LyricAlignment::Start,
                        translation: None,
                        romanization: None,
                    }
                } else if let Some(text) = line.text.as_deref().filter(|t| !t.trim().is_empty()) {
                    let sung_until_ms = line.duration.filter(|&d| d > 0).map(|d| start + d);
                    LyricLine {
                        time_ms: start,
                        text: text.trim().to_string(),
                        words: Vec::new(),
                        sung_until_ms,
                        background: None,
                        alignment: LyricAlignment::Start,
                        translation: None,
                        romanization: None,
                    }
                } else {
                    return None;
                };
                Some((built, line.element.as_ref()))
            })
            .collect();

        sung.sort_by_key(|(line, _)| line.time_ms);

        let singers: Vec<Option<&str>> = sung
            .iter()
            .map(|(_, elem)| singer_of(*elem))
            .collect();
        let agent_types = response.agent_types();
        let sides = line_alignments(&singers, &agent_types);

        let aligned: Vec<LyricLine> = sung
            .into_iter()
            .enumerate()
            .map(|(i, (mut line, elem))| {
                line.alignment = if sides[i] == LyricAlignment::End || says_opposite(elem) {
                    LyricAlignment::End
                } else {
                    LyricAlignment::Start
                };
                line
            })
            .collect();

        with_instrumental_gaps(aligned)
    }
}

async fn fetch(
    host: &str,
    title: &str,
    artist: &str,
    duration_ms: i64,
    album: Option<&str>,
    isrc: Option<&str>,
) -> Option<Vec<LyricLine>> {
    let mut url = Url::parse(&format!("{host}/v2/lyrics/get")).ok()?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("title", title).append_pair("artist", artist);
        let seconds = duration_ms / 1000;
        if seconds > 0 {
            pairs.append_pair("duration", &seconds.to_string());
        }
        if let Some(alb) = album.filter(|a| !a.trim().is_empty()) {
            pairs.append_pair("album", alb);
        }
        if let Some(code) = isrc.filter(|c| !c.trim().is_empty()) {
            pairs.append_pair("isrc", code);
        }
    }
    let body = lyrics_get(url.as_str()).await?;
    let response: Response = serde_json::from_str(&body).ok()?;
    let lines = LyricsPlus::parse(&response);
    if lines.is_empty() {
        None
    } else {
        Some(lines)
    }
}

fn singer_of(element: Option<&Value>) -> Option<&str> {
    element?.as_object()?.get("singer")?.as_str()
}

fn says_opposite(element: Option<&Value>) -> bool {
    let Some(arr) = element.and_then(Value::as_array) else {
        return false;
    };
    arr.iter()
        .filter_map(Value::as_str)
        .any(|tag| tag == "opposite" || tag == "right")
}

fn merge_syllables(syllables: &[Syllable]) -> Vec<LyricWord> {
    let runs: Vec<TimedRun> = syllables
        .iter()
        .filter_map(|s| {
            let text = s.text.as_ref()?.clone();
            let time = s.time?;
            Some(TimedRun {
                start_ms: time,
                end_ms: time + s.duration.unwrap_or(0),
                raw: text,
            })
        })
        .collect();
    words_from_runs(&runs, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_syllables_agent_alignment_and_opposite_elements() {
        let json = r#"{
            "type": "Word",
            "metadata": {
                "agents": {
                    "v1": { "type": "person" },
                    "v2": { "type": "other", "alias": "guest" }
                }
            },
            "lyrics": [
                {
                    "time": 5000,
                    "duration": 1000,
                    "syllabus": [
                        { "time": 5000, "duration": 300, "text": "Hel" },
                        { "time": 5300, "duration": 300, "text": "lo " },
                        { "time": 5600, "duration": 400, "text": "world" }
                    ],
                    "element": { "singer": "v1" }
                },
                {
                    "time": 6500,
                    "duration": 800,
                    "text": "Reply line",
                    "element": ["opposite"]
                }
            ]
        }"#;
        let response: Response = serde_json::from_str(json).expect("valid LyricsPlus JSON");
        let lines = LyricsPlus::parse(&response);
        assert!(lines[0].is_gap());
        assert_eq!(lines[1].text, "Hello world");
        assert!(lines[1].is_word_synced());
        assert_eq!(lines[1].alignment, LyricAlignment::Start);
        assert_eq!(lines[2].text, "Reply line");
        assert_eq!(lines[2].alignment, LyricAlignment::End);
        assert_eq!(lines[2].sung_until_ms, Some(7300));
    }
}
