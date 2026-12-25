pub type DiagnosticLogSink = fn(&str, &str, &str);

static DIAGNOSTIC_LOG_SINK: std::sync::OnceLock<DiagnosticLogSink> = std::sync::OnceLock::new();

pub fn set_diagnostic_log_sink(sink: DiagnosticLogSink) {
    let _ = DIAGNOSTIC_LOG_SINK.set(sink);
}

pub(crate) fn __emit_diagnostic_log(args: std::fmt::Arguments<'_>) {
    if let Some(sink) = DIAGNOSTIC_LOG_SINK.get() {
        let msg = args.to_string();
        sink("", "audio", &msg);
    }
}

pub mod automix;
pub mod beat_meter;
mod decoder;
pub mod download;
pub mod dsp;
mod engine;
pub mod flac;
pub mod flac_cache;
pub mod local_scanner;
pub mod tag_writer;
pub use tag_writer::{build_id3v23_tag, build_vorbis_comment_payload, write_audio_tags, write_flac_tags, write_mp3_tags, AudioMetadata};
pub use local_scanner::{infer_artist_title_from_stem, is_supported_audio_extension, scan_local_folder, LocalAudioEntry};
pub mod output_policy;
pub mod playback_fallback;
mod mixer;
mod processor;
mod state;
pub mod wasapi_exclusive;

pub use playback_fallback::{
    extract_http_status, extract_retry_after_ms, format_terminal_playback_error,
    is_confirmed_unavailable_error, should_force_fresh_on_playback_error, PlaybackFallback,
    StreamRetryDecision, StreamRetryState,
};

pub use automix::{
    analyze_file, analyze_file_with_limit, analyze_samples, assess_transition_tier,
    plan_transition, plan_wsola_transition, synthesize_analysis, AutomixPerformanceMode,
    CrossfadeMode, EnergySample, FilterTransitionVariant, MixCandidate, MixOutAnchor,
    PlanRequest, PlannedTransitionStyle, RankedMixCandidate, TrackAnalysis, TrackAnalyzer,
    TransitionPlan, TransitionPolicyVerdict, TransitionTier, TransitionTrackInfo, WsolaPlanResult,
};

pub use decoder::{is_opus_decoder_available, AudioDecoder, TrackInfo};
pub use download::{
    download_remote_bounded, download_remote_bounded_with, download_remote_progressive,
    parse_content_range, parse_query_clen, parse_query_client, shared_blocking_client,
    ProgressiveState, TempFileCleanup, PROGRESSIVE_INITIAL_BYTES,
};
pub use dsp::{
    decode_dsp_backup, decode_peq_bands, default_peq_band, encode_dsp_backup,
    encode_peq_bands, sanitize_band_gains, DspBackup, DspDeviceType, DspSessionState,
    SavedEqPreset, DEFAULT_PEQ_FREQUENCIES_HZ, DSP_BACKUP_FORMAT_VERSION, EQ_BAND_COUNT,
    PEQ_MAX_BANDS,
    compute_iso226_contour_db, sbc_crest_band_cutoff_hz, CrossfadeFrameParams, CrossfadeRender,
    DbfbMode, DjFilterMode, DspParameters, EqBandConfig, EqFilterType, HdrMode, JadooDspProcessor,
    JadooDspSettings, LoudnessProcessor, MultiBandCompressor4, ParametricEq16,
    SpatialAudioProcessor, SurroundMode, TransitionFilterProcessor,
};
pub use engine::{AudioEngine, StreamCompleteCallback};
pub use flac::{
    flac_encode_pcm, flac_probe_format, flac_verify_file, transcode_to_flac, FlacStreamInfo,
    FlacVerifyReport,
};
pub use flac_cache::{
    FlacCacheManager, FlacCacheStats, FLAC_CACHE_FORMAT_VERSION, FLAC_CACHE_MAX_AGE_MS,
    FLAC_CACHE_MAX_BYTES,
};
pub use mixer::{
    clamp_fade_ms, equal_power_gains, headroom_trim, TransitionStyle, INCOMING_CUE_MS, MAX_FADE_MS,
    MAX_MANUAL_FADE_MS, MIN_FADE_MS,
};
pub use processor::FloatAudioProcessor;
pub use state::{PlaybackSnapshot, PlaybackState};
pub use output_policy::{
    classify_route_kind, evaluate_output_policy_status, infer_bluetooth_codec_hint,
    resolve_bit_perfect_encoding, should_use_float_output, AudioOutputPolicyStatus,
    AudioRouteKind, OutputPcmMode, PcmEncoding,
};
pub use wasapi_exclusive::{
    detect_spatial_capabilities, list_output_devices, AudioOutputDeviceInfo, AudioOutputMode,
    SpatialSoundCapabilities,
};

#[cfg(test)]
mod tests;
