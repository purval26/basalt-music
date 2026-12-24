use crate::{
    automix::{FilterTransitionVariant, PlannedTransitionStyle, TransitionPlan},
    FloatAudioProcessor, TransitionStyle,
};

pub const OPEN_HZ: f32 = 20_000.0;
pub const OFF_HZ: f32 = 20.0;

const Q: [f32; 2] = [0.54120, 1.30656];
const GLIDE_FRAMES: usize = 64;
const GLIDE_RATE: f32 = 0.05;
const MAX_ECHO_SECONDS: usize = 1;
const ECHO_FEEDBACK: f32 = 0.4;
const ECHO_WET: f32 = 0.5;
const ECHO_HIGH_PASS_HZ: f32 = 250.0;
const ECHO_LOW_PASS_HZ: f32 = 3_500.0;

// Verbatim constants from reference-android CrossfadeEngine.kt (lines 2349–2438).
const FILTER_ENTRY_HZ: f64 = 7_000.0;
const FILTER_FLOOR_HZ: f64 = 300.0;
const BASS_SWAP_HZ: f64 = 200.0;
const BASS_SWAP_WIDTH: f64 = 0.10;
const SWAP_BEATS: f64 = 0.5;
const FILTER_BASS_SWAP_AT: f64 = 0.5;
const FILTER_FALL_SHAPE: f32 = 1.6;
const FILTER_RISE_SHAPE: f32 = 0.8;
const FILTER_SWEEP_SHAPE: f64 = 0.75;
const FALLBACK_HANDOFF_ENTRY_HZ: f64 = 900.0;
const FALLBACK_HANDOFF_FLOOR_HZ: f64 = 1_600.0;
const FALLBACK_HANDOFF_SHAPE: f64 = 0.8;
const ENTRY_HIGH_PASS_HZ: f64 = 1_200.0;
const ENTRY_OPEN_BY: f64 = 0.6;
const ENTRY_SHAPE: f64 = 0.35;
const VOCAL_SAFE_ENTRY_HIGH_PASS_HZ: f64 = 2_400.0;
const VOCAL_SAFE_ENTRY_OPEN_BY: f64 = 0.78;
const VOCAL_SAFE_EXIT_SHAPE: f64 = 0.55;
const VOCAL_SAFE_RISE_SHAPE: f32 = 1.65;
const VOCAL_SAFE_FALL_SHAPE: f32 = 0.65;
const VOCAL_SEPARATION_FLOOR_HZ: f64 = 1_600.0;
const VOCAL_SEPARATION_HIGH_PASS_HZ: f64 = 700.0;
const BLEND_ENTRY_HIGH_PASS_HZ: f64 = 520.0;
const BLEND_ENTRY_OPEN_BY: f64 = 0.45;
const BLEND_ENTRY_CLASH_HIGH_PASS_HZ: f64 = 950.0;
const BLEND_ENTRY_CLASH_OPEN_BY: f64 = 0.7;
const BLEND_EXIT_CLASH_FROM: f64 = 0.12;
const BLEND_EXIT_CLASH_LOW_PASS_HZ: f64 = 1_100.0;
const BLEND_EXIT_FROM: f64 = 0.3;
const BLEND_EXIT_LOW_PASS_HZ: f64 = 2_200.0;
const ECHO_RIDE_RISE_SHAPE: f32 = 0.7;
const ECHO_RIDE_FALL_SHAPE: f32 = 1.35;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DjFilterMode {
    #[default]
    Off,
    Sweep,
    BassHandoff,
    EchoRide,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrossfadeFrameParams {
    pub outgoing_gain: f32,
    pub incoming_gain: f32,
    pub outgoing_lp_hz: f32,
    pub outgoing_hp_hz: f32,
    pub incoming_lp_hz: f32,
    pub incoming_hp_hz: f32,
}

impl Default for CrossfadeFrameParams {
    fn default() -> Self {
        Self {
            outgoing_gain: 1.0,
            incoming_gain: 0.0,
            outgoing_lp_hz: OPEN_HZ,
            outgoing_hp_hz: OFF_HZ,
            incoming_lp_hz: OPEN_HZ,
            incoming_hp_hz: OFF_HZ,
        }
    }
}

/// Port of `reference-android` `CrossfadeEngine.Render`.
/// Evaluates beat/bar-snapped DJ fader curves, bass-swap handoff, filter sweeps,
/// and vocal-overlap frequency separation at any normalized crossfade progress `0.0..=1.0`.
#[derive(Clone, Copy, Debug)]
pub struct CrossfadeRender {
    pub style: PlannedTransitionStyle,
    pub bass_swap: bool,
    pub filter_sweep: f64,
    pub filter_variant: FilterTransitionVariant,
    pub vocal_overlap: f64,
    pub advanced: bool,
    clash: f64,
    swap_at: f64,
    swap_width: f64,
    swap_from: f64,
    vocal_entry_open_by: f64,
    blend_entry_open_by: f64,
    blend_exit_from: f64,
    filter_swap_at: f64,
    hold_faders: f32,
}

impl CrossfadeRender {
    pub fn from_plan(
        plan: &TransitionPlan,
        style_override: Option<TransitionStyle>,
        advanced: bool,
    ) -> Self {
        let (style, filter_variant, filter_sweep) = match style_override {
            Some(TransitionStyle::Gapless) => (
                PlannedTransitionStyle::Gapless,
                plan.filter_variant,
                plan.filter_sweep,
            ),
            Some(TransitionStyle::EqualPower) => (
                PlannedTransitionStyle::EqualPower,
                plan.filter_variant,
                plan.filter_sweep,
            ),
            Some(TransitionStyle::DjSweep) => (
                PlannedTransitionStyle::DjFilter,
                FilterTransitionVariant::Sweep,
                plan.filter_sweep.max(0.85),
            ),
            Some(TransitionStyle::DjBassHandoff) => (
                PlannedTransitionStyle::DjFilter,
                FilterTransitionVariant::BassHandoff,
                plan.filter_sweep.max(0.85),
            ),
            Some(TransitionStyle::DjEchoRide) => (
                PlannedTransitionStyle::DjFilter,
                FilterTransitionVariant::Sweep,
                plan.filter_sweep.max(0.85),
            ),
            None => (plan.transition_style, plan.filter_variant, plan.filter_sweep),
        };
        Self::new(
            style,
            plan.bass_swap,
            plan.bass_swap_fraction,
            filter_sweep,
            filter_variant,
            plan.vocal_overlap,
            advanced,
            f64::from(plan.transition_beats.max(0)),
        )
    }

    pub fn simple(style: TransitionStyle) -> Self {
        match style {
            TransitionStyle::Gapless => Self::new(
                PlannedTransitionStyle::Gapless,
                false,
                0.7,
                0.0,
                FilterTransitionVariant::Sweep,
                0.0,
                false,
                0.0,
            ),
            TransitionStyle::EqualPower => Self::new(
                PlannedTransitionStyle::EqualPower,
                false,
                0.7,
                0.0,
                FilterTransitionVariant::Sweep,
                0.0,
                false,
                0.0,
            ),
            TransitionStyle::DjSweep | TransitionStyle::DjEchoRide => Self::new(
                PlannedTransitionStyle::DjFilter,
                false,
                0.7,
                1.0,
                FilterTransitionVariant::Sweep,
                0.0,
                false,
                0.0,
            ),
            TransitionStyle::DjBassHandoff => Self::new(
                PlannedTransitionStyle::DjFilter,
                true,
                0.5,
                1.0,
                FilterTransitionVariant::BassHandoff,
                0.0,
                true,
                0.0,
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        style: PlannedTransitionStyle,
        bass_swap: bool,
        bass_swap_fraction: f64,
        filter_sweep: f64,
        filter_variant: FilterTransitionVariant,
        vocal_overlap: f64,
        advanced: bool,
        beats: f64,
    ) -> Self {
        let grid = if advanced && beats >= 2.0 { beats } else { 0.0 };
        let on_beat = |fraction: f64| -> f64 {
            if grid > 0.0 {
                ((fraction * grid).round() / grid).clamp(1.0 / grid, 1.0 - 1.0 / grid)
            } else {
                fraction
            }
        };
        let on_bar = |fraction: f64| -> f64 {
            if grid >= 8.0 {
                (((fraction * grid / 4.0).round() * 4.0) / grid)
                    .clamp(4.0 / grid, 1.0 - 4.0 / grid)
            } else {
                on_beat(fraction)
            }
        };

        let clash = vocal_overlap.clamp(0.0, 1.0);
        let swap_at = on_beat(bass_swap_fraction.clamp(0.05, 0.95));
        let swap_width = if grid > 0.0 {
            SWAP_BEATS / grid
        } else {
            2.0 * BASS_SWAP_WIDTH
        };
        let swap_from = if grid > 0.0 {
            swap_at - swap_width
        } else {
            swap_at - BASS_SWAP_WIDTH
        };
        let entry_open_by = on_bar(match filter_variant {
            FilterTransitionVariant::Sweep => ENTRY_OPEN_BY,
            FilterTransitionVariant::BassHandoff => 0.38,
            FilterTransitionVariant::EchoRide => 0.52,
        });
        let vocal_entry_open_by =
            on_bar(entry_open_by + (VOCAL_SAFE_ENTRY_OPEN_BY - entry_open_by) * clash);
        let blend_entry_open_by =
            on_bar(BLEND_ENTRY_OPEN_BY + (BLEND_ENTRY_CLASH_OPEN_BY - BLEND_ENTRY_OPEN_BY) * clash);
        let blend_exit_from =
            on_bar(BLEND_EXIT_FROM + (BLEND_EXIT_CLASH_FROM - BLEND_EXIT_FROM) * clash);
        let filter_swap_at = on_bar(match filter_variant {
            FilterTransitionVariant::Sweep => FILTER_BASS_SWAP_AT,
            FilterTransitionVariant::BassHandoff => 0.43,
            FilterTransitionVariant::EchoRide => 0.58,
        });
        let hold_faders = (1.0 - clash) as f32;

        Self {
            style,
            bass_swap,
            filter_sweep,
            filter_variant,
            vocal_overlap,
            advanced,
            clash,
            swap_at,
            swap_width,
            swap_from,
            vocal_entry_open_by,
            blend_entry_open_by,
            blend_exit_from,
            filter_swap_at,
            hold_faders,
        }
    }

    pub fn evaluate(&self, progress: f32) -> CrossfadeFrameParams {
        let p = progress.clamp(0.0, 1.0);
        if self.style == PlannedTransitionStyle::Gapless {
            return CrossfadeFrameParams {
                outgoing_gain: 0.0,
                incoming_gain: 1.0,
                outgoing_lp_hz: OPEN_HZ,
                outgoing_hp_hz: OFF_HZ,
                incoming_lp_hz: OPEN_HZ,
                incoming_hp_hz: OFF_HZ,
            };
        }

        let outgoing_gain = self.mix_fall(p);
        let incoming_gain = self.mix_rise(p);
        let (out_lp, out_hp, in_lp, in_hp) = match self.style {
            PlannedTransitionStyle::DjFilter => match self.filter_variant {
                FilterTransitionVariant::BassHandoff => self.ride_fallback_bass_handoff(p),
                FilterTransitionVariant::Sweep | FilterTransitionVariant::EchoRide => {
                    self.ride_filter_sweep(p)
                }
            },
            PlannedTransitionStyle::DjBlend => {
                if self.bass_swap {
                    self.ride_bass_swap(p)
                } else {
                    self.ride_vocal_separation(p)
                }
            }
            PlannedTransitionStyle::EqualPower => self.ride_vocal_separation(p),
            PlannedTransitionStyle::Gapless => (OPEN_HZ, OFF_HZ, OPEN_HZ, OFF_HZ),
        };

        CrossfadeFrameParams {
            outgoing_gain,
            incoming_gain,
            outgoing_lp_hz: out_lp,
            outgoing_hp_hz: out_hp,
            incoming_lp_hz: in_lp,
            incoming_hp_hz: in_hp,
        }
    }

    fn mix_rise(&self, progress: f32) -> f32 {
        if !self.advanced {
            return rise_gain(progress);
        }
        let styled = match self.style {
            PlannedTransitionStyle::DjBlend => {
                if self.bass_swap {
                    held(
                        rise_gain(progress),
                        rise_gain(progress / (self.swap_at as f32).max(0.001)),
                        self.hold_faders,
                    )
                } else {
                    rise_gain(progress)
                }
            }
            PlannedTransitionStyle::DjFilter => match self.filter_variant {
                FilterTransitionVariant::BassHandoff => {
                    rise_gain(progress / (self.filter_swap_at as f32).max(0.001))
                }
                FilterTransitionVariant::EchoRide => {
                    rise_gain(progress.powf(ECHO_RIDE_RISE_SHAPE))
                }
                FilterTransitionVariant::Sweep => rise_gain(progress.powf(FILTER_RISE_SHAPE)),
            },
            _ => rise_gain(progress),
        };
        let vocal_safe = rise_gain(progress.powf(VOCAL_SAFE_RISE_SHAPE));
        styled + (vocal_safe - styled) * self.clash as f32
    }

    fn mix_fall(&self, progress: f32) -> f32 {
        if !self.advanced {
            return fall_gain(progress);
        }
        let styled = match self.style {
            PlannedTransitionStyle::DjBlend => {
                if !self.bass_swap {
                    fall_gain(progress)
                } else {
                    let swap = self.swap_at as f32;
                    let dj = if progress <= swap {
                        1.0
                    } else {
                        fall_gain((progress - swap) / (1.0 - swap).max(0.001))
                    };
                    held(fall_gain(progress), dj, self.hold_faders)
                }
            }
            PlannedTransitionStyle::DjFilter => match self.filter_variant {
                FilterTransitionVariant::BassHandoff => {
                    let swap = self.filter_swap_at as f32;
                    if progress <= swap {
                        1.0
                    } else {
                        fall_gain((progress - swap) / (1.0 - swap).max(0.001))
                    }
                }
                FilterTransitionVariant::EchoRide => {
                    fall_gain(progress.powf(ECHO_RIDE_FALL_SHAPE))
                }
                FilterTransitionVariant::Sweep => fall_gain(progress.powf(FILTER_FALL_SHAPE)),
            },
            _ => fall_gain(progress),
        };
        let vocal_safe = fall_gain(progress.powf(VOCAL_SAFE_FALL_SHAPE));
        styled + (vocal_safe - styled) * self.clash as f32
    }

    fn ride_vocal_separation(&self, progress: f32) -> (f32, f32, f32, f32) {
        let amount = self.vocal_overlap.clamp(0.0, 1.0);
        if amount <= 0.0 {
            return (OPEN_HZ, OFF_HZ, OPEN_HZ, OFF_HZ);
        }
        let open = f64::from(OPEN_HZ);
        let floor = glide(open, VOCAL_SEPARATION_FLOOR_HZ, amount);
        let out_lp = glide(open, floor, f64::from(progress).powf(FILTER_SWEEP_SHAPE)) as f32;
        let in_hp = entry_high_pass(progress, amount, VOCAL_SEPARATION_HIGH_PASS_HZ, ENTRY_OPEN_BY);
        (out_lp, OFF_HZ, OPEN_HZ, in_hp)
    }

    fn ride_filter_sweep(&self, progress: f32) -> (f32, f32, f32, f32) {
        let sweep = self.filter_sweep.clamp(0.0, 1.0);
        if sweep <= 0.0 {
            return (OPEN_HZ, OFF_HZ, OPEN_HZ, OFF_HZ);
        }
        let open = f64::from(OPEN_HZ);
        let entry = glide(open, FILTER_ENTRY_HZ, sweep);
        let floor = glide(open, FILTER_FLOOR_HZ, sweep);
        let cutoff = glide(entry, floor, f64::from(progress).powf(FILTER_SWEEP_SHAPE)) as f32;
        let entry_corner = entry_high_pass(
            progress,
            sweep,
            glide(ENTRY_HIGH_PASS_HZ, VOCAL_SAFE_ENTRY_HIGH_PASS_HZ, self.clash),
            self.vocal_entry_open_by,
        );
        if !self.advanced {
            return (cutoff, OFF_HZ, OPEN_HZ, entry_corner);
        }
        let handover = ((f64::from(progress) - (self.filter_swap_at - self.swap_width))
            / self.swap_width.max(0.001))
        .clamp(0.0, 1.0);
        (
            cutoff,
            bass_cutoff(handover),
            OPEN_HZ,
            entry_corner.max(bass_cutoff(1.0 - handover)),
        )
    }

    fn ride_fallback_bass_handoff(&self, progress: f32) -> (f32, f32, f32, f32) {
        let p = f64::from(progress);
        let handover = ((p - (self.filter_swap_at - self.swap_width))
            / self.swap_width.max(0.001))
        .clamp(0.0, 1.0);
        let denom = 1.0 - self.filter_swap_at;
        let exit_amount = if denom > 0.0 {
            ((p - self.filter_swap_at) / denom).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let handoff_tone = glide(
            f64::from(OPEN_HZ),
            FALLBACK_HANDOFF_FLOOR_HZ,
            exit_amount.powf(FALLBACK_HANDOFF_SHAPE),
        );
        let vocal_tone = glide(
            f64::from(OPEN_HZ),
            VOCAL_SEPARATION_FLOOR_HZ,
            self.clash * p.powf(VOCAL_SAFE_EXIT_SHAPE),
        );
        let outgoing_tone = handoff_tone.min(vocal_tone) as f32;
        let incoming_entry = entry_high_pass(
            progress,
            1.0,
            glide(
                FALLBACK_HANDOFF_ENTRY_HZ,
                VOCAL_SAFE_ENTRY_HIGH_PASS_HZ,
                self.clash,
            ),
            self.vocal_entry_open_by,
        );
        (
            outgoing_tone,
            bass_cutoff(handover),
            OPEN_HZ,
            incoming_entry.max(bass_cutoff(1.0 - handover)),
        )
    }

    fn ride_bass_swap(&self, progress: f32) -> (f32, f32, f32, f32) {
        let handover = ((f64::from(progress) - self.swap_from) / self.swap_width.max(0.001))
            .clamp(0.0, 1.0);
        let clash = self.vocal_overlap.clamp(0.0, 1.0);
        let entry = bass_cutoff(1.0 - handover).max(entry_high_pass(
            progress,
            1.0,
            glide(BLEND_ENTRY_HIGH_PASS_HZ, BLEND_ENTRY_CLASH_HIGH_PASS_HZ, clash),
            self.blend_entry_open_by,
        ));
        let out_lp = self.blend_exit_low_pass(progress, clash);
        (out_lp, bass_cutoff(handover), OPEN_HZ, entry)
    }

    fn blend_exit_low_pass(&self, progress: f32, clash: f64) -> f32 {
        let from = self.blend_exit_from;
        let denom = 1.0 - from;
        let amount = if denom > 0.0 {
            ((f64::from(progress) - from) / denom).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let floor = glide(BLEND_EXIT_LOW_PASS_HZ, BLEND_EXIT_CLASH_LOW_PASS_HZ, clash);
        glide(f64::from(OPEN_HZ), floor, amount) as f32
    }
}

fn glide(from: f64, to: f64, amount: f64) -> f64 {
    from * (to / from).powf(amount.clamp(0.0, 1.0))
}

fn bass_cutoff(amount: f64) -> f32 {
    glide(f64::from(OFF_HZ), BASS_SWAP_HZ, amount) as f32
}

fn entry_high_pass(progress: f32, amount: f64, top_hz: f64, open_by: f64) -> f32 {
    let denom = open_by.max(0.001);
    let remaining = (1.0 - f64::from(progress) / denom).clamp(0.0, 1.0);
    glide(f64::from(OFF_HZ), top_hz, amount * remaining.powf(ENTRY_SHAPE)) as f32
}

fn rise_gain(progress: f32) -> f32 {
    (progress.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2).sin()
}

fn fall_gain(progress: f32) -> f32 {
    (progress.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2).cos()
}

fn held(plain: f32, dj: f32, hold_faders: f32) -> f32 {
    plain + (dj - plain) * hold_faders
}

#[derive(Clone, Copy, Default)]
struct Svf {
    ic1: f32,
    ic2: f32,
}

pub struct TransitionFilterProcessor {
    sample_rate: f32,
    channels: usize,
    mode: DjFilterMode,
    incoming: bool,
    progress: f32,
    low_cutoff: f32,
    high_cutoff: f32,
    low_target: f32,
    high_target: f32,
    low_state: [[Svf; 2]; 2],
    high_state: [[Svf; 2]; 2],
    glide_counter: usize,
    echo: Vec<f32>,
    echo_cursor: usize,
    echo_delay: usize,
    hp_state: [f32; 2],
    lp_state: [f32; 2],
    previous_echo_input: [f32; 2],
    echo_hp_alpha: f32,
    echo_lp_coeff: f32,
}

impl Default for TransitionFilterProcessor {
    fn default() -> Self {
        Self {
            sample_rate: 48_000.0,
            channels: 2,
            mode: DjFilterMode::Off,
            incoming: false,
            progress: 0.0,
            low_cutoff: OPEN_HZ,
            high_cutoff: OFF_HZ,
            low_target: OPEN_HZ,
            high_target: OFF_HZ,
            low_state: [[Svf::default(); 2]; 2],
            high_state: [[Svf::default(); 2]; 2],
            glide_counter: 0,
            echo: Vec::new(),
            echo_cursor: 0,
            echo_delay: 1,
            hp_state: [0.0; 2],
            lp_state: [0.0; 2],
            previous_echo_input: [0.0; 2],
            echo_hp_alpha: 0.0,
            echo_lp_coeff: 1.0,
        }
    }
}

impl TransitionFilterProcessor {
    pub fn set_cutoffs(&mut self, low_pass_hz: f32, high_pass_hz: f32) {
        let lp = low_pass_hz.clamp(OFF_HZ, OPEN_HZ);
        let hp = high_pass_hz.clamp(OFF_HZ, OPEN_HZ);
        if self.mode != DjFilterMode::Custom {
            self.low_cutoff = lp;
            self.high_cutoff = hp;
        }
        self.low_target = lp;
        self.high_target = hp;
        self.mode = DjFilterMode::Custom;
    }

    pub fn open(&mut self) {
        self.mode = DjFilterMode::Off;
        self.low_cutoff = OPEN_HZ;
        self.high_cutoff = OFF_HZ;
        self.low_target = OPEN_HZ;
        self.high_target = OFF_HZ;
    }

    pub fn configure(&mut self, mode: DjFilterMode, progress: f32, incoming: bool) {
        let mode_changed = mode != self.mode || incoming != self.incoming;
        self.mode = mode;
        self.progress = progress.clamp(0.0, 1.0);
        self.incoming = incoming;
        let p = self.progress;
        if mode_changed {
            match (mode, incoming) {
                (DjFilterMode::Sweep, false) => self.low_cutoff = OPEN_HZ,
                (DjFilterMode::Sweep, true) => self.high_cutoff = 2_000.0,
                (DjFilterMode::BassHandoff, false) => self.high_cutoff = OFF_HZ,
                (DjFilterMode::BassHandoff, true) => self.low_cutoff = 120.0,
                _ => {}
            }
        }
        match (mode, incoming) {
            (DjFilterMode::Sweep, false) => self.low_target = log_lerp(7_000.0, 300.0, p),
            // The incoming high-pass starts narrow and opens back to the
            // normal 20 Hz floor by the end of the transition.
            (DjFilterMode::Sweep, true) => self.high_target = log_lerp(2_000.0, OFF_HZ, p),
            (DjFilterMode::BassHandoff, false) => {
                self.low_target = OPEN_HZ;
                self.high_target = log_lerp(OFF_HZ, 2_000.0, p);
            }
            (DjFilterMode::BassHandoff, true) => {
                // Incoming starts with its low end and opens to full range.
                self.low_target = log_lerp(120.0, OPEN_HZ, p);
                self.high_target = OFF_HZ;
            }
            _ => {
                self.low_target = OPEN_HZ;
                self.high_target = OFF_HZ;
            }
        }
        self.echo_delay = ((self.sample_rate as usize * 3) / 10)
            .clamp(1, self.echo.len().max(1) / self.channels.max(1));
    }

    fn cutoff(&self, cutoff: f32) -> f32 {
        cutoff.clamp(OFF_HZ, (self.sample_rate * 0.45).max(OFF_HZ))
    }

    fn cascade(&mut self, value: f32, channel: usize, cutoff: f32, highpass: bool) -> f32 {
        let g = (std::f32::consts::PI * self.cutoff(cutoff) / self.sample_rate).tan();
        let mut input = value;
        for (stage, q) in Q.into_iter().enumerate() {
            let k = 1.0 / q;
            let a1 = 1.0 / (1.0 + g * (g + k));
            let a2 = g * a1;
            let a3 = g * a2;
            let state = if highpass {
                &mut self.high_state[stage][channel]
            } else {
                &mut self.low_state[stage][channel]
            };
            let v3 = input - state.ic2;
            let v1 = a1 * state.ic1 + a2 * v3;
            let v2 = state.ic2 + a2 * state.ic1 + a3 * v3;
            state.ic1 = 2.0 * v1 - state.ic1;
            state.ic2 = 2.0 * v2 - state.ic2;
            input = if highpass { input - k * v1 - v2 } else { v2 };
        }
        input
    }
}

impl FloatAudioProcessor for TransitionFilterProcessor {
    fn prepare(&mut self, sample_rate: u32, channels: usize) {
        self.sample_rate = sample_rate.max(1) as f32;
        self.channels = channels.clamp(1, 2);
        self.echo.resize(
            (sample_rate as usize * MAX_ECHO_SECONDS * self.channels).max(self.channels),
            0.0,
        );
        self.echo_hp_alpha =
            1.0 - (-2.0 * std::f32::consts::PI * ECHO_HIGH_PASS_HZ / self.sample_rate).exp();
        self.echo_lp_coeff =
            1.0 - (-2.0 * std::f32::consts::PI * ECHO_LOW_PASS_HZ / self.sample_rate).exp();
        self.reset();
    }

    fn process(&mut self, samples: &mut [f32]) {
        if self.mode == DjFilterMode::Off {
            return;
        }
        if self.mode == DjFilterMode::Custom
            && self.low_cutoff >= 19_950.0
            && self.low_target >= 19_950.0
            && self.high_cutoff <= 20.5
            && self.high_target <= 20.5
        {
            return;
        }
        for frame in samples.chunks_mut(self.channels) {
            self.glide_counter += 1;
            if self.glide_counter >= GLIDE_FRAMES {
                self.glide_counter = 0;
                let low_target = self.cutoff(self.low_target);
                let high_target = self.cutoff(self.high_target);
                self.low_cutoff = log_lerp(self.low_cutoff, low_target, GLIDE_RATE);
                self.high_cutoff = log_lerp(self.high_cutoff, high_target, GLIDE_RATE);
            }
            for (ch, sample) in frame.iter_mut().enumerate() {
                let mut value = *sample;
                if matches!(
                    self.mode,
                    DjFilterMode::Sweep | DjFilterMode::BassHandoff | DjFilterMode::Custom
                ) {
                    // Match Android TransitionFilterProcessor: low-pass first, then high-pass.
                    if self.low_cutoff < 19_950.0 {
                        value = self.cascade(value, ch, self.low_cutoff, false);
                    }
                    if self.high_cutoff > 20.5 {
                        value = self.cascade(value, ch, self.high_cutoff, true);
                    }
                }
                if self.mode == DjFilterMode::EchoRide {
                    let delay_samples = self.echo_delay * self.channels;
                    let index = (self.echo_cursor + self.echo.len()
                        - delay_samples % self.echo.len())
                        % self.echo.len()
                        + ch;
                    let delayed = self.echo[index];
                    // Match Android TransitionFilterProcessor: feedback LP(3500) -> HP(250) bandpass.
                    let darker =
                        self.lp_state[ch] + self.echo_lp_coeff * (delayed - self.lp_state[ch]);
                    self.lp_state[ch] = darker;
                    let rumble =
                        self.hp_state[ch] + self.echo_hp_alpha * (darker - self.hp_state[ch]);
                    self.hp_state[ch] = rumble;
                    let write_index = self.echo_cursor + ch;
                    let send = if self.incoming { 0.0 } else { self.progress };
                    let dry = if self.incoming {
                        1.0
                    } else {
                        1.0 - 0.5 * self.progress
                    };
                    self.echo[write_index] = value * send + (darker - rumble) * ECHO_FEEDBACK;
                    value = value * dry + delayed * ECHO_WET * send;
                }
                *sample = value;
            }
            self.echo_cursor =
                (self.echo_cursor + self.channels) % self.echo.len().max(self.channels);
        }
    }

    fn reset(&mut self) {
        self.low_state = [[Svf::default(); 2]; 2];
        self.high_state = [[Svf::default(); 2]; 2];
        self.low_cutoff = OPEN_HZ;
        self.high_cutoff = OFF_HZ;
        self.glide_counter = 0;
        self.echo.fill(0.0);
        self.echo_cursor = 0;
        self.hp_state = [0.0; 2];
        self.lp_state = [0.0; 2];
        self.previous_echo_input = [0.0; 2];
    }
}

fn log_lerp(from: f32, to: f32, amount: f32) -> f32 {
    (from.max(1.0).ln() + (to.max(1.0).ln() - from.max(1.0).ln()) * amount.clamp(0.0, 1.0)).exp()
}

#[cfg(test)]
mod tests {
    use super::{CrossfadeRender, DjFilterMode, TransitionFilterProcessor, OFF_HZ, OPEN_HZ};
    use crate::{
        automix::{FilterTransitionVariant, PlannedTransitionStyle},
        FloatAudioProcessor,
    };

    #[test]
    fn incoming_filter_curves_open_to_normal_full_range() {
        let mut filters = TransitionFilterProcessor::default();
        filters.prepare(48_000, 2);
        filters.configure(DjFilterMode::Sweep, 0.0, true);
        assert!((filters.high_target - 2_000.0).abs() < 1.0);
        filters.configure(DjFilterMode::Sweep, 1.0, true);
        assert!((filters.high_target - 20.0).abs() < 0.1);
        filters.configure(DjFilterMode::BassHandoff, 0.0, true);
        assert!((filters.low_target - 120.0).abs() < 0.1);
        filters.configure(DjFilterMode::BassHandoff, 1.0, true);
        assert!((filters.low_target - 20_000.0).abs() < 1.0);
    }

    #[test]
    fn dj_blend_bass_swap_hands_off_low_end_at_swap_point() {
        let render = CrossfadeRender::new(
            PlannedTransitionStyle::DjBlend,
            true,
            0.5,
            0.0,
            FilterTransitionVariant::Sweep,
            0.0,
            true,
            16.0,
        );
        let early = render.evaluate(0.15);
        let late = render.evaluate(0.85);
        // Before swap: outgoing holds its bass (HP near 20 Hz), incoming bass is cut (>= 200 Hz).
        assert!(early.outgoing_hp_hz <= 25.0);
        assert!(early.incoming_hp_hz >= 195.0);
        assert!(early.outgoing_gain > 0.95);
        // After swap: outgoing bass is cut (>= 195 Hz), incoming opens to full range (HP near 20 Hz).
        assert!(late.outgoing_hp_hz >= 195.0);
        assert!(late.incoming_hp_hz <= 25.0);
        assert!(late.incoming_gain > 0.95);
    }

    #[test]
    fn vocal_overlap_separates_outgoing_and_incoming_bands() {
        let render = CrossfadeRender::new(
            PlannedTransitionStyle::EqualPower,
            false,
            0.5,
            0.0,
            FilterTransitionVariant::Sweep,
            0.9,
            true,
            8.0,
        );
        let mid = render.evaluate(0.35);
        assert!(mid.outgoing_lp_hz < OPEN_HZ * 0.5);
        assert!(mid.incoming_hp_hz > OFF_HZ * 3.0);
        let clean = CrossfadeRender::new(
            PlannedTransitionStyle::EqualPower,
            false,
            0.5,
            0.0,
            FilterTransitionVariant::Sweep,
            0.0,
            true,
            8.0,
        );
        let clean_mid = clean.evaluate(0.35);
        assert!((clean_mid.outgoing_lp_hz - OPEN_HZ).abs() < 1.0);
        assert!((clean_mid.incoming_hp_hz - OFF_HZ).abs() < 1.0);
    }
}
