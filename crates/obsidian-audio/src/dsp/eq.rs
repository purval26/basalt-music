use crate::FloatAudioProcessor;
use serde::{Deserialize, Serialize};

const BANDS: usize = 16;
const COEFFICIENT_RAMP: f32 = 0.05;

#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EqFilterType {
    #[default]
    Peaking = 0,
    LowShelf = 1,
    HighShelf = 2,
    LowPass = 3,
    HighPass = 4,
    BandPass = 5,
    Notch = 6,
    AllPass = 7,
}

impl EqFilterType {
    pub(crate) fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::LowShelf,
            2 => Self::HighShelf,
            3 => Self::LowPass,
            4 => Self::HighPass,
            5 => Self::BandPass,
            6 => Self::Notch,
            7 => Self::AllPass,
            _ => Self::Peaking,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct EqBandConfig {
    pub filter_type: EqFilterType,
    pub frequency_hz: f32,
    pub gain_db: f32,
    pub q: f32,
    pub enabled: bool,
}

impl Default for EqBandConfig {
    fn default() -> Self {
        Self {
            filter_type: EqFilterType::Peaking,
            frequency_hz: 1_000.0,
            gain_db: 0.0,
            q: 0.707,
            enabled: false,
        }
    }
}

#[derive(Clone, Copy)]
struct Coeff {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}
impl Default for Coeff {
    fn default() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }
}
impl Coeff {
    fn step(&mut self, target: Self) {
        self.b0 += (target.b0 - self.b0) * COEFFICIENT_RAMP;
        self.b1 += (target.b1 - self.b1) * COEFFICIENT_RAMP;
        self.b2 += (target.b2 - self.b2) * COEFFICIENT_RAMP;
        self.a1 += (target.a1 - self.a1) * COEFFICIENT_RAMP;
        self.a2 += (target.a2 - self.a2) * COEFFICIENT_RAMP;
    }
}

#[derive(Clone, Copy, Default)]
struct BiquadState {
    z1: f32,
    z2: f32,
}

pub struct ParametricEq16 {
    enabled: bool,
    sample_rate: f32,
    channels: usize,
    bands: [EqBandConfig; BANDS],
    current: [Coeff; BANDS],
    states: Vec<BiquadState>,
    ramp_counter: usize,
}

impl Default for ParametricEq16 {
    fn default() -> Self {
        Self {
            enabled: false,
            sample_rate: 48_000.0,
            channels: 2,
            bands: [EqBandConfig::default(); BANDS],
            current: [Coeff::default(); BANDS],
            states: vec![BiquadState::default(); BANDS * 2],
            ramp_counter: 0,
        }
    }
}

impl ParametricEq16 {
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }
    pub fn set_band(&mut self, index: usize, mut band: EqBandConfig) -> Result<(), String> {
        if index >= BANDS {
            return Err(format!("EQ band index must be below {BANDS}"));
        }
        band.frequency_hz = band.frequency_hz.clamp(20.0, 20_000.0);
        band.gain_db = band.gain_db.clamp(-15.0, 15.0);
        band.q = band.q.clamp(0.1, 18.0);
        self.bands[index] = band;
        Ok(())
    }
    pub fn reset_bands(&mut self) {
        self.bands = [EqBandConfig::default(); BANDS];
        self.states.fill(BiquadState::default());
    }
    fn targets(&self) -> [Coeff; BANDS] {
        std::array::from_fn(|index| {
            if self.bands[index].enabled {
                coefficients(self.bands[index], self.sample_rate)
            } else {
                Coeff::default()
            }
        })
    }
}

impl FloatAudioProcessor for ParametricEq16 {
    fn prepare(&mut self, sample_rate: u32, channels: usize) {
        self.sample_rate = sample_rate.max(1) as f32;
        self.channels = channels.max(1);
        self.current = self.targets();
        self.states.resize(BANDS * self.channels, BiquadState::default());
        self.states.fill(BiquadState::default());
    }
    fn process(&mut self, samples: &mut [f32]) {
        if !self.enabled {
            return;
        }
        let channels = self.channels.max(1);
        if self.states.len() != BANDS * channels {
            self.states.resize(BANDS * channels, BiquadState::default());
        }
        let targets = self.targets();
        for frame in samples.chunks_mut(channels) {
            self.ramp_counter += 1;
            if self.ramp_counter >= 64 {
                self.ramp_counter = 0;
                for (current, target) in self.current.iter_mut().zip(targets) {
                    current.step(target);
                }
            }
            for (channel, sample) in frame.iter_mut().enumerate() {
                let mut value = *sample;
                for band in 0..BANDS {
                    let c = self.current[band];
                    let state = &mut self.states[band * channels + channel];
                    let out = c.b0 * value + state.z1;
                    state.z1 = c.b1 * value - c.a1 * out + state.z2;
                    state.z2 = c.b2 * value - c.a2 * out;
                    value = out;
                }
                *sample = if value.is_finite() { value } else { 0.0 };
            }
        }
    }
    fn reset(&mut self) {
        self.states.fill(BiquadState::default());
    }
}

fn coefficients(band: EqBandConfig, sample_rate: f32) -> Coeff {
    let f = band
        .frequency_hz
        .clamp(20.0, (sample_rate * 0.49).max(20.0));
    let w0 = 2.0 * std::f32::consts::PI * f / sample_rate;
    let cos = w0.cos();
    let sin = w0.sin();
    let q = band.q.clamp(0.1, 18.0);
    let a = 10.0_f32.powf(band.gain_db.clamp(-15.0, 15.0) / 40.0);
    let alpha = sin / (2.0 * q);
    let (b0, b1, b2, a0, a1, a2) = match band.filter_type {
        EqFilterType::Peaking => (
            1.0 + alpha * a,
            -2.0 * cos,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos,
            1.0 - alpha / a,
        ),
        EqFilterType::LowPass => (
            (1.0 - cos) * 0.5,
            1.0 - cos,
            (1.0 - cos) * 0.5,
            1.0 + alpha,
            -2.0 * cos,
            1.0 - alpha,
        ),
        EqFilterType::HighPass => (
            (1.0 + cos) * 0.5,
            -(1.0 + cos),
            (1.0 + cos) * 0.5,
            1.0 + alpha,
            -2.0 * cos,
            1.0 - alpha,
        ),
        EqFilterType::BandPass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
        EqFilterType::Notch => (1.0, -2.0 * cos, 1.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
        EqFilterType::AllPass => (
            1.0 - alpha,
            -2.0 * cos,
            1.0 + alpha,
            1.0 + alpha,
            -2.0 * cos,
            1.0 - alpha,
        ),
        EqFilterType::LowShelf | EqFilterType::HighShelf => {
            let shelf_alpha = sin * 0.5 * ((a + 1.0 / a) * (1.0 / q - 1.0) + 2.0).max(0.0).sqrt();
            let beta = 2.0 * a.sqrt() * shelf_alpha;
            if band.filter_type == EqFilterType::LowShelf {
                (
                    a * ((a + 1.0) - (a - 1.0) * cos + beta),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - beta),
                    (a + 1.0) + (a - 1.0) * cos + beta,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - beta,
                )
            } else {
                (
                    a * ((a + 1.0) + (a - 1.0) * cos + beta),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - beta),
                    (a + 1.0) - (a - 1.0) * cos + beta,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - beta,
                )
            }
        }
    };
    if a0.abs() < 1e-12 || !a0.is_finite() {
        return Coeff::default();
    }
    let norm = 1.0 / a0;
    let coeff = Coeff {
        b0: b0 * norm,
        b1: b1 * norm,
        b2: b2 * norm,
        a1: a1 * norm,
        a2: a2 * norm,
    };
    if coeff.b0.is_finite()
        && coeff.b1.is_finite()
        && coeff.b2.is_finite()
        && coeff.a1.is_finite()
        && coeff.a2.is_finite()
    {
        coeff
    } else {
        Coeff::default()
    }
}

#[cfg(test)]
mod tests {
    use super::{EqBandConfig, EqFilterType, ParametricEq16};
    use crate::FloatAudioProcessor;
    #[test]
    fn all_filter_types_remain_finite_under_signal() {
        let mut eq = ParametricEq16::default();
        eq.prepare(48_000, 2);
        eq.set_enabled(true);
        for (index, filter_type) in [
            EqFilterType::Peaking,
            EqFilterType::LowShelf,
            EqFilterType::HighShelf,
            EqFilterType::LowPass,
            EqFilterType::HighPass,
            EqFilterType::BandPass,
            EqFilterType::Notch,
            EqFilterType::AllPass,
        ]
        .into_iter()
        .enumerate()
        {
            eq.set_band(
                index,
                EqBandConfig {
                    filter_type,
                    frequency_hz: 1_000.0,
                    gain_db: 6.0,
                    q: 0.707,
                    enabled: true,
                },
            )
            .unwrap();
        }
        let mut signal = vec![0.25; 48_000];
        eq.process(&mut signal);
        assert!(signal.iter().all(|sample| sample.is_finite()));
    }
}
