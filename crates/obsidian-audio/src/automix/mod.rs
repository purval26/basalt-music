pub mod analysis;
pub mod analyzer;
pub mod planner;
pub mod policy;
pub mod track_analyzer;

pub use analyzer::{analyze_file, analyze_file_with_limit, analyze_samples};
pub use analysis::{
    synthesize_analysis, EnergySample, MixCandidate, MixOutAnchor, RankedMixCandidate,
    TrackAnalysis, TransitionPolicyVerdict, TransitionTier, ANALYSIS_STATUS_READY,
};
pub use track_analyzer::{AutomixPerformanceMode, TrackAnalyzer};
pub use planner::{
    echo_tail_seconds, incoming_cue_point, incoming_mix_in_point, latest_incoming_cue,
    plan_transition, plan_wsola_transition, CrossfadeMode, FilterTransitionVariant, PlanRequest,
    PlannedTransitionStyle, TransitionPlan, TransitionTrackInfo, WsolaPlanResult,
    ARRANGEMENT_OVERLAP_BEATS, BED_POSITION, ECHO_REPEATS, FILTER_ECHO_AT, FILTER_SWEEP,
    HANDOFF_FRACTION, MAX_ECHO_SECONDS, MAX_INCOMING_SKIP_FRACTION,
};
pub use policy::{
    align_tempo_octave, assess_transition_tier, audible_seconds_between, audible_start_of,
    is_vocal_clash, nearest_value, rank_mix_in_candidates, rank_mix_out_candidates,
    resolve_mix_out_anchor, simultaneous_vocal_fraction, speed_up_between, vocal_activity_between,
    vocal_overlap_amount, MAX_BPM, MAX_DISCARDED_MUSIC_SECONDS, MAX_SPEED_UP,
    MAX_STRETCH_DEVIATION, MIN_BEATMATCH_CONFIDENCE, MIN_BPM, MIN_DJ_CONFIDENCE,
    VOCAL_ACTIVE_THRESHOLD, VOCAL_CLASH_TOLERANCE,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::TransitionStyle as EngineTransitionStyle;

    fn sample_analysis(id: &str, bpm: f64, confidence: f64, duration: f64) -> TrackAnalysis {
        let beat_sec = 60.0 / bpm;
        let downbeats: Vec<f64> = (0..)
            .map(|i| i as f64 * beat_sec * 4.0)
            .take_while(|&t| t < duration)
            .collect();
        TrackAnalysis {
            status: ANALYSIS_STATUS_READY.to_owned(),
            track_id: id.to_owned(),
            duration,
            bpm,
            beat_interval: beat_sec,
            beat_confidence: confidence,
            downbeats,
            key: "C major".to_owned(),
            key_confidence: 0.9,
            audible_start_time: Some(0.0),
            content_end_time: duration,
            mix_in_time: 12.0,
            ..TrackAnalysis::default()
        }
    }

    fn track_info(id: &str, duration_s: i64, title: &str, album: &str) -> TransitionTrackInfo {
        TransitionTrackInfo {
            id: id.to_owned(),
            duration_ms: duration_s * 1_000,
            title: title.to_owned(),
            artist: "Artist".to_owned(),
            album: album.to_owned(),
            album_id: album.to_owned(),
        }
    }

    #[test]
    fn octave_alignment_matches_double_and_half_time() {
        assert!((align_tempo_octave(80.0, 160.0) - 80.0).abs() < 1e-9);
        assert!((align_tempo_octave(160.0, 80.0) - 160.0).abs() < 1e-9);
        assert!((speed_up_between(80.0, 160.0) - 1.0).abs() < 1e-9);
        assert!(speed_up_between(0.0, 120.0).is_infinite());
    }

    #[test]
    fn transition_policy_ladder_degrades_explicitly() {
        let a = sample_analysis("a", 120.0, 0.8, 180.0);
        let b = sample_analysis("b", 122.0, 0.75, 180.0);
        assert_eq!(
            assess_transition_tier(&a, &b, false).tier,
            TransitionTier::Beatmatched
        );

        let far = sample_analysis("c", 145.0, 0.8, 180.0);
        let far_verdict = assess_transition_tier(&a, &far, false);
        assert_eq!(far_verdict.tier, TransitionTier::DjAssisted);
        assert!(far_verdict.reasons.contains(&"tempo-distance".to_owned()));

        let low_a = sample_analysis("a", 120.0, 0.1, 180.0);
        let low_b = sample_analysis("b", 120.0, 0.15, 180.0);
        assert_eq!(
            assess_transition_tier(&low_a, &low_b, false).tier,
            TransitionTier::PlainCrossfade
        );

        let slow = sample_analysis("s", 30.0, 0.9, 180.0);
        let slow_verdict = assess_transition_tier(&slow, &b, false);
        assert_eq!(slow_verdict.tier, TransitionTier::PlainCrossfade);
        assert_eq!(slow_verdict.reasons, vec!["outgoing-tempo"]);
    }

    #[test]
    fn plan_transition_handles_gapless_short_and_blocked_tracks() {
        let a = sample_analysis("a", 120.0, 0.8, 180.0);
        let b = sample_analysis("b", 120.0, 0.8, 180.0);
        let ta = track_info("a", 180, "Track A", "Album 1");
        let tb = track_info("b", 180, "Track B", "Album 1");

        let gapless = plan_transition(PlanRequest {
            analysis: &a,
            next_analysis: &b,
            current_track: Some(&ta),
            next_track: Some(&tb),
            current_time: 179.8,
            duration: 180.0,
            fade_seconds: 6.0,
            min_fade_seconds: 1.0,
            mode: CrossfadeMode::Smart,
            album_sequential: true,
            advanced: true,
        });
        assert_eq!(gapless.transition_style, PlannedTransitionStyle::Gapless);
        assert_eq!(gapless.to_engine_style(), EngineTransitionStyle::Gapless);
        assert!(gapless.should_start);

        let short_t = track_info("s", 30, "Interlude", "Album X");
        let short_plan = plan_transition(PlanRequest {
            analysis: &a,
            next_analysis: &b,
            current_track: Some(&short_t),
            next_track: Some(&tb),
            current_time: 28.0,
            duration: 30.0,
            fade_seconds: 6.0,
            min_fade_seconds: 1.0,
            mode: CrossfadeMode::Smart,
            album_sequential: false,
            advanced: true,
        });
        assert_eq!(short_plan.reason, "short-track-adaptive-blend");

        let live_t = track_info("l", 180, "Song (Live)", "Tour");
        let blocked_plan = plan_transition(PlanRequest {
            analysis: &a,
            next_analysis: &b,
            current_track: Some(&live_t),
            next_track: Some(&tb),
            current_time: 175.0,
            duration: 180.0,
            fade_seconds: 6.0,
            min_fade_seconds: 1.0,
            mode: CrossfadeMode::Smart,
            album_sequential: false,
            advanced: true,
        });
        assert_eq!(blocked_plan.reason, "speech-or-live-smooth-fallback");
        assert_eq!(blocked_plan.transition_style, PlannedTransitionStyle::EqualPower);
    }

    #[test]
    fn harmonic_beatmatched_pair_selects_phrase_switch() {
        let a = sample_analysis("a", 120.0, 0.85, 200.0);
        let b = sample_analysis("b", 122.0, 0.85, 200.0);
        let ta = track_info("a", 200, "Track A", "Album A");
        let tb = track_info("b", 200, "Track B", "Album B");
        let plan = plan_transition(PlanRequest {
            analysis: &a,
            next_analysis: &b,
            current_track: Some(&ta),
            next_track: Some(&tb),
            current_time: 100.0,
            duration: 200.0,
            fade_seconds: 6.0,
            min_fade_seconds: 1.0,
            mode: CrossfadeMode::Smart,
            album_sequential: false,
            advanced: false,
        });
        assert_eq!(plan.transition_style, PlannedTransitionStyle::DjBlend);
        assert_eq!(plan.reason, "before-phrase-switch");
        assert!(plan.bass_swap);
        assert_eq!(plan.echo_seconds, 0.0);
        assert_ne!(plan.to_engine_style(), EngineTransitionStyle::DjEchoRide);
    }

    #[test]
    fn echo_ride_is_never_selected_or_emitted_by_planner() {
        let a = sample_analysis("a", 95.0, 0.8, 200.0);
        let mut b = sample_analysis("b", 140.0, 0.8, 200.0);
        b.key = "F♯ major".to_owned();
        for i in 0..40 {
            let ida = format!("a-{i}");
            let idb = format!("b-{i}");
            let ta = track_info(&ida, 200, "A", "Alb A");
            let tb = track_info(&idb, 200, "B", "Alb B");
            let plan = plan_transition(PlanRequest {
                analysis: &a,
                next_analysis: &b,
                current_track: Some(&ta),
                next_track: Some(&tb),
                current_time: 100.0,
                duration: 200.0,
                fade_seconds: 6.0,
                min_fade_seconds: 1.0,
                mode: CrossfadeMode::Smart,
                album_sequential: false,
                advanced: true,
            });
            assert_ne!(plan.filter_variant, FilterTransitionVariant::EchoRide);
            assert_eq!(plan.echo_seconds, 0.0);
            assert_ne!(plan.to_engine_style(), EngineTransitionStyle::DjEchoRide);
        }
    }

    #[test]
    fn mismatched_track_id_falls_back_cleanly() {
        let a = sample_analysis("wrong-id", 120.0, 0.9, 180.0);
        let b = sample_analysis("b", 120.0, 0.9, 180.0);
        let ta = track_info("a", 180, "A", "Alb A");
        let tb = track_info("b", 180, "B", "Alb B");
        let plan = plan_transition(PlanRequest {
            analysis: &a,
            next_analysis: &b,
            current_track: Some(&ta),
            next_track: Some(&tb),
            current_time: 175.0,
            duration: 180.0,
            fade_seconds: 6.0,
            min_fade_seconds: 1.0,
            mode: CrossfadeMode::Smart,
            album_sequential: false,
            advanced: true,
        });
        assert_eq!(plan.reason, "smart-analysis-fallback");
        assert!(plan.should_start);
    }

    #[test]
    fn mix_out_candidates_respect_max_discarded_limit() {
        let mut a = sample_analysis("a", 120.0, 0.8, 180.0);
        a.mix_out_candidates = vec![
            MixCandidate {
                time: 150.0, // discards 30s > 12s -> filtered out
                score: 1.0,
                kind: "energy_cliff".to_owned(),
            },
            MixCandidate {
                time: 172.0, // discards 8s <= 12s -> kept
                score: 0.9,
                kind: "outro_start".to_owned(),
            },
        ];
        let anchor = resolve_mix_out_anchor(&a, 180.0, 180.0);
        assert_eq!(anchor.kind, "outro_start");
        assert!((anchor.time - 172.0).abs() < 1e-9);
    }

    #[test]
    fn synthesize_analysis_is_deterministic_and_plannable() {
        let a = synthesize_analysis("track-alpha", 210_000);
        let b = synthesize_analysis("track-alpha", 210_000);
        let next = synthesize_analysis("track-beta", 195_000);
        assert_eq!(a, b);
        assert!(a.is_usable());
        assert!(a.bpm >= 85.0 && a.bpm <= 145.0);
        assert_eq!(a.beat_confidence, 0.45);
        assert!(!a.downbeats.is_empty());
        assert_eq!(a.energy_curve.len(), a.vocal_activity_mask.len());
        let plan = plan_transition(PlanRequest {
            analysis: &a,
            next_analysis: &next,
            current_track: None,
            next_track: None,
            current_time: a.mix_out_time,
            duration: a.duration,
            fade_seconds: 6.0,
            min_fade_seconds: 1.0,
            mode: CrossfadeMode::Smart,
            album_sequential: false,
            advanced: true,
        });
        assert!(!plan.blocked);
        assert!(plan.fade_ms() >= 1_000);
    }
}
