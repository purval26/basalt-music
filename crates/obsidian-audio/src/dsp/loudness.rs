use crate::FloatAudioProcessor;

const MIN_TRIM: f32 = 0.5;
const LIMIT: f32 = 0.985;
const RELEASE_SECONDS: f32 = 0.08;
const GAIN_TIME_SECONDS: f32 = 0.04;

pub struct LoudnessProcessor {
    sample_rate: f32,
    target_gain: f32,
    headroom_trim: f32,
    gain: f32,
    peak_gain: f32,
}

impl Default for LoudnessProcessor {
    fn default() -> Self {
        Self {
            sample_rate: 48_000.0,
            target_gain: 1.0,
            headroom_trim: 1.0,
            gain: 1.0,
            peak_gain: 1.0,
        }
    }
}

impl LoudnessProcessor {
    pub fn set_normalization_gain(&mut self, gain: f32) {
        self.target_gain = gain.clamp(0.0, 8.0);
    }
    pub fn set_headroom_trim(&mut self, trim: f32) {
        self.headroom_trim = trim.clamp(MIN_TRIM, 1.0);
    }
    pub fn set_crossfade_gains(&mut self, g_out: f32, g_in: f32) {
        self.set_headroom_trim((1.0 / (g_out.max(0.0) + g_in.max(0.0)).sqrt()).max(MIN_TRIM));
    }
}

impl FloatAudioProcessor for LoudnessProcessor {
    fn prepare(&mut self, sample_rate: u32, _: usize) {
        self.sample_rate = sample_rate.max(1) as f32;
        self.reset();
    }
    fn process(&mut self, samples: &mut [f32]) {
        let glide = 1.0 - (-1.0 / (self.sample_rate * GAIN_TIME_SECONDS)).exp();
        let release = (-1.0 / (self.sample_rate * RELEASE_SECONDS)).exp();
        let target = self.target_gain * self.headroom_trim;
        for sample in samples {
            self.gain += (target - self.gain) * glide;
            let amplified = *sample * self.gain;
            let abs = amplified.abs();
            let needed = if abs > LIMIT { LIMIT / abs } else { 1.0 };
            if needed < self.peak_gain {
                self.peak_gain = needed;
            } else {
                self.peak_gain = 1.0 - (1.0 - self.peak_gain) * release;
            }
            *sample = (amplified * self.peak_gain).clamp(-LIMIT, LIMIT);
        }
    }
    fn reset(&mut self) {
        self.gain = 1.0;
        self.peak_gain = 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::LoudnessProcessor;
    use crate::FloatAudioProcessor;
    #[test]
    fn peak_catcher_never_exceeds_limit() {
        let mut processor = LoudnessProcessor::default();
        processor.prepare(48_000, 2);
        processor.set_normalization_gain(8.0);
        processor.set_headroom_trim(0.5);
        let mut signal = vec![2.0; 4_096];
        processor.process(&mut signal);
        assert!(signal.iter().all(|sample| sample.abs() <= 0.985));
    }
}
