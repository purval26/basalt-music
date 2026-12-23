use super::jadoo::{DbfbMode, SurroundMode};

/// Maximum amount the gain budget may pull the limiter threshold down (dB).
/// Mirrors Android `DspEngine.MAX_HEADROOM_DB`.
pub const MAX_HEADROOM_DB: f32 = 2.0;

/// Automatic input trim ceiling (dB). Deliberately zero to match Android
/// `DspEngine.MAX_AUTO_TRIM_DB`: narrowband boosts should not drop broadband
/// program level.
pub const MAX_AUTO_TRIM_DB: f32 = 0.0;

/// Post-limiter safety ceiling (dBFS) preventing makeup + rounding from clipping.
/// Mirrors Android `DspEngine.computeSafePostGainDb`.
pub const MAX_SAFE_OUTPUT_DBFS: f32 = -0.3;

/// Inputs to [`calculate_gain_budget`], matching Android `DspEngine.calculateGainBudget`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GainBudgetInputs {
    pub hi_res_enabled: bool,
    pub dbfb_mode: DbfbMode,
    pub analog_bass_enabled: bool,
    pub tube_warmth_enabled: bool,
    pub tube_warmth_intensity: f32,
    pub mobile_bass_enabled: bool,
    pub mobile_bass_intensity: f32,
    pub surround_mode: SurroundMode,
    pub harmonic_exciter_enabled: bool,
    pub harmonic_exciter_intensity: f32,
    pub bass_extension: f32,
    pub treble_extension: f32,
    pub pre_eq_bass_peak_db: f32,
    pub pre_eq_treble_peak_db: f32,
}

impl Default for GainBudgetInputs {
    fn default() -> Self {
        Self {
            hi_res_enabled: false,
            dbfb_mode: DbfbMode::Off,
            analog_bass_enabled: false,
            tube_warmth_enabled: false,
            tube_warmth_intensity: 0.0,
            mobile_bass_enabled: false,
            mobile_bass_intensity: 0.0,
            surround_mode: SurroundMode::Off,
            harmonic_exciter_enabled: false,
            harmonic_exciter_intensity: 0.0,
            bass_extension: 1.0,
            treble_extension: 1.0,
            pre_eq_bass_peak_db: 0.0,
            pre_eq_treble_peak_db: 0.0,
        }
    }
}

/// Snapshot of live headroom staging computed by [`update_headroom`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeadroomState {
    pub budget_db: f32,
    /// Negative offset (dB) applied to base limiter threshold.
    pub headroom_db: f32,
    /// Negative input trim (dB); always 0.0 while `MAX_AUTO_TRIM_DB == 0.0`.
    pub auto_trim_db: f32,
    pub active_threshold_db: f32,
    pub limiter_makeup_db: f32,
    pub safe_post_gain_db: f32,
}

#[inline]
pub fn db_to_linear(db: f32) -> f32 {
    if !db.is_finite() {
        return 1.0;
    }
    10.0f32.powf(db / 20.0)
}

/// Computes the combined bass/treble/broadband gain budget (dB).
/// Mirrors Android `DspEngine.calculateGainBudget` (`DspEngine.kt:1725-1828`).
pub fn calculate_gain_budget(inputs: &GainBudgetInputs) -> f32 {
    let bass_ext = inputs.bass_extension.clamp(0.0, 2.0);
    let treble_ext = inputs.treble_extension.clamp(0.0, 2.0);

    let mut bass_zone = 0.0f32;
    match inputs.dbfb_mode {
        DbfbMode::High => bass_zone += 3.9 * bass_ext,
        DbfbMode::Normal => bass_zone += 2.3 * bass_ext,
        DbfbMode::Off => {}
    }
    if inputs.analog_bass_enabled {
        bass_zone += 5.0 * bass_ext;
    }
    if inputs.mobile_bass_enabled {
        bass_zone += inputs.mobile_bass_intensity.clamp(0.0, 1.0) * 4.8;
    }
    bass_zone += match inputs.surround_mode {
        SurroundMode::Off => 0.0,
        SurroundMode::Front => 1.8,
        SurroundMode::Traditional => 3.5,
        SurroundMode::Wide => 5.5,
    };
    bass_zone += inputs.pre_eq_bass_peak_db.max(0.0);

    let mut treble_zone = 0.0f32;
    treble_zone += match inputs.surround_mode {
        SurroundMode::Off | SurroundMode::Front => 0.0,
        SurroundMode::Traditional => 4.0,
        SurroundMode::Wide => 4.5,
    };
    let exciter_credit = if inputs.harmonic_exciter_enabled {
        inputs.harmonic_exciter_intensity.clamp(0.0, 1.0) * 5.0
    } else {
        0.0
    };
    treble_zone += if inputs.hi_res_enabled {
        (5.5 * treble_ext).max(exciter_credit)
    } else {
        exciter_credit
    };
    treble_zone += inputs.pre_eq_treble_peak_db.max(0.0);

    let mut broadband = 0.0f32;
    if inputs.tube_warmth_enabled {
        broadband += 0.5 + inputs.tube_warmth_intensity.clamp(0.0, 1.0) * 1.0;
    }
    if inputs.surround_mode == SurroundMode::Front {
        broadband += 1.2;
    }

    (broadband + bass_zone.max(treble_zone)).max(0.0)
}

/// Splits `budget_db` into `(headroom_db, auto_trim_db)` (both negative or zero).
/// Mirrors Android `DspEngine.splitGainBudget` (`DspEngine.kt:1861-1871`).
pub fn split_gain_budget(budget_db: f32, precise_gain_staging: bool) -> (f32, f32) {
    let budget = if budget_db.is_finite() {
        budget_db.max(0.0)
    } else {
        0.0
    };
    if !precise_gain_staging {
        return (-budget, 0.0);
    }
    let on_limiter = budget.clamp(0.0, MAX_HEADROOM_DB);
    let excess = (budget - on_limiter).clamp(0.0, MAX_AUTO_TRIM_DB);
    (-on_limiter, -excess)
}

/// Makeup gain (dB) compensating for the precise limiter threshold drop.
/// Mirrors Android `DspEngine.effectiveHeadroomMakeupDb` (`DspEngine.kt:233-241`).
pub fn effective_headroom_makeup_db(
    headroom_db: f32,
    use_precise_staging: bool,
    master_enabled: bool,
) -> f32 {
    if master_enabled && use_precise_staging {
        (-headroom_db).clamp(0.0, MAX_HEADROOM_DB)
    } else {
        0.0
    }
}

/// Clamps total post-limiter gain so peaks caught at `active_limiter_threshold_db`
/// stay at or below `-0.3 dBFS`.
/// Mirrors Android `DspEngine.computeSafePostGainDb` (`DspEngine.kt:155-165`).
pub fn compute_safe_post_gain_db(
    user_post_gain_db: f32,
    limiter_makeup_db: f32,
    sbc_trim_db: f32,
    active_limiter_threshold_db: f32,
) -> f32 {
    let max_safe_post_gain = (MAX_SAFE_OUTPUT_DBFS - active_limiter_threshold_db).max(0.0);
    (user_post_gain_db + limiter_makeup_db + sbc_trim_db).clamp(-12.0, max_safe_post_gain)
}

/// Computes the full live headroom staging snapshot.
/// Mirrors Android `DspEngine.updateHeadroom` (`DspEngine.kt:889-939`).
pub fn update_headroom(
    inputs: &GainBudgetInputs,
    base_threshold_db: f32,
    user_post_gain_db: f32,
    sbc_trim_db: f32,
    precise_gain_staging: bool,
    master_enabled: bool,
) -> HeadroomState {
    let budget_db = calculate_gain_budget(inputs);
    let (headroom_db, auto_trim_db) = split_gain_budget(budget_db, precise_gain_staging);
    let active_threshold_db = base_threshold_db + headroom_db;
    let limiter_makeup_db =
        effective_headroom_makeup_db(headroom_db, precise_gain_staging, master_enabled);
    let safe_post_gain_db = compute_safe_post_gain_db(
        user_post_gain_db,
        limiter_makeup_db,
        sbc_trim_db,
        active_threshold_db,
    );
    HeadroomState {
        budget_db,
        headroom_db,
        auto_trim_db,
        active_threshold_db,
        limiter_makeup_db,
        safe_post_gain_db,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_off_is_zero_and_split_is_zero() {
        let state = update_headroom(&GainBudgetInputs::default(), -0.13, 0.0, 0.0, true, true);
        assert_eq!(state.budget_db, 0.0);
        assert_eq!(state.headroom_db, 0.0);
        assert_eq!(state.auto_trim_db, 0.0);
        assert_eq!(state.limiter_makeup_db, 0.0);
        assert_eq!(state.safe_post_gain_db, 0.0);
    }

    #[test]
    fn bass_and_treble_zones_take_max_plus_broadband() {
        let inputs = GainBudgetInputs {
            dbfb_mode: DbfbMode::High,       // 3.9
            analog_bass_enabled: true,       // 5.0 -> bass = 8.9
            surround_mode: SurroundMode::Wide, // bass +5.5 (14.4), treble 4.5
            tube_warmth_enabled: true,
            tube_warmth_intensity: 0.5,      // broadband +1.0
            pre_eq_bass_peak_db: 2.0,        // bass 16.4
            pre_eq_treble_peak_db: 1.0,      // treble 5.5
            ..GainBudgetInputs::default()
        };
        let budget = calculate_gain_budget(&inputs);
        assert!((budget - 17.4).abs() < 1e-4, "expected 17.4, got {budget}");

        let (headroom, trim) = split_gain_budget(budget, true);
        assert_eq!(headroom, -MAX_HEADROOM_DB);
        assert_eq!(trim, 0.0);
    }

    #[test]
    fn exciter_and_hires_take_max_instead_of_summing() {
        let inputs = GainBudgetInputs {
            hi_res_enabled: true,
            treble_extension: 1.0,           // 5.5
            harmonic_exciter_enabled: true,
            harmonic_exciter_intensity: 1.0, // 5.0
            ..GainBudgetInputs::default()
        };
        assert!((calculate_gain_budget(&inputs) - 5.5).abs() < 1e-4);
    }

    #[test]
    fn front_surround_adds_midband_broadband_credit() {
        let inputs = GainBudgetInputs {
            surround_mode: SurroundMode::Front,
            ..GainBudgetInputs::default()
        };
        // bass 1.8 + broadband 1.2 = 3.0
        assert!((calculate_gain_budget(&inputs) - 3.0).abs() < 1e-4);
    }

    #[test]
    fn safe_post_gain_caps_output_at_minus_0_3_dbfs() {
        // threshold = -2.13 dB -> max safe post gain = -0.3 - (-2.13) = 1.83 dB
        let clamped = compute_safe_post_gain_db(2.0, 2.0, 0.0, -2.13);
        assert!((clamped - 1.83).abs() < 1e-4, "got {clamped}");

        // Legacy mode disables makeup and leaves headroom uncapped
        let legacy = update_headroom(
            &GainBudgetInputs {
                analog_bass_enabled: true,
                ..GainBudgetInputs::default()
            },
            -0.13,
            0.0,
            0.0,
            false,
            true,
        );
        assert!((legacy.headroom_db + 5.0).abs() < 1e-4);
        assert_eq!(legacy.limiter_makeup_db, 0.0);
        assert_eq!(legacy.auto_trim_db, 0.0);
    }

    #[test]
    fn makeup_is_zero_when_master_disabled() {
        assert_eq!(effective_headroom_makeup_db(-2.0, true, false), 0.0);
        assert_eq!(effective_headroom_makeup_db(-2.0, false, true), 0.0);
        assert_eq!(effective_headroom_makeup_db(-2.0, true, true), 2.0);
    }
}
