use std::{
    collections::VecDeque,
    path::PathBuf,
    process::{Child, ChildStdout, Command, Stdio},
    sync::OnceLock,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

use serde::Serialize;
use symphonia::core::{
    audio::{Channels, SampleBuffer},
    codecs::{Decoder as SymphoniaDecoder, DecoderOptions, CODEC_TYPE_AAC, CODEC_TYPE_OPUS},
    errors::Error as SymphoniaError,
    formats::{FormatOptions, FormatReader, SeekMode, SeekTo},
    io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions},
    meta::MetadataOptions,
    probe::Hint,
    units::TimeBase,
};

#[cfg(debug_assertions)]
macro_rules! decoder_log {
    ($($arg:tt)*) => { eprintln!("[obsidian-dev][audio] {}", format_args!($($arg)*)) };
}
#[cfg(not(debug_assertions))]
macro_rules! decoder_log {
    ($($arg:tt)*) => {{
        if false {
            let _ = format_args!($($arg)*);
        }
    }};
}

#[derive(Clone, Debug, Serialize)]
pub struct TrackInfo {
    pub sample_rate: u32,
    pub channels: usize,
    /// Zero means the codec/container did not report a source bit depth.
    pub bits_per_sample: u32,
    pub duration_ms: u64,
}

static FFMPEG_BINARY: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Builds a `Command` for `ffmpeg` with `CREATE_NO_WINDOW` on Windows so GUI
/// release builds never flash or open a visible console window.
pub(crate) fn ffmpeg_command(ffmpeg: &Path) -> Command {
    let mut cmd = Command::new(ffmpeg);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub(crate) fn find_ffmpeg_binary() -> Option<&'static Path> {
    FFMPEG_BINARY
        .get_or_init(|| {
            let mut candidates: Vec<PathBuf> = Vec::new();
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    candidates.push(dir.join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" }));
                }
            }
            candidates.push(PathBuf::from(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" }));
            #[cfg(target_os = "windows")]
            {
                if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
                    candidates.push(
                        PathBuf::from(local_app)
                            .join("Microsoft")
                            .join("WinGet")
                            .join("Links")
                            .join("ffmpeg.exe"),
                    );
                }
                candidates.push(PathBuf::from(r"C:\ffmpeg\bin\ffmpeg.exe"));
            }
            for cand in candidates {
                let ok = ffmpeg_command(&cand)
                    .arg("-version")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if ok {
                    return Some(cand);
                }
            }
            None
        })
        .as_deref()
}

/// Returns true when an Opus decoding backend (bundled or system `ffmpeg`) is available.
pub fn is_opus_decoder_available() -> bool {
    find_ffmpeg_binary().is_some()
}

enum DecoderBackend {
    Symphonia {
        format: Box<dyn FormatReader>,
        decoder: Box<dyn SymphoniaDecoder>,
        track_id: u32,
    },
    FfmpegPipe {
        source_path: PathBuf,
        progressive: Option<std::sync::Arc<crate::download::ProgressiveState>>,
        child: Option<Child>,
        stdout: Option<ChildStdout>,
        read_buf: Vec<u8>,
        remainder: Vec<u8>,
    },
}

impl Drop for DecoderBackend {
    fn drop(&mut self) {
        if let DecoderBackend::FfmpegPipe {
            child,
            stdout,
            progressive,
            ..
        } = self
        {
            *stdout = None;
            if let Some(prog) = progressive.take() {
                prog.cancel();
            }
            if let Some(mut c) = child.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}

fn spawn_ffmpeg_pcm(
    ffmpeg: &Path,
    source_path: &Path,
    sample_rate: u32,
    channels: usize,
    seek_ms: u64,
) -> Result<(Child, ChildStdout), String> {
    let mut cmd = ffmpeg_command(ffmpeg);
    cmd.arg("-v").arg("error").arg("-nostdin");
    if seek_ms > 0 {
        cmd.arg("-ss").arg(format!("{:.3}", seek_ms as f64 / 1_000.0));
    }
    cmd.arg("-i")
        .arg(source_path)
        .arg("-vn")
        .arg("-f")
        .arg("f32le")
        .arg("-acodec")
        .arg("pcm_f32le")
        .arg("-ar")
        .arg(sample_rate.to_string())
        .arg("-ac")
        .arg(channels.to_string())
        .arg("pipe:1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn Opus decoder (ffmpeg): {e}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Opus decoder stdout pipe unavailable".to_owned())?;
    Ok((child, stdout))
}

fn spawn_ffmpeg_progressive_pcm(
    ffmpeg: &Path,
    source_path: &Path,
    state: &std::sync::Arc<crate::download::ProgressiveState>,
    sample_rate: u32,
    channels: usize,
    seek_ms: u64,
) -> Result<(Child, ChildStdout), String> {
    if state.is_done() {
        return spawn_ffmpeg_pcm(ffmpeg, source_path, sample_rate, channels, seek_ms);
    }
    let mut cmd = ffmpeg_command(ffmpeg);
    cmd.arg("-v")
        .arg("error")
        .arg("-i")
        .arg("pipe:0");
    if seek_ms > 0 {
        cmd.arg("-ss").arg(format!("{:.3}", seek_ms as f64 / 1_000.0));
    }
    cmd.arg("-vn")
        .arg("-f")
        .arg("f32le")
        .arg("-acodec")
        .arg("pcm_f32le")
        .arg("-ar")
        .arg(sample_rate.to_string())
        .arg("-ac")
        .arg(channels.to_string())
        .arg("pipe:1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn progressive Opus decoder (ffmpeg): {e}"))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Opus decoder stdin pipe unavailable".to_owned())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Opus decoder stdout pipe unavailable".to_owned())?;

    let feed_path = source_path.to_path_buf();
    let feed_state = std::sync::Arc::clone(state);
    std::thread::spawn(move || {
        use std::io::Write;
        let Ok(mut file) = File::open(&feed_path) else {
            return;
        };
        let mut pos = 0u64;
        let mut buf = [0u8; 32 * 1024];
        loop {
            let Ok(available) = feed_state.wait_for_read(pos) else {
                break;
            };
            if pos >= available {
                break;
            }
            let max_len = buf.len().min(available.saturating_sub(pos) as usize);
            if file.seek(SeekFrom::Start(pos)).is_err() {
                break;
            }
            let Ok(n) = file.read(&mut buf[..max_len]) else {
                break;
            };
            if n == 0 {
                break;
            }
            if stdin.write_all(&buf[..n]).is_err() {
                break;
            }
            pos = pos.saturating_add(n as u64);
        }
        let _ = stdin.flush();
    });

    Ok((child, stdout))
}

pub struct AudioDecoder {
    backend: DecoderBackend,
    info: TrackInfo,
    pending: VecDeque<f32>,
    skip_frames: usize,
    eof: bool,
    _temp_cleanup: Option<TempFileCleanup>,
}

struct TempFileCleanup(std::path::PathBuf);
impl Drop for TempFileCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl AudioDecoder {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let file = File::open(path).map_err(|e| format!("Unable to open audio file: {e}"))?;
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|ext| ext.to_str()) {
            hint.with_extension(extension);
        }

        Self::open_source(Box::new(file), hint, None, Some(path.to_path_buf()), None, None)
    }

    pub fn open_temp(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref().to_path_buf();
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|ext| ext.to_str()) {
            hint.with_extension(extension);
        }
        let file = File::open(&path).map_err(|e| format!("Unable to open buffered stream: {e}"))?;
        match Self::open_source(
            Box::new(file),
            hint,
            Some(path.clone()),
            Some(path.clone()),
            None,
            None,
        ) {
            Ok(decoder) => Ok(decoder),
            Err(error) => {
                let _ = std::fs::remove_file(path);
                Err(error)
            }
        }
    }

    pub fn open_progressive(
        path: impl AsRef<Path>,
        state: std::sync::Arc<crate::download::ProgressiveState>,
        extension_hint: Option<&str>,
    ) -> Result<Self, String> {
        let path = path.as_ref().to_path_buf();
        let file = File::open(&path).map_err(|e| format!("Unable to open progressive stream: {e}"))?;
        let mut hint = Hint::new();
        if let Some(ext) = extension_hint.filter(|e| !e.is_empty() && e.len() <= 5) {
            hint.with_extension(ext);
        } else if let Some(ext) = path.extension().and_then(|ext| ext.to_str()) {
            hint.with_extension(ext);
        }
        let cancel_on_drop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let source = ProgressiveFileSource {
            file,
            state: std::sync::Arc::clone(&state),
            cancel_on_drop: std::sync::Arc::clone(&cancel_on_drop),
            position: 0,
        };
        Self::open_source(
            Box::new(source),
            hint,
            None,
            Some(path),
            Some(state),
            Some(cancel_on_drop),
        )
    }

    pub fn open_url(
        url: &str,
        headers: &std::collections::HashMap<String, String>,
    ) -> Result<Self, String> {
        let source = HttpRangeMediaSource::new(url, headers)?;
        let mut hint = Hint::new();
        let extension = url.split('?').next().and_then(|s| s.rsplit('.').next());
        if let Some(ext) = extension {
            if ext.len() <= 5 {
                hint.with_extension(ext);
            }
        }
        decoder_log!(
            "remote decoder opening: host={} extension_hint={}",
            url::Url::parse(url)
                .ok()
                .and_then(|parsed| parsed.host_str().map(str::to_owned))
                .unwrap_or_else(|| "unknown".into()),
            extension.unwrap_or("none")
        );
        Self::open_source(Box::new(source), hint, None, None, None, None)
    }

    fn open_source(
        source: Box<dyn MediaSource>,
        hint: Hint,
        temp_path: Option<std::path::PathBuf>,
        file_path: Option<PathBuf>,
        progressive: Option<std::sync::Arc<crate::download::ProgressiveState>>,
        progressive_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ) -> Result<Self, String> {
        let stream = MediaSourceStream::new(source, MediaSourceStreamOptions::default());
        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                stream,
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .map_err(|e| format!("Unable to identify audio file: {e}"))?;
        let format = probed.format;
        let track = format
            .default_track()
            .ok_or_else(|| "Audio file has no default audio track".to_owned())?;
        let track_id = track.id;
        let mut params = track.codec_params.clone();
        let sample_rate = params
            .sample_rate
            .ok_or_else(|| "Audio track does not report a sample rate".to_owned())?;
        // Symphonia 0.5's MP4 demuxer can omit AAC channel metadata even when
        // the AAC stream is conventional stereo. AAC decoder config still
        // carries the stream and the output path can safely treat this common
        // case as stereo; ffprobe confirms Saavn's AAC tracks are stereo.
        if params.channels.is_none() && (params.codec == CODEC_TYPE_AAC || params.codec == CODEC_TYPE_OPUS) {
            params.channels = Some(Channels::FRONT_LEFT | Channels::FRONT_RIGHT);
        }
        let channels = params
            .channels
            .ok_or_else(|| "Audio track does not report its channel count".to_owned())?
            .count();
        let duration_ms = compute_duration_ms(params.n_frames, params.time_base, sample_rate);
        let info = TrackInfo {
            sample_rate,
            channels,
            bits_per_sample: params
                .bits_per_sample
                .or(params.bits_per_coded_sample)
                .unwrap_or_default(),
            duration_ms,
        };
        match symphonia::default::get_codecs().make(&params, &DecoderOptions::default()) {
            Ok(decoder) => Ok(Self {
                backend: DecoderBackend::Symphonia {
                    format,
                    decoder,
                    track_id,
                },
                info,
                pending: VecDeque::new(),
                skip_frames: 0,
                eof: false,
                _temp_cleanup: temp_path.map(TempFileCleanup),
            }),
            Err(e) => {
                if params.codec == CODEC_TYPE_OPUS {
                    if let (Some(ffmpeg), Some(src_path)) = (find_ffmpeg_binary(), file_path) {
                        if let Some(cancel_flag) = progressive_cancel.as_ref() {
                            cancel_flag.store(false, std::sync::atomic::Ordering::Release);
                        }
                        let (child, stdout) = if let Some(prog) = progressive.as_ref() {
                            spawn_ffmpeg_progressive_pcm(
                                ffmpeg,
                                &src_path,
                                prog,
                                info.sample_rate,
                                info.channels,
                                0,
                            )?
                        } else {
                            spawn_ffmpeg_pcm(ffmpeg, &src_path, info.sample_rate, info.channels, 0)?
                        };
                        return Ok(Self {
                            backend: DecoderBackend::FfmpegPipe {
                                source_path: src_path,
                                progressive,
                                child: Some(child),
                                stdout: Some(stdout),
                                read_buf: vec![0u8; 16_384],
                                remainder: Vec::with_capacity(4),
                            },
                            info,
                            pending: VecDeque::new(),
                            skip_frames: 0,
                            eof: false,
                            _temp_cleanup: temp_path.map(TempFileCleanup),
                        });
                    }
                }
                Err(format!("Unsupported audio codec: {e}"))
            }
        }
    }

    pub fn info(&self) -> &TrackInfo {
        &self.info
    }

    /// Returns up to `max_frames` interleaved Float32 frames.
    pub fn read_frames(&mut self, max_frames: usize) -> Result<Vec<f32>, String> {
        let target_samples = max_frames.saturating_mul(self.info.channels);
        let mut output = Vec::with_capacity(target_samples);

        while output.len() < target_samples {
            while output.len() < target_samples {
                match self.pending.pop_front() {
                    Some(sample) => output.push(sample),
                    None => break,
                }
            }
            if output.len() == target_samples || self.eof {
                break;
            }
            self.decode_next_packet()?;
        }

        Ok(output)
    }

    pub fn seek_to_ms(&mut self, position_ms: u64) -> Result<u64, String> {
        let bounded_ms = if self.info.duration_ms > 0 {
            position_ms.min(self.info.duration_ms)
        } else {
            position_ms
        };
        match &mut self.backend {
            DecoderBackend::Symphonia {
                format,
                decoder,
                track_id,
            } => {
                let seconds = bounded_ms / 1_000;
                let frac = (bounded_ms % 1_000) as f64 / 1_000.0;
                let seeked = format
                    .seek(
                        SeekMode::Coarse,
                        SeekTo::Time {
                            time: symphonia::core::units::Time { seconds, frac },
                            track_id: Some(*track_id),
                        },
                    )
                    .map_err(|e| format!("Unable to seek in audio file: {e}"))?;
                decoder.reset();
                self.pending.clear();
                let delta = seeked.required_ts.saturating_sub(seeked.actual_ts);
                self.skip_frames = format
                    .default_track()
                    .and_then(|track| track.codec_params.time_base)
                    .map(|time_base| {
                        let delta_time = time_base.calc_time(delta);
                        ((delta_time.seconds as f64 + delta_time.frac)
                            * f64::from(self.info.sample_rate)) as usize
                    })
                    .unwrap_or(0);
                self.eof = false;
            }
            DecoderBackend::FfmpegPipe {
                source_path,
                progressive,
                child,
                stdout,
                remainder,
                ..
            } => {
                *stdout = None;
                if let Some(mut c) = child.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                let ffmpeg = find_ffmpeg_binary()
                    .ok_or_else(|| "Opus decoder (ffmpeg) is no longer available".to_owned())?;
                let (new_child, new_stdout) = if let Some(prog) = progressive.as_ref() {
                    spawn_ffmpeg_progressive_pcm(
                        ffmpeg,
                        source_path,
                        prog,
                        self.info.sample_rate,
                        self.info.channels,
                        bounded_ms,
                    )?
                } else {
                    spawn_ffmpeg_pcm(
                        ffmpeg,
                        source_path,
                        self.info.sample_rate,
                        self.info.channels,
                        bounded_ms,
                    )?
                };
                *child = Some(new_child);
                *stdout = Some(new_stdout);
                remainder.clear();
                self.pending.clear();
                self.skip_frames = 0;
                self.eof = false;
            }
        }
        Ok(bounded_ms)
    }

    pub fn is_eof(&self) -> bool {
        self.eof && self.pending.is_empty()
    }

    fn decode_next_packet(&mut self) -> Result<(), String> {
        match &mut self.backend {
            DecoderBackend::Symphonia {
                format,
                decoder,
                track_id,
            } => loop {
                let packet = match format.next_packet() {
                    Ok(packet) => packet,
                    Err(SymphoniaError::IoError(error))
                        if error.kind() == io::ErrorKind::UnexpectedEof =>
                    {
                        self.eof = true;
                        return Ok(());
                    }
                    Err(error) => return Err(format!("Error reading audio packet: {error}")),
                };
                if packet.track_id() != *track_id {
                    continue;
                }
                match decoder.decode(&packet) {
                    Ok(decoded) => {
                        if decoded.capacity() == 0 {
                            continue;
                        }
                        let spec = *decoded.spec();
                        let mut sample_buffer =
                            SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                        sample_buffer.copy_interleaved_ref(decoded);
                        let samples = sample_buffer.samples();
                        let skip_samples = self.skip_frames.saturating_mul(self.info.channels);
                        let skipped = skip_samples.min(samples.len());
                        self.skip_frames = self
                            .skip_frames
                            .saturating_sub(skipped / self.info.channels.max(1));
                        self.pending.extend(samples[skipped..].iter().copied());
                        if !self.pending.is_empty() {
                            return Ok(());
                        }
                    }
                    Err(SymphoniaError::DecodeError(_)) => continue,
                    Err(error) => return Err(format!("Error decoding audio packet: {error}")),
                }
            },
            DecoderBackend::FfmpegPipe {
                stdout,
                read_buf,
                remainder,
                ..
            } => {
                let Some(pipe) = stdout.as_mut() else {
                    self.eof = true;
                    return Ok(());
                };
                let n = pipe
                    .read(read_buf)
                    .map_err(|e| format!("Error reading Opus PCM stream: {e}"))?;
                if n == 0 {
                    remainder.clear();
                    self.eof = true;
                    return Ok(());
                }
                decode_f32_le_aligned(remainder, &read_buf[..n], &mut self.pending);
                Ok(())
            }
        }
    }
}

struct ProgressiveFileSource {
    file: File,
    state: std::sync::Arc<crate::download::ProgressiveState>,
    cancel_on_drop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    position: u64,
}

impl Drop for ProgressiveFileSource {
    fn drop(&mut self) {
        if self.cancel_on_drop.load(std::sync::atomic::Ordering::Acquire) {
            self.state.cancel();
        }
    }
}

impl Read for ProgressiveFileSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let available = self
            .state
            .wait_for_read(self.position)
            .map_err(io::Error::other)?;
        if self.position >= available {
            return Ok(0);
        }
        let max_len = buf
            .len()
            .min(available.saturating_sub(self.position) as usize);
        self.file.seek(SeekFrom::Start(self.position))?;
        let n = self.file.read(&mut buf[..max_len])?;
        self.position = self.position.saturating_add(n as u64);
        Ok(n)
    }
}

impl Seek for ProgressiveFileSource {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let next = match from {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::Current(n) => self.position as i128 + n as i128,
            SeekFrom::End(n) => {
                self.state
                    .byte_len()
                    .ok_or_else(|| io::Error::other("progressive stream length unavailable"))?
                    as i128
                    + n as i128
            }
        };
        if next < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "negative seek"));
        }
        self.position = next as u64;
        Ok(self.position)
    }
}

impl MediaSource for ProgressiveFileSource {
    fn is_seekable(&self) -> bool {
        self.state.byte_len().is_some()
    }
    fn byte_len(&self) -> Option<u64> {
        self.state.byte_len()
    }
}

/// A small range-backed source. Symphonia reads through this on the decoder worker;
/// cache misses fetch a 256 KiB range and seeking resets the byte cursor.
struct HttpRangeMediaSource {
    client: reqwest::blocking::Client,
    url: String,
    headers: std::collections::HashMap<String, String>,
    position: u64,
    length: Option<u64>,
    cache_start: u64,
    cache: Vec<u8>,
}
impl HttpRangeMediaSource {
    fn new(url: &str, headers: &std::collections::HashMap<String, String>) -> Result<Self, String> {
        let client = crate::download::shared_blocking_client();
        let mut request = client
            .get(url)
            .timeout(std::time::Duration::from_secs(15))
            .header(reqwest::header::RANGE, "bytes=0-0");
        for (key, value) in headers {
            request = request.header(key, value);
        }
        let response = request
            .send()
            .map_err(|e| format!("Unable to open remote stream: {e}"))?;
        if !response.status().is_success()
            && response.status() != reqwest::StatusCode::PARTIAL_CONTENT
        {
            return Err(format!("Remote stream returned {}", response.status()));
        }
        let length = response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit('/').next())
            .and_then(|v| v.parse().ok())
            .or_else(|| response.content_length());
        let _ = response.bytes().map_err(|e| e.to_string())?;
        Ok(Self {
            client,
            url: url.into(),
            headers: headers.clone(),
            position: 0,
            length,
            cache_start: u64::MAX,
            cache: Vec::new(),
        })
    }
    fn refill(&mut self) -> io::Result<()> {
        let start = self.position;
        let mut last_refusal = None;
        // Some CDN URLs accept the short health probe but refuse a large first
        // range. Retry smaller windows (Android probes 16 KiB) before failing.
        for window in [256 * 1024u64, 64 * 1024, 16 * 1024, 4 * 1024, 1024] {
            let mut end = start.saturating_add(window - 1);
            if let Some(length) = self.length {
                end = end.min(length.saturating_sub(1));
            }
            let mut request = self
                .client
                .get(&self.url)
                .timeout(std::time::Duration::from_secs(15))
                .header(reqwest::header::RANGE, format!("bytes={start}-{end}"));
            for (key, value) in &self.headers {
                request = request.header(key, value);
            }
            let response = request.send().map_err(io::Error::other)?;
            if response.status() == reqwest::StatusCode::FORBIDDEN {
                last_refusal = Some(format!("{}-{}", start, end));
                continue;
            }
            if !response.status().is_success()
                && response.status() != reqwest::StatusCode::PARTIAL_CONTENT
            {
                return Err(io::Error::other(format!(
                    "range request bytes={start}-{end} returned {}",
                    response.status()
                )));
            }
            let status = response.status();
            let content_range = response
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("none")
                .to_owned();
            self.cache = response.bytes().map_err(io::Error::other)?.to_vec();
            decoder_log!(
                "remote media range: bytes={start}-{end} status={status} content_range={content_range} received_bytes={}",
                self.cache.len()
            );
            if self.cache.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!("range response was empty for bytes={start}-{end}"),
                ));
            }
            self.cache_start = start;
            return Ok(());
        }
        Err(io::Error::other(format!(
            "range request remained forbidden after smaller retries: last bytes={}",
            last_refusal.unwrap_or_else(|| start.to_string())
        )))
    }

    fn cache_contains(&self, position: u64) -> bool {
        self.cache_start != u64::MAX
            && position >= self.cache_start
            && position < self.cache_start.saturating_add(self.cache.len() as u64)
    }
}
impl Read for HttpRangeMediaSource {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() || self.length.is_some_and(|n| self.position >= n) {
            return Ok(0);
        }
        if !self.cache_contains(self.position) {
            self.refill()?;
        }
        let offset =
            self.position.checked_sub(self.cache_start).ok_or_else(|| {
                io::Error::other("range cache does not contain requested position")
            })? as usize;
        let count = output.len().min(self.cache.len().saturating_sub(offset));
        if count == 0 {
            return Ok(0);
        }
        output[..count].copy_from_slice(&self.cache[offset..offset + count]);
        self.position += count as u64;
        Ok(count)
    }
}
impl Seek for HttpRangeMediaSource {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let next = match from {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::Current(n) => self.position as i128 + n as i128,
            SeekFrom::End(n) => {
                self.length
                    .ok_or_else(|| io::Error::other("remote length unavailable"))?
                    as i128
                    + n as i128
            }
        };
        if next < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "negative seek"));
        }
        self.position = next as u64;
        Ok(self.position)
    }
}
impl MediaSource for HttpRangeMediaSource {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        self.length
    }
}

fn compute_duration_ms(n_frames: Option<u64>, time_base: Option<TimeBase>, sample_rate: u32) -> u64 {
    let Some(frames) = n_frames else {
        return 0;
    };
    if let Some(tb) = time_base.filter(|tb| tb.denom > 0) {
        let time = tb.calc_time(frames);
        return time
            .seconds
            .saturating_mul(1_000)
            .saturating_add((time.frac * 1_000.0).round() as u64);
    }
    if sample_rate == 0 {
        return 0;
    }
    frames.saturating_mul(1_000) / u64::from(sample_rate)
}

fn decode_f32_le_aligned(remainder: &mut Vec<u8>, bytes: &[u8], out: &mut VecDeque<f32>) {
    let mut offset = 0usize;
    if !remainder.is_empty() {
        let needed = 4 - remainder.len();
        if bytes.len() < needed {
            remainder.extend_from_slice(bytes);
            return;
        }
        remainder.extend_from_slice(&bytes[..needed]);
        out.push_back(f32::from_le_bytes([
            remainder[0],
            remainder[1],
            remainder[2],
            remainder[3],
        ]));
        remainder.clear();
        offset = needed;
    }
    let slice = &bytes[offset..];
    let full_bytes = slice.len() - (slice.len() % 4);
    for chunk in slice[..full_bytes].chunks_exact(4) {
        out.push_back(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    if full_bytes < slice.len() {
        remainder.extend_from_slice(&slice[full_bytes..]);
    }
}

#[cfg(test)]
mod remote_source_tests {
    use super::*;

    #[test]
    fn decode_f32_le_aligned_preserves_partial_samples_across_reads() {
        let expected = [0.25f32, -0.5f32, 0.75f32, -1.0f32];
        let mut raw = Vec::with_capacity(expected.len() * 4);
        for s in expected {
            raw.extend_from_slice(&s.to_le_bytes());
        }
        let mut remainder = Vec::new();
        let mut out = VecDeque::new();
        // Split across 1, 2, 3, and 10 byte boundaries.
        decode_f32_le_aligned(&mut remainder, &raw[..1], &mut out);
        decode_f32_le_aligned(&mut remainder, &raw[1..3], &mut out);
        decode_f32_le_aligned(&mut remainder, &raw[3..6], &mut out);
        decode_f32_le_aligned(&mut remainder, &raw[6..], &mut out);
        assert!(remainder.is_empty());
        assert_eq!(out.into_iter().collect::<Vec<_>>(), expected);
    }

    #[test]
    fn compute_duration_ms_respects_mkv_millisecond_time_base() {
        // Symphonia's MKV/WebM demuxer reports n_frames in time_base ticks (1/1000s),
        // not sample_rate ticks (1/48000s).
        let duration = compute_duration_ms(Some(251_808), Some(TimeBase::new(1, 1_000)), 48_000);
        assert_eq!(duration, 251_808);
    }

    #[test]
    fn compute_duration_ms_respects_sample_rate_time_base_and_fallback() {
        let mp4_duration = compute_duration_ms(Some(11_106_012), Some(TimeBase::new(1, 44_100)), 44_100);
        assert_eq!(mp4_duration, 251_837);

        let fallback_duration = compute_duration_ms(Some(4_800_000), None, 48_000);
        assert_eq!(fallback_duration, 100_000);
    }

    #[test]
    fn range_cache_does_not_match_positions_before_cached_range() {
        let source = HttpRangeMediaSource {
            client: reqwest::blocking::Client::new(),
            url: String::new(),
            headers: Default::default(),
            position: 0,
            length: Some(1000),
            cache_start: 500,
            cache: vec![0; 100],
        };
        assert!(!source.cache_contains(0));
        assert!(source.cache_contains(500));
        assert!(source.cache_contains(599));
        assert!(!source.cache_contains(600));
    }
}
