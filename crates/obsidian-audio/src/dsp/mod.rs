mod eq;
mod loudness;
mod spatial;
mod transition;

pub use eq::{EqBandConfig, EqFilterType, ParametricEq16};
pub use loudness::LoudnessProcessor;
pub use spatial::SpatialAudioProcessor;
pub use transition::{DjFilterMode, TransitionFilterProcessor};

use crate::FloatAudioProcessor;
use std::sync::atomic::{fence, AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};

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

/// UI-facing controls are atomics; the audio worker reads them without locks.
pub struct DspParameters {
    spatial: AtomicBool,
    eq_enabled: AtomicBool,
    bands: [AtomicBand; 16],
}
impl Default for DspParameters {
    fn default() -> Self {
        Self {
            spatial: AtomicBool::new(false),
            eq_enabled: AtomicBool::new(false),
            bands: std::array::from_fn(|_| AtomicBand::new()),
        }
    }
}
impl DspParameters {
    pub fn set_spatial(&self, value: bool) {
        self.spatial.store(value, Ordering::Release);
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
}

pub struct DspChain {
    spatial: SpatialAudioProcessor,
    transition: TransitionFilterProcessor,
    eq: ParametricEq16,
    loudness: LoudnessProcessor,
}
impl Default for DspChain {
    fn default() -> Self {
        Self {
            spatial: SpatialAudioProcessor::default(),
            transition: TransitionFilterProcessor::default(),
            eq: ParametricEq16::default(),
            loudness: LoudnessProcessor::default(),
        }
    }
}
impl DspChain {
    pub fn set_transition(&mut self, mode: DjFilterMode, progress: f32, incoming: bool) {
        self.transition.configure(mode, progress, incoming);
    }
    pub fn sync_parameters(&mut self, params: &DspParameters) {
        self.spatial
            .set_enabled(params.spatial.load(Ordering::Acquire));
        self.eq
            .set_enabled(params.eq_enabled.load(Ordering::Acquire));
        for (index, band) in params.bands.iter().enumerate() {
            let _ = self.eq.set_band(index, band.load());
        }
    }
}
impl FloatAudioProcessor for DspChain {
    fn prepare(&mut self, sample_rate: u32, channels: usize) {
        self.spatial.prepare(sample_rate, channels);
        self.transition.prepare(sample_rate, channels);
        self.eq.prepare(sample_rate, channels);
        self.loudness.prepare(sample_rate, channels);
    }
    fn process(&mut self, samples: &mut [f32]) {
        self.spatial.process(samples);
        self.transition.process(samples);
        self.eq.process(samples);
        self.loudness.process(samples);
    }
    fn reset(&mut self) {
        self.spatial.reset();
        self.transition.reset();
        self.eq.reset();
        self.loudness.reset();
    }
}
