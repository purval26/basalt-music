use std::sync::RwLock;

use serde::{Deserialize, Serialize};

/// Live audio stream & decoder telemetry snapshot (mirrors Android `NerdStats.Snapshot`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NerdStatsSnapshot {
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
    pub playback_label: String,
}

impl NerdStatsSnapshot {
    pub fn classify(mut self) -> Self {
        let mime = self.mime_type.as_deref().unwrap_or("").to_ascii_lowercase();
        let codec = self.codec.as_deref().unwrap_or("").to_ascii_lowercase();
        self.is_dolby_atmos = is_dolby_atmos_mime(&mime) || codec.contains("ec-3") || codec.contains("eac3");
        self.is_lossless = !self.is_dolby_atmos
            && (is_lossless_mime(&mime) || codec.contains("flac") || codec.contains("alac") || codec.contains("pcm"));
        self.is_hi_res = self.is_lossless
            && (self.bit_depth.unwrap_or(0) > 16 || self.sample_rate_hz.unwrap_or(0) > 48_000);

        if self.pcm_data_rate_kbps.is_none() {
            if let (Some(sr), Some(ch), Some(bits)) = (self.sample_rate_hz, self.channels, self.bit_depth) {
                if sr > 0 && ch > 0 && bits > 0 {
                    self.pcm_data_rate_kbps = Some((sr as u64 * ch as u64 * bits as u64 / 1000) as u32);
                }
            }
        }

        self.quality_badge = if self.is_dolby_atmos {
            "Dolby Atmos".to_owned()
        } else if self.is_hi_res {
            "Hi-Res Lossless".to_owned()
        } else if self.is_lossless {
            "Lossless".to_owned()
        } else if self.bitrate_kbps.unwrap_or(0) >= 256 {
            "High Quality".to_owned()
        } else if self.bitrate_kbps.unwrap_or(0) >= 96 {
            "Medium Quality".to_owned()
        } else if self.mime_type.is_some() || self.source_name.is_some() {
            "Standard".to_owned()
        } else {
            "Idle".to_owned()
        };
        self
    }
}

/// Thread-safe holder for the active track's NerdStats snapshot.
#[derive(Default)]
pub struct NerdStatsState {
    current: RwLock<NerdStatsSnapshot>,
}

impl NerdStatsState {
    pub fn record(&self, snap: NerdStatsSnapshot) {
        if let Ok(mut g) = self.current.write() {
            *g = snap.classify();
        }
    }

    pub fn update_decoded_format(&self, sample_rate_hz: u32, channels: u16, bit_depth: u16, decoder_name: &str) {
        if let Ok(mut g) = self.current.write() {
            let mut next = g.clone();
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
            *g = next.classify();
        }
    }

    pub fn current(&self) -> NerdStatsSnapshot {
        self.current
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

fn is_lossless_mime(mime: &str) -> bool {
    mime.contains("flac") || mime.contains("alac") || mime.contains("wav") || mime.contains("pcm")
}

fn is_dolby_atmos_mime(mime: &str) -> bool {
    mime.contains("eac3-joc") || mime.contains("eac3") || mime.contains("ac4") || mime.contains("true-hd")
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
}
