use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering},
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
    clamp_fade_ms,
    dsp::{DjFilterMode, DspChain, DspParameters, EqBandConfig, LoudnessProcessor},
    equal_power_gains,
    state::PlaybackClock,
    AudioDecoder, FloatAudioProcessor, PlaybackSnapshot, PlaybackState, TrackInfo, TransitionStyle,
    INCOMING_CUE_MS,
};

#[cfg(debug_assertions)]
macro_rules! dev_log {
    ($($arg:tt)*) => { eprintln!("[obsidian-dev][audio] {}", format_args!($($arg)*)); };
}
#[cfg(not(debug_assertions))]
macro_rules! dev_log {
    ($($arg:tt)*) => {};
}

const DECODER_CHUNK_FRAMES: usize = 1_024;
// Queue capacity is measured in individual channel samples. Keeping it short
// limits stale audio after seek while still leaving a useful decode cushion.
const OUTPUT_QUEUE_SAMPLES: usize = 16_384;

#[derive(Clone, Copy, Debug)]
struct QueuedSample {
    generation: u32,
    value: f32,
}

struct StandbyDeck {
    decoder: AudioDecoder,
    resampler: Option<SincFixedIn<f32>>,
    pending: Vec<f32>,
    cursor: usize,
    processed: bool,
    cue_ms: u64,
    played_output_frames: u64,
    input_frames: u64,
    output_frames: u64,
    eof: bool,
    output_rate: u32,
    output_channels: usize,
}

impl StandbyDeck {
    fn open(path: PathBuf, output_rate: u32, output_channels: usize) -> Result<Self, String> {
        let decoder = AudioDecoder::open(path)?;
        let info = decoder.info().clone();
        let resampler = if info.sample_rate == output_rate {
            None
        } else {
            let params = SincInterpolationParameters {
                sinc_len: 256,
                f_cutoff: 0.95,
                interpolation: SincInterpolationType::Cubic,
                oversampling_factor: 128,
                window: WindowFunction::BlackmanHarris2,
            };
            Some(
                SincFixedIn::<f32>::new(
                    f64::from(output_rate) / f64::from(info.sample_rate),
                    2.0,
                    params,
                    DECODER_CHUNK_FRAMES,
                    output_channels,
                )
                .map_err(|e| format!("Unable to prepare sample-rate converter: {e}"))?,
            )
        };
        let mut deck = Self {
            decoder,
            resampler,
            pending: Vec::new(),
            cursor: 0,
            processed: false,
            cue_ms: 0,
            played_output_frames: 0,
            input_frames: 0,
            output_frames: 0,
            eof: false,
            output_rate,
            output_channels,
        };
        deck.cue_ms = INCOMING_CUE_MS.min(info.duration_ms);
        if deck.cue_ms > 0 {
            deck.decoder.seek_to_ms(deck.cue_ms)?;
            deck.input_frames = (deck.cue_ms as u128 * info.sample_rate as u128 / 1_000) as u64;
            deck.output_frames = (deck.cue_ms as u128 * output_rate as u128 / 1_000) as u64;
        }
        Ok(deck)
    }

    fn ensure_samples(&mut self) -> Result<bool, String> {
        if self.cursor < self.pending.len() {
            return Ok(true);
        }
        self.pending.clear();
        self.cursor = 0;
        self.processed = false;
        if self.eof {
            return Ok(false);
        }
        let samples = self.decoder.read_frames(DECODER_CHUNK_FRAMES)?;
        if samples.is_empty() {
            self.eof = true;
            return Ok(false);
        }
        let input_channels = self.decoder.info().channels;
        let source_frames = samples.len() / input_channels.max(1);
        self.input_frames = self.input_frames.saturating_add(source_frames as u64);
        if self.output_frames == self.cue_ms.saturating_mul(u64::from(self.output_rate)) / 1_000 {
            dev_log!(
                "standby PCM ready: frames={} output_rate={} channels={}",
                source_frames,
                self.output_rate,
                self.output_channels
            );
        }
        let remixed = remix_channels(&samples, input_channels, self.output_channels);
        if let Some(resampler) = self.resampler.as_mut() {
            let frames = resampler.input_frames_next();
            let mut planar = vec![vec![0.0; frames]; self.output_channels];
            for frame in 0..(remixed.len() / self.output_channels).min(frames) {
                for ch in 0..self.output_channels {
                    planar[ch][frame] = remixed[frame * self.output_channels + ch];
                }
            }
            let rendered = resampler
                .process(&planar, None)
                .map_err(|e| format!("Resampling failed: {e}"))?;
            let target = (self.input_frames as u128 * self.output_rate as u128
                / self.decoder.info().sample_rate as u128) as u64;
            let allowed = target.saturating_sub(self.output_frames) as usize;
            let count = rendered.first().map_or(0, Vec::len).min(allowed);
            self.pending.reserve(count * self.output_channels);
            for frame in 0..count {
                for ch in 0..self.output_channels {
                    self.pending.push(rendered[ch][frame]);
                }
            }
            self.output_frames += count as u64;
        } else {
            self.output_frames += source_frames as u64;
            self.pending = remixed;
        }
        Ok(!self.pending.is_empty())
    }

    fn position_ms(&self) -> u64 {
        (self.cue_ms
            + self.played_output_frames.saturating_mul(1_000) / u64::from(self.output_rate.max(1)))
        .min(self.decoder.info().duration_ms)
    }
}

struct FadeState {
    style: TransitionStyle,
    total_frames: u64,
    elapsed_frames: u64,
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
    dsp_parameters: Arc<DspParameters>,
    fade_style: AtomicU8,
    fade_duration_ms: AtomicU64,
    fade_requested: AtomicBool,
}

#[derive(Debug)]
enum Command {
    Play(PathBuf),
    QueueNext(PathBuf),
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
            dsp_parameters: Arc::new(DspParameters::default()),
            fade_style: AtomicU8::new(TransitionStyle::EqualPower as u8),
            fade_duration_ms: AtomicU64::new(6_000),
            fade_requested: AtomicBool::new(false),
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
                    dev_log!(
                        "output device ready: rate={} channels={} format={:?}",
                        output_sample_rate,
                        output_channels,
                        supported.sample_format()
                    );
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
        let dsp_parameters = Arc::clone(&shared.dsp_parameters);
        thread::Builder::new()
            .name("obsidian-audio-decode".into())
            .spawn(move || {
                run_decode_worker(
                    &mut producer,
                    receiver,
                    worker_shared,
                    dsp_parameters,
                    processors,
                )
            })
            .map_err(|e| format!("Unable to start audio decoder thread: {e}"))?;

        Ok(Self { commands, shared })
    }

    pub fn play_file(&self, path: impl Into<PathBuf>) -> Result<(), String> {
        self.send(Command::Play(path.into()))
    }

    pub fn queue_next_file(&self, path: impl Into<PathBuf>) -> Result<(), String> {
        self.send(Command::QueueNext(path.into()))
    }
    pub fn trigger_crossfade(
        &self,
        style: TransitionStyle,
        duration_ms: u64,
    ) -> Result<(), String> {
        self.shared.fade_style.store(style as u8, Ordering::Relaxed);
        self.shared
            .fade_duration_ms
            .store(clamp_fade_ms(duration_ms, true), Ordering::Relaxed);
        self.shared.fade_requested.store(true, Ordering::Release);
        dev_log!(
            "crossfade requested: style={style:?} duration_ms={}",
            clamp_fade_ms(duration_ms, true)
        );
        Ok(())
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

    pub fn set_spatial_audio(&self, enabled: bool) {
        self.shared.dsp_parameters.set_spatial(enabled);
        dev_log!("spatial audio requested: enabled={enabled}");
    }
    pub fn set_eq_enabled(&self, enabled: bool) {
        self.shared.dsp_parameters.set_eq_enabled(enabled);
        dev_log!("EQ requested: enabled={enabled}");
    }
    pub fn set_eq_band(&self, index: usize, band: EqBandConfig) -> Result<(), String> {
        self.shared.dsp_parameters.set_eq_band(index, band)?;
        dev_log!("EQ band requested: index={index} config={band:?}");
        Ok(())
    }
    pub fn reset_eq(&self) {
        self.shared.dsp_parameters.reset_eq();
        dev_log!("EQ reset requested");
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
        dev_log!("command queued: {command:?}");
        self.commands.send(command).map_err(|_| {
            dev_log!("command rejected: audio decoder thread is unavailable");
            "Audio decoder thread is unavailable".to_owned()
        })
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
    dsp_parameters: Arc<DspParameters>,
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
    let mut dsp = DspChain::default();
    let mut mix_loudness = LoudnessProcessor::default();
    mix_loudness.prepare(output_sample_rate, output_channels);
    let mut standby: Option<StandbyDeck> = None;
    let mut standby_dsp: Option<DspChain> = None;
    let mut fade: Option<FadeState> = None;

    loop {
        if fade.is_none()
            && standby.is_some()
            && shared.fade_requested.swap(false, Ordering::AcqRel)
        {
            let style = TransitionStyle::from_u8(shared.fade_style.load(Ordering::Relaxed));
            let duration_ms = shared.fade_duration_ms.load(Ordering::Relaxed);
            dev_log!("crossfade started: style={style:?} duration_ms={duration_ms} cue_ms={INCOMING_CUE_MS}");
            let frames = if style == TransitionStyle::Gapless {
                1
            } else {
                (duration_ms as u128 * output_sample_rate as u128 / 1_000).max(1) as u64
            };
            fade = Some(FadeState {
                style,
                total_frames: frames,
                elapsed_frames: 0,
            });
        }
        match receiver.try_recv() {
            Ok(command) => {
                dev_log!("worker applying command: {command:?}");
                let result = apply_command(
                    command,
                    &shared,
                    output_sample_rate,
                    output_channels,
                    &mut dsp,
                    &mut standby,
                    &mut standby_dsp,
                    &mut fade,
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
                    dev_log!("worker command failed: {error}");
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
                    dev_log!("worker applying command: {command:?}");
                    let result = apply_command(
                        command,
                        &shared,
                        output_sample_rate,
                        output_channels,
                        &mut dsp,
                        &mut standby,
                        &mut standby_dsp,
                        &mut fade,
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
                        dev_log!("worker command failed: {error}");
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
            let mut value = pending[pending_cursor];
            let mut fading = false;
            if let (Some(current_fade), Some(next)) = (fade.as_mut(), standby.as_mut()) {
                match next.ensure_samples() {
                    Ok(true) => {
                        fading = true;
                        let progress = ((current_fade.elapsed_frames + 1)
                            .min(current_fade.total_frames)
                            as f32
                            / current_fade.total_frames.max(1) as f32)
                            .clamp(0.0, 1.0);
                        let (g_out, g_in) = if current_fade.style == TransitionStyle::Gapless {
                            (0.0, 1.0)
                        } else {
                            equal_power_gains(progress)
                        };
                        mix_loudness.set_crossfade_gains(g_out, g_in);
                        let mode = match current_fade.style {
                            TransitionStyle::DjSweep => DjFilterMode::Sweep,
                            TransitionStyle::DjBassHandoff => DjFilterMode::BassHandoff,
                            TransitionStyle::DjEchoRide => DjFilterMode::EchoRide,
                            _ => DjFilterMode::Off,
                        };
                        dsp.set_transition(mode, progress, false);
                        if let Some(next_dsp) = standby_dsp.as_mut() {
                            next_dsp.set_transition(mode, progress, true);
                            if !next.processed {
                                next_dsp.sync_parameters(&dsp_parameters);
                                next_dsp.process(&mut next.pending);
                                next.processed = true;
                            }
                        }
                        let incoming = next.pending[next.cursor];
                        value = pending[pending_cursor] * g_out + incoming * g_in;
                    }
                    Ok(false) => {
                        current_fade.elapsed_frames = current_fade.total_frames;
                    }
                    Err(error) => {
                        if let Ok(mut slot) = shared.error.write() {
                            *slot = Some(error);
                        }
                        current_fade.elapsed_frames = current_fade.total_frames;
                    }
                }
            }
            let mut final_sample = [value];
            mix_loudness.process(&mut final_sample);
            value = final_sample[0];
            let sample = QueuedSample { generation, value };
            match producer.try_push(sample) {
                Ok(()) => {
                    pending_cursor += 1;
                    if fading {
                        if let Some(next) = standby.as_mut() {
                            next.cursor += 1;
                        }
                        if pending_cursor % output_channels.max(1) == 0 {
                            if let Some(current_fade) = fade.as_mut() {
                                current_fade.elapsed_frames =
                                    current_fade.elapsed_frames.saturating_add(1);
                            }
                            if let Some(next) = standby.as_mut() {
                                next.played_output_frames =
                                    next.played_output_frames.saturating_add(1);
                            }
                        }
                    }
                    if fade
                        .as_ref()
                        .is_some_and(|f| f.elapsed_frames >= f.total_frames)
                    {
                        if let Some(next) = standby.take() {
                            let track = next.decoder.info().clone();
                            let position = next.position_ms();
                            decoder = Some(next.decoder);
                            resampler = next.resampler;
                            pending = next.pending;
                            pending_cursor = next.cursor;
                            input_frames_total = next.input_frames;
                            output_frames_total = next.output_frames;
                            eof = next.eof;
                            for processor in processors.iter_mut() {
                                processor.reset();
                                processor.prepare(output_sample_rate, output_channels);
                            }
                            if let Some(incoming_dsp) = standby_dsp.take() {
                                dsp = incoming_dsp;
                            } else {
                                dsp.reset();
                                dsp.prepare(output_sample_rate, output_channels);
                                dsp.sync_parameters(&dsp_parameters);
                            }
                            dsp.set_transition(DjFilterMode::Off, 1.0, true);
                            if let Ok(mut slot) = shared.track.write() {
                                *slot = Some(track.clone());
                            }
                            shared.clock.begin(track.duration_ms);
                            shared.clock.seek(position);
                            dev_log!("crossfade completed: new track position_ms={position}");
                        };
                        fade = None;
                        shared.fade_requested.store(false, Ordering::Release);
                    }
                }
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
                if let Some(next) = standby.take() {
                    let track = next.decoder.info().clone();
                    let position = next.position_ms();
                    dev_log!(
                        "outgoing deck reached EOF; gapless handoff to standby deck at {} ms",
                        position
                    );
                    decoder = Some(next.decoder);
                    resampler = next.resampler;
                    pending = next.pending;
                    pending_cursor = next.cursor;
                    input_frames_total = next.input_frames;
                    output_frames_total = next.output_frames;
                    eof = next.eof;
                    if let Some(incoming_dsp) = standby_dsp.take() {
                        dsp = incoming_dsp;
                    } else {
                        dsp.reset();
                        dsp.prepare(output_sample_rate, output_channels);
                        dsp.sync_parameters(&dsp_parameters);
                    }
                    if let Ok(mut slot) = shared.track.write() {
                        *slot = Some(track.clone());
                    }
                    shared.clock.begin(track.duration_ms);
                    shared.clock.seek(position);
                    shared.producer_done.store(false, Ordering::Release);
                } else {
                    eof = true;
                    shared.producer_done.store(true, Ordering::Release);
                }
            }
            Ok(samples) => {
                let input_channels = active_decoder.info().channels;
                let source_frames = samples.len() / input_channels.max(1);
                input_frames_total = input_frames_total.saturating_add(source_frames as u64);
                if input_frames_total == source_frames as u64 {
                    dev_log!(
                        "active PCM ready: frames={} source_rate={} channels={}",
                        source_frames,
                        active_decoder.info().sample_rate,
                        input_channels
                    );
                }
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
                dsp.sync_parameters(&dsp_parameters);
                dsp.process(&mut pending);
            }
            Err(error) => {
                dev_log!("active decoder failed: {error}");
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
    dsp: &mut DspChain,
    standby: &mut Option<StandbyDeck>,
    standby_dsp: &mut Option<DspChain>,
    fade: &mut Option<FadeState>,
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
            dev_log!("opening active deck: {}", path.display());
            shared.fade_requested.store(false, Ordering::Release);
            *standby = None;
            *standby_dsp = None;
            *fade = None;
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
            dev_log!(
                "active deck loaded: rate={} Hz channels={} duration_ms={}",
                track.sample_rate,
                track.channels,
                track.duration_ms
            );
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
            dsp.prepare(output_sample_rate, output_channels);
            dsp.sync_parameters(&shared.dsp_parameters);
            if let Ok(mut slot) = shared.track.write() {
                *slot = Some(track.clone());
            }
            shared.producer_done.store(false, Ordering::Release);
            shared.clock.begin(track.duration_ms);
            *decoder = Some(opened);
        }
        Command::QueueNext(path) => {
            let deck = StandbyDeck::open(path, output_sample_rate, output_channels)?;
            let track = deck.decoder.info();
            dev_log!(
                "standby deck loaded: rate={} Hz channels={} duration_ms={} cue_ms={}",
                track.sample_rate,
                track.channels,
                track.duration_ms,
                deck.cue_ms
            );
            let mut next_dsp = DspChain::default();
            next_dsp.prepare(output_sample_rate, output_channels);
            next_dsp.sync_parameters(&shared.dsp_parameters);
            *standby = Some(deck);
            *standby_dsp = Some(next_dsp);
            *fade = None;
        }
        Command::Pause => {
            shared.clock.set_state(PlaybackState::Paused);
            dev_log!("playback paused at {} ms", shared.clock.position_ms());
        }
        Command::Resume => {
            if decoder.is_some() {
                shared.clock.set_state(PlaybackState::Playing);
                dev_log!("playback resumed at {} ms", shared.clock.position_ms());
            }
        }
        Command::Stop => {
            dev_log!("playback stopped");
            shared.fade_requested.store(false, Ordering::Release);
            *standby = None;
            *standby_dsp = None;
            *fade = None;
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
            dsp.reset();
            shared.producer_done.store(true, Ordering::Release);
            shared.clock.seek(0);
            shared.clock.set_state(PlaybackState::Idle);
        }
        Command::Seek(position_ms) => {
            if let Some(active_decoder) = decoder.as_mut() {
                dev_log!("seek requested: {} ms", position_ms);
                start_new_generation(shared, generation);
                reset_pending(pending, pending_cursor);
                *eof = false;
                *input_frames_total = ((position_ms as u128
                    * u128::from(active_decoder.info().sample_rate))
                    / 1_000) as u64;
                *output_frames_total =
                    ((position_ms as u128 * u128::from(output_sample_rate)) / 1_000) as u64;
                let actual_ms = active_decoder.seek_to_ms(position_ms)?;
                dev_log!("seek completed: {} ms", actual_ms);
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
