use std::f32::consts::PI;

use serde::{Deserialize, Serialize};

use crate::FloatAudioProcessor;

// ── ISO 226:2003 Table 1 (29 one-third-octave frequencies, 20 Hz - 12.5 kHz) ──
const ISO_FREQ: [f64; 29] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0,
    200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0, 1000.0, 1250.0,
    1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0,
    10000.0, 12500.0,
];
const ISO_AF: [f64; 29] = [
    0.532, 0.506, 0.480, 0.455, 0.432, 0.409, 0.387, 0.367, 0.349, 0.330,
    0.315, 0.301, 0.288, 0.276, 0.267, 0.259, 0.253, 0.250, 0.246,
    0.244, 0.243, 0.243, 0.243, 0.242, 0.242, 0.245, 0.254,
    0.271, 0.301,
];
const ISO_LU: [f64; 29] = [
    -31.6, -27.2, -23.0, -19.1, -15.9, -13.0, -10.3, -8.1, -6.2, -4.5,
    -3.1, -2.0, -1.1, -0.4, 0.0, 0.3, 0.5, 0.0, -2.7,
    -4.1, -1.0, 1.7, 2.5, 1.2, -2.1, -7.1, -11.2,
    -10.7, -3.1,
];
const ISO_TF: [f64; 29] = [
    78.5, 68.7, 59.5, 51.1, 44.0, 37.5, 31.5, 26.5, 22.1, 17.9,
    14.4, 11.4, 8.6, 6.2, 4.4, 3.0, 2.2, 2.4, 3.5,
    1.7, -1.3, -4.2, -6.0, -5.4, -1.5, 6.0, 12.6,
    13.9, 12.3,
];
const REF_INDEX: usize = 17; // 1000 Hz

pub const ISO_MIN_PHON: f32 = 20.0;
pub const ISO_MAX_PHON: f32 = 90.0;
pub const ISO_DEFAULT_REFERENCE_PHON: f32 = 80.0;
pub const ISO_MAX_BOOST_DB: f32 = 12.0;

/// 15 standard JadOO EQ band centers (25 Hz .. 16 kHz).
pub const JADOO_EQ_CENTERS_HZ: [f32; 15] = [
    25.0, 40.0, 63.0, 100.0, 160.0, 250.0, 400.0, 630.0, 1000.0, 1600.0, 2500.0, 4000.0, 6300.0,
    10000.0, 16000.0,
];

/// SBC Bluetooth codec 15-band pre-conditioning curve (dB).
pub const SBC_CONDITIONING_CURVE_DB: [f32; 15] = [
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.4, -0.8, 0.5, 2.0, -6.5,
];

/// Pultec selectable low-frequency corner points (Hz).
pub const PULTEC_FREQUENCIES_HZ: [f32; 4] = [20.0, 30.0, 60.0, 100.0];

const SBC_CREST_ATTACK_MS: f32 = 1.5;
const SBC_CREST_RELEASE_MS: f32 = 60.0;
const SBC_CREST_RATIO: f32 = 3.2;
const SBC_CREST_THRESHOLD_DB: f32 = -26.0;
const SBC_CREST_KNEE_DB: f32 = 6.0;
const SBC_HEADROOM_TRIM_LINEAR: f32 = 0.891_250_9; // -1.0 dB

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SurroundMode {
    #[default]
    Off = 0,
    Traditional = 1,
    Front = 2,
    Wide = 3,
}

impl SurroundMode {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Traditional,
            2 => Self::Front,
            3 => Self::Wide,
            _ => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DbfbMode {
    #[default]
    Off = 0,
    Normal = 1,
    High = 2,
}

impl DbfbMode {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Normal,
            2 => Self::High,
            _ => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HdrMode {
    #[default]
    Pure = 0,
    Restoration = 1,
}

impl HdrMode {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Restoration,
            _ => Self::Pure,
        }
    }
}

/// Complete Android JadOO DSP control surface, stored lock-free in `DspParameters`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JadooDspSettings {
    pub surround_mode: SurroundMode,
    pub loudness_contour_enabled: bool,
    pub current_phon: f32,
    pub reference_phon: f32,
    pub loudness_amount: f32,
    pub driver_extension: f32,
    pub sbc_enabled: bool,
    pub mbc_enabled: bool,
    pub analog_bass_enabled: bool,
    pub pultec_freq_index: u8,
    pub pultec_boost: f32,
    pub pultec_cut: f32,
    pub tube_drive: f32,
    pub tube_warmth: f32,
    pub tube_drift: f32,
    pub dbfb_mode: DbfbMode,
    pub hdr_mode: HdrMode,
}

impl Default for JadooDspSettings {
    fn default() -> Self {
        Self {
            surround_mode: SurroundMode::Off,
            loudness_contour_enabled: false,
            current_phon: 65.0,
            reference_phon: ISO_DEFAULT_REFERENCE_PHON,
            loudness_amount: 0.7,
            driver_extension: 0.85,
            sbc_enabled: false,
            mbc_enabled: false,
            analog_bass_enabled: false,
            pultec_freq_index: 2, // 60 Hz
            pultec_boost: 0.0,
            pultec_cut: 0.0,
            tube_drive: 0.4,
            tube_warmth: 0.7,
            tube_drift: 0.2,
            dbfb_mode: DbfbMode::Off,
            hdr_mode: HdrMode::Pure,
        }
    }
}

impl JadooDspSettings {
    pub fn has_any_active_stage(&self) -> bool {
        self.loudness_contour_enabled
            || self.sbc_enabled
            || self.mbc_enabled
            || self.analog_bass_enabled
            || self.dbfb_mode != DbfbMode::Off
            || self.hdr_mode != HdrMode::Pure
    }
}

/// ISO 226:2003 clause 4.1 SPL at ISO table index for loudness level `phon`.
fn spl_at_iso_index(index: usize, phon: f64) -> f64 {
    let af = ISO_AF[index];
    let lu = ISO_LU[index];
    let tf = ISO_TF[index];
    let term1 = 4.47e-3 * (10.0f64.powf(0.025 * phon) - 1.15);
    let term2 = (0.4 * 10.0f64.powf(((tf + lu) / 10.0) - 9.0)).powf(af);
    let a_f = term1 + term2;
    (10.0 / af) * a_f.log10() - lu + 94.0
}

fn contour_shape_at_phon(phon: f64) -> [f64; 29] {
    let ref_spl = spl_at_iso_index(REF_INDEX, phon);
    let mut shape = [0.0f64; 29];
    for i in 0..29 {
        shape[i] = spl_at_iso_index(i, phon) - ref_spl;
    }
    shape
}

fn interpolate_iso_log_freq(values: &[f64; 29], freq_hz: f64) -> f64 {
    if freq_hz <= ISO_FREQ[0] {
        return values[0];
    }
    if freq_hz >= ISO_FREQ[28] {
        return values[28];
    }
    let log_f = freq_hz.ln();
    for i in 0..28 {
        if freq_hz >= ISO_FREQ[i] && freq_hz <= ISO_FREQ[i + 1] {
            let l0 = ISO_FREQ[i].ln();
            let l1 = ISO_FREQ[i + 1].ln();
            let t = (log_f - l0) / (l1 - l0);
            return values[i] + t * (values[i + 1] - values[i]);
        }
    }
    values[28]
}

/// Compute the 15-band ISO 226:2003 equal-loudness contour correction (dB)
/// matching Android `LoudnessContour.kt`. Never cuts bass above `reference_phon`,
/// caps individual bands at `±12 dB`, and scales frequencies < 100 Hz by `driver_extension`.
pub fn compute_iso226_contour_db(
    current_phon: f32,
    reference_phon: f32,
    driver_extension: f32,
    amount: f32,
) -> [f32; 15] {
    let ref_p = reference_phon.clamp(ISO_MIN_PHON, ISO_MAX_PHON) as f64;
    let cur_p = current_phon.clamp(ISO_MIN_PHON, ref_p as f32) as f64;
    let ext = driver_extension.clamp(0.0, 1.0);
    let amt = amount.clamp(0.0, 1.0);
    if (ref_p - cur_p).abs() < 1e-4 || amt <= 1e-4 {
        return [0.0; 15];
    }
    let cur_shape = contour_shape_at_phon(cur_p);
    let ref_shape = contour_shape_at_phon(ref_p);
    let mut delta_iso = [0.0f64; 29];
    for i in 0..29 {
        delta_iso[i] = cur_shape[i] - ref_shape[i];
    }
    let mut out = [0.0f32; 15];
    for (idx, &freq) in JADOO_EQ_CENTERS_HZ.iter().enumerate() {
        let mut db = interpolate_iso_log_freq(&delta_iso, freq as f64) as f32;
        if freq < 100.0 {
            db *= ext;
        }
        out[idx] = db.clamp(-ISO_MAX_BOOST_DB, ISO_MAX_BOOST_DB) * amt;
    }
    out
}

/// SBC high-frequency crest compressor split frequency: `(fs / 4).clamp(9000, 16000)`.
pub fn sbc_crest_band_cutoff_hz(sample_rate: u32) -> f32 {
    (sample_rate as f32 / 4.0).clamp(9_000.0, 16_000.0)
}

#[derive(Clone, Copy, Default)]
struct StereoBiquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: [f32; 2],
    z2: [f32; 2],
}

impl StereoBiquad {
    fn reset(&mut self) {
        self.z1 = [0.0; 2];
        self.z2 = [0.0; 2];
    }

    fn set_peaking(&mut self, sr: f32, freq: f32, q: f32, gain_db: f32) {
        let f = freq.clamp(15.0, sr * 0.45);
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * f / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha / a;
        self.b0 = (1.0 + alpha * a) / a0;
        self.b1 = (-2.0 * cos_w0) / a0;
        self.b2 = (1.0 - alpha * a) / a0;
        self.a1 = (-2.0 * cos_w0) / a0;
        self.a2 = (1.0 - alpha / a) / a0;
    }

    fn set_low_shelf(&mut self, sr: f32, freq: f32, gain_db: f32) {
        let f = freq.clamp(15.0, sr * 0.45);
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * f / sr;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 * 0.5 * 2.0f32.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        self.b0 = (a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha)) / a0;
        self.b1 = (2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0)) / a0;
        self.b2 = (a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha)) / a0;
        self.a1 = (-2.0 * ((a - 1.0) + (a + 1.0) * cos_w0)) / a0;
        self.a2 = ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha) / a0;
    }

    fn set_high_shelf(&mut self, sr: f32, freq: f32, gain_db: f32) {
        let f = freq.clamp(15.0, sr * 0.45);
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * f / sr;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 * 0.5 * 2.0f32.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        self.b0 = (a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha)) / a0;
        self.b1 = (-2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0)) / a0;
        self.b2 = (a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha)) / a0;
        self.a1 = (2.0 * ((a - 1.0) - (a + 1.0) * cos_w0)) / a0;
        self.a2 = ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha) / a0;
    }

    fn set_lowpass(&mut self, sr: f32, freq: f32, q: f32) {
        let f = freq.clamp(15.0, sr * 0.45);
        let w0 = 2.0 * PI * f / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha;
        self.b0 = ((1.0 - cos_w0) * 0.5) / a0;
        self.b1 = (1.0 - cos_w0) / a0;
        self.b2 = ((1.0 - cos_w0) * 0.5) / a0;
        self.a1 = (-2.0 * cos_w0) / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    fn set_highpass(&mut self, sr: f32, freq: f32, q: f32) {
        let f = freq.clamp(15.0, sr * 0.45);
        let w0 = 2.0 * PI * f / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha;
        self.b0 = ((1.0 + cos_w0) * 0.5) / a0;
        self.b1 = -(1.0 + cos_w0) / a0;
        self.b2 = ((1.0 + cos_w0) * 0.5) / a0;
        self.a1 = (-2.0 * cos_w0) / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    #[inline]
    fn process_sample(&mut self, ch: usize, x: f32) -> f32 {
        let y = self.b0 * x + self.z1[ch];
        self.z1[ch] = self.b1 * x - self.a1 * y + self.z2[ch];
        self.z2[ch] = self.b2 * x - self.a2 * y;
        y
    }
}

/// Soft-knee stereo-linked envelope compressor used by SBC HF crest and 4-band MBC.
#[derive(Clone, Copy)]
struct BandCompressor {
    threshold_db: f32,
    ratio: f32,
    knee_db: f32,
    makeup_linear: f32,
    attack_coeff: f32,
    release_coeff: f32,
    env: f32,
}

impl BandCompressor {
    fn new(threshold_db: f32, ratio: f32, knee_db: f32, makeup_db: f32) -> Self {
        Self {
            threshold_db,
            ratio,
            knee_db,
            makeup_linear: 10.0f32.powf(makeup_db / 20.0),
            attack_coeff: 0.01,
            release_coeff: 0.001,
            env: 0.0,
        }
    }

    fn prepare(&mut self, sr: f32, attack_ms: f32, release_ms: f32) {
        self.attack_coeff = 1.0 - (-1.0 / (sr * (attack_ms * 1e-3).max(1e-4))).exp();
        self.release_coeff = 1.0 - (-1.0 / (sr * (release_ms * 1e-3).max(1e-4))).exp();
        self.env = 0.0;
    }

    #[inline]
    fn gain_for_stereo(&mut self, l: f32, r: f32) -> f32 {
        let level = l.abs().max(r.abs());
        let coeff = if level > self.env {
            self.attack_coeff
        } else {
            self.release_coeff
        };
        self.env += (level - self.env) * coeff;
        let db = 20.0 * self.env.max(1e-6).log10();
        let half_knee = self.knee_db * 0.5;
        let overshoot = db - self.threshold_db;
        let gr_db = if overshoot <= -half_knee {
            0.0
        } else if overshoot >= half_knee {
            overshoot * (1.0 - 1.0 / self.ratio)
        } else {
            let x = overshoot + half_knee;
            ((1.0 - 1.0 / self.ratio) * x * x) / (2.0 * self.knee_db.max(0.01))
        };
        10.0f32.powf(-gr_db / 20.0) * self.makeup_linear
    }
}

/// 4-band stereo multi-band compressor (Sub/Bass <120Hz, Low-Mid 120-800Hz, High-Mid 800-4kHz, Air >4kHz).
pub struct MultiBandCompressor4 {
    lp1: StereoBiquad,
    hp1: StereoBiquad,
    lp2: StereoBiquad,
    hp2: StereoBiquad,
    lp3: StereoBiquad,
    hp3: StereoBiquad,
    comp: [BandCompressor; 4],
}

impl Default for MultiBandCompressor4 {
    fn default() -> Self {
        Self {
            lp1: StereoBiquad::default(),
            hp1: StereoBiquad::default(),
            lp2: StereoBiquad::default(),
            hp2: StereoBiquad::default(),
            lp3: StereoBiquad::default(),
            hp3: StereoBiquad::default(),
            comp: [
                BandCompressor::new(-18.0, 2.8, 6.0, 1.0), // Sub/Bass
                BandCompressor::new(-16.0, 2.2, 6.0, 0.5), // Low-Mid
                BandCompressor::new(-16.0, 2.4, 6.0, 0.5), // High-Mid
                BandCompressor::new(-20.0, 2.6, 6.0, 0.8), // Air
            ],
        }
    }
}

impl MultiBandCompressor4 {
    pub fn prepare(&mut self, sample_rate: u32) {
        let sr = sample_rate.max(8_000) as f32;
        let q = std::f32::consts::FRAC_1_SQRT_2;
        self.lp1.set_lowpass(sr, 120.0, q);
        self.hp1.set_highpass(sr, 120.0, q);
        self.lp2.set_lowpass(sr, 800.0, q);
        self.hp2.set_highpass(sr, 800.0, q);
        self.lp3.set_lowpass(sr, 4_000.0, q);
        self.hp3.set_highpass(sr, 4_000.0, q);
        self.comp[0].prepare(sr, 12.0, 120.0);
        self.comp[1].prepare(sr, 8.0, 90.0);
        self.comp[2].prepare(sr, 5.0, 70.0);
        self.comp[3].prepare(sr, 3.0, 50.0);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.lp1.reset();
        self.hp1.reset();
        self.lp2.reset();
        self.hp2.reset();
        self.lp3.reset();
        self.hp3.reset();
        for c in &mut self.comp {
            c.env = 0.0;
        }
    }

    #[inline]
    pub fn process_frame(&mut self, l: f32, r: f32) -> (f32, f32) {
        let b0_l = self.lp1.process_sample(0, l);
        let b0_r = self.lp1.process_sample(1, r);
        let hi1_l = self.hp1.process_sample(0, l);
        let hi1_r = self.hp1.process_sample(1, r);

        let b1_l = self.lp2.process_sample(0, hi1_l);
        let b1_r = self.lp2.process_sample(1, hi1_r);
        let hi2_l = self.hp2.process_sample(0, hi1_l);
        let hi2_r = self.hp2.process_sample(1, hi1_r);

        let b2_l = self.lp3.process_sample(0, hi2_l);
        let b2_r = self.lp3.process_sample(1, hi2_r);
        let b3_l = self.hp3.process_sample(0, hi2_l);
        let b3_r = self.hp3.process_sample(1, hi2_r);

        let g0 = self.comp[0].gain_for_stereo(b0_l, b0_r);
        let g1 = self.comp[1].gain_for_stereo(b1_l, b1_r);
        let g2 = self.comp[2].gain_for_stereo(b2_l, b2_r);
        let g3 = self.comp[3].gain_for_stereo(b3_l, b3_r);

        (
            b0_l * g0 + b1_l * g1 + b2_l * g2 + b3_l * g3,
            b0_r * g0 + b1_r * g1 + b2_r * g2 + b3_r * g3,
        )
    }
}

/// Unified Android JadOO DSP stage processor (AnalogBass/Pultec + Tube Warmth,
/// DBFB, HDR Restoration, ISO 226:2003 Loudness Contour + SBC 15-band curve &
/// HF crest compressor, and 4-Band MBC).
pub struct JadooDspProcessor {
    sample_rate: u32,
    channels: usize,
    settings: JadooDspSettings,
    // Pultec boost + cut
    pultec_boost_filter: StereoBiquad,
    pultec_cut_filter: StereoBiquad,
    // DBFB low shelf
    dbfb_filter: StereoBiquad,
    // HDR high shelf
    hdr_filter: StereoBiquad,
    // Combined ISO 226 + SBC 15-band bank
    contour_filters: [StereoBiquad; 15],
    contour_active: [bool; 15],
    // SBC HF crest splitter + compressor
    sbc_lp: StereoBiquad,
    sbc_hp: StereoBiquad,
    sbc_comp: BandCompressor,
    // 4-band MBC
    mbc: MultiBandCompressor4,
    // Slow analog drift oscillator phase
    drift_phase: f32,
}

impl Default for JadooDspProcessor {
    fn default() -> Self {
        let mut p = Self {
            sample_rate: 48_000,
            channels: 2,
            settings: JadooDspSettings::default(),
            pultec_boost_filter: StereoBiquad::default(),
            pultec_cut_filter: StereoBiquad::default(),
            dbfb_filter: StereoBiquad::default(),
            hdr_filter: StereoBiquad::default(),
            contour_filters: [StereoBiquad::default(); 15],
            contour_active: [false; 15],
            sbc_lp: StereoBiquad::default(),
            sbc_hp: StereoBiquad::default(),
            sbc_comp: BandCompressor::new(
                SBC_CREST_THRESHOLD_DB,
                SBC_CREST_RATIO,
                SBC_CREST_KNEE_DB,
                0.0,
            ),
            mbc: MultiBandCompressor4::default(),
            drift_phase: 0.0,
        };
        p.rebuild_filters();
        p
    }
}

impl JadooDspProcessor {
    pub fn update_settings(&mut self, next: JadooDspSettings) {
        if self.settings != next {
            self.settings = next;
            self.rebuild_filters();
        }
    }

    fn rebuild_filters(&mut self) {
        let sr = self.sample_rate.max(8_000) as f32;
        let idx = (self.settings.pultec_freq_index as usize).min(PULTEC_FREQUENCIES_HZ.len() - 1);
        let pultec_freq = PULTEC_FREQUENCIES_HZ[idx];
        let boost_db = self.settings.pultec_boost.clamp(0.0, 1.0) * 8.0;
        let cut_db = -self.settings.pultec_cut.clamp(0.0, 1.0) * 4.0;
        self.pultec_boost_filter.set_low_shelf(sr, pultec_freq, boost_db);
        self.pultec_cut_filter
            .set_peaking(sr, pultec_freq * 1.45, 0.9, cut_db);

        let dbfb_db = match self.settings.dbfb_mode {
            DbfbMode::Off => 0.0,
            DbfbMode::Normal => 3.5,
            DbfbMode::High => 6.5,
        };
        self.dbfb_filter.set_low_shelf(sr, 65.0, dbfb_db);

        let hdr_db = match self.settings.hdr_mode {
            HdrMode::Pure => 0.0,
            HdrMode::Restoration => 2.5,
        };
        self.hdr_filter.set_high_shelf(sr, 6_500.0, hdr_db);

        let iso_curve = if self.settings.loudness_contour_enabled {
            compute_iso226_contour_db(
                self.settings.current_phon,
                self.settings.reference_phon,
                self.settings.driver_extension,
                self.settings.loudness_amount,
            )
        } else {
            [0.0; 15]
        };

        for i in 0..15 {
            let mut db = iso_curve[i];
            if self.settings.sbc_enabled {
                db += SBC_CONDITIONING_CURVE_DB[i];
            }
            if db.abs() > 0.05 {
                self.contour_filters[i].set_peaking(sr, JADOO_EQ_CENTERS_HZ[i], 1.41, db);
                self.contour_active[i] = true;
            } else {
                self.contour_active[i] = false;
            }
        }

        let cutoff = sbc_crest_band_cutoff_hz(self.sample_rate);
        let q = std::f32::consts::FRAC_1_SQRT_2;
        self.sbc_lp.set_lowpass(sr, cutoff, q);
        self.sbc_hp.set_highpass(sr, cutoff, q);
        self.sbc_comp
            .prepare(sr, SBC_CREST_ATTACK_MS, SBC_CREST_RELEASE_MS);
    }

    #[inline]
    fn saturate_tube(x: f32, drive: f32, warmth: f32, drift: f32) -> f32 {
        let gain = 1.0 + drive * 2.2;
        let driven = (x * gain + drift * 0.015).clamp(-4.0, 4.0);
        // Odd harmonics via tanh, even harmonics via asymmetric quadratic bias.
        let odd = driven.tanh();
        let even = (driven + 0.25 * driven * driven).tanh() - 0.12 * drive * drive;
        let wet = odd * (1.0 - warmth * 0.65) + even * (warmth * 0.65);
        let wet_norm = wet / gain.sqrt();
        x * (1.0 - drive * 0.5) + wet_norm * (drive * 0.5)
    }
}

impl FloatAudioProcessor for JadooDspProcessor {
    fn prepare(&mut self, sample_rate: u32, channels: usize) {
        self.sample_rate = sample_rate.max(8_000);
        self.channels = channels.max(1);
        self.mbc.prepare(self.sample_rate);
        self.rebuild_filters();
        self.reset();
    }

    fn process(&mut self, samples: &mut [f32]) {
        if self.channels != 2 || !self.settings.has_any_active_stage() {
            return;
        }
        let drift_inc = (2.0 * PI * 0.35) / self.sample_rate.max(1) as f32;
        let analog = self.settings.analog_bass_enabled;
        let pultec_active = analog
            && (self.settings.pultec_boost > 0.01 || self.settings.pultec_cut > 0.01);
        let drive = self.settings.tube_drive.clamp(0.0, 1.0);
        let warmth = self.settings.tube_warmth.clamp(0.0, 1.0);
        let drift_amt = self.settings.tube_drift.clamp(0.0, 1.0);
        let dbfb_active = self.settings.dbfb_mode != DbfbMode::Off;
        let hdr_active = self.settings.hdr_mode == HdrMode::Restoration;
        let sbc_active = self.settings.sbc_enabled;
        let mbc_active = self.settings.mbc_enabled;

        for frame in samples.chunks_exact_mut(2) {
            let mut l = frame[0];
            let mut r = frame[1];

            if pultec_active {
                l = self.pultec_boost_filter.process_sample(0, l);
                r = self.pultec_boost_filter.process_sample(1, r);
                l = self.pultec_cut_filter.process_sample(0, l);
                r = self.pultec_cut_filter.process_sample(1, r);
            }

            if analog && drive > 0.01 {
                self.drift_phase += drift_inc;
                if self.drift_phase > 2.0 * PI {
                    self.drift_phase -= 2.0 * PI;
                }
                let drift = self.drift_phase.sin() * drift_amt;
                l = Self::saturate_tube(l, drive, warmth, drift);
                r = Self::saturate_tube(r, drive, warmth, -drift);
            }

            if dbfb_active {
                l = self.dbfb_filter.process_sample(0, l);
                r = self.dbfb_filter.process_sample(1, r);
                if self.settings.dbfb_mode == DbfbMode::High {
                    l = (l * 1.08).tanh();
                    r = (r * 1.08).tanh();
                }
            }

            if hdr_active {
                let hl = self.hdr_filter.process_sample(0, l);
                let hr = self.hdr_filter.process_sample(1, r);
                // Subtle high-frequency harmonic restoration exciter.
                let exc_l = ((hl - l) * 2.5).tanh() * 0.12;
                let exc_r = ((hr - r) * 2.5).tanh() * 0.12;
                l = hl + exc_l;
                r = hr + exc_r;
            }

            for i in 0..15 {
                if self.contour_active[i] {
                    l = self.contour_filters[i].process_sample(0, l);
                    r = self.contour_filters[i].process_sample(1, r);
                }
            }

            if sbc_active {
                let lo_l = self.sbc_lp.process_sample(0, l);
                let lo_r = self.sbc_lp.process_sample(1, r);
                let hi_l = self.sbc_hp.process_sample(0, l);
                let hi_r = self.sbc_hp.process_sample(1, r);
                let crest_gain = self.sbc_comp.gain_for_stereo(hi_l, hi_r);
                l = (lo_l + hi_l * crest_gain) * SBC_HEADROOM_TRIM_LINEAR;
                r = (lo_r + hi_r * crest_gain) * SBC_HEADROOM_TRIM_LINEAR;
            }

            if mbc_active {
                let (ml, mr) = self.mbc.process_frame(l, r);
                l = ml;
                r = mr;
            }

            frame[0] = if l.is_finite() { l } else { 0.0 };
            frame[1] = if r.is_finite() { r } else { 0.0 };
        }
    }

    fn reset(&mut self) {
        self.pultec_boost_filter.reset();
        self.pultec_cut_filter.reset();
        self.dbfb_filter.reset();
        self.hdr_filter.reset();
        for f in &mut self.contour_filters {
            f.reset();
        }
        self.sbc_lp.reset();
        self.sbc_hp.reset();
        self.sbc_comp.env = 0.0;
        self.mbc.reset();
        self.drift_phase = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso226_contour_is_zero_at_1khz_and_boosts_bass_at_low_volume() {
        let curve = compute_iso226_contour_db(40.0, 80.0, 1.0, 1.0);
        // Band 8 is 1000 Hz -> reference frequency must be 0.0 dB.
        assert!(curve[8].abs() < 1e-4, "1 kHz band was {}", curve[8]);
        // Deep bass (25 Hz, 40 Hz, 63 Hz) must be boosted at 40 phon vs 80 phon.
        assert!(curve[0] > 5.0 && curve[0] <= ISO_MAX_BOOST_DB);
        assert!(curve[2] > 4.0);
        // Above reference phon -> never cuts bass.
        let above = compute_iso226_contour_db(90.0, 80.0, 1.0, 1.0);
        assert!(above.iter().all(|&v| v.abs() < 1e-6));
    }

    #[test]
    fn sbc_crest_cutoff_clamps_properly() {
        assert_eq!(sbc_crest_band_cutoff_hz(44_100), 11_025.0);
        assert_eq!(sbc_crest_band_cutoff_hz(48_000), 12_000.0);
        assert_eq!(sbc_crest_band_cutoff_hz(32_000), 9_000.0);
        assert_eq!(sbc_crest_band_cutoff_hz(96_000), 16_000.0);
    }

    #[test]
    fn jadoo_processor_stays_finite_with_all_stages_enabled() {
        let mut proc = JadooDspProcessor::default();
        proc.prepare(48_000, 2);
        proc.update_settings(JadooDspSettings {
            surround_mode: SurroundMode::Wide,
            loudness_contour_enabled: true,
            current_phon: 45.0,
            reference_phon: 80.0,
            loudness_amount: 0.8,
            driver_extension: 0.9,
            sbc_enabled: true,
            mbc_enabled: true,
            analog_bass_enabled: true,
            pultec_freq_index: 2,
            pultec_boost: 0.7,
            pultec_cut: 0.3,
            tube_drive: 0.6,
            tube_warmth: 0.8,
            tube_drift: 0.3,
            dbfb_mode: DbfbMode::High,
            hdr_mode: HdrMode::Restoration,
        });
        let mut buf: Vec<f32> = (0..4_096)
            .map(|i| 0.4 * (2.0 * PI * 110.0 * (i / 2) as f32 / 48_000.0).sin())
            .collect();
        proc.process(&mut buf);
        assert!(buf.iter().all(|s| s.is_finite()));
        assert!(buf.iter().any(|s| s.abs() > 0.01));
    }
}
