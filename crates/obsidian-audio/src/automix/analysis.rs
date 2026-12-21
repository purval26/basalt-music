use serde::{Deserialize, Serialize};

/// Status marker indicating an offline track analysis completed cleanly.
pub const ANALYSIS_STATUS_READY: &str = "ready";

/// Stored offline analysis for one track, in that track's own timeline seconds.
/// Mirrors `core/playback/TrackAnalysis.kt::TrackAnalysis`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackAnalysis {
    /// Blank means "no status was reported", which counts as ready.
    /// Any other value must equal `ANALYSIS_STATUS_READY`.
    pub status: String,
    /// Guards against a stale analysis being paired with the wrong track.
    pub track_id: String,
    pub duration: f64,

    pub bpm: f64,
    /// Seconds per beat. Preferred over `60.0 / bpm` when positive.
    pub beat_interval: f64,
    /// Beat grid confidence in `0.0..=1.0`. Metadata-only BPM merges in at `0.0`.
    pub beat_confidence: f64,
    pub downbeats: Vec<f64>,
    pub phrase_boundaries: Vec<f64>,
    pub first_beat: f64,

    pub key: String,
    pub key_confidence: f64,

    pub audible_start_time: Option<f64>,
    pub pickup_time: Option<f64>,
    pub intro_end_time: f64,
    pub content_end_time: f64,
    pub outro_start_time: f64,

    pub mix_in_time: f64,
    pub mix_out_time: f64,
    pub mix_in_candidates: Vec<MixCandidate>,
    pub mix_out_candidates: Vec<MixCandidate>,

    pub energy_curve: Vec<EnergySample>,
    /// Low-band energy curve, present only when band-split analysis ran.
    pub low_energy_curve: Vec<EnergySample>,
    /// Per-sample vocal activity aligned with `energy_curve`.
    pub vocal_activity_mask: Vec<f64>,
    /// Whole-track vocal likelihood (`0.0..=1.0`).
    pub vocal_probability: f64,
}

impl TrackAnalysis {
    pub fn is_usable(&self) -> bool {
        (self.status.is_empty() || self.status == ANALYSIS_STATUS_READY) && self.bpm > 0.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EnergySample {
    pub time: f64,
    pub energy: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MixCandidate {
    pub time: f64,
    pub score: f64,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RankedMixCandidate {
    pub time: f64,
    pub score: f64,
    pub kind: String,
    pub rank_score: f64,
    pub discarded_music_seconds: f64,
    pub measured: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MixOutAnchor {
    pub time: f64,
    pub kind: String,
    pub discarded_music_seconds: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitionPolicyVerdict {
    pub tier: TransitionTier,
    pub reasons: Vec<String>,
    pub beat_confidence: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TransitionTier {
    /// Both grids trusted and tempi within the transparent stretch window.
    Beatmatched,
    /// Beat-quantized anchors and EQ handoffs allowed; time-stretching disabled.
    DjAssisted,
    /// Evidence supports only an equal-power/filtered fade at the analyzed anchor.
    PlainCrossfade,
}
