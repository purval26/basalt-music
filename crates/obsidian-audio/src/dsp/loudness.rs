use crate::FloatAudioProcessor;

const MIN_TRIM: f32 = 0.5;
const LIMIT: f32 = 0.985;
const RELEASE_SECONDS: f32 = 0.08;
const GAIN_TIME_SECONDS: f32 = 0.04;
const SETTLED: f32 = 1e-4;

pub struct LoudnessProcessor {
    sample_rate: f32,
    channels: usize,
    glide_coeff: f32,
    release_coeff: f32,
    target_gain: f32,
    headroom_trim: f32,
    gain: f32,
    trim: f32,
    peak_gain: f32,
    snap: bool,
}

impl Default for LoudnessProcessor {
    fn default() -> Self {
        let sample_rate = 48_000.0;
        Self {
            sample_rate,
            channels: 2,
            glide_coeff: 1.0 - (-1.0 / (sample_rate * GAIN_TIME_SECONDS)).exp(),
            release_coeff: 1.0 - (-1.0 / (sample_rate * RELEASE_SECONDS)).exp(),
            target_gain: 1.0,
            headroom_trim: 1.0,
            gain: 1.0,
            trim: 1.0,
            peak_gain: 1.0,
            snap: true,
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
        let sum = g_out.max(0.0) + g_in.max(0.0);
        let trim = if sum <= 1.0 {
            1.0
        } else {
            (1.0 / sum.sqrt()).max(MIN_TRIM)
        };
        self.set_headroom_trim(trim);
    }
    pub fn peak_gain(&self) -> f32 {
        self.peak_gain
    }
}

impl FloatAudioProcessor for LoudnessProcessor {
    fn prepare(&mut self, sample_rate: u32, channels: usize) {
        self.sample_rate = sample_rate.max(1) as f32;
        self.channels = channels.max(1);
        self.glide_coeff = 1.0 - (-1.0 / (self.sample_rate * GAIN_TIME_SECONDS)).exp();
        self.release_coeff = 1.0 - (-1.0 / (self.sample_rate * RELEASE_SECONDS)).exp();
        self.reset();
    }
    fn process(&mut self, samples: &mut [f32]) {
        if samples.is_empty() {
            return;
        }
        let target_gain = self.target_gain;
        let target_trim = self.headroom_trim;
        if self.snap {
            self.gain = target_gain;
            self.trim = target_trim;
            self.snap = false;
        }
        // Parked fast-path: bit-exact pass-through when neutral and no peak exceeds LIMIT.
        if (target_gain - 1.0).abs() < f32::EPSILON
            && target_trim >= 1.0
            && (self.gain - 1.0).abs() < SETTLED
            && self.trim >= 1.0 - SETTLED
            && self.peak_gain >= 1.0 - SETTLED
            && samples.iter().all(|s| s.abs() <= LIMIT)
        {
            self.gain = 1.0;
            self.trim = 1.0;
            self.peak_gain = 1.0;
            return;
        }
        let glide = self.glide_coeff;
        let release = self.release_coeff;
        let channels = self.channels.max(1);
        for frame in samples.chunks_mut(channels) {
            self.gain += (target_gain - self.gain) * glide;
            self.trim += (target_trim - self.trim) * glide;
            let scale = self.gain * self.trim;
            let peak = frame
                .iter()
                .fold(0.0f32, |acc, sample| acc.max(sample.abs()))
                * scale;
            let needed = if peak > LIMIT { LIMIT / peak } else { 1.0 };
            if needed < self.peak_gain {
                self.peak_gain = needed;
            } else {
                self.peak_gain += (needed - self.peak_gain) * release;
            }
            let applied = scale * self.peak_gain;
            for sample in frame {
                *sample = (*sample * applied).clamp(-LIMIT, LIMIT);
            }
        }
    }
    fn reset(&mut self) {
        self.gain = 1.0;
        self.trim = 1.0;
        self.peak_gain = 1.0;
        self.snap = true;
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

    #[test]
    fn peak_catcher_is_stereo_linked_per_frame() {
        let mut processor = LoudnessProcessor::default();
        processor.prepare(48_000, 2);
        let mut frame = vec![1.97, 0.5];
        processor.process(&mut frame);
        assert!((frame[0] - 0.985).abs() < 1e-5);
        assert!((frame[1] - 0.25).abs() < 1e-5);
        assert!((processor.peak_gain() - 0.5).abs() < 1e-5);
    }

    #[test]
    fn release_tracks_needed_instead_of_jumping_toward_unity() {
        let mut processor = LoudnessProcessor::default();
        processor.prepare(48_000, 2);
        let mut loud = vec![1.97, 1.97];
        processor.process(&mut loud);
        assert!((processor.peak_gain() - 0.5).abs() < 1e-5);
        let mut still_hot = vec![1.407, 1.407];
        processor.process(&mut still_hot);
        let expected_needed = 0.985 / 1.407;
        assert!(processor.peak_gain() < expected_needed + 1e-3);
    }
}
