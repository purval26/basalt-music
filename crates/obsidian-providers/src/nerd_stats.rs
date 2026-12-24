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
#[allow(dead_code)]
struct DecodedAudioMeta {
    sample_rate_hz: u32,
    channels: u16,
    bit_depth: u16,
}

#[derive(Default)]
struct NerdStatsInner {
    active_media_id: Option<String>,
    current: NerdStatsSnapshot,
    last_known: Option<NerdStatsSnapshot>,
    recorded_sources: HashMap<String, String>,
    declared_formats: HashMap<String, ClaimedStreamFormat>,
    recorded_decoders: HashMap<String, String>,
    recorded_audio_meta: HashMap<String, DecodedAudioMeta>,
    racing_lossless: HashSet<String>,
}

/// Thread-safe holder for active & per-track NerdStats (mirrors Android `NerdStats` object).
#[derive(Default)]
pub struct NerdStatsState {
    inner: RwLock<NerdStatsInner>,
}

impl NerdStatsState {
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
                snap.racing_lossless = g.racing_lossless.contains(&id);
                g.active_media_id = Some(id);
            } else if let Some(ref active) = g.active_media_id {
                snap.racing_lossless = g.racing_lossless.contains(active);
            }
            let classified = snap.classify();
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
            if let Some(ref id) = g.active_media_id.clone() {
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

pub fn is_lossless_mime(mime: &str) -> bool {
    let lower = mime.to_ascii_lowercase();
    lower.contains("flac")
        || lower.contains("alac")
        || lower.contains("wav")
        || lower.contains("pcm")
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
}
