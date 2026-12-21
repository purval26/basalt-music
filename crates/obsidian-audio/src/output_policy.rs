use serde::{Deserialize, Serialize};

use crate::wasapi_exclusive::{detect_spatial_capabilities, list_output_devices, AudioOutputMode};

/// Output route classification (mirrors Android `AudioRouting.Kind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AudioRouteKind {
    Speaker,
    Wired,
    Usb,
    Bluetooth,
    Hdmi,
    #[default]
    Other,
}

/// Requested PCM output mode (mirrors Android `OutputPcmMode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OutputPcmMode {
    #[default]
    Pcm16,
    Float32,
}

/// PCM encoding tiers for bit-perfect routing (mirrors Android `PcmEncoding`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PcmEncoding {
    Pcm16Bit,
    Pcm24BitPacked,
    Pcm32Bit,
    PcmFloat,
}

/// Live pipeline status snapshot (mirrors Android `AudioOutputStatus.Snapshot` + `DeviceCodecs`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioOutputPolicyStatus {
    pub active_endpoint_name: String,
    pub route_kind: AudioRouteKind,
    pub output_mode: AudioOutputMode,
    pub allow_float_output: bool,
    pub recommended_encoding: PcmEncoding,
    pub output_exact: bool,
    pub output_exact_detail: String,
    pub hardware_bit_perfect: bool,
    pub hardware_bit_perfect_detail: String,
    pub dolby_atmos_decoder_available: bool,
    pub bluetooth_codec_hint: Option<String>,
    pub dsp_format: String,
}

/// Classify a desktop output endpoint name into an `AudioRouteKind`.
pub fn classify_route_kind(endpoint_name: &str) -> AudioRouteKind {
    let lower = endpoint_name.to_ascii_lowercase();
    if lower.contains("bluetooth")
        || lower.contains("airpods")
        || lower.contains("buds")
        || lower.contains("wh-1000")
        || lower.contains("wf-1000")
        || lower.contains("hands-free")
        || lower.contains("a2dp")
        || lower.contains("bthhf")
        || lower.contains("bth")
    {
        return AudioRouteKind::Bluetooth;
    }
    if lower.contains("usb")
        || lower.contains("dac")
        || lower.contains("fiio")
        || lower.contains("schiit")
        || lower.contains("focusrite")
        || lower.contains("scarlett")
        || lower.contains("motu")
        || lower.contains("audioquest")
        || lower.contains("dragonfly")
    {
        return AudioRouteKind::Usb;
    }
    if lower.contains("hdmi")
        || lower.contains("displayport")
        || lower.contains("nvidia high definition")
        || lower.contains("amd high definition")
        || lower.contains("intel(r) display audio")
        || lower.contains("tv")
    {
        return AudioRouteKind::Hdmi;
    }
    if lower.contains("headphone")
        || lower.contains("headset")
        || lower.contains("earphone")
        || lower.contains("line out")
        || lower.contains("aux")
    {
        return AudioRouteKind::Wired;
    }
    if lower.contains("speaker")
        || lower.contains("realtek")
        || lower.contains("built-in")
        || lower.contains("internal")
    {
        return AudioRouteKind::Speaker;
    }
    AudioRouteKind::Other
}

/// Best-effort hint for Bluetooth endpoints based on advertised endpoint naming.
/// Windows does not expose a public WinRT API for active A2DP codec negotiation,
/// so we report explicit codec tags when present in the device name and otherwise
/// label Bluetooth endpoints as standard A2DP.
pub fn infer_bluetooth_codec_hint(endpoint_name: &str, route_kind: AudioRouteKind) -> Option<String> {
    if route_kind != AudioRouteKind::Bluetooth {
        return None;
    }
    let lower = endpoint_name.to_ascii_lowercase();
    if lower.contains("ldac") {
        Some("LDAC".to_owned())
    } else if lower.contains("aptx hd") || lower.contains("aptx-hd") {
        Some("aptX HD".to_owned())
    } else if lower.contains("aptx adaptive") {
        Some("aptX Adaptive".to_owned())
    } else if lower.contains("aptx") {
        Some("aptX".to_owned())
    } else if lower.contains("aac") {
        Some("AAC".to_owned())
    } else if lower.contains("hands-free") || lower.contains("hfp") {
        Some("HFP (voice)".to_owned())
    } else {
        Some("Bluetooth A2DP (codec managed by Windows)".to_owned())
    }
}

/// Route-aware float output safety decision (mirrors `AudioOutputPolicy.shouldUseFloatOutput`).
/// Built-in speakers stay capped at 16-bit integer to avoid mixer distortion; external
/// routes may use Float32 when requested and supported.
pub fn should_use_float_output(
    requested_mode: OutputPcmMode,
    route_kind: AudioRouteKind,
    advertises_pcm_float: bool,
) -> bool {
    if requested_mode != OutputPcmMode::Float32 {
        return false;
    }
    if route_kind == AudioRouteKind::Speaker {
        return false;
    }
    advertises_pcm_float
}

/// Resolves the highest-fidelity bit-perfect target encoding without needlessly
/// promoting 16-bit sources or exceeding built-in speaker limits.
pub fn resolve_bit_perfect_encoding(
    input: PcmEncoding,
    route_kind: AudioRouteKind,
    route_supports_24bit: bool,
    route_supports_float: bool,
) -> PcmEncoding {
    if input == PcmEncoding::Pcm16Bit || route_kind == AudioRouteKind::Speaker {
        return PcmEncoding::Pcm16Bit;
    }
    match input {
        PcmEncoding::Pcm16Bit => PcmEncoding::Pcm16Bit,
        PcmEncoding::Pcm24BitPacked => {
            if route_supports_24bit {
                PcmEncoding::Pcm24BitPacked
            } else if route_supports_float {
                PcmEncoding::PcmFloat
            } else {
                PcmEncoding::Pcm16Bit
            }
        }
        PcmEncoding::Pcm32Bit | PcmEncoding::PcmFloat => {
            if route_supports_float {
                PcmEncoding::PcmFloat
            } else if route_supports_24bit {
                PcmEncoding::Pcm24BitPacked
            } else {
                PcmEncoding::Pcm16Bit
            }
        }
    }
}

/// Builds a live snapshot combining endpoint routing, output mode policy,
/// Bluetooth codec hint, and Windows Spatial/Dolby Atmos availability.
pub fn evaluate_output_policy_status(
    output_mode: AudioOutputMode,
    source_sample_rate: Option<u32>,
    source_bits_per_sample: Option<u8>,
    output_sample_rate: Option<u32>,
) -> AudioOutputPolicyStatus {
    let devices = list_output_devices();
    let default_dev = devices
        .iter()
        .find(|d| d.is_default)
        .or_else(|| devices.first());
    let active_endpoint_name = default_dev
        .map(|d| d.name.clone())
        .unwrap_or_else(|| "Default Output".to_owned());
    let route_kind = classify_route_kind(&active_endpoint_name);
    let spatial = detect_spatial_capabilities();

    let input_encoding = match source_bits_per_sample.unwrap_or(16) {
        24 => PcmEncoding::Pcm24BitPacked,
        32 => PcmEncoding::Pcm32Bit,
        _ => PcmEncoding::Pcm16Bit,
    };
    let route_supports_24 = route_kind != AudioRouteKind::Speaker;
    let route_supports_float = matches!(
        route_kind,
        AudioRouteKind::Usb | AudioRouteKind::Wired | AudioRouteKind::Hdmi
    );
    let allow_float_output = should_use_float_output(
        OutputPcmMode::Float32,
        route_kind,
        route_supports_float,
    );
    let recommended_encoding = resolve_bit_perfect_encoding(
        input_encoding,
        route_kind,
        route_supports_24,
        route_supports_float,
    );

    let (output_exact, output_exact_detail) = match (source_sample_rate, output_sample_rate) {
        (Some(src), Some(out)) if src > 0 && src == out => (
            true,
            format!("Sample-rate matched ({src} Hz)"),
        ),
        (Some(src), Some(out)) if src > 0 && out > 0 => (
            false,
            format!("Resampled {src} Hz -> {out} Hz"),
        ),
        _ => (false, "No active track".to_owned()),
    };

    let hardware_bit_perfect = output_mode == AudioOutputMode::WasapiExclusive && output_exact;
    let hardware_bit_perfect_detail = if output_mode == AudioOutputMode::WasapiExclusive {
        if output_exact {
            "WASAPI Exclusive (mixer bypassed)".to_owned()
        } else {
            "WASAPI Exclusive active (rate mismatched or idle)".to_owned()
        }
    } else {
        "Shared Windows mixer mode".to_owned()
    };

    let bluetooth_codec_hint = infer_bluetooth_codec_hint(&active_endpoint_name, route_kind);

    AudioOutputPolicyStatus {
        active_endpoint_name,
        route_kind,
        output_mode,
        allow_float_output,
        recommended_encoding,
        output_exact,
        output_exact_detail,
        hardware_bit_perfect,
        hardware_bit_perfect_detail,
        dolby_atmos_decoder_available: spatial.dolby_atmos_available,
        bluetooth_codec_hint,
        dsp_format: "Float32".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_windows_endpoints() {
        assert_eq!(classify_route_kind("Speakers (Realtek(R) Audio)"), AudioRouteKind::Speaker);
        assert_eq!(classify_route_kind("Headphones (Sony WH-1000XM5)"), AudioRouteKind::Bluetooth);
        assert_eq!(classify_route_kind("FiiO K7 USB DAC"), AudioRouteKind::Usb);
        assert_eq!(classify_route_kind("DELL U2723QE (NVIDIA High Definition Audio)"), AudioRouteKind::Hdmi);
        assert_eq!(classify_route_kind("Headphones (3.5mm Aux)"), AudioRouteKind::Wired);
    }

    #[test]
    fn built_in_speaker_caps_float_and_bit_perfect_to_pcm16() {
        assert!(!should_use_float_output(OutputPcmMode::Float32, AudioRouteKind::Speaker, true));
        assert!(should_use_float_output(OutputPcmMode::Float32, AudioRouteKind::Usb, true));
        assert_eq!(
            resolve_bit_perfect_encoding(PcmEncoding::Pcm24BitPacked, AudioRouteKind::Speaker, true, true),
            PcmEncoding::Pcm16Bit
        );
        assert_eq!(
            resolve_bit_perfect_encoding(PcmEncoding::Pcm24BitPacked, AudioRouteKind::Usb, true, true),
            PcmEncoding::Pcm24BitPacked
        );
        assert_eq!(
            resolve_bit_perfect_encoding(PcmEncoding::Pcm32Bit, AudioRouteKind::Usb, true, false),
            PcmEncoding::Pcm24BitPacked
        );
    }

    #[test]
    fn bluetooth_codec_hint_detects_known_tags_and_falls_back() {
        assert_eq!(
            infer_bluetooth_codec_hint("Sony WF-1000XM5 LDAC", AudioRouteKind::Bluetooth).as_deref(),
            Some("LDAC")
        );
        assert_eq!(
            infer_bluetooth_codec_hint("Headphones (JBL Live Bluetooth)", AudioRouteKind::Bluetooth).as_deref(),
            Some("Bluetooth A2DP (codec managed by Windows)")
        );
        assert!(infer_bluetooth_codec_hint("FiiO USB DAC", AudioRouteKind::Usb).is_none());
    }
}
