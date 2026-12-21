use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::mixer::TransitionStyle as EngineTransitionStyle;

use super::{
    analysis::{
        EnergySample, MixOutAnchor, TrackAnalysis, TransitionTier, ANALYSIS_STATUS_READY,
    },
    policy::{
        align_tempo_octave, assess_transition_tier, audible_start_of, clamp, is_vocal_clash,
        nearest_value, or_zero, or_zero_opt, rank_mix_in_candidates, rank_mix_out_candidates,
        resolve_mix_out_anchor, simultaneous_vocal_fraction, speed_up_between,
        vocal_activity_between, MAX_DISCARDED_MUSIC_SECONDS, MAX_SPEED_UP,
        MIN_BEATMATCH_CONFIDENCE, MIN_DJ_CONFIDENCE, VOCAL_ACTIVE_THRESHOLD,
        VOCAL_CLASH_TOLERANCE,
    },
};

const AUTO_TRANSITION_MAX_BEATS: f64 = 16.0;
const AUTO_MIN_SECONDS: f64 = 4.0;
const AUTO_FAST_TRACK_MIN_SECONDS: f64 = 6.0;
const AUTO_TRANSITION_MAX_SECONDS: f64 = 12.0;
const AUTO_FALLBACK_SECONDS: f64 = 8.0;
const MIN_SMART_DURATION_SECONDS: f64 = 45.0;
const MIN_INCOMING_CLEARANCE_SECONDS: f64 = 5.0;
const MIN_FADE_BEATS: i32 = 4;
const MAX_FADE_BEATS: i32 = 16;
const MAX_OVERLAP_SECONDS: f64 = 16.0;
pub const ARRANGEMENT_OVERLAP_BEATS: i32 = 8;
pub const HANDOFF_FRACTION: f64 = 0.5;
pub const BED_POSITION: f64 = 0.5;
const DEFAULT_BASS_SWAP_FRACTION: f64 = 0.7;
const MAX_BASS_SWAP_FRACTION: f64 = 0.85;
const MIN_BASS_STRUCTURE_SCORE: f64 = 0.25;
const BASS_SWAP_MAX_SECONDS: f64 = 6.0;
pub const FILTER_SWEEP: f64 = 1.0;
const MIN_CLEARANCE_SECONDS: f64 = 5.0;
pub const MAX_INCOMING_SKIP_FRACTION: f64 = 0.25;

const VOCAL_CONFLICT_PROBABILITY: f64 = 0.62;
const MAX_ADVANCED_BEATS: i32 = 32;
const CALM_MAX_SECONDS: f64 = 16.0;
const ENERGY_WINDOW_BEATS: f64 = 8.0;
const CALM_ENERGY: f64 = 0.7;
const VOCAL_REROUTE_OVERLAP: f64 = 0.3;
const VOCAL_SAFE_FALLBACK_THRESHOLD: f64 = 0.18;
const VOCAL_MASK_MISSING_PROTECTION: f64 = 0.55;
const VOCAL_REROUTE_GAIN: f64 = 0.5;
const MAX_REROUTE_CANDIDATES: usize = 3;

pub const ECHO_REPEATS: i32 = 5;
pub const FILTER_ECHO_AT: f64 = 0.5;
pub const MAX_ECHO_SECONDS: f64 = 1.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CrossfadeMode {
    #[default]
    Standard,
    Smart,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitionTrackInfo {
    pub id: String,
    pub duration_ms: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PlannedTransitionStyle {
    #[default]
    EqualPower,
    Gapless,
    DjBlend,
    DjFilter,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FilterTransitionVariant {
    #[default]
    Sweep,
    BassHandoff,
    /// Disabled in planner selection because delay loops repeat outgoing lyrics/tails.
    EchoRide,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitionPlan {
    pub should_start: bool,
    pub marker_visible: bool,
    pub blocked: bool,
    pub reason: String,
    pub transition_start: f64,
    pub transition_end: f64,
    pub fade_seconds: f64,
    pub transition_style: PlannedTransitionStyle,
    pub incoming_cue_time: f64,
    pub incoming_handoff_time: f64,
    pub incoming_playback_rate: f64,
    pub outgoing_playback_rate: f64,
    pub handoff_start_seconds: f64,
    pub handoff_duration: f64,
    pub pickup_seconds: f64,
    pub transition_beats: i32,
    pub bass_swap: bool,
    pub handoff_fraction: f64,
    pub bed_position: f64,
    pub bass_swap_fraction: f64,
    pub filter_sweep: f64,
    pub filter_variant: FilterTransitionVariant,
    pub vocal_overlap: f64,
    pub outgoing_bpm: f64,
    pub incoming_bpm: f64,
    pub beat_seconds: f64,
    pub phase_lock: bool,
    pub echo_seconds: f64,
    pub policy_reasons: Vec<String>,
}

impl Default for TransitionPlan {
    fn default() -> Self {
        Self {
            should_start: false,
            marker_visible: false,
            blocked: false,
            reason: String::new(),
            transition_start: 0.0,
            transition_end: 0.0,
            fade_seconds: 0.0,
            transition_style: PlannedTransitionStyle::EqualPower,
            incoming_cue_time: 0.0,
            incoming_handoff_time: 0.0,
            incoming_playback_rate: 1.0,
            outgoing_playback_rate: 1.0,
            handoff_start_seconds: 0.0,
            handoff_duration: 0.0,
            pickup_seconds: 0.0,
            transition_beats: 0,
            bass_swap: false,
            handoff_fraction: HANDOFF_FRACTION,
            bed_position: BED_POSITION,
            bass_swap_fraction: DEFAULT_BASS_SWAP_FRACTION,
            filter_sweep: 0.0,
            filter_variant: FilterTransitionVariant::Sweep,
            vocal_overlap: 0.0,
            outgoing_bpm: 0.0,
            incoming_bpm: 0.0,
            beat_seconds: 0.0,
            phase_lock: false,
            echo_seconds: 0.0,
            policy_reasons: Vec::new(),
        }
    }
}

impl TransitionPlan {
    pub fn fade_ms(&self) -> i64 {
        (self.fade_seconds * 1000.0).round() as i64
    }

    /// Maps the planned transition to the desktop audio engine's DSP style.
    /// Never emits `DjEchoRide` (matches Android's echo-repeat disablement).
    pub fn to_engine_style(&self) -> EngineTransitionStyle {
        match self.transition_style {
            PlannedTransitionStyle::Gapless => EngineTransitionStyle::Gapless,
            PlannedTransitionStyle::EqualPower => EngineTransitionStyle::EqualPower,
            PlannedTransitionStyle::DjBlend => EngineTransitionStyle::DjBassHandoff,
            PlannedTransitionStyle::DjFilter => match self.filter_variant {
                FilterTransitionVariant::Sweep => EngineTransitionStyle::DjSweep,
                FilterTransitionVariant::BassHandoff | FilterTransitionVariant::EchoRide => {
                    EngineTransitionStyle::DjBassHandoff
                }
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum WsolaPlanResult {
    Refused {
        reason: String,
    },
    Planned {
        tier: TransitionTier,
        beat_confidence: f64,
        mix_out_type: String,
        vocal_clash: bool,
        transition_start: f64,
        transition_end: f64,
        overlap_seconds: f64,
        beats: i32,
        fade_beats: i32,
        handoff_fraction: f64,
        bed_position: f64,
        bass_swap_fraction: f64,
        filter_sweep: f64,
        outgoing_bpm: f64,
        incoming_bpm: f64,
        stretch_ratio: f64,
        incoming_cue_time: f64,
        incoming_drop_time: f64,
        incoming_handoff_time: f64,
        incoming_resume_time: f64,
    },
}

#[derive(Clone, Debug)]
pub struct PlanRequest<'a> {
    pub analysis: &'a TrackAnalysis,
    pub next_analysis: &'a TrackAnalysis,
    pub current_track: Option<&'a TransitionTrackInfo>,
    pub next_track: Option<&'a TransitionTrackInfo>,
    pub current_time: f64,
    pub duration: f64,
    pub fade_seconds: f64,
    pub min_fade_seconds: f64,
    pub mode: CrossfadeMode,
    pub album_sequential: bool,
    pub advanced: bool,
}

fn blocked(reason: &str, transition_start: f64, transition_end: f64) -> TransitionPlan {
    TransitionPlan {
        blocked: true,
        reason: reason.to_owned(),
        transition_start,
        transition_end,
        ..TransitionPlan::default()
    }
}

fn track_duration_seconds(track: Option<&TransitionTrackInfo>) -> f64 {
    match track {
        Some(t) if t.duration_ms > 0 => t.duration_ms as f64 / 1000.0,
        _ => 0.0,
    }
}

fn item_text(track: Option<&TransitionTrackInfo>) -> String {
    let Some(t) = track else {
        return String::new();
    };
    [t.title.as_str(), t.artist.as_str(), t.album.as_str()]
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn contains_blocked_text(text: &str) -> bool {
    const BLOCKED_WORDS: &[&str] = &[
        "podcast",
        "episode",
        "audiobook",
        "live",
        "concert",
        "performance",
    ];
    text.split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .any(|word| {
            let lower = word.to_ascii_lowercase();
            BLOCKED_WORDS.contains(&lower.as_str())
        })
}

fn filter_variant_for(
    current: Option<&TransitionTrackInfo>,
    next: Option<&TransitionTrackInfo>,
) -> FilterTransitionVariant {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    let key = format!(
        "{}\0{}",
        current.map(|t| t.id.as_str()).unwrap_or(""),
        next.map(|t| t.id.as_str()).unwrap_or("")
    );
    for ch in key.encode_utf16() {
        hash = (hash ^ u64::from(ch)).wrapping_mul(0x100_0000_01B3);
    }
    // Never pick ECHO_RIDE: its 0.5-1.0s delay loop repeats the outgoing track's last lyrics/tail.
    if hash % 2 == 0 {
        FilterTransitionVariant::Sweep
    } else {
        FilterTransitionVariant::BassHandoff
    }
}

fn same_album(
    left: Option<&TransitionTrackInfo>,
    right: Option<&TransitionTrackInfo>,
) -> bool {
    let (Some(l), Some(r)) = (left, right) else {
        return false;
    };
    if !l.album_id.trim().is_empty() && l.album_id == r.album_id {
        return true;
    }
    !l.album.trim().is_empty() && l.album == r.album && l.artist == r.artist
}

fn normalized_tempo_ratio(current_bpm: f64, next_bpm: f64) -> f64 {
    if current_bpm <= 0.0 || next_bpm <= 0.0 {
        return 1.0;
    }
    let mut ratio = next_bpm / current_bpm;
    while ratio > 1.5 {
        ratio /= 2.0;
    }
    while ratio < 0.67 {
        ratio *= 2.0;
    }
    ratio
}

fn key_index(note: &str) -> Option<i32> {
    match note {
        "C" => Some(0),
        "C♯" | "D♭" | "C#" | "Db" => Some(1),
        "D" => Some(2),
        "D♯" | "E♭" | "D#" | "Eb" => Some(3),
        "E" => Some(4),
        "F" => Some(5),
        "F♯" | "G♭" | "F#" | "Gb" => Some(6),
        "G" => Some(7),
        "G♯" | "A♭" | "G#" | "Ab" => Some(8),
        "A" => Some(9),
        "A♯" | "B♭" | "A#" | "Bb" => Some(10),
        "B" => Some(11),
        _ => None,
    }
}

fn split_key(key: &str) -> (Option<i32>, Option<&str>) {
    let mut parts = key.trim().split(' ');
    let note = parts.next().and_then(key_index);
    let mode = parts.next();
    (note, mode)
}

fn key_distance(left: &str, right: &str) -> Option<i32> {
    let (li, lm) = split_key(left);
    let (ri, rm) = split_key(right);
    let (li, ri) = (li?, ri?);
    let pitch_distance = ((li - ri + 12) % 12).min((ri - li + 12) % 12);
    let mode_penalty = match (lm, rm) {
        (Some(a), Some(b)) if a != b => 1,
        _ => 0,
    };
    Some(pitch_distance + mode_penalty)
}

fn harmonically_compatible(left: &str, right: &str) -> bool {
    let (li, lm) = split_key(left);
    let (ri, rm) = split_key(right);
    let (Some(li), Some(ri)) = (li, ri) else {
        return false;
    };
    let distance = ((li - ri + 12) % 12).min((ri - li + 12) % 12);
    if let (Some(a), Some(b)) = (lm, rm) {
        if a != b {
            return distance <= 1;
        }
    }
    distance <= 2 || distance == 5
}

fn trusted_key(analysis: &TrackAnalysis) -> &str {
    if analysis.key.trim().is_empty() || analysis.key_confidence < 0.25 {
        ""
    } else {
        analysis.key.as_str()
    }
}

fn nearest_timed_value(values: &[f64], target: f64, tolerance: f64, minimum: f64) -> Option<f64> {
    values
        .iter()
        .copied()
        .filter(|&v| v.is_finite() && v >= minimum && (v - target).abs() <= tolerance)
        .min_by(|a, b| (a - target).abs().partial_cmp(&(b - target).abs()).unwrap_or(Ordering::Equal))
}

fn timed_value_near_or_before(
    values: &[f64],
    target: f64,
    tolerance: f64,
    minimum: f64,
) -> Option<f64> {
    values
        .iter()
        .copied()
        .filter(|&v| v.is_finite() && v >= minimum && v <= target && target - v <= tolerance)
        .fold(None, |acc, v| Some(acc.map_or(v, |prev: f64| prev.max(v))))
}

fn nearest_at_or_before(values: &[f64], target: f64) -> Option<f64> {
    values
        .iter()
        .copied()
        .filter(|&v| v.is_finite() && v >= 0.0 && v <= target)
        .fold(None, |acc, v| Some(acc.map_or(v, |prev: f64| prev.max(v))))
}

fn beat_interval_of(analysis: &TrackAnalysis) -> f64 {
    let bi = or_zero(analysis.beat_interval);
    if bi > 0.0 {
        bi
    } else if or_zero(analysis.bpm) > 0.0 {
        60.0 / analysis.bpm
    } else {
        0.0
    }
}

fn aligned_transition_start(
    analysis: &TrackAnalysis,
    target: f64,
    end: f64,
    prefer_earlier: bool,
    minimum: f64,
) -> f64 {
    let interval = beat_interval_of(analysis);
    let phrase_tol = (interval * 4.0).max(1.0);
    let downbeat_tol = (interval * 2.0).max(0.75);
    let phrase = if prefer_earlier {
        timed_value_near_or_before(&analysis.phrase_boundaries, target, phrase_tol, minimum)
    } else {
        nearest_timed_value(&analysis.phrase_boundaries, target, phrase_tol, minimum)
    };
    let downbeat = if prefer_earlier {
        timed_value_near_or_before(&analysis.downbeats, target, downbeat_tol, minimum)
    } else {
        nearest_timed_value(&analysis.downbeats, target, downbeat_tol, minimum)
    };
    clamp(phrase.or(downbeat).unwrap_or(target), minimum, end)
}

pub fn latest_incoming_cue(length: f64) -> f64 {
    if length.is_finite() && length > 0.0 {
        length * MAX_INCOMING_SKIP_FRACTION
    } else {
        f64::INFINITY
    }
}

pub fn incoming_cue_point(analysis: &TrackAnalysis, latest: f64) -> f64 {
    if let Some(best) = rank_mix_in_candidates(analysis)
        .into_iter()
        .find(|c| c.time <= latest)
    {
        return best.time;
    }
    let interval = beat_interval_of(analysis);
    let downbeats = &analysis.downbeats;
    let within = |time: f64| {
        if time <= latest {
            time
        } else {
            nearest_at_or_before(downbeats, latest).unwrap_or(latest)
        }
    };

    let analyzed_mix_in = analysis.mix_in_time;
    if analyzed_mix_in.is_finite() && analyzed_mix_in > 0.0 {
        let tol = (interval * 2.0).max(0.5);
        return within(nearest_timed_value(downbeats, analyzed_mix_in, tol, 0.0).unwrap_or(analyzed_mix_in));
    }

    let pickup = {
        let intro = or_zero(analysis.intro_end_time);
        let aud = or_zero_opt(analysis.audible_start_time.or(analysis.pickup_time));
        let raw = if intro != 0.0 {
            intro
        } else if aud != 0.0 {
            aud
        } else {
            or_zero(analysis.first_beat)
        };
        raw.max(0.0)
    };
    let duration = {
        let d = or_zero(analysis.duration);
        if d != 0.0 {
            d
        } else {
            300.0
        }
    };
    if pickup > 0.0 && pickup < duration - 10.0 {
        if let Some(&db) = downbeats.iter().find(|&&t| t >= pickup) {
            return within(db);
        }
    }
    if analysis.phrase_boundaries.len() > 1 && analysis.phrase_boundaries[1] > 4.0 {
        return within(analysis.phrase_boundaries[1]);
    }
    if downbeats.len() >= 8 {
        return within(or_zero(downbeats[8.min(downbeats.len() - 1)]));
    }
    within(pickup)
}

fn cap_incoming_skip(
    mut plan: TransitionPlan,
    next_analysis: &TrackAnalysis,
    next_length: f64,
) -> TransitionPlan {
    let latest = latest_incoming_cue(next_length);
    if plan.incoming_cue_time <= latest {
        return plan;
    }
    let beat = beat_interval_of(next_analysis);
    let over = plan.incoming_cue_time - latest;
    let shift = if beat > 0.0 {
        (over / (4.0 * beat)).ceil() * 4.0 * beat
    } else {
        over
    };
    let cue = (plan.incoming_cue_time - shift).max(0.0);
    let moved = plan.incoming_cue_time - cue;
    plan.incoming_cue_time = cue;
    plan.incoming_handoff_time = cue.max(plan.incoming_handoff_time - moved);
    plan
}

fn incoming_start_point(analysis: &TrackAnalysis) -> f64 {
    [
        analysis.audible_start_time,
        analysis.pickup_time,
        Some(analysis.first_beat),
    ]
    .into_iter()
    .flatten()
    .find(|&v| v.is_finite() && v >= 0.0)
    .unwrap_or(0.0)
}

fn average_energy(curve: &[EnergySample], from: f64, until: f64) -> Option<f64> {
    if until <= from {
        return None;
    }
    let mut index = curve.partition_point(|p| p.time < from);
    let mut sum = 0.0;
    let mut count = 0usize;
    while index < curve.len() && curve[index].time < until {
        let point = curve[index];
        index += 1;
        if point.time.is_finite() && point.energy.is_finite() && point.energy >= 0.0 {
            sum += point.energy;
            count += 1;
        }
    }
    (count > 0).then_some(sum / count as f64)
}

fn low_energy_reference(curve: &[EnergySample]) -> Option<f64> {
    let mut energies: Vec<f64> = curve
        .iter()
        .map(|p| p.energy)
        .filter(|&e| e.is_finite() && e >= 0.0)
        .collect();
    if energies.is_empty() {
        return None;
    }
    energies.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let upper_decile = energies[((energies.len() - 1) as f64 * 0.9) as usize];
    let peak = energies.last().copied().unwrap_or(0.0) * 0.25;
    let reference = upper_decile.max(peak);
    (reference > 1e-9).then_some(reference)
}

fn low_energy_resolution(curve: &[EnergySample]) -> f64 {
    let mut gaps: Vec<f64> = curve
        .windows(2)
        .map(|w| w[1].time - w[0].time)
        .filter(|&g| g.is_finite() && g > 0.0)
        .collect();
    if gaps.is_empty() {
        return 0.0;
    }
    gaps.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    gaps[gaps.len() / 2]
}

fn low_energy_change(
    curve: &[EnergySample],
    reference: Option<f64>,
    at: f64,
    window_seconds: f64,
) -> Option<f64> {
    let reference = reference?;
    if curve.is_empty() || window_seconds <= 0.0 {
        return None;
    }
    let before = average_energy(curve, at - window_seconds, at)?;
    let after = average_energy(curve, at, at + window_seconds)?;
    Some((after / reference).clamp(0.0, 1.5) - (before / reference).clamp(0.0, 1.5))
}

#[allow(clippy::too_many_arguments)]
fn bass_swap_fraction_for(
    analysis: &TrackAnalysis,
    next_analysis: &TrackAnalysis,
    transition_start: f64,
    incoming_cue_time: f64,
    outgoing_beat_seconds: f64,
    incoming_beat_seconds: f64,
    overlap_seconds: f64,
    overlap_beats: i32,
) -> f64 {
    if overlap_seconds <= 0.0 {
        return DEFAULT_BASS_SWAP_FRACTION;
    }
    let latest_fraction = MAX_BASS_SWAP_FRACTION
        .min(BASS_SWAP_MAX_SECONDS / overlap_seconds)
        .clamp(0.0, 1.0);
    let prior = DEFAULT_BASS_SWAP_FRACTION.min(latest_fraction);
    if overlap_beats < 2 {
        return prior;
    }
    let earliest_fraction = HANDOFF_FRACTION.min(latest_fraction);
    let earliest_beat = ((earliest_fraction * overlap_beats as f64 - 1e-9).ceil() as i32)
        .clamp(1, overlap_beats - 1);
    let latest_beat = ((latest_fraction * overlap_beats as f64 + 1e-9).floor() as i32)
        .clamp(earliest_beat, overlap_beats - 1);
    let candidates: Vec<i32> = (earliest_beat..=latest_beat).collect();
    let fallback_beat = candidates
        .iter()
        .copied()
        .min_by(|&a, &b| {
            let da = (a as f64 / overlap_beats as f64 - prior).abs();
            let db = (b as f64 / overlap_beats as f64 - prior).abs();
            da.partial_cmp(&db)
                .unwrap_or(Ordering::Equal)
                .then_with(|| {
                    let pa = if a % 4 == 0 { 0 } else { 1 };
                    let pb = if b % 4 == 0 { 0 } else { 1 };
                    pa.cmp(&pb)
                })
        })
        .unwrap_or(earliest_beat);

    let out_ref = low_energy_reference(&analysis.low_energy_curve);
    let in_ref = low_energy_reference(&next_analysis.low_energy_curve);
    let out_win = outgoing_beat_seconds.max(low_energy_resolution(&analysis.low_energy_curve) * 1.1);
    let in_win =
        incoming_beat_seconds.max(low_energy_resolution(&next_analysis.low_energy_curve) * 1.1);

    let strongest = candidates
        .into_iter()
        .filter_map(|beat| {
            let out_at = transition_start + beat as f64 * outgoing_beat_seconds;
            let in_at = incoming_cue_time + beat as f64 * incoming_beat_seconds;
            let in_change = low_energy_change(&next_analysis.low_energy_curve, in_ref, in_at, in_win);
            let out_change = low_energy_change(&analysis.low_energy_curve, out_ref, out_at, out_win);
            if in_change.is_none() && out_change.is_none() {
                return None;
            }
            Some((beat, in_change.unwrap_or(0.0) - out_change.unwrap_or(0.0)))
        })
        .max_by(|&(ba, sa), &(bb, sb)| {
            sa.partial_cmp(&sb)
                .unwrap_or(Ordering::Equal)
                .then_with(|| {
                    let pa = if ba % 4 == 0 { 1 } else { 0 };
                    let pb = if bb % 4 == 0 { 1 } else { 0 };
                    pa.cmp(&pb)
                })
                .then_with(|| {
                    let da = -(ba as f64 / overlap_beats as f64 - prior).abs();
                    let db = -(bb as f64 / overlap_beats as f64 - prior).abs();
                    da.partial_cmp(&db).unwrap_or(Ordering::Equal)
                })
        });

    let chosen_beat = strongest
        .filter(|&(_, score)| score >= MIN_BASS_STRUCTURE_SCORE)
        .map(|(beat, _)| beat)
        .unwrap_or(fallback_beat);
    chosen_beat as f64 / overlap_beats as f64
}

fn planned_vocal_overlap(
    analysis: &TrackAnalysis,
    next_analysis: &TrackAnalysis,
    transition_start: f64,
    transition_end: f64,
    incoming_cue_time: f64,
    incoming_playback_rate: f64,
) -> f64 {
    let span = transition_end - transition_start;
    if span <= 0.0 || !span.is_finite() {
        return 0.0;
    }
    let rate = if incoming_playback_rate.is_finite() && incoming_playback_rate > 0.0 {
        incoming_playback_rate
    } else {
        1.0
    };
    simultaneous_vocal_fraction(
        analysis,
        next_analysis,
        transition_start,
        transition_end,
        incoming_cue_time,
        rate,
    )
    .unwrap_or(0.0)
}

pub fn incoming_mix_in_point(analysis: &TrackAnalysis, latest: f64) -> Option<f64> {
    let beat_seconds = beat_interval_of(analysis);
    let tolerance = (beat_seconds * 2.0).max(0.5);
    let target = rank_mix_in_candidates(analysis)
        .into_iter()
        .find(|c| c.time <= latest)
        .map(|c| c.time)
        .or(Some(analysis.mix_in_time))
        .filter(|&t| t.is_finite() && t > 0.0 && t <= latest)?;
    Some(
        nearest_value(&analysis.downbeats, target, tolerance)
            .filter(|&t| t <= latest)
            .unwrap_or(target),
    )
}

pub fn plan_wsola_transition(
    analysis: &TrackAnalysis,
    next_analysis: &TrackAnalysis,
    duration: f64,
    next_duration: f64,
    advanced: bool,
) -> WsolaPlanResult {
    let policy = assess_transition_tier(analysis, next_analysis, advanced);
    if policy.tier != TransitionTier::Beatmatched {
        return WsolaPlanResult::Refused {
            reason: policy
                .reasons
                .into_iter()
                .next()
                .unwrap_or_else(|| "policy".to_owned()),
        };
    }

    let outgoing_bpm = or_zero(analysis.bpm);
    let incoming_bpm = align_tempo_octave(outgoing_bpm, or_zero(next_analysis.bpm));
    let stretch_ratio = outgoing_bpm / incoming_bpm;

    let outgoing_length = or_zero(duration).max(or_zero(analysis.duration));
    let incoming_length = or_zero(next_duration).max(or_zero(next_analysis.duration));
    if outgoing_length <= 0.0 || incoming_length <= 0.0 {
        return WsolaPlanResult::Refused {
            reason: "missing-duration".to_owned(),
        };
    }

    let incoming_beat_seconds = 60.0 / incoming_bpm;
    let outgoing_beat_seconds = 60.0 / outgoing_bpm;

    let Some(incoming_drop_time) =
        incoming_mix_in_point(next_analysis, latest_incoming_cue(incoming_length))
    else {
        return WsolaPlanResult::Refused {
            reason: "incoming-mix-in".to_owned(),
        };
    };
    if !incoming_drop_time.is_finite() || incoming_drop_time < 0.0 {
        return WsolaPlanResult::Refused {
            reason: "incoming-mix-in".to_owned(),
        };
    }

    let content_end = {
        let c = or_zero(analysis.content_end_time);
        if c != 0.0 {
            c
        } else {
            outgoing_length
        }
    };
    let mix_out_anchor = resolve_mix_out_anchor(analysis, content_end, outgoing_length);
    let unshifted_overlap_end = outgoing_length.min(mix_out_anchor.time);
    let outgoing_arrangement_overlap = if mix_out_anchor.kind == "content_end" {
        (ARRANGEMENT_OVERLAP_BEATS as f64 * outgoing_beat_seconds).min(MAX_DISCARDED_MUSIC_SECONDS)
    } else {
        0.0
    };
    let overlap_end_target =
        MIN_CLEARANCE_SECONDS.max(unshifted_overlap_end - outgoing_arrangement_overlap);

    let audible_start = audible_start_of(next_analysis);
    let available_fade_beats = (incoming_drop_time - audible_start).max(0.0) / incoming_beat_seconds;
    let capped_by_overlap =
        ((MAX_OVERLAP_SECONDS / incoming_beat_seconds).floor() / 4.0).floor() as i32 * 4;
    if capped_by_overlap < MIN_FADE_BEATS {
        return WsolaPlanResult::Refused {
            reason: "overlap-too-long".to_owned(),
        };
    }
    let mut fade_beats = MAX_FADE_BEATS
        .min(capped_by_overlap)
        .min((available_fade_beats / 4.0).floor() as i32 * 4);
    if fade_beats < MIN_FADE_BEATS {
        fade_beats = MIN_FADE_BEATS;
    }

    let clash_over = |beats: i32| -> bool {
        let out_start = overlap_end_target - beats as f64 * outgoing_beat_seconds;
        let in_start = audible_start.max(incoming_drop_time - beats as f64 * incoming_beat_seconds);
        let out_vocal = vocal_activity_between(analysis, out_start, overlap_end_target);
        let in_vocal = vocal_activity_between(next_analysis, in_start, incoming_drop_time);
        let rate = if outgoing_beat_seconds > 0.0 {
            incoming_beat_seconds / outgoing_beat_seconds
        } else {
            1.0
        };
        if let Some(sim) = simultaneous_vocal_fraction(
            analysis,
            next_analysis,
            out_start,
            overlap_end_target,
            in_start,
            rate,
        ) {
            if sim > VOCAL_CLASH_TOLERANCE {
                return true;
            }
        }
        if is_vocal_clash(out_vocal, in_vocal) {
            return true;
        }
        if beats > 8 && out_vocal.is_some_and(|v| v >= VOCAL_ACTIVE_THRESHOLD) {
            if let Some(deep) = vocal_activity_between(
                analysis,
                out_start,
                overlap_end_target - 8.0 * outgoing_beat_seconds,
            ) {
                if deep >= VOCAL_ACTIVE_THRESHOLD {
                    return true;
                }
            }
        }
        false
    };

    let mut fade_vocal_clash = clash_over(fade_beats);
    while fade_vocal_clash && fade_beats > MIN_FADE_BEATS {
        fade_beats -= 4;
        fade_vocal_clash = clash_over(fade_beats);
    }

    let coverable_beats =
        ((incoming_drop_time - audible_start).max(0.0) / incoming_beat_seconds).floor() as i32;
    let overlap_beats = fade_beats.min(coverable_beats);
    if overlap_beats < 1 {
        return WsolaPlanResult::Refused {
            reason: "incoming-no-intro".to_owned(),
        };
    }

    let outgoing_overlap_seconds = overlap_beats as f64 * outgoing_beat_seconds;
    let overlap_seconds = overlap_beats as f64 * incoming_beat_seconds;

    let requested_incoming_handoff =
        incoming_drop_time + ARRANGEMENT_OVERLAP_BEATS as f64 * incoming_beat_seconds;
    let max_incoming_handoff = incoming_length - MIN_CLEARANCE_SECONDS;
    if max_incoming_handoff < incoming_drop_time {
        return WsolaPlanResult::Refused {
            reason: "incoming-too-short".to_owned(),
        };
    }
    let incoming_handoff_time = requested_incoming_handoff.min(max_incoming_handoff);
    let incoming_cue_time = incoming_handoff_time - overlap_seconds;
    if incoming_cue_time < audible_start - 0.05 {
        return WsolaPlanResult::Refused {
            reason: "incoming-no-runway".to_owned(),
        };
    }

    let start_target = overlap_end_target - outgoing_overlap_seconds;
    let transition_start =
        nearest_at_or_before(&analysis.downbeats, start_target).unwrap_or(start_target);
    if transition_start < MIN_CLEARANCE_SECONDS {
        return WsolaPlanResult::Refused {
            reason: "outgoing-too-short".to_owned(),
        };
    }
    let transition_end = transition_start + outgoing_overlap_seconds;
    if transition_end > outgoing_length + 0.05 {
        return WsolaPlanResult::Refused {
            reason: "outgoing-overlap-overruns".to_owned(),
        };
    }
    let incoming_resume_time = incoming_cue_time + overlap_seconds;
    if incoming_resume_time + MIN_CLEARANCE_SECONDS > incoming_length {
        return WsolaPlanResult::Refused {
            reason: "incoming-too-short".to_owned(),
        };
    }

    WsolaPlanResult::Planned {
        tier: policy.tier,
        beat_confidence: policy.beat_confidence,
        mix_out_type: mix_out_anchor.kind,
        vocal_clash: fade_vocal_clash,
        transition_start,
        transition_end,
        overlap_seconds,
        beats: overlap_beats,
        fade_beats: overlap_beats,
        handoff_fraction: HANDOFF_FRACTION,
        bed_position: BED_POSITION,
        bass_swap_fraction: bass_swap_fraction_for(
            analysis,
            next_analysis,
            transition_start,
            incoming_cue_time,
            outgoing_beat_seconds,
            incoming_beat_seconds,
            overlap_seconds,
            overlap_beats,
        ),
        filter_sweep: FILTER_SWEEP,
        outgoing_bpm,
        incoming_bpm,
        stretch_ratio,
        incoming_cue_time,
        incoming_drop_time,
        incoming_handoff_time,
        incoming_resume_time,
    }
}

fn round_rate(rate: f64) -> f64 {
    (rate * 10_000.0).round() / 10_000.0
}

fn incoming_rate_for(media_ratio: f64, advanced: bool) -> f64 {
    round_rate(if advanced && media_ratio < 1.0 {
        1.0
    } else {
        media_ratio
    })
}

fn phrase_switch(
    analysis: &TrackAnalysis,
    next_analysis: &TrackAnalysis,
    length: f64,
    next_length: f64,
    advanced: bool,
) -> Option<TransitionPlan> {
    if !harmonically_compatible(trusted_key(analysis), trusted_key(next_analysis)) {
        return None;
    }
    let WsolaPlanResult::Planned {
        transition_start,
        transition_end,
        beats,
        handoff_fraction,
        bed_position,
        bass_swap_fraction,
        outgoing_bpm,
        incoming_bpm,
        stretch_ratio,
        incoming_cue_time,
        incoming_handoff_time,
        ..
    } = plan_wsola_transition(analysis, next_analysis, length, next_length, advanced)
    else {
        return None;
    };
    if advanced && stretch_ratio < 1.0 {
        return None;
    }
    let overlap = transition_end - transition_start;
    let rendered_rate = incoming_rate_for(stretch_ratio, advanced);
    Some(TransitionPlan {
        marker_visible: true,
        transition_start,
        transition_end,
        fade_seconds: overlap,
        handoff_start_seconds: 0.0,
        handoff_duration: overlap,
        incoming_cue_time,
        incoming_handoff_time,
        incoming_playback_rate: rendered_rate,
        outgoing_playback_rate: 1.0,
        pickup_seconds: audible_start_of(next_analysis),
        transition_beats: beats,
        bass_swap: true,
        handoff_fraction,
        bed_position,
        bass_swap_fraction,
        filter_sweep: 0.0,
        vocal_overlap: planned_vocal_overlap(
            analysis,
            next_analysis,
            transition_start,
            transition_end,
            incoming_cue_time,
            rendered_rate,
        ),
        outgoing_bpm,
        incoming_bpm,
        beat_seconds: 60.0 / outgoing_bpm,
        phase_lock: false,
        transition_style: PlannedTransitionStyle::DjBlend,
        ..TransitionPlan::default()
    })
}

struct PairTraits {
    tempo_far: bool,
    key_clash: bool,
    vocal_conflict: bool,
    phase_lockable: bool,
    outgoing_grid: bool,
    outgoing_mean_energy: f64,
    incoming_mean_energy: f64,
}

impl PairTraits {
    fn new(analysis: &TrackAnalysis, next_analysis: &TrackAnalysis) -> Self {
        let current_bpm = or_zero(analysis.bpm);
        let next_bpm = or_zero(next_analysis.bpm);
        let tempo_far = current_bpm > 0.0
            && next_bpm > 0.0
            && speed_up_between(current_bpm, next_bpm) - 1.0 > MAX_SPEED_UP;
        let left_key = trusted_key(analysis);
        let right_key = trusted_key(next_analysis);
        let key_clash = !left_key.is_empty()
            && !right_key.is_empty()
            && !harmonically_compatible(left_key, right_key);
        let vocal_conflict = analysis.vocal_probability >= VOCAL_CONFLICT_PROBABILITY
            && next_analysis.vocal_probability >= VOCAL_CONFLICT_PROBABILITY;
        let phase_lockable = current_bpm > 0.0
            && next_bpm > 0.0
            && !tempo_far
            && or_zero(analysis.beat_confidence) >= MIN_BEATMATCH_CONFIDENCE
            && or_zero(next_analysis.beat_confidence) >= MIN_BEATMATCH_CONFIDENCE;
        let outgoing_grid = current_bpm > 0.0 && or_zero(analysis.beat_confidence) >= MIN_DJ_CONFIDENCE;
        Self {
            tempo_far,
            key_clash,
            vocal_conflict,
            phase_lockable,
            outgoing_grid,
            outgoing_mean_energy: mean_energy(&analysis.energy_curve),
            incoming_mean_energy: mean_energy(&next_analysis.energy_curve),
        }
    }
}

fn mean_energy(curve: &[EnergySample]) -> f64 {
    let mut sum = 0.0;
    let mut count = 0usize;
    for point in curve {
        if point.energy.is_finite() && point.energy >= 0.0 {
            sum += point.energy;
            count += 1;
        }
    }
    if count > 0 {
        sum / count as f64
    } else {
        0.0
    }
}

fn energy_scale(
    analysis: &TrackAnalysis,
    next_analysis: &TrackAnalysis,
    traits: &PairTraits,
    exit_at: f64,
    beat_seconds: f64,
) -> f64 {
    if beat_seconds <= 0.0
        || traits.outgoing_mean_energy <= 0.0
        || traits.incoming_mean_energy <= 0.0
    {
        return 1.0;
    }
    let window = ENERGY_WINDOW_BEATS * beat_seconds;
    let entry = incoming_start_point(next_analysis);
    let Some(out) = average_energy(&analysis.energy_curve, exit_at - window, exit_at) else {
        return 1.0;
    };
    let Some(into) = average_energy(&next_analysis.energy_curve, entry, entry + window) else {
        return 1.0;
    };
    if out / traits.outgoing_mean_energy < CALM_ENERGY
        && into / traits.incoming_mean_energy < CALM_ENERGY
    {
        2.0
    } else {
        1.0
    }
}

fn whole_bars(seconds: f64, beat_seconds: f64, maximum: f64) -> f64 {
    if beat_seconds <= 0.0 {
        return seconds;
    }
    let bar = 4.0 * beat_seconds;
    let mut bars = (seconds / bar).round();
    if bars * bar > maximum + 1e-6 {
        bars = (maximum / bar + 1e-6).floor();
    }
    if bars >= 1.0 {
        bars * bar
    } else {
        seconds
    }
}

fn adaptive_overlap(
    analysis: &TrackAnalysis,
    next_analysis: &TrackAnalysis,
    traits: Option<&PairTraits>,
    energy: f64,
    filter_variant: FilterTransitionVariant,
) -> (f64, i32, f64) {
    let current_bpm = or_zero(analysis.bpm);
    let next_bpm = or_zero(next_analysis.bpm);
    if current_bpm <= 0.0 || next_bpm <= 0.0 {
        return (AUTO_FALLBACK_SECONDS, 0, 1.0);
    }
    let ratio = normalized_tempo_ratio(current_bpm, next_bpm);
    let transition_beats = match traits {
        None => {
            let distance = key_distance(trusted_key(analysis), trusted_key(next_analysis));
            let vocal_conflict = analysis.vocal_probability >= VOCAL_CONFLICT_PROBABILITY
                && next_analysis.vocal_probability >= VOCAL_CONFLICT_PROBABILITY;
            if !vocal_conflict && ((1.0 - ratio).abs() > 0.07 || distance.is_some_and(|d| d > 4)) {
                16
            } else {
                8
            }
        }
        Some(t) => {
            let base = if t.tempo_far {
                match filter_variant {
                    FilterTransitionVariant::Sweep => 12,
                    FilterTransitionVariant::BassHandoff | FilterTransitionVariant::EchoRide => 8,
                }
            } else if t.key_clash || t.vocal_conflict {
                8
            } else {
                16
            };
            ((base as f64 * energy).round() as i32).clamp(MIN_FADE_BEATS, MAX_ADVANCED_BEATS)
        }
    };
    let beat_seconds = 60.0 / current_bpm;
    let min_overlap = if current_bpm >= 140.0 {
        AUTO_FAST_TRACK_MIN_SECONDS
    } else {
        AUTO_MIN_SECONDS
    };
    let max_overlap = if traits.is_some() && energy > 1.0 {
        CALM_MAX_SECONDS
    } else {
        AUTO_TRANSITION_MAX_SECONDS
    };
    let overlap = clamp(transition_beats as f64 * beat_seconds, min_overlap, max_overlap);
    let final_overlap = if traits.is_some() {
        whole_bars(overlap, beat_seconds, max_overlap)
    } else {
        overlap
    };
    let incoming_rate = if traits.is_some() {
        if traits.is_some_and(|t| t.tempo_far) {
            1.0
        } else {
            round_rate(1.0 / ratio)
        }
    } else if (0.9..=1.1).contains(&ratio) {
        round_rate(clamp(1.0 / ratio, 0.9, 1.1))
    } else {
        1.0
    };
    (final_overlap, transition_beats, incoming_rate)
}

fn standard_transition(
    length: f64,
    playback_time: f64,
    fade_seconds: f64,
    min_fade_seconds: f64,
    reason: &str,
) -> TransitionPlan {
    let fade = clamp(fade_seconds, min_fade_seconds, 12.0);
    let transition_start = (length - fade).max(0.0);
    let started = playback_time >= transition_start;
    TransitionPlan {
        should_start: started,
        marker_visible: true,
        transition_start,
        transition_end: length,
        fade_seconds: fade,
        transition_style: PlannedTransitionStyle::EqualPower,
        reason: if started {
            reason.to_owned()
        } else {
            format!("before-{reason}-window")
        },
        ..TransitionPlan::default()
    }
}

fn analysis_ready_for_track(
    analysis: &TrackAnalysis,
    track: Option<&TransitionTrackInfo>,
) -> bool {
    if analysis.status.trim().is_empty() {
        return true;
    }
    if analysis.status != ANALYSIS_STATUS_READY {
        return false;
    }
    let track_id = track.map(|t| t.id.as_str()).unwrap_or("");
    analysis.track_id.trim().is_empty() || track_id.trim().is_empty() || analysis.track_id == track_id
}

fn enforce_outro_bounds(mut plan: TransitionPlan, length: f64) -> TransitionPlan {
    if plan.blocked || length <= 0.0 {
        return plan;
    }
    let max_lead = (plan.fade_seconds + 4.0).max(18.0);
    let min_allowed_start = (length - max_lead).max(0.0);
    if plan.transition_start >= min_allowed_start {
        return plan;
    }
    plan.transition_start = min_allowed_start;
    plan.fade_seconds = plan
        .fade_seconds
        .min((plan.transition_end - min_allowed_start).max(1.0));
    plan
}

pub fn echo_tail_seconds(echo_seconds: f64) -> f64 {
    echo_seconds * ECHO_REPEATS as f64
}

pub fn plan_transition(req: PlanRequest<'_>) -> TransitionPlan {
    let length = or_zero(req.duration).max(track_duration_seconds(req.current_track));
    let playback_time = or_zero(req.current_time).max(0.0);
    if length <= 0.0 {
        return blocked("no-duration", 0.0, 0.0);
    }
    let standard_fade = clamp(req.fade_seconds, req.min_fade_seconds, 12.0);
    if req.mode != CrossfadeMode::Smart {
        return standard_transition(length, playback_time, standard_fade, req.min_fade_seconds, "standard");
    }

    if length < MIN_SMART_DURATION_SECONDS {
        let adaptive_fade = clamp(length / 4.0, 1.0, 3.0);
        let transition_start = (length - adaptive_fade).max(0.0);
        let started = playback_time >= transition_start;
        return TransitionPlan {
            should_start: started,
            marker_visible: true,
            transition_start,
            transition_end: length,
            fade_seconds: adaptive_fade,
            transition_style: PlannedTransitionStyle::DjFilter,
            reason: "short-track-adaptive-blend".to_owned(),
            filter_sweep: 0.8,
            bass_swap: true,
            bass_swap_fraction: 0.5,
            beat_seconds: 0.5,
            ..TransitionPlan::default()
        };
    }

    let analyzed_end = {
        let c = or_zero(req.analysis.content_end_time);
        if c != 0.0 {
            c
        } else {
            length
        }
    };
    let final_mix_anchor = if analyzed_end > 0.0 && analyzed_end <= length {
        analyzed_end
    } else {
        length
    };
    let ranked_mix_outs = rank_mix_out_candidates(req.analysis, final_mix_anchor, length);
    let mix_out_anchor = ranked_mix_outs
        .first()
        .map(|r| MixOutAnchor {
            time: r.time,
            kind: r.kind.clone(),
            discarded_music_seconds: r.discarded_music_seconds,
        })
        .unwrap_or(MixOutAnchor {
            time: final_mix_anchor,
            kind: "content_end".to_owned(),
            discarded_music_seconds: 0.0,
        });
    let has_interior_mix_out = mix_out_anchor.time < final_mix_anchor - 1.0;

    if req.album_sequential && same_album(req.current_track, req.next_track) && !has_interior_mix_out {
        let transition_start = (length - 0.45).max(0.0);
        let started = playback_time >= transition_start;
        return TransitionPlan {
            should_start: started,
            marker_visible: true,
            transition_start,
            transition_end: length,
            fade_seconds: 0.12,
            transition_style: PlannedTransitionStyle::Gapless,
            reason: if started {
                "same-album-gapless".to_owned()
            } else {
                "before-gapless-window".to_owned()
            },
            ..TransitionPlan::default()
        };
    }

    let combined_text = format!(
        "{} {}",
        item_text(req.current_track),
        item_text(req.next_track)
    );
    if contains_blocked_text(&combined_text) {
        return standard_transition(
            length,
            playback_time,
            standard_fade,
            req.min_fade_seconds,
            "speech-or-live-smooth-fallback",
        );
    }

    if !analysis_ready_for_track(req.analysis, req.current_track)
        || !analysis_ready_for_track(req.next_analysis, req.next_track)
    {
        let transition_start = (length - standard_fade).max(0.0);
        let started = playback_time >= transition_start;
        return TransitionPlan {
            should_start: started,
            marker_visible: true,
            transition_start,
            transition_end: length,
            fade_seconds: standard_fade,
            transition_style: PlannedTransitionStyle::DjFilter,
            filter_variant: FilterTransitionVariant::Sweep,
            filter_sweep: 0.85,
            bass_swap: true,
            bass_swap_fraction: 0.5,
            beat_seconds: 0.5,
            incoming_cue_time: incoming_start_point(req.next_analysis),
            reason: if started {
                "smart-analysis-fallback".to_owned()
            } else {
                "before-smart-analysis-fallback".to_owned()
            },
            ..TransitionPlan::default()
        };
    }

    let preferred_mix_anchor = length.min(mix_out_anchor.time);
    let past_preferred =
        playback_time >= preferred_mix_anchor - 0.05 && preferred_mix_anchor < final_mix_anchor - 1.0;
    let mix_anchor = if past_preferred {
        final_mix_anchor
    } else {
        preferred_mix_anchor
    };

    let seamless_anchor_plan = |raw: TransitionPlan| -> TransitionPlan {
        let mut bounded = enforce_outro_bounds(raw, length);
        if !past_preferred || bounded.transition_start <= playback_time {
            return bounded;
        }
        let max_lead_floor = (length - (bounded.fade_seconds + 4.0).max(18.0)).max(0.0);
        bounded.transition_start = clamp(
            bounded.transition_start.min(preferred_mix_anchor - 0.05),
            max_lead_floor,
            bounded.transition_end,
        );
        bounded
    };

    let policy = assess_transition_tier(req.analysis, req.next_analysis, req.advanced);
    if policy.tier == TransitionTier::PlainCrossfade {
        let transition_start = (mix_anchor - standard_fade).max(0.0);
        let raw = TransitionPlan {
            should_start: false,
            marker_visible: true,
            transition_start,
            transition_end: mix_anchor,
            fade_seconds: mix_anchor - transition_start,
            transition_style: PlannedTransitionStyle::DjFilter,
            filter_variant: FilterTransitionVariant::Sweep,
            filter_sweep: 0.85,
            bass_swap: true,
            bass_swap_fraction: 0.5,
            beat_seconds: 0.5,
            incoming_cue_time: incoming_start_point(req.next_analysis),
            policy_reasons: policy.reasons,
            reason: "smart-plain-crossfade".to_owned(),
            ..TransitionPlan::default()
        };
        let mut bounded = seamless_anchor_plan(raw);
        let started = playback_time >= bounded.transition_start;
        bounded.should_start = started;
        bounded.reason = if started {
            "smart-plain-crossfade".to_owned()
        } else {
            "before-plain-crossfade-window".to_owned()
        };
        return bounded;
    }

    let next_length = or_zero(req.next_analysis.duration).max(track_duration_seconds(req.next_track));

    if let Some(raw_plan) = phrase_switch(req.analysis, req.next_analysis, length, next_length, req.advanced) {
        if playback_time < raw_plan.transition_end {
            let mut bounded = enforce_outro_bounds(raw_plan, length);
            let started = playback_time >= bounded.transition_start;
            bounded.should_start = started;
            bounded.policy_reasons = policy.reasons;
            bounded.reason = if started {
                "smart-phrase-switch".to_owned()
            } else {
                "before-phrase-switch".to_owned()
            };
            return cap_incoming_skip(bounded, req.next_analysis, next_length);
        }
    }

    let traits = req
        .advanced
        .then(|| PairTraits::new(req.analysis, req.next_analysis));
    let filter_variant = if traits.is_some() {
        filter_variant_for(req.current_track, req.next_track)
    } else {
        FilterTransitionVariant::Sweep
    };
    let primary = mix_plan(
        req.analysis,
        req.next_analysis,
        mix_anchor,
        &mix_out_anchor.kind,
        length,
        next_length,
        traits.as_ref(),
        filter_variant,
    );

    let chosen = if traits.is_some()
        && primary.vocal_overlap > VOCAL_REROUTE_OVERLAP
        && playback_time < primary.transition_start
    {
        ranked_mix_outs
            .iter()
            .filter(|c| (c.time - mix_anchor).abs() > 1.0 && c.time <= length)
            .take(MAX_REROUTE_CANDIDATES)
            .map(|c| {
                mix_plan(
                    req.analysis,
                    req.next_analysis,
                    c.time,
                    &c.kind,
                    length,
                    next_length,
                    traits.as_ref(),
                    filter_variant,
                )
            })
            .filter(|p| playback_time < p.transition_start)
            .min_by(|a, b| a.vocal_overlap.partial_cmp(&b.vocal_overlap).unwrap_or(Ordering::Equal))
            .filter(|best| best.vocal_overlap <= primary.vocal_overlap * VOCAL_REROUTE_GAIN)
            .unwrap_or(primary)
    } else {
        primary
    };

    let mut bounded = seamless_anchor_plan(chosen);
    let started = playback_time >= bounded.transition_start;
    bounded.should_start = started;
    bounded.policy_reasons = policy.reasons;
    if !started {
        bounded.reason = format!("before-{}", bounded.reason);
    }
    cap_incoming_skip(bounded, req.next_analysis, next_length)
}

#[allow(clippy::too_many_arguments)]
fn mix_plan(
    analysis: &TrackAnalysis,
    next_analysis: &TrackAnalysis,
    mix_anchor: f64,
    mix_out_type: &str,
    length: f64,
    next_length: f64,
    traits: Option<&PairTraits>,
    filter_variant: FilterTransitionVariant,
) -> TransitionPlan {
    let _ = length;
    let current_bpm = or_zero(analysis.bpm);
    let next_bpm = or_zero(next_analysis.bpm);
    let grid_beat_seconds = if traits.is_some_and(|t| t.outgoing_grid) {
        60.0 / current_bpm
    } else {
        0.0
    };
    let energy = match traits {
        Some(t) => energy_scale(analysis, next_analysis, t, mix_anchor, grid_beat_seconds),
        None => 1.0,
    };
    let (overlap, transition_beats, incoming_playback_rate) =
        adaptive_overlap(analysis, next_analysis, traits, energy, filter_variant);
    let handoff_bpm = if current_bpm > 0.0 {
        current_bpm
    } else {
        next_bpm
    };
    let same_beat_blend = (traits.is_none() || incoming_playback_rate >= 1.0)
        && ((current_bpm > 0.0
            && next_bpm > 0.0
            && (1.0 - normalized_tempo_ratio(current_bpm, next_bpm)).abs() <= 0.05
            && (or_zero(analysis.beat_confidence) >= 0.2
                || or_zero(next_analysis.beat_confidence) >= 0.2))
            || traits.is_some_and(|t| t.phase_lockable));
    let outgoing_arrangement_overlap = if same_beat_blend && mix_out_type == "content_end" {
        (ARRANGEMENT_OVERLAP_BEATS as f64 * 60.0 / current_bpm).min(MAX_DISCARDED_MUSIC_SECONDS)
    } else {
        0.0
    };
    let arrangement_end = (mix_anchor - outgoing_arrangement_overlap).max(0.0);
    let mix_end = if grid_beat_seconds > 0.0 {
        timed_value_near_or_before(&analysis.downbeats, arrangement_end, 4.0 * grid_beat_seconds, 0.0)
            .unwrap_or(arrangement_end)
    } else {
        arrangement_end
    };
    let max_beats = if traits.is_some() {
        MAX_ADVANCED_BEATS as f64
    } else {
        AUTO_TRANSITION_MAX_BEATS
    };
    let fallback_max = match filter_variant {
        FilterTransitionVariant::Sweep => 8.0,
        FilterTransitionVariant::BassHandoff | FilterTransitionVariant::EchoRide => 7.0,
    };
    let max_seconds = if traits.is_some() && !same_beat_blend {
        fallback_max
    } else if traits.is_some() && energy > 1.0 {
        CALM_MAX_SECONDS
    } else {
        AUTO_TRANSITION_MAX_SECONDS
    };
    let max_overlap = (if handoff_bpm > 0.0 {
        (max_beats * 60.0) / handoff_bpm
    } else {
        max_seconds
    })
    .min(max_seconds)
    .min(mix_end * 0.4)
    .min(if next_length > 0.0 {
        next_length * 0.4
    } else {
        max_seconds
    });
    let handoff_beats = if same_beat_blend { 8.0 } else { 4.0 };
    let beat_seconds = if handoff_bpm > 0.0 {
        60.0 / handoff_bpm
    } else {
        0.5
    };
    let handoff_seconds = if handoff_bpm > 0.0 {
        clamp(
            (handoff_beats * 60.0) / handoff_bpm,
            2.0,
            if same_beat_blend { 6.0 } else { 5.0 },
        )
    } else {
        4.0
    };
    let analyzed_pickup = next_analysis.audible_start_time.or(next_analysis.pickup_time);
    let pickup_seconds = analyzed_pickup
        .filter(|&v| v.is_finite() && v >= 0.0)
        .unwrap_or(0.0);
    let incoming_drop_time = incoming_cue_point(next_analysis, latest_incoming_cue(next_length));
    let aligned_incoming_bpm = align_tempo_octave(current_bpm, next_bpm);
    let requested_incoming_handoff = if same_beat_blend && aligned_incoming_bpm > 0.0 {
        incoming_drop_time + ARRANGEMENT_OVERLAP_BEATS as f64 * 60.0 / aligned_incoming_bpm
    } else {
        incoming_drop_time
    };
    let max_incoming_handoff = next_length - MIN_INCOMING_CLEARANCE_SECONDS;
    let incoming_handoff_time = if max_incoming_handoff >= incoming_drop_time {
        requested_incoming_handoff.min(max_incoming_handoff)
    } else {
        incoming_drop_time
    };
    let raw_incoming_cue = incoming_start_point(next_analysis);
    let analyzed_incoming_handoff = next_analysis.mix_in_time;
    let has_incoming_preroll =
        analyzed_incoming_handoff.is_finite() && analyzed_incoming_handoff > raw_incoming_cue + 0.5;
    let incoming_cue_time = if has_incoming_preroll {
        raw_incoming_cue
    } else {
        incoming_handoff_time
    };
    let intro_preroll = if has_incoming_preroll {
        (incoming_handoff_time - incoming_cue_time) / incoming_playback_rate.max(0.8)
    } else {
        0.0
    }
    .max(0.0);

    let (transition_start, final_incoming_cue) = if same_beat_blend && beat_seconds > 0.0 {
        let intro_drop_time = incoming_handoff_time / incoming_playback_rate.max(0.8);
        let clamped = clamp(intro_drop_time, 12.0f64.min(max_overlap), max_overlap);
        let total_overlap = if traits.is_some() {
            whole_bars(clamped, beat_seconds, max_overlap)
        } else {
            clamped
        };
        let target_start = (mix_end - total_overlap).max(0.0);
        let earliest_start = (mix_end - max_overlap).max(0.0);
        let start = aligned_transition_start(
            analysis,
            target_start,
            mix_end - 0.05,
            true,
            earliest_start,
        );
        let cue =
            (incoming_handoff_time - (mix_end - start) * incoming_playback_rate).max(0.0);
        (start, cue)
    } else {
        let desired_overlap = overlap.max(intro_preroll + handoff_seconds * 0.42);
        let clamped = clamp(desired_overlap, handoff_seconds.min(max_overlap), max_overlap);
        let actual_overlap = if traits.is_some() {
            whole_bars(clamped, beat_seconds, max_overlap)
        } else {
            clamped
        };
        let target_start = (mix_end - actual_overlap).max(0.0);
        let earliest_start = (mix_end - max_overlap).max(0.0);
        let start = aligned_transition_start(
            analysis,
            target_start,
            mix_end - 0.05,
            desired_overlap > overlap + 0.5,
            earliest_start,
        );
        let cue = if has_incoming_preroll {
            (incoming_handoff_time - (mix_end - start) * incoming_playback_rate).max(0.0)
        } else {
            incoming_cue_time
        };
        (start, cue)
    };

    let aligned_overlap = mix_end - transition_start;
    let has_bass_content =
        !analysis.low_energy_curve.is_empty() || !next_analysis.low_energy_curve.is_empty();
    let measured_vocal_overlap = planned_vocal_overlap(
        analysis,
        next_analysis,
        transition_start,
        mix_end,
        final_incoming_cue,
        incoming_playback_rate,
    );
    let vocal_overlap = measured_vocal_overlap.max(
        if traits.is_some_and(|t| t.vocal_conflict)
            && (analysis.vocal_activity_mask.is_empty()
                || next_analysis.vocal_activity_mask.is_empty())
        {
            VOCAL_MASK_MISSING_PROTECTION
        } else {
            0.0
        },
    );
    let vocal_safe_fallback = !same_beat_blend && vocal_overlap >= VOCAL_SAFE_FALLBACK_THRESHOLD;
    // Disable delay-ring echo tails so outgoing vocals/lyrics never repeat at track end.
    let echo_seconds = 0.0;
    let resolved_variant = if vocal_safe_fallback {
        FilterTransitionVariant::Sweep
    } else if filter_variant == FilterTransitionVariant::EchoRide {
        FilterTransitionVariant::BassHandoff
    } else {
        filter_variant
    };
    TransitionPlan {
        marker_visible: true,
        transition_start,
        transition_end: mix_end,
        fade_seconds: aligned_overlap,
        handoff_start_seconds: 0.0,
        handoff_duration: aligned_overlap,
        incoming_cue_time: final_incoming_cue,
        incoming_handoff_time,
        incoming_playback_rate: incoming_rate_for(incoming_playback_rate, traits.is_some()),
        outgoing_playback_rate: 1.0,
        pickup_seconds,
        transition_beats,
        bass_swap: same_beat_blend || has_bass_content,
        transition_style: if same_beat_blend {
            PlannedTransitionStyle::DjBlend
        } else {
            PlannedTransitionStyle::DjFilter
        },
        filter_sweep: if same_beat_blend { 0.0 } else { FILTER_SWEEP },
        filter_variant: if same_beat_blend {
            FilterTransitionVariant::Sweep
        } else {
            resolved_variant
        },
        vocal_overlap,
        beat_seconds: grid_beat_seconds,
        phase_lock: false,
        echo_seconds,
        reason: "smart-duration".to_owned(),
        ..TransitionPlan::default()
    }
}
