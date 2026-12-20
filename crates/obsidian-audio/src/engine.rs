use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
        Arc, RwLock,
    },
    thread,
    time::Duration,
};

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig,
};
use ringbuf::{
    traits::{Consumer, Producer, Split},
    HeapRb,
};
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};

use crate::{
    state::PlaybackClock, AudioDecoder, FloatAudioProcessor, PlaybackSnapshot, PlaybackState,
    TrackInfo,
};

const DECODER_CHUNK_FRAMES: usize = 1_024;
// Queue capacity is measured in individual channel samples. Keeping it short
// limits stale audio after seek while still leaving a useful decode cushion.
const OUTPUT_QUEUE_SAMPLES: usize = 16_384;

#[derive(Clone, Copy, Debug)]
struct QueuedSample {
    generation: u32,
    value: f32,
}

struct SharedState {
    clock: PlaybackClock,
    generation: AtomicU32,
    volume_bits: AtomicU32,
    producer_done: AtomicBool,
    track: RwLock<Option<TrackInfo>>,
    error: RwLock<Option<String>>,
    output_sample_rate: AtomicU32,
    output_channels: std::sync::atomic::AtomicUsize,
}

enum Command {
    Play(PathBuf),
    Pause,
    Resume,
    Stop,
    Seek(u64),
}

/// Local-file playback engine with a dedicated decode/resample producer and a CPAL sink.
/// The CPAL callback only reads the SPSC queue and atomics.
#[derive(Clone)]
pub struct AudioEngine {
    commands: Sender<Command>,
    shared: Arc<SharedState>,
}

impl AudioEngine {
    pub fn new() -> Result<Self, String> {
        Self::with_processors(Vec::new())
    }

    pub fn with_processors(processors: Vec<Box<dyn FloatAudioProcessor>>) -> Result<Self, String> {
        let ring = HeapRb::<QueuedSample>::new(OUTPUT_QUEUE_SAMPLES);
        let (mut producer, consumer) = ring.split();
        let shared = Arc::new(SharedState {
            clock: PlaybackClock::new(48_000),
            generation: AtomicU32::new(0),
            volume_bits: AtomicU32::new(1.0f32.to_bits()),
            producer_done: AtomicBool::new(false),
            track: RwLock::new(None),
            error: RwLock::new(None),
            output_sample_rate: AtomicU32::new(0),
            output_channels: std::sync::atomic::AtomicUsize::new(0),
        });

        let output_shared = Arc::clone(&shared);
        let (ready_sender, ready_receiver) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("obsidian-audio-output".into())
            .spawn(move || {
                let result = (|| {
                    let host = cpal::default_host();
                    let device = host
                        .default_output_device()
                        .ok_or_else(|| "No default audio output device is available".to_owned())?;
                    let supported = device
                        .default_output_config()
                        .map_err(|e| format!("Unable to read audio output configuration: {e}"))?;
                    let output_sample_rate = supported.sample_rate().0;
                    let output_channels = usize::from(supported.channels());
                    let output_config: StreamConfig = supported.clone().into();
                    output_shared
                        .output_sample_rate
                        .store(output_sample_rate, Ordering::Release);
                    output_shared
                        .output_channels
                        .store(output_channels, Ordering::Release);
                    output_shared
                        .clock
                        .set_output_sample_rate(output_sample_rate);
                    let stream = match supported.sample_format() {
                        SampleFormat::F32 => build_output_stream::<f32, _>(
                            &device,
                            output_config,
                            consumer,
                            Arc::clone(&output_shared),
                        )?,
                        SampleFormat::I16 => build_output_stream::<i16, _>(
                            &device,
                            output_config,
                            consumer,
                            Arc::clone(&output_shared),
                        )?,
                        SampleFormat::U16 => build_output_stream::<u16, _>(
                            &device,
                            output_config,
                            consumer,
                            Arc::clone(&output_shared),
                        )?,
                        other => {
                            return Err(format!(
                                "Unsupported audio output sample format: {other:?}"
                            ))
                        }
                    };
                    stream
                        .play()
                        .map_err(|e| format!("Unable to start audio output: {e}"))?;
                    Ok((stream, output_sample_rate, output_channels))
                })();
                match result {
                    Ok((stream, sample_rate, channels)) => {
                        let _ = ready_sender.send(Ok((sample_rate, channels)));
                        loop {
                            let _keep_stream_alive = &stream;
                            thread::park();
                        }
                    }
                    Err(error) => {
                        let _ = ready_sender.send(Err(error));
                    }
                }
            })
            .map_err(|e| format!("Unable to start audio output thread: {e}"))?;
        ready_receiver
            .recv()
            .map_err(|_| "Audio output thread exited during startup".to_owned())??;

        let (commands, receiver) = mpsc::channel();
        let worker_shared = Arc::clone(&shared);
        thread::Builder::new()
            .name("obsidian-audio-decode".into())
            .spawn(move || run_decode_worker(&mut producer, receiver, worker_shared, processors))
            .map_err(|e| format!("Unable to start audio decoder thread: {e}"))?;

        Ok(Self { commands, shared })
    }

    pub fn play_file(&self, path: impl Into<PathBuf>) -> Result<(), String> {
        self.send(Command::Play(path.into()))
    }

    pub fn pause(&self) -> Result<(), String> {
        self.send(Command::Pause)
    }

    pub fn resume(&self) -> Result<(), String> {
        self.send(Command::Resume)
    }

    pub fn stop(&self) -> Result<(), String> {
        self.send(Command::Stop)
    }

    pub fn seek(&self, position_ms: u64) -> Result<(), String> {
        self.send(Command::Seek(position_ms))
    }

    pub fn set_volume(&self, volume: f32) {
        self.shared
            .volume_bits
            .store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Release);
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        let track = self
            .shared
            .track
            .read()
            .ok()
            .and_then(|guard| guard.clone());
        let error = self
            .shared
            .error
            .read()
            .ok()
            .and_then(|guard| guard.clone());
        PlaybackSnapshot::new(
            &self.shared.clock,
            track,
            self.shared.output_sample_rate.load(Ordering::Acquire),
            self.shared.output_channels.load(Ordering::Acquire),
            f32::from_bits(self.shared.volume_bits.load(Ordering::Acquire)),
            error,
        )
    }

    fn send(&self, command: Command) -> Result<(), String> {
        self.commands
            .send(command)
            .map_err(|_| "Audio decoder thread is unavailable".to_owned())
    }
}

fn build_output_stream<T, C>(
    device: &cpal::Device,
    config: StreamConfig,
    mut consumer: C,
    shared: Arc<SharedState>,
) -> Result<Stream, String>
where
    T: SizedSample + Sample + FromSample<f32>,
    C: Consumer<Item = QueuedSample> + Send + 'static,
{
    // The consumer is moved into the callback; it uses only stack values and
    // lock-free ring/atomic operations while the device is rendering.
    device
        .build_output_stream(
            &config,
            move |output: &mut [T], _| fill_output(output, &mut consumer, &shared),
            move |error| eprintln!("Audio output stream error: {error}"),
            None,
        )
        .map_err(|e| format!("Unable to open audio output stream: {e}"))
}

fn fill_output<T>(
    output: &mut [T],
    consumer: &mut impl Consumer<Item = QueuedSample>,
    shared: &SharedState,
) where
    T: Sample + FromSample<f32>,
{
    let channels = shared.output_channels.load(Ordering::Relaxed).max(1);
    let generation = shared.generation.load(Ordering::Acquire);
    let volume = f32::from_bits(shared.volume_bits.load(Ordering::Acquire));
    let playing = shared.clock.state() == PlaybackState::Playing;
    let mut rendered_frames = 0u64;

    for frame in output.chunks_mut(channels) {
        let mut frame_has_audio = false;
        for sample in frame {
            let value = if playing {
                match pop_current_sample(consumer, generation) {
                    Some(value) => {
                        frame_has_audio = true;
                        value * volume
                    }
                    None => 0.0,
                }
            } else {
                0.0
            };
            *sample = T::from_sample(value);
        }
        if frame_has_audio {
            rendered_frames += 1;
        }
    }

    shared.clock.advance_output_frames(rendered_frames);
    if playing && shared.producer_done.load(Ordering::Acquire) && consumer.is_empty() {
        shared.clock.set_state(PlaybackState::Idle);
    }
}

/// Discard queued samples from earlier play/seek commands without spending
/// their full playback duration outputting silence. The loop is bounded by
/// the fixed queue capacity and uses only lock-free SPSC pops.
fn pop_current_sample(
    consumer: &mut impl Consumer<Item = QueuedSample>,
    generation: u32,
) -> Option<f32> {
    while let Some(sample) = consumer.try_pop() {
        if sample.generation == generation {
            return Some(sample.value);
        }
    }
    None
}

fn run_decode_worker(
    producer: &mut impl Producer<Item = QueuedSample>,
    receiver: Receiver<Command>,
    shared: Arc<SharedState>,
    mut processors: Vec<Box<dyn FloatAudioProcessor>>,
) {
    let output_sample_rate = shared.output_sample_rate.load(Ordering::Acquire);
    let output_channels = shared.output_channels.load(Ordering::Acquire);
    let mut decoder: Option<AudioDecoder> = None;
    let mut resampler: Option<SincFixedIn<f32>> = None;
    let mut pending = Vec::<f32>::new();
    let mut pending_cursor = 0usize;
    let mut eof = false;
    let mut input_frames_total = 0u64;
    let mut output_frames_total = 0u64;
    let mut generation = 0u32;

    loop {
        match receiver.try_recv() {
            Ok(command) => {
                let result = apply_command(
                    command,
                    &shared,
                    output_sample_rate,
                    output_channels,
                    &mut decoder,
                    &mut resampler,
                    &mut processors,
                    &mut pending,
                    &mut pending_cursor,
                    &mut eof,
                    &mut input_frames_total,
                    &mut output_frames_total,
                    &mut generation,
                );
                if let Err(error) = result {
                    if let Ok(mut slot) = shared.error.write() {
                        *slot = Some(error);
                    }
                }
            }
            Err(TryRecvError::Disconnected) => return,
            Err(TryRecvError::Empty) => {}
        }

        if decoder.is_none() || shared.clock.state() != PlaybackState::Playing || eof {
            match receiver.recv_timeout(Duration::from_millis(4)) {
                Ok(command) => {
                    let result = apply_command(
                        command,
                        &shared,
                        output_sample_rate,
                        output_channels,
                        &mut decoder,
                        &mut resampler,
                        &mut processors,
                        &mut pending,
                        &mut pending_cursor,
                        &mut eof,
                        &mut input_frames_total,
                        &mut output_frames_total,
                        &mut generation,
                    );
                    if let Err(error) = result {
                        if let Ok(mut slot) = shared.error.write() {
                            *slot = Some(error);
                        }
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            continue;
        }

        if pending_cursor < pending.len() {
            let sample = QueuedSample {
                generation,
                value: pending[pending_cursor],
            };
            match producer.try_push(sample) {
                Ok(()) => pending_cursor += 1,
                Err(_) => thread::sleep(Duration::from_millis(2)),
            }
            if pending_cursor == pending.len() {
                pending.clear();
                pending_cursor = 0;
            }
            continue;
        }

        let Some(active_decoder) = decoder.as_mut() else {
            continue;
        };
        match active_decoder.read_frames(DECODER_CHUNK_FRAMES) {
            Ok(samples) if samples.is_empty() => {
                eof = true;
                shared.producer_done.store(true, Ordering::Release);
            }
            Ok(samples) => {
                let input_channels = active_decoder.info().channels;
                let source_frames = samples.len() / input_channels.max(1);
                input_frames_total = input_frames_total.saturating_add(source_frames as u64);
                let remixed = remix_channels(&samples, input_channels, output_channels);
                if let Some(active_resampler) = resampler.as_mut() {
                    let in_frames = active_resampler.input_frames_next();
                    let mut planar = vec![vec![0.0f32; in_frames]; output_channels];
                    let remixed_frames = remixed.len() / output_channels.max(1);
                    for frame in 0..remixed_frames.min(in_frames) {
                        for channel in 0..output_channels {
                            planar[channel][frame] = remixed[frame * output_channels + channel];
                        }
                    }
                    match active_resampler.process(&planar, None) {
                        Ok(planar_out) => {
                            let target_frames = ((input_frames_total as u128
                                * output_sample_rate as u128)
                                / u128::from(active_decoder.info().sample_rate))
                                as u64;
                            let allowed_frames =
                                target_frames.saturating_sub(output_frames_total) as usize;
                            let generated_frames =
                                planar_out.first().map_or(0, Vec::len).min(allowed_frames);
                            pending.reserve(generated_frames.saturating_mul(output_channels));
                            for frame in 0..generated_frames {
                                for channel in 0..output_channels {
                                    pending.push(planar_out[channel][frame]);
                                }
                            }
                            output_frames_total += generated_frames as u64;
                        }
                        Err(error) => {
                            if let Ok(mut slot) = shared.error.write() {
                                *slot = Some(format!("Resampling failed: {error}"));
                            }
                            eof = true;
                            shared.producer_done.store(true, Ordering::Release);
                        }
                    }
                } else {
                    pending = remixed;
                    output_frames_total += source_frames as u64;
                }
                for processor in &mut processors {
                    processor.process(&mut pending);
                }
            }
            Err(error) => {
                if let Ok(mut slot) = shared.error.write() {
                    *slot = Some(error);
                }
                eof = true;
                shared.producer_done.store(true, Ordering::Release);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_command(
    command: Command,
    shared: &SharedState,
    output_sample_rate: u32,
    output_channels: usize,
    decoder: &mut Option<AudioDecoder>,
    resampler: &mut Option<SincFixedIn<f32>>,
    processors: &mut [Box<dyn FloatAudioProcessor>],
    pending: &mut Vec<f32>,
    pending_cursor: &mut usize,
    eof: &mut bool,
    input_frames_total: &mut u64,
    output_frames_total: &mut u64,
    generation: &mut u32,
) -> Result<(), String> {
    let start_new_generation = |shared: &SharedState, generation: &mut u32| {
        *generation = shared
            .generation
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        shared.producer_done.store(false, Ordering::Release);
    };
    let reset_pending = |pending: &mut Vec<f32>, cursor: &mut usize| {
        pending.clear();
        *cursor = 0;
    };

    match command {
        Command::Play(path) => {
            start_new_generation(shared, generation);
            reset_pending(pending, pending_cursor);
            *decoder = None;
            *resampler = None;
            *eof = false;
            *input_frames_total = 0;
            *output_frames_total = 0;
            shared.clock.set_state(PlaybackState::Idle);
            shared.clock.seek(0);
            shared.producer_done.store(true, Ordering::Release);
            if let Ok(mut slot) = shared.track.write() {
                *slot = None;
            }
            if let Ok(mut slot) = shared.error.write() {
                *slot = None;
            }
            let opened = AudioDecoder::open(path)?;
            let track = opened.info().clone();
            if track.sample_rate != output_sample_rate {
                let params = SincInterpolationParameters {
                    sinc_len: 256,
                    f_cutoff: 0.95,
                    interpolation: SincInterpolationType::Cubic,
                    oversampling_factor: 128,
                    window: WindowFunction::BlackmanHarris2,
                };
                *resampler = Some(
                    SincFixedIn::<f32>::new(
                        f64::from(output_sample_rate) / f64::from(track.sample_rate),
                        2.0,
                        params,
                        DECODER_CHUNK_FRAMES,
                        output_channels,
                    )
                    .map_err(|e| format!("Unable to prepare sample-rate converter: {e}"))?,
                );
            }
            for processor in processors.iter_mut() {
                processor.reset();
                processor.prepare(output_sample_rate, output_channels);
            }
            if let Ok(mut slot) = shared.track.write() {
                *slot = Some(track.clone());
            }
            shared.producer_done.store(false, Ordering::Release);
            shared.clock.begin(track.duration_ms);
            *decoder = Some(opened);
        }
        Command::Pause => shared.clock.set_state(PlaybackState::Paused),
        Command::Resume => {
            if decoder.is_some() {
                shared.clock.set_state(PlaybackState::Playing);
            }
        }
        Command::Stop => {
            start_new_generation(shared, generation);
            reset_pending(pending, pending_cursor);
            *decoder = None;
            *resampler = None;
            *eof = false;
            *input_frames_total = 0;
            *output_frames_total = 0;
            for processor in processors.iter_mut() {
                processor.reset();
            }
            shared.producer_done.store(true, Ordering::Release);
            shared.clock.seek(0);
            shared.clock.set_state(PlaybackState::Idle);
        }
        Command::Seek(position_ms) => {
            if let Some(active_decoder) = decoder.as_mut() {
                start_new_generation(shared, generation);
                reset_pending(pending, pending_cursor);
                *eof = false;
                *input_frames_total = ((position_ms as u128
                    * u128::from(active_decoder.info().sample_rate))
                    / 1_000) as u64;
                *output_frames_total =
                    ((position_ms as u128 * u128::from(output_sample_rate)) / 1_000) as u64;
                let actual_ms = active_decoder.seek_to_ms(position_ms)?;
                shared.clock.seek(actual_ms);
                shared.producer_done.store(false, Ordering::Release);
                for processor in processors.iter_mut() {
                    processor.reset();
                }
            }
        }
    }

    Ok(())
}

fn remix_channels(input: &[f32], input_channels: usize, output_channels: usize) -> Vec<f32> {
    let input_channels = input_channels.max(1);
    let output_channels = output_channels.max(1);
    if input_channels == output_channels {
        return input.to_vec();
    }

    let frames = input.len() / input_channels;
    let mut output = Vec::with_capacity(frames * output_channels);
    for frame in input.chunks_exact(input_channels) {
        if input_channels == 1 {
            output.extend(std::iter::repeat_n(frame[0], output_channels));
        } else if output_channels == 1 {
            output.push(frame.iter().copied().sum::<f32>() / input_channels as f32);
        } else {
            for channel in 0..output_channels {
                output.push(frame.get(channel).copied().unwrap_or(0.0));
            }
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::{pop_current_sample, remix_channels, QueuedSample};
    use ringbuf::{
        traits::{Consumer, Observer, Producer, Split},
        HeapRb,
    };

    #[test]
    fn ring_buffer_hands_off_interleaved_samples() {
        let ring = HeapRb::<QueuedSample>::new(4);
        let (mut producer, mut consumer) = ring.split();
        producer
            .try_push(QueuedSample {
                generation: 7,
                value: -0.5,
            })
            .unwrap();
        producer
            .try_push(QueuedSample {
                generation: 7,
                value: 0.25,
            })
            .unwrap();
        assert_eq!(
            consumer
                .try_pop()
                .map(|sample| (sample.generation, sample.value)),
            Some((7, -0.5))
        );
        assert_eq!(consumer.try_pop().map(|sample| sample.value), Some(0.25));
        assert!(consumer.is_empty());
    }

    #[test]
    fn output_skips_stale_samples_after_seek() {
        let ring = HeapRb::<QueuedSample>::new(4);
        let (mut producer, mut consumer) = ring.split();
        for value in [0.1, 0.2] {
            producer
                .try_push(QueuedSample {
                    generation: 3,
                    value,
                })
                .unwrap();
        }
        producer
            .try_push(QueuedSample {
                generation: 4,
                value: 0.9,
            })
            .unwrap();

        assert_eq!(pop_current_sample(&mut consumer, 4), Some(0.9));
        assert!(consumer.is_empty());
    }

    #[test]
    fn channel_remix_duplicates_mono_to_stereo() {
        assert_eq!(
            remix_channels(&[0.5, -0.25], 1, 2),
            vec![0.5, 0.5, -0.25, -0.25]
        );
    }
}
