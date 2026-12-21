pub mod automix;
mod decoder;
pub mod download;
mod dsp;
mod engine;
mod mixer;
mod processor;
mod state;

pub use automix::{
    assess_transition_tier, plan_transition, plan_wsola_transition, synthesize_analysis, CrossfadeMode, EnergySample,
    FilterTransitionVariant, MixCandidate, MixOutAnchor, PlanRequest, PlannedTransitionStyle,
    RankedMixCandidate, TrackAnalysis, TransitionPlan, TransitionPolicyVerdict, TransitionTier,
    TransitionTrackInfo, WsolaPlanResult,
};

pub use decoder::{AudioDecoder, TrackInfo};
pub use download::{
    download_remote_bounded, download_remote_bounded_with, download_remote_progressive,
    parse_content_range, parse_query_clen, parse_query_client, shared_blocking_client,
    ProgressiveState, TempFileCleanup, PROGRESSIVE_INITIAL_BYTES,
};
pub use dsp::{
    DjFilterMode, DspParameters, EqBandConfig, EqFilterType, LoudnessProcessor, ParametricEq16,
    SpatialAudioProcessor, TransitionFilterProcessor,
};
pub use engine::AudioEngine;
pub use mixer::{
    clamp_fade_ms, equal_power_gains, headroom_trim, TransitionStyle, INCOMING_CUE_MS, MAX_FADE_MS,
    MAX_MANUAL_FADE_MS, MIN_FADE_MS,
};
pub use processor::FloatAudioProcessor;
pub use state::{PlaybackSnapshot, PlaybackState};

#[cfg(test)]
mod tests;
