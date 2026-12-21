use serde::{Deserialize, Serialize};

pub const MIN_FADE_MS: u64 = 4_000;
pub const MAX_FADE_MS: u64 = 12_000;
pub const MAX_MANUAL_FADE_MS: u64 = 30_000;
pub const INCOMING_CUE_MS: u64 = 450;

#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TransitionStyle {
    Gapless = 0,
    #[default]
    EqualPower = 1,
    DjSweep = 2,
    DjBassHandoff = 3,
    DjEchoRide = 4,
}
impl TransitionStyle {
    pub(crate) fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::Gapless,
            2 => Self::DjSweep,
            3 => Self::DjBassHandoff,
            4 => Self::DjEchoRide,
            _ => Self::EqualPower,
        }
    }
}

pub fn clamp_fade_ms(duration_ms: u64, manual: bool) -> u64 {
    duration_ms.clamp(
        MIN_FADE_MS,
        if manual {
            MAX_MANUAL_FADE_MS
        } else {
            MAX_FADE_MS
        },
    )
}

pub fn equal_power_gains(progress: f32) -> (f32, f32) {
    let p = progress.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    (p.cos(), p.sin())
}

pub fn headroom_trim(g_out: f32, g_in: f32) -> f32 {
    let sum = g_out.max(0.0) + g_in.max(0.0);
    if sum <= 1.0 {
        1.0
    } else {
        (1.0 / sum.sqrt()).max(0.5)
    }
}

#[cfg(test)]
mod tests {
    use super::{equal_power_gains, headroom_trim};

    #[test]
    fn equal_power_trim_preserves_overlap_headroom() {
        let (out, incoming) = equal_power_gains(0.5);
        assert!((out - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        assert!((incoming - out).abs() < 1e-6);
        assert!(
            (headroom_trim(out, incoming) - (1.0 / (out + incoming).sqrt()).max(0.5)).abs() < 1e-6
        );
        assert_eq!(headroom_trim(1.0, 1.0), 0.70710677);
        assert_eq!(headroom_trim(0.0, 0.0), 1.0);
        assert_eq!(headroom_trim(0.5, 0.4), 1.0);
    }
}
