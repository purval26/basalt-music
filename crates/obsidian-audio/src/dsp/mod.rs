mod eq;
mod headroom;
mod jadoo;
mod loudness;
pub mod profiles;
mod spatial;
mod transition;

pub use eq::{EqBandConfig, EqFilterType, ParametricEq16};
pub use headroom::{
    calculate_gain_budget, compute_safe_post_gain_db, db_to_linear, effective_headroom_makeup_db,
    split_gain_budget, update_headroom, GainBudgetInputs, HeadroomState, MAX_AUTO_TRIM_DB,
    MAX_HEADROOM_DB, MAX_SAFE_OUTPUT_DBFS,
};
pub use profiles::{
    decode_dsp_backup, decode_peq_bands, default_peq_band, encode_dsp_backup,
    encode_peq_bands, sanitize_band_gains, DspBackup, DspDeviceType, DspSessionState,
    SavedEqPreset, DEFAULT_PEQ_FREQUENCIES_HZ, DSP_BACKUP_FORMAT_VERSION, EQ_BAND_COUNT,
    PEQ_MAX_BANDS,
};
pub use jadoo::{
    compute_iso226_contour_db, sbc_crest_band_cutoff_hz, DbfbMode, HdrMode, JadooDspProcessor,
    JadooDspSettings, MultiBandCompressor4, SurroundMode, ISO_DEFAULT_REFERENCE_PHON,
    ISO_MAX_BOOST_DB, ISO_MAX_PHON, ISO_MIN_PHON, JADOO_EQ_CENTERS_HZ, PULTEC_FREQUENCIES_HZ,
    SBC_CONDITIONING_CURVE_DB,
};
pub use loudness::LoudnessProcessor;
pub use spatial::SpatialAudioProcessor;
pub use transition::{
    CrossfadeFrameParams, CrossfadeRender, DjFilterMode, TransitionFilterProcessor,
};

use crate::FloatAudioProcessor;
use std::sync::{
    atomic::{fence, AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering},
    RwLock,
};

struct AtomicBand {
    seq: AtomicU64,
    kind: AtomicU8,
    frequency: AtomicU32,
    gain: AtomicU32,
    q: AtomicU32,
    enabled: AtomicBool,
}
impl AtomicBand {
    fn new() -> Self {
        let b = EqBandConfig::default();
        Self {
            seq: AtomicU64::new(0),
            kind: AtomicU8::new(b.filter_type as u8),
            frequency: AtomicU32::new(b.frequency_hz.to_bits()),
            gain: AtomicU32::new(b.gain_db.to_bits()),
            q: AtomicU32::new(b.q.to_bits()),
            enabled: AtomicBool::new(b.enabled),
        }
    }
    fn load(&self) -> EqBandConfig {
        for _ in 0..8 {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let band = EqBandConfig {
                filter_type: EqFilterType::from_u8(self.kind.load(Ordering::Relaxed)),
                frequency_hz: f32::from_bits(self.frequency.load(Ordering::Relaxed)),
                gain_db: f32::from_bits(self.gain.load(Ordering::Relaxed)),
                q: f32::from_bits(self.q.load(Ordering::Relaxed)),
                enabled: self.enabled.load(Ordering::Relaxed),
            };
            fence(Ordering::Acquire);
            if self.seq.load(Ordering::Relaxed) == s1 {
                return band;
            }
        }
        EqBandConfig::default()
    }
    fn store(&self, b: EqBandConfig) {
        let prev = self.seq.fetch_add(1, Ordering::AcqRel);
        debug_assert_eq!(prev & 1, 0, "concurrent AtomicBand writers not supported");
        self.kind.store(b.filter_type as u8, Ordering::Relaxed);
        self.frequency
            .store(b.frequency_hz.to_bits(), Ordering::Relaxed);
        self.gain.store(b.gain_db.to_bits(), Ordering::Relaxed);
        self.q.store(b.q.to_bits(), Ordering::Relaxed);
        self.enabled.store(b.enabled, Ordering::Relaxed);
        self.seq.store(prev.wrapping_add(2), Ordering::Release);
    }
}

/// UI-facing controls are atomics; the audio worker reads them without blocking.
pub struct DspParameters {
    spatial: AtomicBool,
    eq_enabled: AtomicBool,
    bypass: AtomicBool,
    normalization_gain_bits: AtomicU32,
    bands: [AtomicBand; 16],
    jadoo_version: AtomicU64,
    jadoo: RwLock<JadooDspSettings>,
}
impl Default for DspParameters {
    fn default() -> Self {
        Self {
            spatial: AtomicBool::new(false),
            eq_enabled: AtomicBool::new(false),
            bypass: AtomicBool::new(false),
            normalization_gain_bits: AtomicU32::new(1.0f32.to_bits()),
            bands: std::array::from_fn(|_| AtomicBand::new()),
            jadoo_version: AtomicU64::new(0),
            jadoo: RwLock::new(JadooDspSettings::default()),
        }
    }
}
impl DspParameters {
    pub fn set_bypass(&self, value: bool) {
        self.bypass.store(value, Ordering::Release);
    }
    pub fn is_bypassed(&self) -> bool {
        self.bypass.load(Ordering::Acquire)
    }
    pub fn set_spatial(&self, value: bool) {
        self.spatial.store(value, Ordering::Release);
        if let Ok(mut guard) = self.jadoo.write() {
            guard.surround_mode = if value {
                SurroundMode::Traditional
            } else {
                SurroundMode::Off
            };
            self.jadoo_version.fetch_add(1, Ordering::Release);
        }
    }
    pub fn set_eq_enabled(&self, value: bool) {
        self.eq_enabled.store(value, Ordering::Release);
    }
    pub fn set_eq_band(&self, index: usize, band: EqBandConfig) -> Result<(), String> {
        let target = self
            .bands
            .get(index)
            .ok_or("EQ band index must be below 16")?;
        target.store(band);
        Ok(())
    }
    pub fn reset_eq(&self) {
        for band in &self.bands {
            band.store(EqBandConfig::default());
        }
    }
    pub fn set_normalization_gain(&self, gain: f32) {
        let clamped = if gain.is_finite() {
            gain.clamp(0.0, 8.0)
        } else {
            1.0
        };
        self.normalization_gain_bits
            .store(clamped.to_bits(), Ordering::Release);
    }
    pub fn normalization_gain(&self) -> f32 {
        f32::from_bits(self.normalization_gain_bits.load(Ordering::Acquire))
    }
    pub fn set_jadoo_settings(&self, settings: JadooDspSettings) {
        self.spatial
            .store(settings.surround_mode != SurroundMode::Off, Ordering::Release);
        if let Ok(mut guard) = self.jadoo.write() {
            *guard = settings;
            self.jadoo_version.fetch_add(1, Ordering::Release);
        }
    }
    pub fn jadoo_settings(&self) -> JadooDspSettings {
        self.jadoo
            .read()
            .map(|g| *g)
            .unwrap_or_default()
    }
}

pub struct DspChain {
    spatial: SpatialAudioProcessor,
    transition: TransitionFilterProcessor,
    jadoo: JadooDspProcessor,
    eq: ParametricEq16,
    loudness: LoudnessProcessor,
    headroom: HeadroomState,
    last_jadoo_settings: JadooDspSettings,
    last_jadoo_version: u64,
    bypass: bool,
}
impl Default for DspChain {
    fn default() -> Self {
        Self {
            spatial: SpatialAudioProcessor::default(),
            transition: TransitionFilterProcessor::default(),
            jadoo: JadooDspProcessor::default(),
            eq: ParametricEq16::default(),
            loudness: LoudnessProcessor::default(),
            headroom: HeadroomState {
                active_threshold_db: LoudnessProcessor::base_limiter_threshold_db(),
                ..HeadroomState::default()
            },
            last_jadoo_settings: JadooDspSettings::default(),
            last_jadoo_version: 0,
            bypass: false,
        }
    }
}
impl DspChain {
    pub fn headroom_state(&self) -> HeadroomState {
        self.headroom
    }
    pub fn set_transition(&mut self, mode: DjFilterMode, progress: f32, incoming: bool) {
        self.transition.configure(mode, progress, incoming);
    }
    pub fn set_transition_cutoffs(&mut self, low_pass_hz: f32, high_pass_hz: f32) {
        self.transition.set_cutoffs(low_pass_hz, high_pass_hz);
    }
    pub fn open_transition(&mut self) {
        self.transition.open();
    }
    pub fn sync_parameters(&mut self, params: &DspParameters) {
        let base_threshold_db = LoudnessProcessor::base_limiter_threshold_db();
        self.bypass = params.is_bypassed();
        if self.bypass {
            self.spatial.set_mode(SurroundMode::Off);
            self.eq.set_enabled(false);
            self.loudness.set_normalization_gain(1.0);
            self.loudness.set_limiter_staging(base_threshold_db, 0.0);
            self.headroom = HeadroomState {
                active_threshold_db: base_threshold_db,
                ..HeadroomState::default()
            };
            return;
        }
        let jadoo_ver = params.jadoo_version.load(Ordering::Acquire);
        if jadoo_ver != self.last_jadoo_version {
            if let Ok(guard) = params.jadoo.try_read() {
                let settings = *guard;
                self.spatial.set_mode(settings.surround_mode);
                self.jadoo.update_settings(settings);
                self.last_jadoo_settings = settings;
                self.last_jadoo_version = jadoo_ver;
            }
        } else if !params.spatial.load(Ordering::Acquire) {
            self.spatial.set_mode(SurroundMode::Off);
            self.last_jadoo_settings.surround_mode = SurroundMode::Off;
        }
        let eq_enabled = params.eq_enabled.load(Ordering::Acquire);
        self.eq.set_enabled(eq_enabled);
        let mut pre_eq_bass_peak_db = 0.0f32;
        let mut pre_eq_treble_peak_db = 0.0f32;
        for (index, band) in params.bands.iter().enumerate() {
            let cfg = band.load();
            if eq_enabled && cfg.enabled && cfg.gain_db.is_finite() && cfg.gain_db > 0.0 {
                if cfg.frequency_hz <= 250.0 {
                    pre_eq_bass_peak_db = pre_eq_bass_peak_db.max(cfg.gain_db);
                } else if cfg.frequency_hz >= 2_500.0 {
                    pre_eq_treble_peak_db = pre_eq_treble_peak_db.max(cfg.gain_db);
                }
            }
            let _ = self.eq.set_band(index, cfg);
        }
        let settings = self.last_jadoo_settings;
        let tube_active = settings.analog_bass_enabled && settings.tube_drive > 0.01;
        let inputs = GainBudgetInputs {
            dbfb_mode: settings.dbfb_mode,
            analog_bass_enabled: settings.analog_bass_enabled,
            tube_warmth_enabled: tube_active,
            tube_warmth_intensity: if tube_active {
                settings.tube_warmth
            } else {
                0.0
            },
            surround_mode: settings.surround_mode,
            pre_eq_bass_peak_db,
            pre_eq_treble_peak_db,
            ..GainBudgetInputs::default()
        };
        let headroom = update_headroom(&inputs, base_threshold_db, 0.0, 0.0, true, true);
        self.headroom = headroom;
        self.loudness
            .set_limiter_staging(headroom.active_threshold_db, headroom.safe_post_gain_db);
        self.loudness
            .set_normalization_gain(params.normalization_gain());
    }
}
impl FloatAudioProcessor for DspChain {
    fn prepare(&mut self, sample_rate: u32, channels: usize) {
        self.spatial.prepare(sample_rate, channels);
        self.transition.prepare(sample_rate, channels);
        self.jadoo.prepare(sample_rate, channels);
        self.eq.prepare(sample_rate, channels);
        self.loudness.prepare(sample_rate, channels);
    }
    fn process(&mut self, samples: &mut [f32]) {
        if self.bypass {
            self.transition.process(samples);
            return;
        }
        self.spatial.process(samples);
        self.transition.process(samples);
        self.jadoo.process(samples);
        self.eq.process(samples);
        self.loudness.process(samples);
    }
    fn reset(&mut self) {
        self.spatial.reset();
        self.transition.reset();
        self.jadoo.reset();
        self.eq.reset();
        self.loudness.reset();
    }
}
