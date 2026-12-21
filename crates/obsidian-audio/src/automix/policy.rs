use std::cmp::Ordering;

use super::analysis::{
    MixCandidate, MixOutAnchor, RankedMixCandidate, TrackAnalysis, TransitionPolicyVerdict,
    TransitionTier,
};

pub const MIN_BEATMATCH_CONFIDENCE: f64 = 0.55;
pub const MIN_DJ_CONFIDENCE: f64 = 0.2;
pub const MIN_BPM: f64 = 40.0;
pub const MAX_BPM: f64 = 220.0;
pub const MAX_STRETCH_DEVIATION: f64 = 0.04;
pub const MAX_SPEED_UP: f64 = 0.10;
pub const VOCAL_ACTIVE_THRESHOLD: f64 = 0.6;
pub const MAX_DISCARDED_MUSIC_SECONDS: f64 = 12.0;
const AUDIBLE_ENERGY_FRACTION: f64 = 0.1;
pub const VOCAL_CLASH_TOLERANCE: f64 = 0.05;

#[inline]
pub fn or_zero(value: f64) -> f64 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

#[inline]
pub fn or_zero_opt(value: Option<f64>) -> f64 {
    value.filter(|v| v.is_finite()).unwrap_or(0.0)
}

#[inline]
pub fn clamp(value: f64, min: f64, max: f64) -> f64 {
    if value.is_finite() {
        value.max(min).min(max)
    } else {
        min
    }
}

fn mix_in_type_weight(kind: &str) -> f64 {
    match kind {
        "main_drop" => 0.5,
        "intro_drop" => 0.4,
        "pickup" => 0.15,
        "phrase" => 0.1,
        _ => 0.0,
    }
}

fn mix_out_type_score(kind: &str) -> f64 {
    match kind {
        "energy_cliff" => 0.95,
        "interior_mix_out" => 0.95,
        "outro_start" => 0.9,
        "content_end" => 0.75,
        _ => 0.0,
    }
}

pub fn align_tempo_octave(outgoing_bpm: f64, incoming_bpm: f64) -> f64 {
    if outgoing_bpm <= 0.0 || incoming_bpm <= 0.0 {
        return incoming_bpm;
    }
    let mut aligned = incoming_bpm;
    while aligned / outgoing_bpm > 1.5 {
        aligned /= 2.0;
    }
    while aligned / outgoing_bpm < 0.67 {
        aligned *= 2.0;
    }
    aligned
}

pub fn speed_up_between(outgoing_bpm: f64, incoming_bpm: f64) -> f64 {
    if outgoing_bpm <= 0.0 || incoming_bpm <= 0.0 {
        return f64::INFINITY;
    }
    let ratio = outgoing_bpm / align_tempo_octave(outgoing_bpm, incoming_bpm);
    ratio.max(1.0 / ratio)
}

pub fn vocal_activity_between(analysis: &TrackAnalysis, start: f64, end: f64) -> Option<f64> {
    let mask = &analysis.vocal_activity_mask;
    let curve = &analysis.energy_curve;
    if mask.is_empty() || mask.len() != curve.len() || end <= start {
        return None;
    }
    let mut sum = 0.0;
    let mut count = 0usize;
    for (idx, &value) in mask.iter().enumerate() {
        let time = curve[idx].time;
        if !time.is_finite() || time < start || time > end {
            continue;
        }
        if !value.is_finite() {
            continue;
        }
        sum += value;
        count += 1;
    }
    (count > 0).then_some(sum / count as f64)
}

pub fn is_vocal_clash(outgoing_activity: Option<f64>, incoming_activity: Option<f64>) -> bool {
    matches!(
        (outgoing_activity, incoming_activity),
        (Some(out), Some(inc)) if out >= VOCAL_ACTIVE_THRESHOLD && inc >= VOCAL_ACTIVE_THRESHOLD
    )
}

pub fn vocal_overlap_amount(outgoing_activity: Option<f64>, incoming_activity: Option<f64>) -> f64 {
    let (Some(out), Some(inc)) = (outgoing_activity, incoming_activity) else {
        return 0.0;
    };
    let both = out.min(inc);
    if both <= VOCAL_ACTIVE_THRESHOLD {
        return 0.0;
    }
    ((both - VOCAL_ACTIVE_THRESHOLD) / (1.0 - VOCAL_ACTIVE_THRESHOLD)).clamp(0.0, 1.0)
}

pub fn simultaneous_vocal_fraction(
    outgoing: &TrackAnalysis,
    incoming: &TrackAnalysis,
    out_start: f64,
    out_end: f64,
    in_start: f64,
    rate: f64,
) -> Option<f64> {
    let out_mask = &outgoing.vocal_activity_mask;
    let out_curve = &outgoing.energy_curve;
    let in_mask = &incoming.vocal_activity_mask;
    let in_curve = &incoming.energy_curve;
    if out_mask.is_empty() || out_mask.len() != out_curve.len() {
        return None;
    }
    if in_mask.is_empty() || in_mask.len() != in_curve.len() {
        return None;
    }
    if out_end <= out_start {
        return None;
    }
    let step = if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        1.0
    };

    let mut in_index = 0usize;
    let mut both = 0usize;
    let mut total = 0usize;
    for (idx, &out_val) in out_mask.iter().enumerate() {
        let time = out_curve[idx].time;
        if !time.is_finite() || time < out_start {
            continue;
        }
        if time > out_end {
            break;
        }
        total += 1;
        if out_val < VOCAL_ACTIVE_THRESHOLD {
            continue;
        }
        let target = in_start + (time - out_start) * step;
        while in_index + 1 < in_curve.len() && in_curve[in_index + 1].time <= target {
            in_index += 1;
        }
        if in_mask[in_index] >= VOCAL_ACTIVE_THRESHOLD {
            both += 1;
        }
    }
    (total > 0).then_some(both as f64 / total as f64)
}

pub fn audible_seconds_between(analysis: &TrackAnalysis, start: f64, end: f64) -> Option<f64> {
    let curve = &analysis.energy_curve;
    if curve.len() < 2 || end <= start {
        return None;
    }
    let mut energies: Vec<f64> = curve
        .iter()
        .map(|p| p.energy)
        .filter(|&e| e.is_finite() && e >= 0.0)
        .collect();
    if energies.is_empty() {
        return None;
    }
    energies.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let ref_idx = ((energies.len() - 1) as f64 * 0.85).floor() as usize;
    let reference = or_zero(energies[ref_idx]);
    if reference <= 0.0 {
        return Some(0.0);
    }
    let threshold = reference * AUDIBLE_ENERGY_FRACTION;
    let first = curve.first()?.time;
    let last = curve.last()?.time;
    if !first.is_finite() || !last.is_finite() || last <= first {
        return None;
    }
    let sample_seconds = (last - first) / (curve.len() - 1) as f64;
    let mut audible = 0.0;
    for point in curve {
        if !point.time.is_finite() || point.time < start || point.time > end {
            continue;
        }
        if point.energy >= threshold {
            audible += sample_seconds;
        }
    }
    Some(audible)
}

pub fn audible_start_of(analysis: &TrackAnalysis) -> f64 {
    let first_beat = (analysis.first_beat.is_finite() && analysis.first_beat > 0.0)
        .then_some(analysis.first_beat);
    [analysis.audible_start_time, analysis.pickup_time, first_beat]
        .into_iter()
        .flatten()
        .filter(|&v| v.is_finite() && v >= 0.0)
        .fold(f64::INFINITY, f64::min)
        .pipe_if_infinite(0.0)
}

trait PipeIfInf {
    fn pipe_if_infinite(self, fallback: f64) -> f64;
}

impl PipeIfInf for f64 {
    #[inline]
    fn pipe_if_infinite(self, fallback: f64) -> f64 {
        if self.is_finite() {
            self
        } else {
            fallback
        }
    }
}

pub fn nearest_value(values: &[f64], target: f64, tolerance: f64) -> Option<f64> {
    values
        .iter()
        .copied()
        .filter(|&v| v.is_finite() && (v - target).abs() <= tolerance)
        .min_by(|a, b| (a - target).abs().partial_cmp(&(b - target).abs()).unwrap_or(Ordering::Equal))
}

pub fn rank_mix_in_candidates(analysis: &TrackAnalysis) -> Vec<RankedMixCandidate> {
    let candidates: Vec<&MixCandidate> = analysis
        .mix_in_candidates
        .iter()
        .filter(|c| c.time.is_finite() && c.time >= 0.0)
        .collect();
    if candidates.is_empty() {
        return Vec::new();
    }
    let beat_seconds = {
        let bi = or_zero(analysis.beat_interval);
        if bi > 0.0 {
            bi
        } else if or_zero(analysis.bpm) > 0.0 {
            60.0 / analysis.bpm
        } else {
            0.5
        }
    };
    let audible_start = audible_start_of(analysis);
    let mut ranked: Vec<RankedMixCandidate> = candidates
        .into_iter()
        .map(|candidate| {
            let mut rank_score = or_zero(candidate.score) + mix_in_type_weight(&candidate.kind);
            if nearest_value(&analysis.downbeats, candidate.time, beat_seconds / 2.0).is_some() {
                rank_score += 0.1;
            }
            if candidate.time - audible_start < beat_seconds * 4.0 {
                rank_score -= 0.2;
            }
            if let Some(vocal) = vocal_activity_between(
                analysis,
                audible_start.max(candidate.time - beat_seconds * 16.0),
                candidate.time,
            ) {
                rank_score += (0.5 - vocal) * 0.4;
            }
            RankedMixCandidate {
                time: candidate.time,
                score: or_zero(candidate.score),
                kind: candidate.kind.clone(),
                rank_score,
                discarded_music_seconds: 0.0,
                measured: true,
            }
        })
        .collect();
    ranked.sort_by(|a, b| b.rank_score.partial_cmp(&a.rank_score).unwrap_or(Ordering::Equal));
    ranked
}

fn mix_out_candidates_of(analysis: &TrackAnalysis, content_end: f64) -> Vec<MixCandidate> {
    let supplied: Vec<&MixCandidate> = analysis
        .mix_out_candidates
        .iter()
        .filter(|c| c.time.is_finite() && c.time > 0.0)
        .collect();
    let mut candidates: Vec<MixCandidate> = supplied
        .iter()
        .map(|c| MixCandidate {
            time: c.time,
            score: or_zero(c.score),
            kind: c.kind.clone(),
        })
        .collect();
    if supplied.is_empty() {
        let mix_out = or_zero(analysis.mix_out_time);
        let outro_start = or_zero(analysis.outro_start_time);
        if mix_out > 0.0 && mix_out < content_end - 1.0 {
            candidates.push(MixCandidate {
                time: mix_out,
                score: 0.95,
                kind: "energy_cliff".to_owned(),
            });
        }
        if outro_start > 0.0 && outro_start < content_end - 1.0 {
            candidates.push(MixCandidate {
                time: outro_start,
                score: 0.9,
                kind: "outro_start".to_owned(),
            });
        }
    }
    if candidates.iter().all(|c| (c.time - content_end).abs() >= 0.05) {
        candidates.push(MixCandidate {
            time: content_end,
            score: 0.75,
            kind: "content_end".to_owned(),
        });
    }
    candidates
}

fn resolve_content_end(analysis: &TrackAnalysis, content_end: f64, duration: f64) -> f64 {
    let c = or_zero(content_end);
    if c != 0.0 {
        return c;
    }
    let ac = or_zero(analysis.content_end_time);
    if ac != 0.0 {
        return ac;
    }
    let d = or_zero(duration);
    if d != 0.0 {
        return d;
    }
    or_zero(analysis.duration)
}

pub fn rank_mix_out_candidates(
    analysis: &TrackAnalysis,
    content_end: f64,
    duration: f64,
) -> Vec<RankedMixCandidate> {
    let end = resolve_content_end(analysis, content_end, duration);
    if end <= 0.0 {
        return Vec::new();
    }
    let mut ranked: Vec<RankedMixCandidate> = mix_out_candidates_of(analysis, end)
        .into_iter()
        .map(|candidate| {
            let physical_discarded = (end - candidate.time).max(0.0);
            let measured = audible_seconds_between(analysis, candidate.time, end);
            RankedMixCandidate {
                time: candidate.time,
                score: candidate.score,
                kind: candidate.kind.clone(),
                rank_score: candidate.score + mix_out_type_score(&candidate.kind),
                discarded_music_seconds: physical_discarded.max(measured.unwrap_or(0.0)),
                measured: measured.is_some(),
            }
        })
        .filter(|c| {
            c.discarded_music_seconds <= MAX_DISCARDED_MUSIC_SECONDS
                && (end - c.time) <= MAX_DISCARDED_MUSIC_SECONDS
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.rank_score
            .partial_cmp(&a.rank_score)
            .unwrap_or(Ordering::Equal)
            .then_with(|| b.time.partial_cmp(&a.time).unwrap_or(Ordering::Equal))
    });
    ranked
}

pub fn resolve_mix_out_anchor(
    analysis: &TrackAnalysis,
    content_end: f64,
    duration: f64,
) -> MixOutAnchor {
    let end = resolve_content_end(analysis, content_end, duration);
    if let Some(best) = rank_mix_out_candidates(analysis, end, duration).into_iter().next() {
        MixOutAnchor {
            time: best.time,
            kind: best.kind,
            discarded_music_seconds: best.discarded_music_seconds,
        }
    } else {
        MixOutAnchor {
            time: end,
            kind: "content_end".to_owned(),
            discarded_music_seconds: 0.0,
        }
    }
}

pub fn assess_transition_tier(
    analysis: &TrackAnalysis,
    next_analysis: &TrackAnalysis,
    advanced: bool,
) -> TransitionPolicyVerdict {
    let outgoing_bpm = or_zero(analysis.bpm);
    let incoming_bpm = or_zero(next_analysis.bpm);
    let outgoing_conf = or_zero(analysis.beat_confidence);
    let incoming_conf = or_zero(next_analysis.beat_confidence);
    let floor_conf = outgoing_conf.min(incoming_conf);
    let mut reasons = Vec::new();

    if !(MIN_BPM..=MAX_BPM).contains(&outgoing_bpm) {
        reasons.push("outgoing-tempo".to_owned());
    }
    if !(MIN_BPM..=MAX_BPM).contains(&incoming_bpm) {
        reasons.push("incoming-tempo".to_owned());
    }
    if !reasons.is_empty() {
        return TransitionPolicyVerdict {
            tier: TransitionTier::PlainCrossfade,
            reasons,
            beat_confidence: floor_conf,
        };
    }

    if outgoing_conf < MIN_DJ_CONFIDENCE && incoming_conf < MIN_DJ_CONFIDENCE {
        return TransitionPolicyVerdict {
            tier: TransitionTier::PlainCrossfade,
            reasons: vec!["beat-confidence".to_owned()],
            beat_confidence: floor_conf,
        };
    }

    let stretch_ratio = outgoing_bpm / align_tempo_octave(outgoing_bpm, incoming_bpm);
    let tempo_too_far = if advanced {
        speed_up_between(outgoing_bpm, incoming_bpm) - 1.0 > MAX_SPEED_UP
    } else {
        (stretch_ratio - 1.0).abs() > MAX_STRETCH_DEVIATION
    };
    if tempo_too_far {
        reasons.push("tempo-distance".to_owned());
    }
    if outgoing_conf < MIN_BEATMATCH_CONFIDENCE || incoming_conf < MIN_BEATMATCH_CONFIDENCE {
        reasons.push("beat-confidence".to_owned());
    }

    let tier = if reasons.is_empty() {
        TransitionTier::Beatmatched
    } else {
        TransitionTier::DjAssisted
    };
    TransitionPolicyVerdict {
        tier,
        reasons,
        beat_confidence: floor_conf,
    }
}
