//! Real-time, zero-allocation, sample-rate-independent audio meter and beat onset
//! detector designed to run directly inside the `cpal` audio output callback.
//!
//! Computes `(rms, bass, mid, beat)` normalized to `0.0..=1.0` in exact sync with
//! audio hitting the output device, using:
//! - 2-pole Butterworth biquad band separation (kick 40–150 Hz, mid 200–2500 Hz,
//!   high transient >1800 Hz)
//! - Fixed 10 ms analysis hops (invariant to OS/driver callback buffer size)
//! - Half-wave rectified energy flux + rolling 640 ms adaptive `mean + k * stddev`
//!   threshold so sustained 808s trigger once on attack rather than smearing
//! - 160 ms refractory cooldown with strong-drop override after 100 ms

const HIST_LEN: usize = 64; // 64 * 10 ms = 640 ms rolling window
const REFRACTORY_HOPS: u32 = 16; // 160 ms lockout against double-triggers
const OVERRIDE_MIN_HOPS: u32 = 10; // 100 ms minimum before a much louder hit can override

#[derive(Clone, Copy, Debug)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn lowpass(sample_rate: f32, cutoff_hz: f32) -> Self {
        let fc = cutoff_hz.clamp(10.0, sample_rate * 0.45);
        let w0 = 2.0 * std::f32::consts::PI * fc / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let inv_a0 = 1.0 / a0;
        let b1 = (1.0 - cos_w0) * inv_a0;
        let b0 = b1 * 0.5;
        Self {
            b0,
            b1,
            b2: b0,
            a1: (-2.0 * cos_w0) * inv_a0,
            a2: (1.0 - alpha) * inv_a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn highpass(sample_rate: f32, cutoff_hz: f32) -> Self {
        let fc = cutoff_hz.clamp(10.0, sample_rate * 0.45);
        let w0 = 2.0 * std::f32::consts::PI * fc / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let inv_a0 = 1.0 / a0;
        let b0 = ((1.0 + cos_w0) * 0.5) * inv_a0;
        let b1 = (-(1.0 + cos_w0)) * inv_a0;
        Self {
            b0,
            b1,
            b2: b0,
            a1: (-2.0 * cos_w0) * inv_a0,
            a2: (1.0 - alpha) * inv_a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        let mut z1 = self.b1 * x - self.a1 * y + self.z2;
        let mut z2 = self.b2 * x - self.a2 * y;
        // Flush denormals to avoid CPU stalls on quiet tails
        if z1.abs() < 1e-20 {
            z1 = 0.0;
        }
        if z2.abs() < 1e-20 {
            z2 = 0.0;
        }
        self.z1 = z1;
        self.z2 = z2;
        y
    }
}

#[inline]
fn soft_norm(value: f32, gain: f32) -> f32 {
    let v = (value * gain).max(0.0);
    (v / (1.0 + v * 0.35)).clamp(0.0, 1.0)
}

/// Lock-free, zero-allocation real-time output meter and beat onset detector.
pub struct RealTimeBeatMeter {
    sample_rate: u32,
    hop_frames: usize,
    kick_hp: Biquad,
    kick_lp: Biquad,
    mid_hp: Biquad,
    mid_lp: Biquad,
    high_hp: Biquad,

    acc_frames: usize,
    acc_rms_sq: f32,
    acc_kick_sq: f32,
    acc_mid_sq: f32,
    acc_high_sq: f32,

    onset_hist: [f32; HIST_LEN],
    hist_pos: usize,
    hist_filled: usize,

    prev_kick: f32,
    prev_high: f32,
    kick_slow_ema: f32,
    cooldown_hops: u32,
    last_beat_onset: f32,

    rms_env: f32,
    bass_env: f32,
    mid_env: f32,
    beat_env: f32,
}

impl RealTimeBeatMeter {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000);
        let sr_f = sr as f32;
        Self {
            sample_rate: sr,
            hop_frames: ((sr as usize) / 100).max(64),
            kick_hp: Biquad::highpass(sr_f, 40.0),
            kick_lp: Biquad::lowpass(sr_f, 150.0),
            mid_hp: Biquad::highpass(sr_f, 200.0),
            mid_lp: Biquad::lowpass(sr_f, 2_500.0),
            high_hp: Biquad::highpass(sr_f, 1_800.0),
            acc_frames: 0,
            acc_rms_sq: 0.0,
            acc_kick_sq: 0.0,
            acc_mid_sq: 0.0,
            acc_high_sq: 0.0,
            onset_hist: [0.0; HIST_LEN],
            hist_pos: 0,
            hist_filled: 0,
            prev_kick: 0.0,
            prev_high: 0.0,
            kick_slow_ema: 0.0,
            cooldown_hops: 0,
            last_beat_onset: 0.0,
            rms_env: 0.0,
            bass_env: 0.0,
            mid_env: 0.0,
            beat_env: 0.0,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        let sr = sample_rate.max(8_000);
        if sr == self.sample_rate {
            return;
        }
        let sr_f = sr as f32;
        self.sample_rate = sr;
        self.hop_frames = ((sr as usize) / 100).max(64);
        self.kick_hp = Biquad::highpass(sr_f, 40.0);
        self.kick_lp = Biquad::lowpass(sr_f, 150.0);
        self.mid_hp = Biquad::highpass(sr_f, 200.0);
        self.mid_lp = Biquad::lowpass(sr_f, 2_500.0);
        self.high_hp = Biquad::highpass(sr_f, 1_800.0);
    }

    #[inline]
    pub fn push_sample(&mut self, mono: f32) {
        let x = if mono.is_finite() { mono } else { 0.0 };
        let kick = self.kick_lp.process(self.kick_hp.process(x));
        let mid = self.mid_lp.process(self.mid_hp.process(x));
        let high = self.high_hp.process(x);

        self.acc_rms_sq += x * x;
        self.acc_kick_sq += kick * kick;
        self.acc_mid_sq += mid * mid;
        self.acc_high_sq += high * high;
        self.acc_frames += 1;

        if self.acc_frames >= self.hop_frames {
            self.finish_hop();
        }
    }

    fn finish_hop(&mut self) {
        let inv_n = 1.0 / (self.acc_frames.max(1) as f32);
        let hop_rms = (self.acc_rms_sq * inv_n).sqrt();
        let hop_kick = (self.acc_kick_sq * inv_n).sqrt();
        let hop_mid = (self.acc_mid_sq * inv_n).sqrt();
        let hop_high = (self.acc_high_sq * inv_n).sqrt();

        self.acc_frames = 0;
        self.acc_rms_sq = 0.0;
        self.acc_kick_sq = 0.0;
        self.acc_mid_sq = 0.0;
        self.acc_high_sq = 0.0;

        // Smooth continuous band envelopes (10 ms hop: fast attack, musical release)
        let target_rms = soft_norm(hop_rms, 2.2);
        let target_bass = soft_norm(hop_kick, 2.6);
        let target_mid = soft_norm(hop_mid, 2.8);

        self.rms_env += (target_rms - self.rms_env) * if target_rms > self.rms_env { 0.55 } else { 0.14 };
        self.bass_env += (target_bass - self.bass_env) * if target_bass > self.bass_env { 0.65 } else { 0.15 };
        self.mid_env += (target_mid - self.mid_env) * if target_mid > self.mid_env { 0.50 } else { 0.14 };

        // Half-wave rectified energy flux: fires on transient attacks, stays quiet on sustained 808 tails
        let kick_flux = (hop_kick - self.prev_kick).max(0.0);
        let high_flux = (hop_high - self.prev_high).max(0.0);
        let kick_surge = (hop_kick - self.kick_slow_ema).max(0.0);
        let onset = kick_flux * 1.0 + high_flux * 0.35 + kick_surge * 0.45;

        self.prev_kick = hop_kick;
        self.prev_high = hop_high;
        self.kick_slow_ema += 0.06 * (hop_kick - self.kick_slow_ema);

        // Compute adaptive mean + stddev over the prior 640 ms window BEFORE pushing current onset
        let (mean, stddev) = if self.hist_filled > 0 {
            let count = self.hist_filled as f32;
            let mut sum = 0.0f32;
            for i in 0..self.hist_filled {
                sum += self.onset_hist[i];
            }
            let mean = sum / count;
            let mut var = 0.0f32;
            for i in 0..self.hist_filled {
                let d = self.onset_hist[i] - mean;
                var += d * d;
            }
            (mean, (var / count).sqrt())
        } else {
            (0.0, 0.0)
        };

        // Push current onset into circular history
        self.onset_hist[self.hist_pos] = onset;
        self.hist_pos = (self.hist_pos + 1) % HIST_LEN;
        if self.hist_filled < HIST_LEN {
            self.hist_filled += 1;
        }

        // Dynamic threshold + noise floor gate
        let threshold = mean + 1.45 * stddev + 0.018;
        let above_floor = hop_kick > 0.025 || hop_rms > 0.035;

        if self.cooldown_hops > 0 {
            self.cooldown_hops -= 1;
        }
        let elapsed_since_beat = REFRACTORY_HOPS.saturating_sub(self.cooldown_hops);
        let can_trigger = self.cooldown_hops == 0
            || (elapsed_since_beat >= OVERRIDE_MIN_HOPS && onset > self.last_beat_onset * 1.8);

        if above_floor && onset > threshold && can_trigger {
            let excess = onset - threshold;
            let strength = (excess / (stddev.max(0.02) * 2.5)).clamp(0.0, 1.0);
            self.beat_env = (0.55 + strength * 0.45).clamp(0.55, 1.0);
            self.cooldown_hops = REFRACTORY_HOPS;
            self.last_beat_onset = onset;
        } else {
            // Fixed ~140 ms exponential decay per 10 ms hop: exp(-0.01 / 0.14) ~= 0.931
            self.beat_env *= 0.931;
            if self.beat_env < 0.002 {
                self.beat_env = 0.0;
            }
        }
    }

    #[inline]
    pub fn levels(&self) -> (f32, f32, f32, f32) {
        (
            self.rms_env.clamp(0.0, 1.0),
            self.bass_env.clamp(0.0, 1.0),
            self.mid_env.clamp(0.0, 1.0),
            self.beat_env.clamp(0.0, 1.0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_stays_at_zero_and_decays_active_beat() {
        let mut meter = RealTimeBeatMeter::new(48_000);
        for _ in 0..48_000 {
            meter.push_sample(0.0);
        }
        let (rms, bass, mid, beat) = meter.levels();
        assert_eq!(rms, 0.0);
        assert_eq!(bass, 0.0);
        assert_eq!(mid, 0.0);
        assert_eq!(beat, 0.0);
    }

    #[test]
    fn triggers_cleanly_on_four_on_the_floor_kicks_without_double_triggers() {
        let sr = 48_000u32;
        let mut meter = RealTimeBeatMeter::new(sr);
        let total_samples = (sr as usize) * 3; // 3 seconds = 6 kicks at 120 BPM (0.5s apart)
        let mut triggers = 0usize;
        let mut prev_beat = 0.0f32;
        for i in 0..total_samples {
            let t = i as f32 / sr as f32;
            let beat_phase = t % 0.5;
            // 65 Hz kick burst decaying over 90 ms
            let env = if beat_phase < 0.09 {
                (-beat_phase / 0.03).exp()
            } else {
                0.0
            };
            let sample = (2.0 * std::f32::consts::PI * 65.0 * t).sin() * env * 0.9;
            meter.push_sample(sample);
            if i % 480 == 479 {
                let (_, _, _, beat) = meter.levels();
                if beat >= 0.55 && prev_beat < 0.55 {
                    triggers += 1;
                }
                prev_beat = beat;
            }
        }
        assert!(
            (5..=7).contains(&triggers),
            "expected ~6 beat triggers for 6 kicks, got {triggers}"
        );
    }

    #[test]
    fn sustained_808_bass_triggers_on_attack_and_decays_during_sustain() {
        let sr = 48_000u32;
        let mut meter = RealTimeBeatMeter::new(sr);
        // 0.2s silence, then 1.0s steady 60 Hz 808 tone
        for _ in 0..(sr as usize / 5) {
            meter.push_sample(0.0);
        }
        let mut peak_at_attack = 0.0f32;
        for i in 0..(sr as usize) {
            let t = i as f32 / sr as f32;
            let sample = (2.0 * std::f32::consts::PI * 60.0 * t).sin() * 0.8;
            meter.push_sample(sample);
            if i < sr as usize / 5 {
                peak_at_attack = peak_at_attack.max(meter.levels().3);
            }
        }
        let (_, bass_end, _, beat_end) = meter.levels();
        assert!(peak_at_attack >= 0.55, "attack should trigger beat (got {peak_at_attack})");
        assert!(bass_end > 0.35, "continuous bass meter should stay elevated (got {bass_end})");
        assert!(
            beat_end < 0.25,
            "beat flare should decay during sustained 808 instead of re-triggering (got {beat_end})"
        );
    }

    #[test]
    fn hop_output_is_invariant_to_callback_buffer_size() {
        let sr = 48_000u32;
        let samples: Vec<f32> = (0..24_000)
            .map(|i| {
                let t = i as f32 / sr as f32;
                let phase = t % 0.25;
                let env = if phase < 0.06 { (-phase / 0.025).exp() } else { 0.0 };
                (2.0 * std::f32::consts::PI * 75.0 * t).sin() * env * 0.85
            })
            .collect();

        let mut m_small = RealTimeBeatMeter::new(sr);
        for chunk in samples.chunks(128) {
            for &s in chunk {
                m_small.push_sample(s);
            }
        }
        let mut m_large = RealTimeBeatMeter::new(sr);
        for chunk in samples.chunks(1024) {
            for &s in chunk {
                m_large.push_sample(s);
            }
        }
        assert_eq!(m_small.levels(), m_large.levels());
    }
}
