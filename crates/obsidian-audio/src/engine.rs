use std::{
    fs::File,
    io::{Seek, SeekFrom, Write},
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
// Queue capacity is measured in individual channel samples. 49,152 samples is
// ~512 ms at 48 kHz stereo; seeks remain immediate because generation tags
// cause stale queued samples to be skipped in the output callback.
const OUTPUT_QUEUE_SAMPLES: usize = 49_152;

fn build_resampler(
    input_rate: u32,
    output_rate: u32,
    output_channels: usize,
) -> Result<Option<SincFixedIn<f32>>, String> {
    if input_rate == output_rate {
        return Ok(None);
    }
    let params = SincInterpolationParameters {
        sinc_len: 256,
        f_cutoff: 0.95,
        interpolation: SincInterpolationType::Cubic,
        oversampling_factor: 128,
        window: WindowFunction::BlackmanHarris2,
    };
    SincFixedIn::<f32>::new(
        f64::from(output_rate) / f64::from(input_rate),
        2.0,
        params,
        DECODER_CHUNK_FRAMES,
        output_channels,
    )
    .map(Some)
    .map_err(|e| format!("Unable to prepare sample-rate converter: {e}"))
}

/// Resample interleaved samples into `output` without dropping frames from
/// rubato's fractional phase accumulator. Full chunks go through `process`;
/// trailing partial chunks at EOF go through `process_partial`.
fn resample_chunk(
    resampler: &mut SincFixedIn<f32>,
    remixed: &[f32],
    output_channels: usize,
    output: &mut Vec<f32>,
) -> Result<usize, String> {
    let channels = output_channels.max(1);
    let in_frames = resampler.input_frames_next();
    let remixed_frames = remixed.len() / channels;
    let planar_out = if remixed_frames >= in_frames {
        let mut planar = vec![vec![0.0f32; in_frames]; channels];
        for frame in 0..in_frames {
            for ch in 0..channels {
                planar[ch][frame] = remixed[frame * channels + ch];
            }
        }
        resampler
            .process(&planar, None)
            .map_err(|e| format!("Resampling failed: {e}"))?
    } else {
        let mut planar = vec![vec![0.0f32; remixed_frames]; channels];
        for frame in 0..remixed_frames {
            for ch in 0..channels {
                planar[ch][frame] = remixed[frame * channels + ch];
            }
        }
        let slices: Vec<&[f32]> = planar.iter().map(Vec::as_slice).collect();
        resampler
            .process_partial(Some(&slices), None)
            .map_err(|e| format!("Resampling failed: {e}"))?
    };
    let generated_frames = planar_out.first().map_or(0, Vec::len);
    output.reserve(generated_frames.saturating_mul(channels));
    for frame in 0..generated_frames {
        for ch in 0..channels {
            output.push(planar_out[ch][frame]);
        }
    }
    Ok(generated_frames)
}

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

impl std::fmt::Debug for StandbyDeck {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("StandbyDeck")
            .field("track", self.decoder.info())
            .field("cue_ms", &self.cue_ms)
            .finish()
    }
}

impl StandbyDeck {
    fn open(input: MediaInput, output_rate: u32, output_channels: usize) -> Result<Self, String> {
        let decoder = input.open()?;
        let info = decoder.info().clone();
        let resampler = build_resampler(info.sample_rate, output_rate, output_channels)?;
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
            let count = resample_chunk(
                resampler,
                &remixed,
                self.output_channels,
                &mut self.pending,
            )?;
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
    pre_limiter_peak: f32,
    min_limiter_gain: f32,
    start_underruns: u64,
    start_ring_full: u64,
    started_at: std::time::Instant,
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
    underrun_frames: AtomicU64,
    ring_full_retries: AtomicU64,
}

#[derive(Debug)]
enum Command {
    Play(MediaInput),
    PlayReady(Result<MediaInput, String>),
    QueueNext(MediaInput),
    QueueNextReady(Result<StandbyDeck, String>),
    Pause,
    Resume,
    Stop,
    Seek(u64),
}

enum MediaInput {
    Local(PathBuf),
    Buffered(PathBuf),
    Remote {
        url: String,
        headers: std::collections::HashMap<String, String>,
    },
}
impl std::fmt::Debug for MediaInput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Local(path) => formatter.debug_tuple("Local").field(path).finish(),
            Self::Buffered(path) => formatter.debug_tuple("Buffered").field(path).finish(),
            Self::Remote { url, headers } => {
                let safe_url = url.split('?').next().unwrap_or("remote stream");
                formatter
                    .debug_struct("Remote")
                    .field("endpoint", &safe_url)
                    .field("header_names", &headers.keys().collect::<Vec<_>>())
                    .finish()
            }
        }
    }
}
impl MediaInput {
    fn open(self) -> Result<AudioDecoder, String> {
        match self {
            Self::Local(path) => AudioDecoder::open(path),
            Self::Buffered(path) => AudioDecoder::open_temp(path),
            Self::Remote { url, headers } => AudioDecoder::open_url(&url, &headers),
        }
    }

    fn buffer_remote(self) -> Result<Self, String> {
        let Self::Remote { url, headers } = self else {
            return Ok(self);
        };
        static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("obsidian-remote-{}-{id}.media", std::process::id()));
        let result = download_remote_bounded(&url, &headers, &path).map(|bytes| {
            dev_log!("remote standby buffered: bytes={bytes}");
            Self::Buffered(path.clone())
        });
        if result.is_err() {
            let _ = std::fs::remove_file(&path);
        }
        result
    }
}

const PREFETCH_CHUNK_WINDOWS: &[u64] = &[
    512 * 1024,
    256 * 1024,
    128 * 1024,
    64 * 1024,
    16 * 1024,
    4 * 1024,
    1024,
];

fn parse_query_clen(url: &str) -> Option<u64> {
    url::Url::parse(url)
        .ok()?
        .query_pairs()
        .find(|(key, _)| key == "clen")
        .and_then(|(_, value)| value.parse::<u64>().ok())
}

fn parse_query_client(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|parsed| {
            parsed
                .query_pairs()
                .find(|(key, _)| key.eq_ignore_ascii_case("c"))
                .map(|(_, value)| value.to_ascii_uppercase())
        })
        .unwrap_or_else(|| "unknown".into())
}

fn parse_content_range(header: &str) -> Option<(u64, u64, Option<u64>)> {
    let rest = header.trim().strip_prefix("bytes ")?;
    let (range_part, total_part) = rest.split_once('/')?;
    let (start_str, end_str) = range_part.split_once('-')?;
    let start = start_str.parse::<u64>().ok()?;
    let end = end_str.parse::<u64>().ok()?;
    let total = if total_part == "*" {
        None
    } else {
        Some(total_part.parse::<u64>().ok()?)
    };
    Some((start, end, total))
}

fn map_prefetch_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "Remote prefetch timed out".to_owned()
    } else if error.is_connect() {
        "Could not connect to the remote media server".to_owned()
    } else {
        "Remote prefetch request failed".to_owned()
    }
}

fn download_remote_bounded(
    url: &str,
    headers: &std::collections::HashMap<String, String>,
    path: &std::path::Path,
) -> Result<u64, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|error| format!("Unable to start remote prefetch: {error}"))?;
    let mut file = File::create(path)
        .map_err(|error| format!("Unable to create remote cache file: {error}"))?;

    let client_tag = parse_query_client(url);
    let mut total_len = parse_query_clen(url);
    let mut offset = 0u64;
    let mut window_idx = 0usize;

    loop {
        if total_len.is_some_and(|total| offset >= total) {
            break;
        }
        let mut last_forbidden = None;
        let mut fetched_chunk = false;

        while window_idx < PREFETCH_CHUNK_WINDOWS.len() {
            let window = PREFETCH_CHUNK_WINDOWS[window_idx];
            let mut end = offset.saturating_add(window - 1);
            if let Some(total) = total_len {
                end = end.min(total.saturating_sub(1));
            }
            let mut request = client
                .get(url)
                .header(reqwest::header::RANGE, format!("bytes={offset}-{end}"));
            for (key, value) in headers {
                request = request.header(key, value);
            }
            let mut response = request.send().map_err(map_prefetch_error)?;
            let status = response.status();

            if status == reqwest::StatusCode::FORBIDDEN {
                dev_log!(
                    "remote prefetch range refused: client={client_tag} bytes={offset}-{end} total={total_len:?} status={status}"
                );
                last_forbidden = Some(status);
                window_idx += 1;
                thread::sleep(Duration::from_millis(150));
                continue;
            }
            if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE
                && offset > 0
                && total_len.is_none()
            {
                fetched_chunk = true;
                total_len = Some(offset);
                break;
            }
            if status == reqwest::StatusCode::OK {
                if offset > 0 {
                    return Err(format!(
                        "Remote server ignored range at offset {offset} (HTTP 200)"
                    ));
                }
                let bytes = response
                    .copy_to(&mut file)
                    .map_err(|error| format!("Unable to buffer remote track: {error}"))?;
                file.flush()
                    .map_err(|error| format!("Unable to flush remote cache file: {error}"))?;
                if bytes == 0 {
                    return Err("Remote track download returned no audio data".into());
                }
                return Ok(bytes);
            }
            if status != reqwest::StatusCode::PARTIAL_CONTENT {
                return Err(format!("Remote prefetch returned HTTP {status}"));
            }
            if let Some(range_header) = response
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|value| value.to_str().ok())
            {
                if let Some((start, _end, total)) = parse_content_range(range_header) {
                    if start != offset {
                        return Err(format!(
                            "Remote prefetch returned unexpected range start {start} (expected {offset})"
                        ));
                    }
                    if total_len.is_none() {
                        total_len = total;
                    }
                }
            }
            let bytes = response
                .copy_to(&mut file)
                .map_err(|error| format!("Unable to buffer remote track: {error}"))?;
            if bytes == 0 {
                if total_len.is_none() {
                    total_len = Some(offset);
                    fetched_chunk = true;
                    break;
                }
                return Err(format!(
                    "Remote prefetch returned empty chunk at bytes={offset}-{end}"
                ));
            }
            offset = offset.saturating_add(bytes);
            fetched_chunk = true;
            break;
        }

        if !fetched_chunk {
            if last_forbidden.is_some() {
                // Retry once as a single plain GET without Range (some edges
                // reject repeated Range requests after ~1 MiB while still
                // serving a direct full response).
                dev_log!(
                    "remote prefetch retrying plain GET after range 403: client={client_tag} offset={offset} total={total_len:?}"
                );
                file.set_len(0)
                    .and_then(|_| file.seek(SeekFrom::Start(0)))
                    .map_err(|error| format!("Unable to reset remote cache file: {error}"))?;
                let mut request = client.get(url);
                for (key, value) in headers {
                    request = request.header(key, value);
                }
                let mut response = request.send().map_err(map_prefetch_error)?;
                let status = response.status();
                if status.is_success() {
                    let bytes = response
                        .copy_to(&mut file)
                        .map_err(|error| format!("Unable to buffer remote track: {error}"))?;
                    file.flush()
                        .map_err(|error| format!("Unable to flush remote cache file: {error}"))?;
                    if bytes == 0 {
                        return Err("Remote track download returned no audio data".into());
                    }
                    return Ok(bytes);
                }
                return Err(format!("Remote prefetch returned HTTP {status}"));
            }
            return Err(format!(
                "Remote prefetch returned HTTP {}",
                last_forbidden.unwrap_or(reqwest::StatusCode::FORBIDDEN)
            ));
        }
    }

    file.flush()
        .map_err(|error| format!("Unable to flush remote cache file: {error}"))?;
    if offset == 0 {
        return Err("Remote track download returned no audio data".into());
    }
    Ok(offset)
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
            underrun_frames: AtomicU64::new(0),
            ring_full_retries: AtomicU64::new(0),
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
        let worker_commands = commands.clone();
        let worker_shared = Arc::clone(&shared);
        let dsp_parameters = Arc::clone(&shared.dsp_parameters);
        thread::Builder::new()
            .name("obsidian-audio-decode".into())
            .spawn(move || {
                run_decode_worker(
                    &mut producer,
                    receiver,
                    worker_commands,
                    worker_shared,
                    dsp_parameters,
                    processors,
                )
            })
            .map_err(|e| format!("Unable to start audio decoder thread: {e}"))?;

        Ok(Self { commands, shared })
    }

    pub fn play_file(&self, path: impl Into<PathBuf>) -> Result<(), String> {
        self.send(Command::Play(MediaInput::Local(path.into())))
    }

    pub fn play_url(
        &self,
        url: String,
        headers: std::collections::HashMap<String, String>,
    ) -> Result<(), String> {
        self.send(Command::Play(MediaInput::Remote { url, headers }))
    }

    pub fn queue_next_file(&self, path: impl Into<PathBuf>) -> Result<(), String> {
        self.send(Command::QueueNext(MediaInput::Local(path.into())))
    }
    pub fn queue_next_url(
        &self,
        url: String,
        headers: std::collections::HashMap<String, String>,
    ) -> Result<(), String> {
        self.send(Command::QueueNext(MediaInput::Remote { url, headers }))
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
        dev_log!("volume requested: {:.1}%", volume.clamp(0.0, 1.0) * 100.0);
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
        let mut frame_underrun = false;
        for sample in frame {
            let value = if playing {
                match pop_current_sample(consumer, generation) {
                    Some(value) => {
                        frame_has_audio = true;
                        value * volume
                    }
                    None => {
                        frame_underrun = true;
                        0.0
                    }
                }
            } else {
                0.0
            };
            *sample = T::from_sample(value);
        }
        if frame_has_audio {
            rendered_frames += 1;
        } else if frame_underrun && !shared.producer_done.load(Ordering::Acquire) {
            shared.underrun_frames.fetch_add(1, Ordering::Relaxed);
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
    worker_commands: Sender<Command>,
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
    let channels = output_channels.max(1);
    let mut frame_buf = vec![0.0f32; channels];
    let mut queued_buf = vec![
        QueuedSample {
            generation: 0,
            value: 0.0,
        };
        channels
    ];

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
                pre_limiter_peak: 0.0,
                min_limiter_gain: 1.0,
                start_underruns: shared.underrun_frames.load(Ordering::Relaxed),
                start_ring_full: shared.ring_full_retries.load(Ordering::Relaxed),
                started_at: std::time::Instant::now(),
            });
        }
        match receiver.try_recv() {
            Ok(command) => {
                dev_log!("worker applying command: {command:?}");
                let result = apply_command(
                    command,
                    &shared,
                    &worker_commands,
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
                        &worker_commands,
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

        if pending_cursor + channels <= pending.len() {
            // Do not mix/limit or advance state until the output ring has room
            // for a complete interleaved frame. Pushing whole frames avoids
            // splitting stereo pairs across ring boundaries or reprocessing
            // samples during backpressure.
            if producer.vacant_len() < channels {
                shared.ring_full_retries.fetch_add(1, Ordering::Relaxed);
                thread::sleep(Duration::from_millis(1));
                continue;
            }
            frame_buf.copy_from_slice(&pending[pending_cursor..pending_cursor + channels]);
            let mut fading = false;
            if let (Some(current_fade), Some(next)) = (fade.as_mut(), standby.as_mut()) {
                match next.ensure_samples() {
                    Ok(true) if next.cursor + channels <= next.pending.len() => {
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
                        if current_fade.elapsed_frames % 64 == 0 {
                            dsp.set_transition(mode, progress, false);
                        }
                        if !next.processed {
                            if let Some(next_dsp) = standby_dsp.as_mut() {
                                next_dsp.set_transition(mode, progress, true);
                                next_dsp.sync_parameters(&dsp_parameters);
                                next_dsp.process(&mut next.pending);
                            }
                            next.processed = true;
                        }
                        for ch in 0..channels {
                            let incoming = next.pending[next.cursor + ch];
                            frame_buf[ch] = frame_buf[ch] * g_out + incoming * g_in;
                            let peak = frame_buf[ch].abs();
                            if peak > current_fade.pre_limiter_peak {
                                current_fade.pre_limiter_peak = peak;
                            }
                        }
                    }
                    Ok(_) => {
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
            mix_loudness.process(&mut frame_buf);
            if let Some(current_fade) = fade.as_mut() {
                let gain = mix_loudness.peak_gain();
                if gain < current_fade.min_limiter_gain {
                    current_fade.min_limiter_gain = gain;
                }
            }
            for ch in 0..channels {
                queued_buf[ch] = QueuedSample {
                    generation,
                    value: frame_buf[ch],
                };
            }
            let pushed = producer.push_slice(&queued_buf);
            debug_assert_eq!(pushed, channels);
            pending_cursor += channels;
            if fading {
                if let Some(next) = standby.as_mut() {
                    next.cursor += channels;
                    next.played_output_frames = next.played_output_frames.saturating_add(1);
                }
                if let Some(current_fade) = fade.as_mut() {
                    current_fade.elapsed_frames = current_fade.elapsed_frames.saturating_add(1);
                }
            }
            if let Some(done_fade) = fade
                .as_ref()
                .is_some_and(|f| f.elapsed_frames >= f.total_frames)
                .then(|| fade.take())
                .flatten()
            {
                let underruns = shared
                    .underrun_frames
                    .load(Ordering::Relaxed)
                    .saturating_sub(done_fade.start_underruns);
                let ring_full = shared
                    .ring_full_retries
                    .load(Ordering::Relaxed)
                    .saturating_sub(done_fade.start_ring_full);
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
                    dev_log!(
                        "crossfade completed: style={:?} position_ms={position} elapsed_ms={} underrun_frames={underruns} ring_full_retries={ring_full} pre_limiter_peak={:.4} min_limiter_gain={:.4}",
                        done_fade.style,
                        done_fade.started_at.elapsed().as_millis(),
                        done_fade.pre_limiter_peak,
                        done_fade.min_limiter_gain
                    );
                }
                mix_loudness.set_headroom_trim(1.0);
                shared.fade_requested.store(false, Ordering::Release);
            }
            if pending_cursor + channels > pending.len() {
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
                    match resample_chunk(
                        active_resampler,
                        &remixed,
                        output_channels,
                        &mut pending,
                    ) {
                        Ok(generated_frames) => {
                            output_frames_total += generated_frames as u64;
                        }
                        Err(error) => {
                            if let Ok(mut slot) = shared.error.write() {
                                *slot = Some(error);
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
    worker_commands: &Sender<Command>,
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
        Command::Play(input @ MediaInput::Remote { .. }) => {
            let commands = worker_commands.clone();
            thread::Builder::new()
                .name("obsidian-remote-play-prefetch".into())
                .spawn(move || {
                    let result = input.buffer_remote();
                    if let Err(error) = commands.send(Command::PlayReady(result)) {
                        dev_log!("remote play result was discarded: {error}");
                    }
                })
                .map_err(|error| format!("Unable to start remote play fetch: {error}"))?;
            dev_log!("remote play prefetch started in background");
        }
        Command::PlayReady(Err(error)) => return Err(error),
        Command::Play(input) | Command::PlayReady(Ok(input)) => {
            dev_log!("opening active deck");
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
            let opened = input.open()?;
            let track = opened.info().clone();
            dev_log!(
                "active deck loaded: rate={} Hz channels={} duration_ms={}",
                track.sample_rate,
                track.channels,
                track.duration_ms
            );
            *resampler = build_resampler(track.sample_rate, output_sample_rate, output_channels)?;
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
        Command::QueueNext(input) => {
            let commands = worker_commands.clone();
            let is_remote = matches!(input, MediaInput::Remote { .. });
            thread::Builder::new()
                .name("obsidian-standby-prepare".into())
                .spawn(move || {
                    let result = input
                        .buffer_remote()
                        .and_then(|ready| StandbyDeck::open(ready, output_sample_rate, output_channels));
                    if let Err(error) = commands.send(Command::QueueNextReady(result)) {
                        dev_log!("standby deck result was discarded: {error}");
                    }
                })
                .map_err(|error| format!("Unable to prepare standby deck: {error}"))?;
            if is_remote {
                dev_log!("remote standby prefetch started in background");
            } else {
                dev_log!("local standby open started in background");
            }
        }
        Command::QueueNextReady(Err(error)) => return Err(error),
        Command::QueueNextReady(Ok(deck)) => {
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
    use super::{
        build_resampler, download_remote_bounded, pop_current_sample, remix_channels,
        resample_chunk, QueuedSample, DECODER_CHUNK_FRAMES,
    };
    use ringbuf::{
        traits::{Consumer, Observer, Producer, Split},
        HeapRb,
    };
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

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

    #[test]
    fn whole_frame_ring_push_avoids_partial_stereo_frame() {
        let ring = HeapRb::<QueuedSample>::new(3);
        let (mut producer, consumer) = ring.split();
        let frame = [
            QueuedSample {
                generation: 1,
                value: 0.25,
            },
            QueuedSample {
                generation: 1,
                value: -0.25,
            },
        ];
        assert_eq!(producer.push_slice(&frame), 2);
        // Only 1 slot remains; whole-frame guard must wait instead of splitting.
        assert!(producer.vacant_len() < frame.len());
        assert_eq!(consumer.occupied_len(), 2);
    }

    #[test]
    fn resample_chunk_44100_to_48000_has_no_chunk_boundary_discontinuities() {
        let input_rate = 44_100u32;
        let output_rate = 48_000u32;
        let freq = 440.0f32;
        let mut resampler = build_resampler(input_rate, output_rate, 2)
            .expect("resampler should build")
            .expect("rates differ");
        let mut out = Vec::new();
        let total_chunks = 20usize;
        for chunk in 0..total_chunks {
            let mut input = Vec::with_capacity(DECODER_CHUNK_FRAMES * 2);
            for frame in 0..DECODER_CHUNK_FRAMES {
                let n = (chunk * DECODER_CHUNK_FRAMES + frame) as f32;
                let s = (2.0 * std::f32::consts::PI * freq * n / input_rate as f32).sin() * 0.5;
                input.push(s);
                input.push(s);
            }
            resample_chunk(&mut resampler, &input, 2, &mut out).expect("resample chunk");
        }
        // Theoretical max sample-to-sample step for a 0.5-amp 440 Hz sine at 48 kHz.
        let max_expected_step = 0.5 * 2.0 * std::f32::consts::PI * freq / output_rate as f32;
        let skip_frames = 512usize;
        let total_frames = out.len() / 2;
        let mut max_step = 0.0f32;
        for frame in skip_frames..(total_frames - 512) {
            let prev = out[(frame - 1) * 2];
            let curr = out[frame * 2];
            max_step = max_step.max((curr - prev).abs());
        }
        assert!(
            max_step < max_expected_step * 1.15,
            "unexpected discontinuity in resampled output: max_step={max_step} expected<={}",
            max_expected_step * 1.15
        );
    }

    #[test]
    fn bounded_prefetch_shrinks_range_on_403_and_completes() {
        let payload: Vec<u8> = (0..(150 * 1024)).map(|i| (i % 251) as u8).collect();
        let server_payload = payload.clone();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let addr = listener.local_addr().expect("local addr");
        let server = std::thread::spawn(move || {
            for stream in listener.incoming().take(16) {
                let mut stream = stream.expect("accept");
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
                    continue;
                }
                let mut range = None;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        if k.eq_ignore_ascii_case("range") {
                            range = Some(v.trim().to_owned());
                        }
                    }
                }
                let Some(range_val) = range.and_then(|r| r.strip_prefix("bytes=").map(str::to_owned))
                else {
                    let _ = stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
                    continue;
                };
                let Some((s, e)) = range_val.split_once('-') else {
                    let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n");
                    continue;
                };
                if e.is_empty() {
                    let _ = stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
                let start: usize = s.parse().unwrap();
                let end: usize = e.parse::<usize>().unwrap().min(server_payload.len() - 1);
                let len = end - start + 1;
                // Simulate CDN rejecting ranges larger than 64 KiB with HTTP 403.
                if len > 64 * 1024 {
                    let _ = stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
                let header = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n",
                    server_payload.len()
                );
                stream.write_all(header.as_bytes()).unwrap();
                stream.write_all(&server_payload[start..=end]).unwrap();
                if end + 1 >= server_payload.len() {
                    break;
                }
            }
        });

        let temp_path = std::env::temp_dir().join(format!(
            "obsidian-bounded-test-{}.bin",
            std::process::id()
        ));
        let url = format!("http://{addr}/videoplayback?clen={}", payload.len());
        let written =
            download_remote_bounded(&url, &Default::default(), &temp_path).expect("download");
        let got = std::fs::read(&temp_path).expect("read downloaded file");
        let _ = std::fs::remove_file(&temp_path);
        server.join().expect("server thread");

        assert_eq!(written as usize, payload.len());
        assert_eq!(got, payload);
    }
}
