use crate::FloatAudioProcessor;

const Q: [f32; 2] = [0.54120, 1.30656];
const GLIDE_FRAMES: usize = 64;
const GLIDE_RATE: f32 = 0.05;
const MAX_ECHO_SECONDS: usize = 1;
const ECHO_FEEDBACK: f32 = 0.4;
const ECHO_WET: f32 = 0.5;
const ECHO_HIGH_PASS_HZ: f32 = 250.0;
const ECHO_LOW_PASS_HZ: f32 = 3_500.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DjFilterMode {
    #[default]
    Off,
    Sweep,
    BassHandoff,
    EchoRide,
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
            low_cutoff: 20_000.0,
            high_cutoff: 20.0,
            low_target: 20_000.0,
            high_target: 20.0,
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
    pub fn configure(&mut self, mode: DjFilterMode, progress: f32, incoming: bool) {
        let mode_changed = mode != self.mode || incoming != self.incoming;
        self.mode = mode;
        self.progress = progress.clamp(0.0, 1.0);
        self.incoming = incoming;
        let p = self.progress;
        if mode_changed {
            match (mode, incoming) {
                (DjFilterMode::Sweep, false) => self.low_cutoff = 20_000.0,
                (DjFilterMode::Sweep, true) => self.high_cutoff = 2_000.0,
                (DjFilterMode::BassHandoff, false) => self.high_cutoff = 20.0,
                (DjFilterMode::BassHandoff, true) => self.low_cutoff = 120.0,
                _ => {}
            }
        }
        match (mode, incoming) {
            (DjFilterMode::Sweep, false) => self.low_target = log_lerp(7_000.0, 300.0, p),
            // The incoming high-pass starts narrow and opens back to the
            // normal 20 Hz floor by the end of the transition.
            (DjFilterMode::Sweep, true) => self.high_target = log_lerp(2_000.0, 20.0, p),
            (DjFilterMode::BassHandoff, false) => {
                self.low_target = 20_000.0;
                self.high_target = log_lerp(20.0, 2_000.0, p);
            }
            (DjFilterMode::BassHandoff, true) => {
                // Incoming starts with its low end and opens to full range.
                self.low_target = log_lerp(120.0, 20_000.0, p);
                self.high_target = 20.0;
            }
            _ => {
                self.low_target = 20_000.0;
                self.high_target = 20.0;
            }
        }
        self.echo_delay = ((self.sample_rate as usize * 3) / 10)
            .clamp(1, self.echo.len().max(1) / self.channels.max(1));
    }
    fn cutoff(&self, cutoff: f32) -> f32 {
        cutoff.clamp(20.0, (self.sample_rate * 0.45).max(20.0))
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
                if matches!(self.mode, DjFilterMode::Sweep | DjFilterMode::BassHandoff) {
                    // Match Android TransitionFilterProcessor: low-pass first, then high-pass.
                    value = self.cascade(value, ch, self.low_cutoff, false);
                    value = self.cascade(value, ch, self.high_cutoff, true);
                }
                if self.mode == DjFilterMode::EchoRide {
                    let delay_samples = self.echo_delay * self.channels;
                    let index = (self.echo_cursor + self.echo.len()
                        - delay_samples % self.echo.len())
                        % self.echo.len()
                        + ch;
                    let delayed = self.echo[index];
                    // Match Android TransitionFilterProcessor: feedback LP(3500) -> HP(250) bandpass.
                    let darker = self.lp_state[ch] + self.echo_lp_coeff * (delayed - self.lp_state[ch]);
                    self.lp_state[ch] = darker;
                    let rumble = self.hp_state[ch] + self.echo_hp_alpha * (darker - self.hp_state[ch]);
                    self.hp_state[ch] = rumble;
                    let write_index = self.echo_cursor + ch;
                    let send = if self.incoming { 0.0 } else { self.progress };
                    let dry = if self.incoming { 1.0 } else { 1.0 - 0.5 * self.progress };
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
        self.low_cutoff = 20_000.0;
        self.high_cutoff = 20.0;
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
    use super::{DjFilterMode, TransitionFilterProcessor};
    use crate::FloatAudioProcessor;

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
}
