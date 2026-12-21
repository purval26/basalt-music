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
    /// Approximate integrated loudness in dBFS/LUFS from real DSP analysis.
    #[serde(default)]
    pub integrated_lufs: Option<f64>,
    /// Linear loudness normalization gain targeting -14 LUFS (clamped 0.25..=4.0).
    #[serde(default)]
    pub normalization_gain: Option<f32>,
}

impl TrackAnalysis {
    pub fn is_usable(&self) -> bool {
        (self.status.is_empty() || self.status == ANALYSIS_STATUS_READY) && self.bpm > 0.0
    }

    pub fn effective_normalization_gain(&self) -> f32 {
        self.normalization_gain
            .filter(|g| g.is_finite() && *g > 0.0)
            .map(|g| g.clamp(0.25, 4.0))
            .unwrap_or(1.0)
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

fn java_string_hash_code(s: &str) -> i32 {
    let mut h: i32 = 0;
    for unit in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(unit as i32);
    }
    h
}

/// Deterministic heuristic track analysis mirroring `core/playback/TrackAnalyzer.kt::synthesizeAnalysis`.
/// Keeps `beat_confidence = 0.45` (below `MIN_BEATMATCH_CONFIDENCE`) to avoid fake tempo-warping.
pub fn synthesize_analysis(track_id: &str, duration_ms: i64) -> TrackAnalysis {
    let duration_sec = (duration_ms.max(0) as f64) / 1_000.0;
    if track_id.trim().is_empty() || duration_sec <= 0.0 {
        return TrackAnalysis {
            track_id: track_id.to_owned(),
            ..TrackAnalysis::default()
        };
    }

    let hash = java_string_hash_code(track_id).unsigned_abs() as usize;
    let bpm = 85.0 + (hash % 61) as f64;
    let beat_interval = 60.0 / bpm;

    let mut downbeats = Vec::new();
    let mut beat_t = 0.5_f64;
    while beat_t < duration_sec - 1.0 {
        downbeats.push(beat_t);
        beat_t += 4.0 * beat_interval;
    }
    let phrase_boundaries: Vec<f64> = downbeats
        .iter()
        .enumerate()
        .filter(|(idx, _)| idx % 8 == 0)
        .map(|(_, &t)| t)
        .collect();

    let pickup = 0.45_f64;
    let content_end = (duration_sec - 1.5).max(0.0);
    let mix_in = pickup;
    let mix_out = if downbeats.len() > 8 {
        downbeats[downbeats.len() - 4]
    } else {
        content_end
    };

    const KEYS: [&str; 12] = [
        "C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B",
    ];
    let mut key = KEYS[(hash / 61) % KEYS.len()].to_owned();
    if hash % 2 == 0 {
        key.push_str(" m");
    }

    let mut energy_curve = Vec::new();
    let mut low_energy_curve = Vec::new();
    let mut vocal_activity_mask = Vec::new();
    let step = 0.5_f64;
    let mut t = 0.0_f64;
    while t <= duration_sec {
        let intro_fade = (t / 12.0).clamp(0.1, 1.0);
        let outro_fade = ((duration_sec - t) / 12.0).clamp(0.1, 1.0);
        let s = (2.0 * std::f64::consts::PI * t / 16.0).sin();
        let base_energy = intro_fade * outro_fade * (0.4 + 0.6 * s * s);
        let c = (2.0 * std::f64::consts::PI * t / 8.0).cos();
        let low_energy = base_energy * (0.5 + 0.5 * c * c);
        energy_curve.push(EnergySample {
            time: t,
            energy: base_energy,
        });
        low_energy_curve.push(EnergySample {
            time: t,
            energy: low_energy,
        });
        let is_vocal =
            duration_sec > 30.0 && t >= 15.0 && t <= (duration_sec - 15.0) && (t % 16.0 < 10.0);
        vocal_activity_mask.push(if is_vocal { 0.75 } else { 0.2 });
        t += step;
    }

    TrackAnalysis {
        status: ANALYSIS_STATUS_READY.to_owned(),
        track_id: track_id.to_owned(),
        duration: duration_sec,
        bpm,
        beat_interval,
        beat_confidence: 0.45,
        downbeats,
        phrase_boundaries,
        first_beat: 0.5,
        key,
        key_confidence: 0.0,
        audible_start_time: Some(pickup),
        pickup_time: Some(pickup),
        intro_end_time: 0.0,
        content_end_time: content_end,
        outro_start_time: 0.0,
        mix_in_time: mix_in,
        mix_out_time: mix_out,
        mix_in_candidates: vec![MixCandidate {
            time: pickup,
            score: 0.85,
            kind: "pickup".to_owned(),
        }],
        mix_out_candidates: vec![
            MixCandidate {
                time: mix_out,
                score: 0.9,
                kind: "outro_start".to_owned(),
            },
            MixCandidate {
                time: content_end,
                score: 0.75,
                kind: "content_end".to_owned(),
            },
        ],
        energy_curve,
        low_energy_curve,
        vocal_activity_mask,
        vocal_probability: 0.7,
        integrated_lufs: None,
        normalization_gain: None,
    }
}
