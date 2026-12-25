use std::collections::{HashMap, HashSet};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

/// Declared stream metadata before decoder inspection (mirrors Android `StreamFormat`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimedStreamFormat {
    pub codec: Option<String>,
    pub kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u16>,
    pub bit_depth: Option<u16>,
    pub is_lossless: bool,
    pub is_dolby_atmos: bool,
}

/// Live audio stream & decoder telemetry snapshot (mirrors Android `NerdStats.Snapshot`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NerdStatsSnapshot {
    pub media_id: Option<String>,
    pub source_name: Option<String>,
    pub mime_type: Option<String>,
    pub container: Option<String>,
    pub codec: Option<String>,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u16>,
    pub bit_depth: Option<u16>,
    pub pcm_data_rate_kbps: Option<u32>,
    pub decoder_name: Option<String>,
    pub quality_badge: String,
    pub is_lossless: bool,
    pub is_hi_res: bool,
    pub is_dolby_atmos: bool,
    pub racing_lossless: bool,
    pub claimed: Option<ClaimedStreamFormat>,
    pub playback_label: String,
}

impl NerdStatsSnapshot {
    pub fn classify(mut self) -> Self {
        let mime = self.mime_type.as_deref().unwrap_or("").to_ascii_lowercase();
        let codec = self.codec.as_deref().unwrap_or("").to_ascii_lowercase();

        let demuxed_is_atmos = is_dolby_atmos_mime(&mime) || is_dolby_atmos_mime(&codec);
        let demuxed_is_lossless = is_lossless_mime(&mime) || is_lossless_mime(&codec);
        let demuxed_is_lossy =
            !demuxed_is_lossless && (is_known_lossy_mime(&mime) || is_known_lossy_mime(&codec));

        // Reconcile demuxed container/codec facts against claimed metadata (mirrors Android NerdStats.kt).
        if let Some(claimed) = self.claimed.as_mut() {
            if claimed.is_lossless && demuxed_is_lossy {
                claimed.is_lossless = false;
                claimed.bit_depth = None;
                if let Some(ref c) = self.codec {
                    if !c.is_empty() {
                        claimed.codec = Some(c.clone());
                    }
                }
                if self.bitrate_kbps.is_some() {
                    claimed.kbps = self.bitrate_kbps;
                }
                if self.sample_rate_hz.is_some() {
                    claimed.sample_rate_hz = self.sample_rate_hz;
                }
            } else if demuxed_is_lossless && !claimed.is_lossless {
                claimed.is_lossless = true;
                if let Some(ref c) = self.codec {
                    if !c.is_empty() {
                        claimed.codec = Some(c.clone());
                    }
                }
                if self.bit_depth.is_some() {
                    claimed.bit_depth = self.bit_depth;
                }
                if self.sample_rate_hz.is_some() {
                    claimed.sample_rate_hz = self.sample_rate_hz;
                }
                if self.channels.is_some() {
                    claimed.channels = self.channels;
                }
            }
        }

        let claimed = self.claimed.as_ref();

        self.is_dolby_atmos =
            demuxed_is_atmos || claimed.is_some_and(|c| c.is_dolby_atmos);

        self.is_lossless = if demuxed_is_lossless {
            true
        } else if demuxed_is_lossy || self.is_dolby_atmos {
            false
        } else {
            claimed.is_some_and(|c| c.is_lossless)
        };

        let resolved_bit_depth = self.bit_depth.or_else(|| claimed.and_then(|c| c.bit_depth));
        let resolved_sample_rate = self
            .sample_rate_hz
            .or_else(|| claimed.and_then(|c| c.sample_rate_hz));
        self.is_hi_res = self.is_lossless
            && (resolved_bit_depth.unwrap_or(0) > 16 || resolved_sample_rate.unwrap_or(0) > 48_000);

        if self.pcm_data_rate_kbps.is_none() {
            if let (Some(sr), Some(ch), Some(bits)) = (
                resolved_sample_rate,
                self.channels.or_else(|| claimed.and_then(|c| c.channels)),
                resolved_bit_depth,
            ) {
                if sr > 0 && ch > 0 && bits > 0 {
                    self.pcm_data_rate_kbps =
                        Some((sr as u64 * ch as u64 * bits as u64 / 1000) as u32);
                }
            }
        }

        let effective_kbps = self
            .bitrate_kbps
            .or_else(|| claimed.and_then(|c| c.kbps))
            .unwrap_or(0);

        self.quality_badge = if self.is_dolby_atmos {
            "Dolby Atmos".to_owned()
        } else if self.is_hi_res {
            "Hi-Res Lossless".to_owned()
        } else if self.is_lossless {
            "Lossless".to_owned()
        } else if effective_kbps >= 256 {
            "High Quality".to_owned()
        } else if effective_kbps >= 96 {
            "Medium Quality".to_owned()
        } else if self.mime_type.is_some() || self.source_name.is_some() {
            "Standard".to_owned()
        } else {
            "Idle".to_owned()
        };
        self
    }
}

#[derive(Clone, Copy, Debug)]
struct DecodedAudioMeta {
    sample_rate_hz: u32,
    channels: u16,
    bit_depth: u16,
}

struct NerdStatsInner {
    active_media_id: Option<String>,
    current: NerdStatsSnapshot,
    last_known: Option<NerdStatsSnapshot>,
    playback_state_label: String,
    recorded_sources: HashMap<String, String>,
    declared_formats: HashMap<String, ClaimedStreamFormat>,
    recorded_decoders: HashMap<String, String>,
    recorded_audio_meta: HashMap<String, DecodedAudioMeta>,
    racing_lossless: HashSet<String>,
}

impl Default for NerdStatsInner {
    fn default() -> Self {
        Self {
            active_media_id: None,
            current: NerdStatsSnapshot::default(),
            last_known: None,
            playback_state_label: "Idle / No track active".to_owned(),
            recorded_sources: HashMap::new(),
            declared_formats: HashMap::new(),
            recorded_decoders: HashMap::new(),
            recorded_audio_meta: HashMap::new(),
            racing_lossless: HashSet::new(),
        }
    }
}

/// Thread-safe holder for active & per-track NerdStats (mirrors Android `NerdStats` object).
#[derive(Default)]
pub struct NerdStatsState {
    inner: RwLock<NerdStatsInner>,
}

impl NerdStatsState {
    pub fn record_playback_state(&self, state: &str) {
        let trimmed = state.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Ok(mut g) = self.inner.write() {
            g.playback_state_label = trimmed.to_owned();
        }
    }

    pub fn current_playback_state(&self) -> String {
        self.inner
            .read()
            .map(|g| g.playback_state_label.clone())
            .unwrap_or_else(|_| "Idle / No track active".to_owned())
    }

    pub fn active_media_id(&self) -> Option<String> {
        self.inner
            .read()
            .ok()
            .and_then(|g| g.active_media_id.clone())
    }

    /// Sets the currently active playing track ID. Switching tracks restores
    /// previously recorded metadata for `media_id` without letting standby or
    /// prewarmed tracks pollute the active snapshot.
    pub fn set_active_media_id(&self, media_id: Option<&str>) {
        let normalized = media_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if let Ok(mut g) = self.inner.write() {
            let previous = g.active_media_id.clone();
            g.active_media_id = normalized.clone();
            match normalized {
                None => {
                    g.current = NerdStatsSnapshot::default().classify();
                }
                Some(ref id) if previous.as_deref() != Some(id.as_str()) => {
                    if let Some(declared) = g.declared_formats.get(id).cloned() {
                        let source = g
                            .recorded_sources
                            .get(id)
                            .cloned()
                            .unwrap_or_else(|| "Stream".to_owned());
                        let decoder = g.recorded_decoders.get(id).cloned();
                        let decoded_meta = g.recorded_audio_meta.get(id).copied();
                        let snap = NerdStatsSnapshot {
                            media_id: Some(id.clone()),
                            source_name: Some(source),
                            mime_type: declared.codec.clone(),
                            container: declared.codec.clone(),
                            codec: declared.codec.clone(),
                            bitrate_kbps: declared.kbps,
                            sample_rate_hz: declared
                                .sample_rate_hz
                                .or_else(|| decoded_meta.map(|m| m.sample_rate_hz)),
                            channels: declared
                                .channels
                                .or_else(|| decoded_meta.map(|m| m.channels)),
                            bit_depth: declared
                                .bit_depth
                                .or_else(|| decoded_meta.filter(|m| m.bit_depth > 0).map(|m| m.bit_depth)),
                            decoder_name: decoder,
                            racing_lossless: g.racing_lossless.contains(id),
                            claimed: Some(declared),
                            ..Default::default()
                        }
                        .classify();
                        g.last_known = Some(snap.clone());
                        g.current = snap;
                    } else {
                        g.current = NerdStatsSnapshot {
                            media_id: Some(id.clone()),
                            racing_lossless: g.racing_lossless.contains(id),
                            ..Default::default()
                        }
                        .classify();
                    }
                }
                Some(_) => {}
            }
        }
    }

    pub fn record(&self, mut snap: NerdStatsSnapshot) {
        if let Ok(mut g) = self.inner.write() {
            if let Some(id) = snap.media_id.clone() {
                if let Some(src) = snap.source_name.clone() {
                    g.recorded_sources.insert(id.clone(), src);
                }
                if let Some(dec) = snap.decoder_name.clone() {
                    g.recorded_decoders.insert(id.clone(), dec);
                }
                if let Some(claimed) = snap.claimed.clone() {
                    g.declared_formats.insert(id.clone(), claimed);
                }
                // Standby isolation: if another track is currently active, store
                // metadata per-track above without polluting the active snapshot.
                if let Some(ref active) = g.active_media_id {
                    if active != &id {
                        return;
                    }
                } else {
                    g.active_media_id = Some(id.clone());
                }
                let same_format = snap.claimed.is_some() && g.current.claimed == snap.claimed;
                if same_format {
                    if snap.mime_type.is_none() {
                        snap.mime_type = g.current.mime_type.clone();
                    }
                    if snap.bitrate_kbps.is_none() {
                        snap.bitrate_kbps = g.current.bitrate_kbps;
                    }
                    if snap.sample_rate_hz.is_none() {
                        snap.sample_rate_hz = g.current.sample_rate_hz;
                    }
                    if snap.channels.is_none() {
                        snap.channels = g.current.channels;
                    }
                    if snap.bit_depth.is_none() {
                        snap.bit_depth = g.current.bit_depth;
                    }
                    if snap.decoder_name.is_none() {
                        snap.decoder_name = g.current.decoder_name.clone();
                    }
                }
                snap.racing_lossless = g.racing_lossless.contains(&id);
            } else if let Some(ref active) = g.active_media_id {
                snap.racing_lossless = g.racing_lossless.contains(active);
            }
            let classified = snap.classify();
            if let (Some(ref id), Some(ref reconciled)) = (&classified.media_id, &classified.claimed) {
                g.declared_formats.insert(id.clone(), reconciled.clone());
            }
            g.last_known = Some(classified.clone());
            g.current = classified;
        }
    }

    pub fn update_decoded_format(
        &self,
        sample_rate_hz: u32,
        channels: u16,
        bit_depth: u16,
        decoder_name: &str,
    ) {
        if let Ok(mut g) = self.inner.write() {
            let mut next = g.current.clone();
            if sample_rate_hz > 0 {
                next.sample_rate_hz = Some(sample_rate_hz);
            }
            if channels > 0 {
                next.channels = Some(channels);
            }
            if bit_depth > 0 {
                next.bit_depth = Some(bit_depth);
            }
            if !decoder_name.is_empty() {
                next.decoder_name = Some(decoder_name.to_owned());
            }
            let active_id = g.active_media_id.clone();
            if let Some(ref id) = active_id {
                if !decoder_name.is_empty() {
                    g.recorded_decoders
                        .insert(id.clone(), decoder_name.to_owned());
                }
                if sample_rate_hz > 0 && channels > 0 {
                    g.recorded_audio_meta.insert(
                        id.clone(),
                        DecodedAudioMeta {
                            sample_rate_hz,
                            channels,
                            bit_depth,
                        },
                    );
                }
                next.racing_lossless = g.racing_lossless.contains(id);
            }
            let classified = next.classify();
            if let (Some(ref id), Some(ref reconciled)) = (&active_id, &classified.claimed) {
                g.declared_formats.insert(id.clone(), reconciled.clone());
            }
            g.last_known = Some(classified.clone());
            g.current = classified;
        }
    }

    pub fn on_lossless_race_start(&self, media_id: &str) {
        if media_id.is_empty() {
            return;
        }
        if let Ok(mut g) = self.inner.write() {
            g.racing_lossless.insert(media_id.to_owned());
            if g.active_media_id.as_deref() == Some(media_id) || g.active_media_id.is_none() {
                g.current.racing_lossless = true;
            }
        }
    }

    pub fn on_lossless_race_end(&self, media_id: &str) {
        if media_id.is_empty() {
            return;
        }
        if let Ok(mut g) = self.inner.write() {
            g.racing_lossless.remove(media_id);
            if g.active_media_id.as_deref() == Some(media_id) || g.active_media_id.is_none() {
                g.current.racing_lossless = false;
            }
        }
    }

    pub fn clear(&self, media_id: Option<&str>, clear_history: bool) {
        if let Ok(mut g) = self.inner.write() {
            if let Some(id) = media_id {
                g.recorded_sources.remove(id);
                g.declared_formats.remove(id);
                g.recorded_decoders.remove(id);
                g.recorded_audio_meta.remove(id);
                g.racing_lossless.remove(id);
                if g.active_media_id.as_deref() == Some(id) {
                    g.current = NerdStatsSnapshot::default().classify();
                }
            } else {
                g.recorded_decoders.clear();
                g.recorded_audio_meta.clear();
                g.current = NerdStatsSnapshot::default().classify();
                g.active_media_id = None;
                if clear_history {
                    g.recorded_sources.clear();
                    g.declared_formats.clear();
                    g.last_known = None;
                    g.playback_state_label = "Idle / No track active".to_owned();
                }
            }
        }
    }

    pub fn current(&self) -> NerdStatsSnapshot {
        self.inner
            .read()
            .map(|g| {
                let mut snap = g.current.clone();
                if let Some(ref id) = g.active_media_id {
                    snap.racing_lossless = g.racing_lossless.contains(id);
                }
                snap
            })
            .unwrap_or_default()
    }

    pub fn last_known(&self) -> Option<NerdStatsSnapshot> {
        self.inner.read().ok().and_then(|g| g.last_known.clone())
    }
}

/// Word-boundary lossless MIME/codec matcher mirroring Android `NerdStats.LOSSLESS_TOKEN`.
pub fn is_lossless_mime(mime: &str) -> bool {
    const TOKENS: &[&str] = &[
        "flac",
        "x-flac",
        "alac",
        "wav",
        "x-wav",
        "wave",
        "aiff",
        "x-aiff",
        "aif",
        "pcm",
        "lpcm",
        "ape",
        "x-ape",
        "monkey",
        "monkeys",
        "wavpack",
        "x-wavpack",
        "wv",
        "dsd",
        "dsf",
        "dff",
        "mqa",
        "lossless",
    ];
    let lower = mime.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for token in TOKENS {
        let mut search_from = 0usize;
        while let Some(rel) = lower[search_from..].find(token) {
            let start = search_from + rel;
            let end = start + token.len();
            let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
            let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
            if left_ok && right_ok {
                return true;
            }
            search_from = start + 1;
        }
    }
    false
}

pub fn lossless_codec_from_extension(ext: &str) -> Option<&'static str> {
    let clean = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    match clean.as_str() {
        "flac" => Some("flac"),
        "alac" => Some("alac"),
        "wav" => Some("wav"),
        "aiff" | "aif" => Some("aiff"),
        "ape" => Some("ape"),
        "wv" => Some("wv"),
        "dsf" => Some("dsf"),
        "dff" => Some("dff"),
        _ => None,
    }
}

pub fn lossless_codec_from_uri(uri: &str) -> Option<&'static str> {
    let path = uri.split('?').next().unwrap_or(uri);
    let path = path.split('#').next().unwrap_or(path);
    let (_, ext) = path.rsplit_once('.')?;
    lossless_codec_from_extension(ext)
}

pub fn is_lossless_file_uri(uri: &str) -> bool {
    lossless_codec_from_uri(uri).is_some()
}

pub fn is_known_lossy_mime(mime: &str) -> bool {
    let lower = mime.to_ascii_lowercase();
    if is_lossless_mime(&lower) {
        return false;
    }
    lower.contains("opus")
        || lower.contains("mp4a")
        || lower.contains("aac")
        || lower.contains("mpeg")
        || lower.contains("mp3")
        || lower.contains("vorbis")
        || lower.contains("m4a")
        || ((lower.contains("eac3") || lower.contains("ec-3")) && !is_dolby_atmos_mime(&lower))
}

pub fn is_dolby_atmos_mime(mime: &str) -> bool {
    let lower = mime.to_ascii_lowercase();
    lower.contains("eac3-joc")
        || (lower.contains("eac3") && lower.contains("joc"))
        || lower.contains("ac4")
        || lower.contains("ac-4")
        || lower.contains("true-hd")
        || lower.contains("truehd")
        || lower.contains("atmos")
}

pub fn codec_label(mime: &str) -> Option<String> {
    let trimmed = mime.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let label = if lower.contains("flac") {
        "FLAC"
    } else if lower.contains("alac") {
        "ALAC"
    } else if lower.contains("aiff") || lower == "aif" {
        "AIFF"
    } else if lower.contains("wavpack") || lower == "wv" {
        "WavPack"
    } else if lower.contains("x-ape") || lower == "ape" || lower.contains("monkey") {
        "APE"
    } else if lower.contains("dsf") || lower.contains("dff") || lower.contains("dsd") {
        "DSD"
    } else if lower.contains("mqa") {
        "MQA"
    } else if lower.contains("lpcm") || lower.contains("pcm") {
        "PCM"
    } else if lower.contains("wav") || lower.contains("wave") {
        "WAV"
    } else if lower.contains("opus") {
        "Opus"
    } else if lower.contains("mp4a") || lower.contains("aac") {
        "AAC"
    } else if lower.contains("ac4") || lower.contains("ac-4") {
        "Dolby AC-4 (Atmos)"
    } else if lower.contains("true-hd") || lower.contains("truehd") {
        "Dolby TrueHD"
    } else if lower.contains("eac3-joc") {
        "E-AC-3 JOC (Atmos)"
    } else if lower.contains("eac3") {
        "E-AC-3"
    } else if lower.contains("ac3") || lower.contains("ac-3") {
        "Dolby Digital (AC-3)"
    } else if lower.contains("dts") {
        "DTS"
    } else if lower.contains("mp3") || lower.contains("mpeg") {
        "MP3"
    } else if lower.contains("vorbis") {
        "Vorbis"
    } else {
        return Some(
            trimmed
                .rsplit('/')
                .next()
                .unwrap_or(trimmed)
                .to_ascii_uppercase(),
        );
    };
    Some(label.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_hi_res_lossless_dolby_and_lossy_tiers() {
        let hi_res = NerdStatsSnapshot {
            mime_type: Some("audio/flac".to_owned()),
            sample_rate_hz: Some(96_000),
            channels: Some(2),
            bit_depth: Some(24),
            ..Default::default()
        }
        .classify();
        assert!(hi_res.is_lossless);
        assert!(hi_res.is_hi_res);
        assert_eq!(hi_res.quality_badge, "Hi-Res Lossless");
        assert_eq!(hi_res.pcm_data_rate_kbps, Some(4608));

        let atmos = NerdStatsSnapshot {
            mime_type: Some("audio/eac3-joc".to_owned()),
            ..Default::default()
        }
        .classify();
        assert!(atmos.is_dolby_atmos);
        assert!(!atmos.is_lossless);
        assert_eq!(atmos.quality_badge, "Dolby Atmos");

        let hq = NerdStatsSnapshot {
            mime_type: Some("audio/mp4".to_owned()),
            bitrate_kbps: Some(320),
            ..Default::default()
        }
        .classify();
        assert!(!hq.is_lossless);
        assert_eq!(hq.quality_badge, "High Quality");
    }

    #[test]
    fn state_updates_decoded_format_and_computes_pcm_rate() {
        let state = NerdStatsState::default();
        state.record(NerdStatsSnapshot {
            media_id: Some("track-1".to_owned()),
            source_name: Some("Monochrome".to_owned()),
            mime_type: Some("audio/flac".to_owned()),
            ..Default::default()
        });
        state.update_decoded_format(48_000, 2, 16, "Symphonia");
        let snap = state.current();
        assert_eq!(snap.source_name.as_deref(), Some("Monochrome"));
        assert_eq!(snap.decoder_name.as_deref(), Some("Symphonia"));
        assert_eq!(snap.quality_badge, "Lossless");
        assert_eq!(snap.pcm_data_rate_kbps, Some(1536));
    }

    #[test]
    fn tracks_racing_lossless_and_claimed_fallback() {
        let state = NerdStatsState::default();
        state.record(NerdStatsSnapshot {
            media_id: Some("track-2".to_owned()),
            source_name: Some("YouTube Music".to_owned()),
            claimed: Some(ClaimedStreamFormat {
                codec: Some("opus".to_owned()),
                kbps: Some(160),
                is_lossless: false,
                ..Default::default()
            }),
            ..Default::default()
        });
        state.on_lossless_race_start("track-2");
        assert!(state.current().racing_lossless);
        assert_eq!(state.current().quality_badge, "Medium Quality");

        state.on_lossless_race_end("track-2");
        assert!(!state.current().racing_lossless);
    }

    #[test]
    fn plain_eac3_is_not_dolby_atmos_and_demuxed_reconciles_claimed() {
        // Plain E-AC-3 (5.1 surround without JOC) must NOT be tagged as Dolby Atmos
        assert!(!is_dolby_atmos_mime("audio/eac3"));
        assert!(!is_dolby_atmos_mime("audio/ec-3"));
        assert!(is_dolby_atmos_mime("audio/eac3-joc"));
        assert!(is_dolby_atmos_mime("audio/eac3+joc"));
        assert!(is_dolby_atmos_mime("audio/ac-4"));
        assert!(is_dolby_atmos_mime("audio/truehd"));
        assert!(is_dolby_atmos_mime("audio/dolby-atmos"));

        let plain_eac3 = NerdStatsSnapshot {
            mime_type: Some("audio/eac3".to_owned()),
            codec: Some("ec-3".to_owned()),
            bitrate_kbps: Some(384),
            ..Default::default()
        }
        .classify();
        assert!(!plain_eac3.is_dolby_atmos);
        assert!(!plain_eac3.is_lossless);
        assert_eq!(plain_eac3.quality_badge, "High Quality");

        // Demuxed lossy overrides a falsely claimed lossless format
        let downgraded = NerdStatsSnapshot {
            mime_type: Some("audio/mp4a-latm".to_owned()),
            codec: Some("aac".to_owned()),
            bitrate_kbps: Some(256),
            sample_rate_hz: Some(44_100),
            claimed: Some(ClaimedStreamFormat {
                codec: Some("flac".to_owned()),
                kbps: Some(1411),
                bit_depth: Some(24),
                sample_rate_hz: Some(96_000),
                is_lossless: true,
                ..Default::default()
            }),
            ..Default::default()
        }
        .classify();
        assert!(!downgraded.is_lossless);
        assert_eq!(downgraded.quality_badge, "High Quality");
        let c = downgraded.claimed.as_ref().expect("claimed present");
        assert!(!c.is_lossless);
        assert_eq!(c.bit_depth, None);

        // Demuxed lossless upgrades a claimed lossy format
        let upgraded = NerdStatsSnapshot {
            mime_type: Some("audio/flac".to_owned()),
            codec: Some("flac".to_owned()),
            sample_rate_hz: Some(96_000),
            bit_depth: Some(24),
            channels: Some(2),
            claimed: Some(ClaimedStreamFormat {
                codec: Some("aac".to_owned()),
                kbps: Some(256),
                is_lossless: false,
                ..Default::default()
            }),
            ..Default::default()
        }
        .classify();
        assert!(upgraded.is_lossless);
        assert!(upgraded.is_hi_res);
        assert_eq!(upgraded.quality_badge, "Hi-Res Lossless");
        let c2 = upgraded.claimed.as_ref().expect("claimed present");
        assert!(c2.is_lossless);
        assert_eq!(c2.bit_depth, Some(24));
    }

    #[test]
    fn standby_isolation_prevents_prewarm_polluting_active_stats_and_restores_on_switch() {
        let state = NerdStatsState::default();
        state.set_active_media_id(Some("active-1"));
        state.record(NerdStatsSnapshot {
            media_id: Some("active-1".to_owned()),
            source_name: Some("YouTube Music".to_owned()),
            mime_type: Some("audio/webm".to_owned()),
            codec: Some("opus".to_owned()),
            bitrate_kbps: Some(160),
            ..Default::default()
        });
        assert_eq!(state.current().media_id.as_deref(), Some("active-1"));
        assert_eq!(state.current().quality_badge, "Medium Quality");

        // Standby/prewarmed track records metadata without polluting active current snapshot
        state.record(NerdStatsSnapshot {
            media_id: Some("standby-2".to_owned()),
            source_name: Some("Monochrome".to_owned()),
            mime_type: Some("audio/flac".to_owned()),
            codec: Some("flac".to_owned()),
            sample_rate_hz: Some(96_000),
            bit_depth: Some(24),
            channels: Some(2),
            claimed: Some(ClaimedStreamFormat {
                codec: Some("flac".to_owned()),
                sample_rate_hz: Some(96_000),
                bit_depth: Some(24),
                channels: Some(2),
                is_lossless: true,
                ..Default::default()
            }),
            ..Default::default()
        });
        assert_eq!(state.current().media_id.as_deref(), Some("active-1"));
        assert_eq!(state.current().quality_badge, "Medium Quality");

        // Switching active_media_id to standby-2 immediately restores its recorded metadata
        state.set_active_media_id(Some("standby-2"));
        let switched = state.current();
        assert_eq!(switched.media_id.as_deref(), Some("standby-2"));
        assert_eq!(switched.source_name.as_deref(), Some("Monochrome"));
        assert_eq!(switched.quality_badge, "Hi-Res Lossless");

        // Playback state tracking & clear
        state.record_playback_state("Playing");
        assert_eq!(state.current_playback_state(), "Playing");
        state.clear(Some("standby-2"), false);
        assert_eq!(state.current().quality_badge, "Idle");
        state.clear(None, true);
        assert!(state.last_known().is_none());
        assert_eq!(state.current_playback_state(), "Idle / No track active");
    }

    #[test]
    fn lossless_mime_word_boundaries_and_file_uri_helpers() {
        for mime in [
            "audio/flac",
            "audio/x-flac",
            "audio/alac",
            "audio/wav",
            "audio/x-aiff",
            "audio/aiff",
            "audio/aif",
            "audio/x-ape",
            "audio/ape",
            "audio/wavpack",
            "audio/x-wavpack",
            "wv",
            "audio/dsd",
            "audio/dsf",
            "audio/dff",
            "audio/mqa",
            "lossless",
        ] {
            assert!(is_lossless_mime(mime), "expected lossless: {mime}");
        }
        // Word-boundary check: must NOT match substrings inside unrelated words
        assert!(!is_lossless_mime("audio/escape"));
        assert!(!is_lossless_mime("audio/waver"));
        assert!(!is_lossless_mime("audio/aac"));

        assert!(is_lossless_file_uri("file:///music/song.aiff"));
        assert!(is_lossless_file_uri("file:///music/song.wv?v=1"));
        assert!(is_lossless_file_uri("file:///music/song.dsf"));
        assert!(!is_lossless_file_uri("file:///music/song.mp3"));
        assert_eq!(lossless_codec_from_extension(".aif"), Some("aiff"));
        assert_eq!(lossless_codec_from_uri("file:///music/track.ape#frag"), Some("ape"));
        assert_eq!(codec_label("audio/wavpack").as_deref(), Some("WavPack"));
        assert_eq!(codec_label("audio/dsf").as_deref(), Some("DSD"));
    }
}
