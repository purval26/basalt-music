use crate::FloatAudioProcessor;

const WIDTH_GAIN: f32 = 2.5;
const OUTPUT_GAIN: f32 = 0.82;
const DELAY_MS: usize = 15;
const LOWPASS_COEFF: f32 = 0.3;
const CROSSFEED_GAIN: f32 = 0.2;

pub struct SpatialAudioProcessor {
    enabled: bool,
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
            enabled: false,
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
        self.enabled = enabled;
    }
}

impl FloatAudioProcessor for SpatialAudioProcessor {
    fn prepare(&mut self, sample_rate: u32, channels: usize) {
        self.sample_rate = sample_rate as usize;
        self.channels = channels.max(1);
        let delay = (self.sample_rate * DELAY_MS / 1_000).max(1);
        self.delay_left.resize(delay, 0.0);
        self.delay_right.resize(delay, 0.0);
        self.reset();
    }

    fn process(&mut self, samples: &mut [f32]) {
        if !self.enabled || self.channels != 2 {
            return;
        }
        let delay_len = self.delay_left.len();
        if delay_len == 0 {
            return;
        }
        for frame in samples.chunks_exact_mut(2) {
            let left = frame[0];
            let right = frame[1];
            let mid = (left + right) * 0.5;
            let side = (left - right) * 0.5 * WIDTH_GAIN;
            self.low_left += LOWPASS_COEFF * (self.delay_left[self.cursor] - self.low_left);
            self.low_right += LOWPASS_COEFF * (self.delay_right[self.cursor] - self.low_right);
            self.delay_left[self.cursor] = left;
            self.delay_right[self.cursor] = right;
            self.cursor = (self.cursor + 1) % delay_len;
            frame[0] = ((mid + side) + self.low_right * CROSSFEED_GAIN) * OUTPUT_GAIN;
            frame[1] = ((mid - side) + self.low_left * CROSSFEED_GAIN) * OUTPUT_GAIN;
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
}
