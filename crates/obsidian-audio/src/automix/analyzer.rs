use std::f32::consts::PI;
use std::path::Path;

use realfft::RealFftPlanner;

use crate::automix::{EnergySample, MixCandidate, TrackAnalysis, ANALYSIS_STATUS_READY};
use crate::AudioDecoder;

const FFT_SIZE: usize = 2_048;
const HOP_SIZE: usize = 512;
const ENERGY_WINDOW_SEC: f64 = 0.5;
const TARGET_LUFS: f64 = -14.0;
const MAX_ANALYSIS_SECONDS: f64 = 600.0;
const MIN_BPM: f64 = 60.0;
const MAX_BPM: f64 = 180.0;

// Krumhansl-Kessler tonal hierarchy profiles (C, C#, D, ..., B).
const MAJOR_PROFILE: [f64; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
const MINOR_PROFILE: [f64; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];
const PITCH_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// Decode a local audio file and run full DSP track analysis (BPM, beat grid,
/// musical key, energy/low-energy curves, vocal activity mask, structural
/// anchors, and integrated loudness normalization gain).
pub fn analyze_file(track_id: &str, path: impl AsRef<Path>) -> Result<TrackAnalysis, String> {
    analyze_file_with_limit(track_id, path, MAX_ANALYSIS_SECONDS)
}

/// Same as `analyze_file`, capped at `max_seconds` for `AutomixPerformanceMode` budgets.
pub fn analyze_file_with_limit(
    track_id: &str,
    path: impl AsRef<Path>,
    max_seconds: f64,
) -> Result<TrackAnalysis, String> {
    let mut decoder = AudioDecoder::open(path)?;
    let info = decoder.info().clone();
    let sample_rate = info.sample_rate.max(1);
    let channels = info.channels.max(1);
    let cap_sec = max_seconds.clamp(10.0, MAX_ANALYSIS_SECONDS);
    let max_frames = (sample_rate as f64 * cap_sec) as usize;

    let mut mono = Vec::with_capacity(
        ((info.duration_ms as f64 / 1_000.0) * sample_rate as f64)
            .min(max_frames as f64)
            .max(4_096.0) as usize,
    );

    loop {
        if mono.len() >= max_frames {
            break;
        }
        let chunk = decoder.read_frames(4_096)?;
        if chunk.is_empty() {
            break;
        }
        let inv_ch = 1.0 / channels as f32;
        for frame in chunk.chunks_exact(channels) {
            let sum: f32 = frame.iter().copied().sum();
            mono.push(sum * inv_ch);
            if mono.len() >= max_frames {
                break;
            }
        }
    }

    if mono.is_empty() {
        return Err("Audio file contained no decodable samples".to_owned());
    }

    analyze_mono(track_id, &mono, sample_rate)
}

/// Run real DSP track analysis directly on interleaved PCM samples.
pub fn analyze_samples(
    track_id: &str,
    interleaved: &[f32],
    sample_rate: u32,
    channels: usize,
) -> Result<TrackAnalysis, String> {
    if sample_rate == 0 {
        return Err("Sample rate must be positive".to_owned());
    }
    let ch = channels.max(1);
    if interleaved.len() < ch {
        return Err("Not enough audio samples to analyze".to_owned());
    }
    let frames = interleaved.len() / ch;
    let inv_ch = 1.0 / ch as f32;
    let mut mono = Vec::with_capacity(frames);
    for frame in interleaved.chunks_exact(ch) {
        let sum: f32 = frame.iter().copied().sum();
        mono.push(sum * inv_ch);
    }
    analyze_mono(track_id, &mono, sample_rate)
}

fn analyze_mono(track_id: &str, mono: &[f32], sample_rate: u32) -> Result<TrackAnalysis, String> {
    let sr = sample_rate as f64;
    let duration = mono.len() as f64 / sr;
    if duration < 0.25 {
        return Err("Track too short for DSP analysis".to_owned());
    }

    // 1. Gated integrated loudness (simplified ITU-R BS.1770 400ms block gating).
    let (integrated_lufs, normalization_gain) = compute_loudness(mono, sample_rate);

    // 2. Audible start and content end using 50ms RMS windows (-50 dBFS threshold).
    let (audible_start, content_end) = detect_audible_bounds(mono, sample_rate, duration);

    // 3. STFT (2048-point Hann window, 512-sample hop) for onset flux, bands, and chromagram.
    let mut planner = RealFftPlanner::<f32>::new();
    let r2c = planner.plan_fft_forward(FFT_SIZE);
    let mut input_buf = r2c.make_input_vec();
    let mut spectrum = r2c.make_output_vec();
    let mut scratch = r2c.make_scratch_vec();

    let hann: Vec<f32> = (0..FFT_SIZE)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos()))
        .collect();

    let num_bins = FFT_SIZE / 2 + 1;
    let bin_hz = sr / FFT_SIZE as f64;
    let low_bin_end = ((250.0 / bin_hz).round() as usize).clamp(1, num_bins - 1);
    let vocal_bin_start = ((300.0 / bin_hz).round() as usize).clamp(1, num_bins - 1);
    let vocal_bin_end = ((3_400.0 / bin_hz).round() as usize).clamp(vocal_bin_start + 1, num_bins - 1);
    let chroma_bin_start = ((65.0 / bin_hz).round() as usize).clamp(1, num_bins - 1);
    let chroma_bin_end = ((2_100.0 / bin_hz).round() as usize).clamp(chroma_bin_start + 1, num_bins - 1);

    let bin_pitch_class: Vec<usize> = (0..num_bins)
        .map(|bin| {
            let freq = (bin as f64 * bin_hz).max(1.0);
            let midi = 69.0 + 12.0 * (freq / 440.0).log2();
            ((midi.round() as i64).rem_euclid(12)) as usize
        })
        .collect();

    let mut prev_mag = vec![0.0f32; num_bins];
    let mut onset_flux = Vec::new();
    let mut chroma_totals = [0.0f64; 12];

    let num_windows = ((duration / ENERGY_WINDOW_SEC).ceil() as usize).max(1);
    let mut win_total_energy = vec![0.0f64; num_windows];
    let mut win_low_energy = vec![0.0f64; num_windows];
    let mut win_vocal_energy = vec![0.0f64; num_windows];
    let mut win_counts = vec![0u32; num_windows];

    let mut pos = 0usize;
    while pos + FFT_SIZE <= mono.len() {
        for i in 0..FFT_SIZE {
            input_buf[i] = mono[pos + i] * hann[i];
        }
        r2c.process_with_scratch(&mut input_buf, &mut spectrum, &mut scratch)
            .map_err(|e| format!("FFT error: {e}"))?;

        let frame_time = (pos + FFT_SIZE / 2) as f64 / sr;
        let win_idx = ((frame_time / ENERGY_WINDOW_SEC) as usize).min(num_windows - 1);

        let mut flux = 0.0f64;
        let mut total_e = 0.0f64;
        let mut low_e = 0.0f64;
        let mut vocal_e = 0.0f64;

        for bin in 1..num_bins {
            let c = spectrum[bin];
            let power = (c.re * c.re + c.im * c.im) as f64;
            let mag = power.sqrt() as f32;
            let diff = mag - prev_mag[bin];
            if diff > 0.0 {
                // Weight percussion/mid-low bins slightly stronger for beat tracking.
                let weight = if bin <= low_bin_end { 1.35 } else { 1.0 };
                flux += diff as f64 * weight;
            }
            prev_mag[bin] = mag;

            total_e += power;
            if bin <= low_bin_end {
                low_e += power;
            }
            if bin >= vocal_bin_start && bin <= vocal_bin_end {
                vocal_e += power;
            }
            if bin >= chroma_bin_start && bin <= chroma_bin_end {
                chroma_totals[bin_pitch_class[bin]] += power.sqrt();
            }
        }

        onset_flux.push(flux);
        win_total_energy[win_idx] += total_e.sqrt();
        win_low_energy[win_idx] += low_e.sqrt();
        win_vocal_energy[win_idx] += vocal_e.sqrt();
        win_counts[win_idx] += 1;

        pos += HOP_SIZE;
    }

    // 4. Normalize energy_curve, low_energy_curve, and vocal_activity_mask.
    let mut raw_energy = vec![0.0f64; num_windows];
    let mut raw_low = vec![0.0f64; num_windows];
    let mut vocal_mask = vec![0.0f64; num_windows];

    for i in 0..num_windows {
        if win_counts[i] > 0 {
            let inv = 1.0 / win_counts[i] as f64;
            raw_energy[i] = win_total_energy[i] * inv;
            raw_low[i] = win_low_energy[i] * inv;
            let voc = win_vocal_energy[i] * inv;
            let ratio = if raw_energy[i] > 1e-6 {
                (voc / raw_energy[i]).clamp(0.0, 1.0)
            } else {
                0.0
            };
            vocal_mask[i] = ((ratio - 0.25) / 0.55).clamp(0.0, 1.0);
        }
    }

    let max_e = raw_energy
        .iter()
        .copied()
        .fold(0.0f64, f64::max)
        .max(1e-9);
    let max_low = raw_low
        .iter()
        .copied()
        .fold(0.0f64, f64::max)
        .max(1e-9);

    let energy_curve: Vec<EnergySample> = (0..num_windows)
        .map(|i| EnergySample {
            time: i as f64 * ENERGY_WINDOW_SEC,
            energy: (raw_energy[i] / max_e).clamp(0.0, 1.0),
        })
        .collect();

    let low_energy_curve: Vec<EnergySample> = (0..num_windows)
        .map(|i| EnergySample {
            time: i as f64 * ENERGY_WINDOW_SEC,
            energy: (raw_low[i] / max_low).clamp(0.0, 1.0),
        })
        .collect();

    // Suppress vocal mask on near-silent windows.
    for (i, sample) in energy_curve.iter().enumerate() {
        if sample.energy < 0.08 {
            vocal_mask[i] = 0.0;
        }
    }
    let vocal_probability = if vocal_mask.is_empty() {
        0.0
    } else {
        (vocal_mask.iter().sum::<f64>() / vocal_mask.len() as f64).clamp(0.0, 1.0)
    };

    // 5. BPM, beat confidence, first_beat, downbeats, and phrase boundaries.
    let hop_sec = HOP_SIZE as f64 / sr;
    let (bpm, beat_confidence, first_beat) = estimate_tempo_and_phase(&onset_flux, hop_sec);
    let beat_interval = 60.0 / bpm;

    let mut downbeats = Vec::new();
    let mut t = first_beat;
    while t < duration {
        downbeats.push(t);
        t += beat_interval * 4.0;
    }
    let phrase_boundaries: Vec<f64> = downbeats
        .iter()
        .step_by(4)
        .copied()
        .collect();

    // 6. Musical key via Krumhansl-Schmuckler chromagram correlation.
    let (key, key_confidence) = estimate_key(&chroma_totals);

    // 7. Structural anchors (intro_end, outro_start, mix_in, mix_out, candidates).
    let intro_end_time = energy_curve
        .iter()
        .find(|s| s.time >= audible_start && s.energy >= 0.45)
        .map(|s| s.time)
        .unwrap_or((duration * 0.1).min(16.0))
        .clamp(audible_start, (duration * 0.35).max(audible_start));

    let outro_start_time = energy_curve
        .iter()
        .rev()
        .find(|s| s.time <= content_end && s.energy >= 0.40)
        .map(|s| s.time)
        .unwrap_or((content_end - 12.0).max(intro_end_time))
        .clamp(intro_end_time, content_end);

    let mix_in_time = snap_to_downbeat(intro_end_time.min(duration * 0.2), &downbeats, audible_start);
    let mix_out_time = snap_to_downbeat(
        outro_start_time.max((content_end - 12.0).max(0.0)),
        &downbeats,
        (content_end - 8.0).max(0.0),
    )
    .min(content_end);

    let mix_in_candidates = vec![
        MixCandidate {
            time: mix_in_time,
            score: 0.85,
            kind: "intro_end".to_owned(),
        },
        MixCandidate {
            time: audible_start,
            score: 0.65,
            kind: "audible_start".to_owned(),
        },
    ];

    let mix_out_candidates = vec![
        MixCandidate {
            time: mix_out_time,
            score: 0.85,
            kind: "outro_start".to_owned(),
        },
        MixCandidate {
            time: (content_end - 4.0).max(0.0),
            score: 0.65,
            kind: "content_end".to_owned(),
        },
    ];

    Ok(TrackAnalysis {
        status: ANALYSIS_STATUS_READY.to_owned(),
        track_id: track_id.to_owned(),
        duration,
        bpm,
        beat_interval,
        beat_confidence,
        downbeats,
        phrase_boundaries,
        first_beat,
        key,
        key_confidence,
        audible_start_time: Some(audible_start),
        pickup_time: Some(audible_start),
        intro_end_time,
        content_end_time: content_end,
        outro_start_time,
        mix_in_time,
        mix_out_time,
        mix_in_candidates,
        mix_out_candidates,
        energy_curve,
        low_energy_curve,
        vocal_activity_mask: vocal_mask,
        vocal_probability,
        integrated_lufs: Some(integrated_lufs),
        normalization_gain: Some(normalization_gain),
    })
}

fn compute_loudness(mono: &[f32], sample_rate: u32) -> (f64, f32) {
    let block_samples = ((sample_rate as usize * 400) / 1_000).max(1);
    let hop_samples = (block_samples / 4).max(1);
    let mut block_powers = Vec::new();
    let mut i = 0usize;
    while i + block_samples <= mono.len() {
        let mean_sq = mono[i..i + block_samples]
            .iter()
            .map(|&s| (s as f64) * (s as f64))
            .sum::<f64>()
            / block_samples as f64;
        if mean_sq > 1e-7 {
            // Above -70 dBFS absolute gate.
            block_powers.push(mean_sq);
        }
        i += hop_samples;
    }
    if block_powers.is_empty() {
        let mean_sq = mono
            .iter()
            .map(|&s| (s as f64) * (s as f64))
            .sum::<f64>()
            / mono.len().max(1) as f64;
        if mean_sq <= 1e-10 {
            return (-70.0, 1.0);
        }
        let lufs = -0.691 + 10.0 * mean_sq.log10();
        let gain = 10.0f64.powf((TARGET_LUFS - lufs) / 20.0).clamp(0.25, 4.0) as f32;
        return (lufs, gain);
    }

    let ungated_mean = block_powers.iter().sum::<f64>() / block_powers.len() as f64;
    let rel_threshold = ungated_mean * 0.1; // -10 dB relative gate
    let gated: Vec<f64> = block_powers
        .into_iter()
        .filter(|&p| p >= rel_threshold)
        .collect();
    let final_power = if gated.is_empty() {
        ungated_mean
    } else {
        gated.iter().sum::<f64>() / gated.len() as f64
    };
    let lufs = (-0.691 + 10.0 * final_power.max(1e-10).log10()).clamp(-70.0, 0.0);
    let gain = 10.0f64.powf((TARGET_LUFS - lufs) / 20.0).clamp(0.25, 4.0) as f32;
    (lufs, gain)
}

fn detect_audible_bounds(mono: &[f32], sample_rate: u32, duration: f64) -> (f64, f64) {
    let win = ((sample_rate as usize * 50) / 1_000).max(1);
    let threshold_sq = 1e-5f64; // ~ -50 dBFS
    let mut first = 0.0;
    let mut found_start = false;
    let mut last = duration;

    let mut i = 0usize;
    while i < mono.len() {
        let end = (i + win).min(mono.len());
        let mean_sq = mono[i..end]
            .iter()
            .map(|&s| (s as f64) * (s as f64))
            .sum::<f64>()
            / (end - i).max(1) as f64;
        if mean_sq >= threshold_sq {
            if !found_start {
                first = i as f64 / sample_rate as f64;
                found_start = true;
            }
            last = end as f64 / sample_rate as f64;
        }
        i += win;
    }

    if !found_start {
        (0.0, duration)
    } else {
        (first.min(duration), last.max(first).min(duration))
    }
}

fn estimate_tempo_and_phase(onset_flux: &[f64], hop_sec: f64) -> (f64, f64, f64) {
    if onset_flux.len() < 16 || hop_sec <= 0.0 {
        return (120.0, 0.0, 0.0);
    }

    // Subtract local mean so autocorrelation reflects periodic onsets, not DC level.
    let mean = onset_flux.iter().sum::<f64>() / onset_flux.len() as f64;
    let centered: Vec<f64> = onset_flux.iter().map(|&x| (x - mean).max(0.0)).collect();
    let energy: f64 = centered.iter().map(|&x| x * x).sum();
    if energy <= 1e-12 {
        return (120.0, 0.0, 0.0);
    }

    let min_lag = ((60.0 / MAX_BPM) / hop_sec).floor().max(1.0) as usize;
    let max_lag = ((60.0 / MIN_BPM) / hop_sec)
        .ceil()
        .min((centered.len() / 2) as f64) as usize;
    if min_lag >= max_lag {
        return (120.0, 0.0, 0.0);
    }

    let mut best_lag = min_lag;
    let mut best_weighted = -1.0f64;
    let mut best_raw = 0.0f64;
    let mut sum_raw = 0.0f64;
    let mut count_lags = 0usize;

    for lag in min_lag..=max_lag {
        let mut dot = 0.0f64;
        let n = centered.len() - lag;
        for i in 0..n {
            dot += centered[i] * centered[i + lag];
        }
        let norm = (dot / energy).clamp(0.0, 1.0);
        let bpm = 60.0 / (lag as f64 * hop_sec);
        // Gentle log-normal prior centered at 120 BPM to discourage half/double-time drift.
        let oct_dist = (bpm / 120.0).log2();
        let prior = (-0.5 * (oct_dist / 0.85).powi(2)).exp();
        let weighted = norm * (0.65 + 0.35 * prior);
        sum_raw += norm;
        count_lags += 1;
        if weighted > best_weighted {
            best_weighted = weighted;
            best_raw = norm;
            best_lag = lag;
        }
    }

    // Parabolic refinement around best_lag for sub-hop BPM accuracy.
    let refined_lag = if best_lag > min_lag && best_lag < max_lag {
        let corr = |l: usize| -> f64 {
            let n = centered.len() - l;
            (0..n).map(|i| centered[i] * centered[i + l]).sum::<f64>() / energy
        };
        let y0 = corr(best_lag - 1);
        let y1 = best_raw;
        let y2 = corr(best_lag + 1);
        let denom = y0 - 2.0 * y1 + y2;
        if denom.abs() > 1e-12 {
            let delta = (0.5 * (y0 - y2) / denom).clamp(-0.5, 0.5);
            best_lag as f64 + delta
        } else {
            best_lag as f64
        }
    } else {
        best_lag as f64
    };

    let bpm = (60.0 / (refined_lag * hop_sec)).clamp(MIN_BPM, MAX_BPM);
    let avg_raw = if count_lags > 0 {
        sum_raw / count_lags as f64
    } else {
        0.0
    };
    let prominence = if avg_raw > 1e-9 {
        ((best_raw - avg_raw) / (best_raw + 1e-9)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let confidence = (best_raw.sqrt() * 0.6 + prominence * 0.4).clamp(0.0, 1.0);

    // Phase alignment: find offset within one beat that maximizes comb-filtered onset energy.
    let period = refined_lag.max(1.0);
    let steps = (period.ceil() as usize).max(1);
    let mut best_phase = 0usize;
    let mut best_phase_score = -1.0f64;
    for phase in 0..steps {
        let mut score = 0.0f64;
        let mut k = 0usize;
        loop {
            let idx = (phase as f64 + k as f64 * period).round() as usize;
            if idx >= centered.len() {
                break;
            }
            score += centered[idx];
            k += 1;
        }
        if score > best_phase_score {
            best_phase_score = score;
            best_phase = phase;
        }
    }
    let first_beat = best_phase as f64 * hop_sec;

    (bpm, confidence, first_beat)
}

fn estimate_key(chroma: &[f64; 12]) -> (String, f64) {
    let sum: f64 = chroma.iter().sum();
    if sum <= 1e-9 {
        return ("C major".to_owned(), 0.0);
    }
    let mean_c = sum / 12.0;

    let mut scores: Vec<(String, f64)> = Vec::with_capacity(24);
    for root in 0..12 {
        let maj_r = pearson_shifted(chroma, mean_c, &MAJOR_PROFILE, root);
        scores.push((format!("{} major", PITCH_NAMES[root]), maj_r));
        let min_r = pearson_shifted(chroma, mean_c, &MINOR_PROFILE, root);
        scores.push((format!("{} minor", PITCH_NAMES[root]), min_r));
    }
    scores.sort_by(|a, b| b.1.total_cmp(&a.1));

    let best = &scores[0];
    let second = &scores[1];
    let margin = (best.1 - second.1).max(0.0);
    let confidence = (best.1.max(0.0) * 0.65 + (margin * 3.0).min(1.0) * 0.35).clamp(0.0, 1.0);
    (best.0.clone(), confidence)
}

fn pearson_shifted(chroma: &[f64; 12], mean_c: f64, profile: &[f64; 12], root: usize) -> f64 {
    let mean_p = profile.iter().sum::<f64>() / 12.0;
    let mut num = 0.0;
    let mut den_c = 0.0;
    let mut den_p = 0.0;
    for i in 0..12 {
        let dc = chroma[(root + i) % 12] - mean_c;
        let dp = profile[i] - mean_p;
        num += dc * dp;
        den_c += dc * dc;
        den_p += dp * dp;
    }
    let denom = (den_c * den_p).sqrt();
    if denom <= 1e-12 {
        0.0
    } else {
        num / denom
    }
}

fn snap_to_downbeat(target: f64, downbeats: &[f64], fallback: f64) -> f64 {
    downbeats
        .iter()
        .copied()
        .min_by(|a, b| (a - target).abs().total_cmp(&(b - target).abs()))
        .unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyzer_detects_bpm_from_synthetic_click_track() {
        let sr = 44_100u32;
        let duration_sec = 16;
        let total = sr as usize * duration_sec;
        let mut pcm = vec![0.0f32; total];
        // 120 BPM = 0.5 s per beat -> damped percussive click every 0.5 s.
        let beat_samples = sr as usize / 2;
        for beat in 0..(duration_sec * 2) {
            let start = beat * beat_samples;
            for j in 0..1_200 {
                if start + j < total {
                    let t = j as f32 / sr as f32;
                    let env = (-t * 45.0).exp();
                    pcm[start + j] += env * (2.0 * PI * 180.0 * t).sin() * 0.8;
                }
            }
        }
        let analysis = analyze_samples("click-120", &pcm, sr, 1).expect("analysis should succeed");
        assert!(analysis.is_usable());
        assert!(
            (analysis.bpm - 120.0).abs() < 2.5,
            "expected ~120 BPM, got {}",
            analysis.bpm
        );
        assert!(analysis.beat_confidence > 0.35);
        assert!(!analysis.downbeats.is_empty());
    }

    #[test]
    fn analyzer_detects_key_from_synthetic_chord() {
        let sr = 44_100u32;
        let total = sr as usize * 4;
        // C major triad: C4 (261.63), E4 (329.63), G4 (392.00), C5 (523.25)
        let freqs = [261.63f32, 329.63, 392.00, 523.25];
        let mut pcm = vec![0.0f32; total];
        for (i, sample) in pcm.iter_mut().enumerate() {
            let t = i as f32 / sr as f32;
            let val: f32 = freqs.iter().map(|&f| (2.0 * PI * f * t).sin()).sum();
            *sample = val * 0.15;
        }
        let analysis = analyze_samples("c-major", &pcm, sr, 1).expect("analysis should succeed");
        assert_eq!(analysis.key, "C major");
        assert!(analysis.key_confidence > 0.4);
    }

    #[test]
    fn analyzer_computes_loudness_normalization_gain() {
        let sr = 44_100u32;
        let total = sr as usize * 3;
        let quiet: Vec<f32> = (0..total)
            .map(|i| 0.05 * (2.0 * PI * 440.0 * i as f32 / sr as f32).sin())
            .collect();
        let loud: Vec<f32> = (0..total)
            .map(|i| 0.85 * (2.0 * PI * 440.0 * i as f32 / sr as f32).sin())
            .collect();

        let q_res = analyze_samples("quiet", &quiet, sr, 1).expect("quiet analysis");
        let l_res = analyze_samples("loud", &loud, sr, 1).expect("loud analysis");

        assert!(q_res.integrated_lufs.unwrap() < -20.0);
        assert!(q_res.effective_normalization_gain() > 1.5);
        assert!(l_res.integrated_lufs.unwrap() > -10.0);
        assert!(l_res.effective_normalization_gain() < 0.75);
    }

    #[test]
    fn analyzer_populates_vocal_mask_and_energy_curves() {
        let sr = 44_100u32;
        let total = sr as usize * 4;
        // 1 kHz tone sits squarely in the 300..3400 Hz vocal band.
        let pcm: Vec<f32> = (0..total)
            .map(|i| 0.3 * (2.0 * PI * 1_000.0 * i as f32 / sr as f32).sin())
            .collect();
        let res = analyze_samples("vocal-band", &pcm, sr, 1).expect("analysis");
        assert_eq!(res.energy_curve.len(), res.vocal_activity_mask.len());
        assert_eq!(res.energy_curve.len(), res.low_energy_curve.len());
        assert!(res.vocal_probability > 0.5);
    }
}
