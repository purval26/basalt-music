use std::{collections::VecDeque, fs::File, io, path::Path};

use serde::Serialize;
use symphonia::core::{
    audio::SampleBuffer,
    codecs::{Decoder as SymphoniaDecoder, DecoderOptions},
    errors::Error as SymphoniaError,
    formats::{FormatOptions, FormatReader, SeekMode, SeekTo},
    io::{MediaSourceStream, MediaSourceStreamOptions},
    meta::MetadataOptions,
    probe::Hint,
};

#[derive(Clone, Debug, Serialize)]
pub struct TrackInfo {
    pub sample_rate: u32,
    pub channels: usize,
    /// Zero means the codec/container did not report a source bit depth.
    pub bits_per_sample: u32,
    pub duration_ms: u64,
}

pub struct AudioDecoder {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn SymphoniaDecoder>,
    track_id: u32,
    info: TrackInfo,
    pending: VecDeque<f32>,
    skip_frames: usize,
    eof: bool,
}

impl AudioDecoder {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let file = File::open(path).map_err(|e| format!("Unable to open audio file: {e}"))?;
        let stream = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|ext| ext.to_str()) {
            hint.with_extension(extension);
        }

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
        let params = track.codec_params.clone();
        let sample_rate = params
            .sample_rate
            .ok_or_else(|| "Audio track does not report a sample rate".to_owned())?;
        let channels = params
            .channels
            .ok_or_else(|| "Audio track does not report its channel count".to_owned())?
            .count();
        let duration_ms = params
            .n_frames
            .map(|frames| frames.saturating_mul(1_000) / u64::from(sample_rate))
            .unwrap_or_default();
        let info = TrackInfo {
            sample_rate,
            channels,
            bits_per_sample: params
                .bits_per_sample
                .or(params.bits_per_coded_sample)
                .unwrap_or_default(),
            duration_ms,
        };
        let decoder = symphonia::default::get_codecs()
            .make(&params, &DecoderOptions::default())
            .map_err(|e| format!("Unsupported audio codec: {e}"))?;

        Ok(Self {
            format,
            decoder,
            track_id,
            info,
            pending: VecDeque::new(),
            skip_frames: 0,
            eof: false,
        })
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
        let seconds = bounded_ms / 1_000;
        let frac = (bounded_ms % 1_000) as f64 / 1_000.0;
        let seeked = self
            .format
            .seek(
                // FLAC files without a populated seek table can make an
                // accurate seek decode/scan a large portion of the stream.
                // Coarse jumps to the nearest indexed packet; `skip_frames`
                // below trims to the requested sample position.
                SeekMode::Coarse,
                SeekTo::Time {
                    time: symphonia::core::units::Time { seconds, frac },
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|e| format!("Unable to seek in audio file: {e}"))?;
        self.decoder.reset();
        self.pending.clear();
        let delta = seeked.required_ts.saturating_sub(seeked.actual_ts);
        self.skip_frames = self
            .format
            .default_track()
            .and_then(|track| track.codec_params.time_base)
            .map(|time_base| {
                let delta_time = time_base.calc_time(delta);
                ((delta_time.seconds as f64 + delta_time.frac) * f64::from(self.info.sample_rate))
                    as usize
            })
            .unwrap_or(0);
        self.eof = false;
        Ok(bounded_ms)
    }

    pub fn is_eof(&self) -> bool {
        self.eof && self.pending.is_empty()
    }

    fn decode_next_packet(&mut self) -> Result<(), String> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(packet) => packet,
                Err(SymphoniaError::IoError(error))
                    if error.kind() == io::ErrorKind::UnexpectedEof =>
                {
                    self.eof = true;
                    return Ok(());
                }
                Err(error) => return Err(format!("Error reading audio packet: {error}")),
            };
            if packet.track_id() != self.track_id {
                continue;
            }

            match self.decoder.decode(&packet) {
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
        }
    }
}
