use crate::dsp::jadoo::SurroundMode;
use crate::FloatAudioProcessor;

const WIDTH_GAIN: f32 = 2.5;
const OUTPUT_GAIN: f32 = 0.82;
const DELAY_MS: usize = 15;
const LOWPASS_COEFF: f32 = 0.3;
const CROSSFEED_GAIN: f32 = 0.2;

pub struct SpatialAudioProcessor {
    mode: SurroundMode,
    sample_rate: usize,
    channels: usize,
    delay_left: Vec<f32>,
    delay_right: Vec<f32>,
    cursor: usize,
    low_left: f32,
    low_right: f32,
}

impl Default for SpatialAudioProcessor {
    fn default() -> Self {
        Self {
            mode: SurroundMode::Off,
            sample_rate: 48_000,
            channels: 2,
            delay_left: Vec::new(),
            delay_right: Vec::new(),
            cursor: 0,
            low_left: 0.0,
            low_right: 0.0,
        }
    }
}

impl SpatialAudioProcessor {
    pub fn set_enabled(&mut self, enabled: bool) {
        self.mode = if enabled {
            SurroundMode::Traditional
        } else {
            SurroundMode::Off
        };
    }

    pub fn set_mode(&mut self, mode: SurroundMode) {
        if self.mode != mode {
            self.mode = mode;
            self.resize_delay();
        }
    }

    fn delay_ms_for_mode(&self) -> usize {
        match self.mode {
            SurroundMode::Off | SurroundMode::Traditional => DELAY_MS,
            SurroundMode::Front => 8,
            SurroundMode::Wide => 22,
        }
    }

    fn resize_delay(&mut self) {
        let delay = (self.sample_rate * self.delay_ms_for_mode() / 1_000).max(1);
        if self.delay_left.len() != delay {
            self.delay_left.resize(delay, 0.0);
            self.delay_right.resize(delay, 0.0);
            self.cursor %= delay;
        }
    }
}

impl FloatAudioProcessor for SpatialAudioProcessor {
    fn prepare(&mut self, sample_rate: u32, channels: usize) {
        self.sample_rate = sample_rate as usize;
        self.channels = channels.max(1);
        self.resize_delay();
        self.reset();
    }

    fn process(&mut self, samples: &mut [f32]) {
        if self.mode == SurroundMode::Off || self.channels != 2 {
            return;
        }
        let delay_len = self.delay_left.len();
        if delay_len == 0 {
            return;
        }
        let (width_gain, crossfeed_gain, output_gain) = match self.mode {
            SurroundMode::Off => return,
            SurroundMode::Traditional => (WIDTH_GAIN, CROSSFEED_GAIN, OUTPUT_GAIN),
            SurroundMode::Front => (1.45, 0.14, 0.90),
            SurroundMode::Wide => (3.1, 0.28, 0.78),
        };
        for frame in samples.chunks_exact_mut(2) {
            let left = frame[0];
            let right = frame[1];
            let mid = (left + right) * 0.5;
            let side = (left - right) * 0.5 * width_gain;
            self.low_left += LOWPASS_COEFF * (self.delay_left[self.cursor] - self.low_left);
            self.low_right += LOWPASS_COEFF * (self.delay_right[self.cursor] - self.low_right);
            self.delay_left[self.cursor] = left;
            self.delay_right[self.cursor] = right;
            self.cursor = (self.cursor + 1) % delay_len;
            frame[0] = ((mid + side) + self.low_right * crossfeed_gain) * output_gain;
            frame[1] = ((mid - side) + self.low_left * crossfeed_gain) * output_gain;
        }
    }

    fn reset(&mut self) {
        self.delay_left.fill(0.0);
        self.delay_right.fill(0.0);
        self.cursor = 0;
        self.low_left = 0.0;
        self.low_right = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::SpatialAudioProcessor;
    use crate::dsp::jadoo::SurroundMode;
    use crate::FloatAudioProcessor;

    #[test]
    fn spatial_ms_and_crossfeed_math() {
        let mut processor = SpatialAudioProcessor::default();
        processor.prepare(1_000, 2);
        processor.set_enabled(true);
        let mut samples = vec![1.0, -1.0];
        processor.process(&mut samples);
        assert!((samples[0] - 2.05).abs() < 1e-6);
        assert!((samples[1] + 2.05).abs() < 1e-6);
        let mut impulse = vec![0.0; 32];
        impulse[0] = 1.0;
        impulse.resize(64, 0.0);
        processor.reset();
        processor.process(&mut impulse);
        assert!((impulse[31] - 0.0492).abs() < 1e-6);
    }

    #[test]
    fn spatial_front_and_wide_modes_remain_finite() {
        let mut processor = SpatialAudioProcessor::default();
        processor.prepare(48_000, 2);
        for mode in [SurroundMode::Front, SurroundMode::Wide] {
            processor.set_mode(mode);
            let mut buf = vec![0.5, -0.5, 0.25, 0.75, -0.3, 0.1];
            processor.process(&mut buf);
            assert!(buf.iter().all(|s| s.is_finite()));
        }
    }
}
