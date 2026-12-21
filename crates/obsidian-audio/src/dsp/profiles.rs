use serde::{Deserialize, Serialize};

use super::eq::{EqBandConfig, EqFilterType};
use super::jadoo::JadooDspSettings;

/// Standard 15-band EQ count (mirrors Android `EqBands.count`).
pub const EQ_BAND_COUNT: usize = 15;

/// Standard 16-band PEQ count (mirrors Android `DigitalFilterEngine.MAX_BANDS`).
pub const PEQ_MAX_BANDS: usize = 16;

/// Default center frequencies for the 16-band parametric EQ.
pub const DEFAULT_PEQ_FREQUENCIES_HZ: [f32; PEQ_MAX_BANDS] = [
    25.0, 40.0, 63.0, 100.0, 160.0, 250.0, 400.0, 630.0, 1_000.0, 1_600.0, 2_500.0, 4_000.0,
    6_300.0, 10_000.0, 16_000.0, 20_000.0,
];

/// Current backup JSON schema version (mirrors Android `BackupCodec.FORMAT_VERSION`).
pub const DSP_BACKUP_FORMAT_VERSION: u32 = 1;

/// Saved user EQ preset (mirrors Android `SavedEqPreset.kt`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedEqPreset {
    pub name: String,
    pub gains: Vec<f32>,
    #[serde(default)]
    pub pre_gain_db: f32,
    #[serde(default)]
    pub post_gain_db: f32,
}

impl SavedEqPreset {
    pub fn sanitized(mut self) -> Self {
        self.gains = sanitize_band_gains(&self.gains);
        self.pre_gain_db = sanitize_db(self.pre_gain_db, -12.0, 12.0);
        self.post_gain_db = sanitize_db(self.post_gain_db, -12.0, 12.0);
        self
    }
}

/// Physical output device class (mirrors Android `DeviceType.kt`).
/// Scales bass/treble extension limits, crossfeed factor, and average neutral correction curve.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DspDeviceType {
    #[default]
    General,
    Iem,
    OnEar,
    OverEar,
    CompactSpeaker,
    HomeSpeaker,
}

impl DspDeviceType {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Iem => "In-Ear Monitor",
            Self::OnEar => "On-Ear Headphones",
            Self::OverEar => "Over-Ear Headphones",
            Self::CompactSpeaker => "Compact Speaker",
            Self::HomeSpeaker => "Home Speaker",
        }
    }

    pub fn from_name(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "iem" | "in-ear monitor" => Self::Iem,
            "onear" | "on-ear" | "on-ear headphones" => Self::OnEar,
            "overear" | "over-ear" | "over-ear headphones" => Self::OverEar,
            "compactspeaker" | "compact speaker" => Self::CompactSpeaker,
            "homespeaker" | "home speaker" => Self::HomeSpeaker,
            _ => Self::General,
        }
    }

    pub fn bass_range(self) -> (f32, f32) {
        match self {
            Self::General => (1.0, 1.0),
            Self::Iem => (0.6, 0.95),
            Self::OnEar => (0.4, 0.7),
            Self::OverEar => (0.5, 0.9),
            Self::CompactSpeaker => (0.2, 0.55),
            Self::HomeSpeaker => (0.6, 1.0),
        }
    }

    pub fn treble_range(self) -> (f32, f32) {
        match self {
            Self::General => (1.0, 1.0),
            Self::Iem => (0.35, 0.9),
            Self::OnEar => (0.4, 0.75),
            Self::OverEar => (0.45, 0.9),
            Self::CompactSpeaker => (0.5, 0.8),
            Self::HomeSpeaker => (0.6, 0.95),
        }
    }

    pub fn bass_extension(self, quality_tier: f32) -> f32 {
        lerp_range(self.bass_range(), quality_tier)
    }

    pub fn treble_extension(self, quality_tier: f32) -> f32 {
        lerp_range(self.treble_range(), quality_tier)
    }

    pub fn crossfeed_factor(self) -> f32 {
        match self {
            Self::Iem => 1.0,
            Self::OnEar => 0.85,
            Self::OverEar => 0.7,
            _ => 1.0,
        }
    }

    /// Average neutral tonal correction in dB per 15-band EQ slot (exact curves from `DeviceType.kt`).
    pub fn correction_db(self, band_index: usize, quality_tier: f32) -> f32 {
        let curve: [f32; EQ_BAND_COUNT] = match self {
            Self::General => return 0.0,
            Self::Iem => [
                1.0, 0.8, 0.3, 0.0, -0.5, -0.5, -0.3, 0.0, 0.0, 0.0, -0.5, -0.8, -1.0, 0.5, 1.0,
            ],
            Self::OnEar => [
                1.5, 1.8, 1.5, 1.0, 0.5, 0.0, -0.5, -0.5, 0.0, -0.5, -1.0, -0.5, 0.0, 0.5, 1.0,
            ],
            Self::OverEar => [
                1.2, 1.0, 0.6, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.5, -0.5, -0.3, 0.3, 0.8,
            ],
            Self::CompactSpeaker => [
                0.0, 0.0, 0.5, 1.0, 0.5, -1.0, -1.5, -0.5, 0.0, 0.5, 0.5, 0.0, -0.5, 0.0, 0.0,
            ],
            Self::HomeSpeaker => [
                0.0, -0.3, -0.8, -1.0, -0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3, 0.5,
            ],
        };
        let raw = curve.get(band_index).copied().unwrap_or(0.0);
        raw * (1.0 - 0.4 * quality_tier.clamp(0.0, 1.0))
    }

    pub fn correction_curve(self, quality_tier: f32) -> [f32; EQ_BAND_COUNT] {
        let mut out = [0.0f32; EQ_BAND_COUNT];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = self.correction_db(i, quality_tier);
        }
        out
    }
}

/// Full persisted DSP session state (mirrors Android `SessionState.kt`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DspSessionState {
    pub master_enabled: bool,
    pub pre_gain: f32,
    pub post_gain: f32,
    pub hi_res_enabled: bool,
    pub dbfb_mode: String,
    pub hdr_enabled: bool,
    pub hdr_mode: String,
    pub surround_mode: String,
    pub band_gains: Vec<f32>,
    pub analog_bass_enabled: bool,
    pub analog_bass_drive: f32,
    pub analog_bass_warmth: f32,
    pub analog_bass_drift: f32,
    pub analog_bass_pultec_boost: f32,
    pub analog_bass_pultec_cut: f32,
    pub analog_bass_pultec_freq_index: usize,
    pub tube_warmth_enabled: bool,
    pub tube_warmth_intensity: f32,
    pub mobile_bass_enabled: bool,
    pub mobile_bass_intensity: f32,
    pub harmonic_exciter_enabled: bool,
    pub harmonic_exciter_intensity: f32,
    pub peq_enabled: bool,
    pub peq_bands: String,
    pub sbc_mode_enabled: bool,
    pub device_type: DspDeviceType,
    pub device_quality_tier: f32,
    pub crossfeed_enabled: bool,
    pub crossfeed_strength: f32,
    pub loudness_enabled: bool,
    pub loudness_amount: f32,
    pub loudness_reference_phon: f32,
    pub precise_gain_staging: bool,
    pub selected_preset_name: String,
}

impl Default for DspSessionState {
    fn default() -> Self {
        Self {
            master_enabled: false,
            pre_gain: 0.0,
            post_gain: 0.0,
            hi_res_enabled: false,
            dbfb_mode: "Off".to_owned(),
            hdr_enabled: false,
            hdr_mode: "Restoration".to_owned(),
            surround_mode: "Off".to_owned(),
            band_gains: vec![0.0; EQ_BAND_COUNT],
            analog_bass_enabled: false,
            analog_bass_drive: 0.4,
            analog_bass_warmth: 0.7,
            analog_bass_drift: 0.2,
            analog_bass_pultec_boost: 0.5,
            analog_bass_pultec_cut: 0.3,
            analog_bass_pultec_freq_index: 2,
            tube_warmth_enabled: false,
            tube_warmth_intensity: 0.5,
            mobile_bass_enabled: false,
            mobile_bass_intensity: 0.5,
            harmonic_exciter_enabled: false,
            harmonic_exciter_intensity: 0.5,
            peq_enabled: false,
            peq_bands: String::new(),
            sbc_mode_enabled: false,
            device_type: DspDeviceType::General,
            device_quality_tier: 0.5,
            crossfeed_enabled: false,
            crossfeed_strength: 0.5,
            loudness_enabled: false,
            loudness_amount: 0.7,
            loudness_reference_phon: 80.0,
            precise_gain_staging: true,
            selected_preset_name: String::new(),
        }
    }
}

impl DspSessionState {
    /// Overlay live `JadooDspSettings` onto this session state for backup export.
    pub fn apply_jadoo(&mut self, jadoo: &JadooDspSettings) {
        self.surround_mode = format!("{:?}", jadoo.surround_mode);
        self.loudness_enabled = jadoo.loudness_contour_enabled;
        self.loudness_amount = jadoo.loudness_amount;
        self.loudness_reference_phon = jadoo.reference_phon;
        self.sbc_mode_enabled = jadoo.sbc_enabled;
        self.analog_bass_enabled = jadoo.analog_bass_enabled;
        self.analog_bass_pultec_freq_index = jadoo.pultec_freq_index as usize;
        self.analog_bass_pultec_boost = jadoo.pultec_boost;
        self.analog_bass_pultec_cut = jadoo.pultec_cut;
        self.analog_bass_drive = jadoo.tube_drive;
        self.analog_bass_warmth = jadoo.tube_warmth;
        self.analog_bass_drift = jadoo.tube_drift;
        self.dbfb_mode = format!("{:?}", jadoo.dbfb_mode);
        self.hdr_mode = format!("{:?}", jadoo.hdr_mode);
    }
}

/// JSON backup envelope compatible with Android `BackupCodec.kt`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DspBackup {
    pub format_version: u32,
    pub session_state: DspSessionState,
    #[serde(default)]
    pub eq_presets: Vec<SavedEqPreset>,
}

impl Default for DspBackup {
    fn default() -> Self {
        Self {
            format_version: DSP_BACKUP_FORMAT_VERSION,
            session_state: DspSessionState::default(),
            eq_presets: Vec::new(),
        }
    }
}

pub fn encode_dsp_backup(
    session_state: &DspSessionState,
    eq_presets: &[SavedEqPreset],
) -> Result<String, String> {
    let backup = DspBackup {
        format_version: DSP_BACKUP_FORMAT_VERSION,
        session_state: session_state.clone(),
        eq_presets: eq_presets.iter().cloned().map(SavedEqPreset::sanitized).collect(),
    };
    serde_json::to_string_pretty(&backup).map_err(|e| format!("Failed to encode DSP backup: {e}"))
}

pub fn decode_dsp_backup(raw: &str) -> Result<DspBackup, String> {
    let mut parsed: DspBackup =
        serde_json::from_str(raw).map_err(|e| format!("Invalid DSP backup JSON: {e}"))?;
    parsed.session_state.band_gains = sanitize_band_gains(&parsed.session_state.band_gains);
    parsed.session_state.device_quality_tier =
        parsed.session_state.device_quality_tier.clamp(0.0, 1.0);
    parsed.eq_presets = parsed
        .eq_presets
        .into_iter()
        .filter(|p| !p.name.trim().is_empty())
        .map(SavedEqPreset::sanitized)
        .collect();
    Ok(parsed)
}

/// Encodes up to 16 PEQ bands into the pipe/comma format used by Android `PeqBandCodec.kt`.
pub fn encode_peq_bands(bands: &[EqBandConfig]) -> String {
    (0..PEQ_MAX_BANDS)
        .map(|i| {
            let band = bands
                .get(i)
                .copied()
                .unwrap_or_else(|| default_peq_band(i));
            let b = sanitize_peq_band(band, i);
            let type_name = filter_type_to_android_name(b.filter_type);
            format!(
                "{type_name},{},{},{},{}",
                b.frequency_hz, b.gain_db, b.q, b.enabled
            )
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// Decodes Android `PeqBandCodec` strings into a full 16-band bank.
/// Legacy 8-band profiles populate slots 0..8 and pad 8..16 with disabled defaults.
pub fn decode_peq_bands(serialized: &str) -> [EqBandConfig; PEQ_MAX_BANDS] {
    let mut out: [EqBandConfig; PEQ_MAX_BANDS] =
        std::array::from_fn(default_peq_band);
    if serialized.trim().is_empty() {
        return out;
    }
    for (index, part) in serialized.split('|').take(PEQ_MAX_BANDS).enumerate() {
        let fields: Vec<&str> = part.split(',').collect();
        if fields.len() < 5 {
            continue;
        }
        let filter_type = filter_type_from_name(fields[0]);
        let frequency_hz = fields[1]
            .trim()
            .parse::<f32>()
            .unwrap_or(DEFAULT_PEQ_FREQUENCIES_HZ[index]);
        let gain_db = fields[2].trim().parse::<f32>().unwrap_or(0.0);
        let q = fields[3].trim().parse::<f32>().unwrap_or(1.0);
        let enabled = fields[4].trim().parse::<bool>().unwrap_or(false);
        out[index] = sanitize_peq_band(
            EqBandConfig {
                filter_type,
                frequency_hz,
                gain_db,
                q,
                enabled,
            },
            index,
        );
    }
    out
}

pub fn default_peq_band(index: usize) -> EqBandConfig {
    let idx = index.min(PEQ_MAX_BANDS - 1);
    EqBandConfig {
        filter_type: EqFilterType::Peaking,
        frequency_hz: DEFAULT_PEQ_FREQUENCIES_HZ[idx],
        gain_db: 0.0,
        q: 1.0,
        enabled: false,
    }
}

fn sanitize_peq_band(band: EqBandConfig, index: usize) -> EqBandConfig {
    let fallback_freq = DEFAULT_PEQ_FREQUENCIES_HZ[index.min(PEQ_MAX_BANDS - 1)];
    let freq = if band.frequency_hz.is_finite() {
        band.frequency_hz.clamp(20.0, 20_000.0)
    } else {
        fallback_freq
    };
    let gain = sanitize_db(band.gain_db, -18.0, 18.0);
    let q = if band.q.is_finite() {
        band.q.clamp(0.1, 18.0)
    } else {
        1.0
    };
    EqBandConfig {
        filter_type: band.filter_type,
        frequency_hz: freq,
        gain_db: gain,
        q,
        enabled: band.enabled,
    }
}

fn filter_type_to_android_name(ft: EqFilterType) -> &'static str {
    match ft {
        EqFilterType::Peaking => "Peak",
        EqFilterType::LowShelf => "LowShelf",
        EqFilterType::HighShelf => "HighShelf",
        EqFilterType::LowPass => "LowPass",
        EqFilterType::HighPass => "HighPass",
        EqFilterType::BandPass => "BandPass",
        EqFilterType::Notch => "Notch",
        EqFilterType::AllPass => "AllPass",
    }
}

fn filter_type_from_name(raw: &str) -> EqFilterType {
    match raw.trim().to_ascii_lowercase().as_str() {
        "lowshelf" | "low_shelf" => EqFilterType::LowShelf,
        "highshelf" | "high_shelf" => EqFilterType::HighShelf,
        "lowpass" | "low_pass" => EqFilterType::LowPass,
        "highpass" | "high_pass" => EqFilterType::HighPass,
        "bandpass" | "band_pass" => EqFilterType::BandPass,
        "notch" => EqFilterType::Notch,
        "allpass" | "all_pass" => EqFilterType::AllPass,
        _ => EqFilterType::Peaking,
    }
}

pub fn sanitize_band_gains(gains: &[f32]) -> Vec<f32> {
    (0..EQ_BAND_COUNT)
        .map(|i| sanitize_db(gains.get(i).copied().unwrap_or(0.0), -12.0, 12.0))
        .collect()
}

fn sanitize_db(v: f32, lo: f32, hi: f32) -> f32 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        0.0
    }
}

fn lerp_range((lo, hi): (f32, f32), t: f32) -> f32 {
    lo + (hi - lo) * t.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_type_correction_and_extensions_match_android_curves() {
        assert_eq!(DspDeviceType::General.correction_db(0, 0.0), 0.0);
        assert_eq!(DspDeviceType::General.bass_extension(0.2), 1.0);
        assert_eq!(DspDeviceType::Iem.crossfeed_factor(), 1.0);
        assert_eq!(DspDeviceType::OnEar.crossfeed_factor(), 0.85);
        assert_eq!(DspDeviceType::OverEar.crossfeed_factor(), 0.7);

        let budget_iem = DspDeviceType::Iem.correction_db(0, 0.0);
        let flagship_iem = DspDeviceType::Iem.correction_db(0, 1.0);
        assert!((budget_iem - 1.0).abs() < 1e-5);
        assert!((flagship_iem - 0.6).abs() < 1e-5);
    }

    #[test]
    fn peq_band_codec_round_trips_and_pads_legacy_8_band_strings() {
        let mut bands = [default_peq_band(0); PEQ_MAX_BANDS];
        for (i, b) in bands.iter_mut().enumerate() {
            *b = default_peq_band(i);
        }
        bands[0] = EqBandConfig {
            filter_type: EqFilterType::LowShelf,
            frequency_hz: 80.0,
            gain_db: 3.5,
            q: 0.8,
            enabled: true,
        };
        let encoded = encode_peq_bands(&bands);
        let decoded = decode_peq_bands(&encoded);
        assert_eq!(decoded[0].filter_type, EqFilterType::LowShelf);
        assert!((decoded[0].frequency_hz - 80.0).abs() < 1e-3);
        assert!((decoded[0].gain_db - 3.5).abs() < 1e-3);
        assert!(decoded[0].enabled);

        let legacy = "Peak,60,2.0,1.2,true|HighShelf,12000,-1.5,0.7,true";
        let padded = decode_peq_bands(legacy);
        assert_eq!(padded.len(), PEQ_MAX_BANDS);
        assert!(padded[0].enabled);
        assert_eq!(padded[1].filter_type, EqFilterType::HighShelf);
        assert!(!padded[8].enabled);
    }

    #[test]
    fn backup_codec_round_trips_session_state_and_presets() {
        let mut state = DspSessionState::default();
        state.device_type = DspDeviceType::OverEar;
        state.device_quality_tier = 0.8;
        state.band_gains[2] = 4.0;
        let presets = vec![SavedEqPreset {
            name: "Warm Bass".to_owned(),
            gains: vec![3.0, 2.5, 1.0],
            pre_gain_db: -1.0,
            post_gain_db: 0.0,
        }];
        let json = encode_dsp_backup(&state, &presets).expect("encode backup");
        let decoded = decode_dsp_backup(&json).expect("decode backup");
        assert_eq!(decoded.format_version, DSP_BACKUP_FORMAT_VERSION);
        assert_eq!(decoded.session_state.device_type, DspDeviceType::OverEar);
        assert_eq!(decoded.session_state.band_gains.len(), EQ_BAND_COUNT);
        assert_eq!(decoded.eq_presets.len(), 1);
        assert_eq!(decoded.eq_presets[0].name, "Warm Bass");
        assert_eq!(decoded.eq_presets[0].gains.len(), EQ_BAND_COUNT);
    }
}
