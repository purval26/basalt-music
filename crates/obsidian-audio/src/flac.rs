use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};
use symphonia::core::{
    codecs::{DecoderOptions, CODEC_TYPE_FLAC},
    errors::Error as SymphoniaError,
    formats::FormatOptions,
    io::{MediaSourceStream, MediaSourceStreamOptions},
    meta::MetadataOptions,
    probe::Hint,
};

const FLAC_MAGIC: &[u8; 4] = b"fLaC";
const DEFAULT_BLOCK_SIZE: usize = 4_096;

/// Metadata probed directly from a FLAC file's STREAMINFO header block.
/// Mirrors Android `FlacNative.probeFormat`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlacStreamInfo {
    pub sample_rate: u32,
    pub channels: u8,
    pub bits_per_sample: u8,
    pub total_samples: u64,
    pub duration_ms: u64,
    pub md5_present: bool,
}

/// Full-file integrity verification report for a FLAC stream.
/// Mirrors Android `FlacNative.verifyFile`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlacVerifyReport {
    pub valid: bool,
    pub frames_verified: u64,
    pub samples_decoded: u64,
    pub info: FlacStreamInfo,
    pub error: Option<String>,
}

/// Fast O(1) header probe that parses the `fLaC` marker and `STREAMINFO` block.
pub fn flac_probe_format(path: impl AsRef<Path>) -> Result<FlacStreamInfo, String> {
    let mut file = File::open(path).map_err(|e| format!("Unable to open FLAC file: {e}"))?;
    let mut header = [0u8; 42];
    file.read_exact(&mut header)
        .map_err(|e| format!("FLAC file too short to contain STREAMINFO: {e}"))?;

    if &header[0..4] != FLAC_MAGIC {
        return Err("Not a valid FLAC stream (missing fLaC magic)".to_owned());
    }
    let block_type = header[4] & 0x7F;
    if block_type != 0 {
        return Err(format!(
            "First FLAC metadata block must be STREAMINFO (0), found {block_type}"
        ));
    }
    let block_len = ((header[5] as usize) << 16)
        | ((header[6] as usize) << 8)
        | (header[7] as usize);
    if block_len < 34 {
        return Err(format!("Invalid STREAMINFO length: {block_len}"));
    }

    let s = &header[8..42];
    // Bytes 10..18 of STREAMINFO pack sample_rate(20), channels-1(3), bps-1(5), total_samples(36).
    let packed = u64::from_be_bytes([s[10], s[11], s[12], s[13], s[14], s[15], s[16], s[17]]);
    let sample_rate = ((packed >> 44) & 0xF_FFFF) as u32;
    let channels = (((packed >> 41) & 0x07) as u8) + 1;
    let bits_per_sample = (((packed >> 36) & 0x1F) as u8) + 1;
    let total_samples = packed & 0x000F_FFFF_FFFF;
    let md5_present = s[18..34].iter().any(|&b| b != 0);

    if sample_rate == 0 {
        return Err("FLAC STREAMINFO reported 0 Hz sample rate".to_owned());
    }
    let duration_ms = total_samples.saturating_mul(1_000) / u64::from(sample_rate);

    Ok(FlacStreamInfo {
        sample_rate,
        channels,
        bits_per_sample,
        total_samples,
        duration_ms,
        md5_present,
    })
}

/// Full-file FLAC integrity verification via Symphonia with CRC-8/CRC-16 and
/// MD5 frame checking enabled (`DecoderOptions { verify: true }`).
pub fn flac_verify_file(path: impl AsRef<Path>) -> Result<FlacVerifyReport, String> {
    let path = path.as_ref();
    let info = flac_probe_format(path)?;
    let file = File::open(path).map_err(|e| format!("Unable to open FLAC file: {e}"))?;
    let stream = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    hint.with_extension("flac");

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            stream,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("FLAC container probe failed: {e}"))?;
    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| "FLAC file has no audio track".to_owned())?;
    if track.codec_params.codec != CODEC_TYPE_FLAC {
        return Err("File is not a FLAC audio track".to_owned());
    }
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions { verify: true })
        .map_err(|e| format!("Unable to initialize FLAC verifier: {e}"))?;

    let mut frames_verified = 0u64;
    let mut samples_decoded = 0u64;

    loop {
        match format.next_packet() {
            Ok(packet) => {
                if packet.track_id() != track_id {
                    continue;
                }
                match decoder.decode(&packet) {
                    Ok(decoded) => {
                        frames_verified += 1;
                        samples_decoded += decoded.frames() as u64;
                    }
                    Err(e) => {
                        return Ok(FlacVerifyReport {
                            valid: false,
                            frames_verified,
                            samples_decoded,
                            info,
                            error: Some(format!("FLAC frame decode/CRC verification failed: {e}")),
                        });
                    }
                }
            }
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(e) => {
                return Ok(FlacVerifyReport {
                    valid: false,
                    frames_verified,
                    samples_decoded,
                    info,
                    error: Some(format!("FLAC packet read failed: {e}")),
                });
            }
        }
    }

    let md5_failed = matches!(decoder.finalize().verify_ok, Some(false));
    if md5_failed {
        return Ok(FlacVerifyReport {
            valid: false,
            frames_verified,
            samples_decoded,
            info,
            error: Some("FLAC MD5 checksum mismatch".to_owned()),
        });
    }

    if info.total_samples > 0 && samples_decoded != info.total_samples {
        let expected_samples = info.total_samples;
        return Ok(FlacVerifyReport {
            valid: false,
            frames_verified,
            samples_decoded,
            info,
            error: Some(format!(
                "Truncated FLAC stream: expected {} samples, decoded {}",
                expected_samples, samples_decoded
            )),
        });
    }

    Ok(FlacVerifyReport {
        valid: frames_verified > 0,
        frames_verified,
        samples_decoded,
        info,
        error: None,
    })
}

/// Pure-Rust RFC 9639 lossless PCM-to-FLAC encoder (supports 16-bit and 24-bit
/// mono/stereo interleaved `i32` samples, writing valid STREAMINFO, CRC-8 frame
/// headers, verbatim subframes, and CRC-16 frame footers).
pub fn flac_encode_pcm(
    interleaved_pcm: &[i32],
    sample_rate: u32,
    channels: u8,
    bits_per_sample: u8,
    out_path: impl AsRef<Path>,
) -> Result<FlacStreamInfo, String> {
    if sample_rate == 0 || sample_rate > 655_350 {
        return Err(format!("Unsupported FLAC sample rate: {sample_rate}"));
    }
    if channels == 0 || channels > 8 {
        return Err(format!("Unsupported FLAC channel count: {channels}"));
    }
    if bits_per_sample != 16 && bits_per_sample != 24 {
        return Err(format!(
            "FLAC encoder supports 16-bit or 24-bit PCM, got {bits_per_sample}"
        ));
    }
    let ch = channels as usize;
    if interleaved_pcm.len() % ch != 0 {
        return Err("Interleaved PCM length is not a multiple of channel count".to_owned());
    }
    let total_samples = (interleaved_pcm.len() / ch) as u64;
    if total_samples == 0 {
        return Err("Cannot encode empty PCM buffer to FLAC".to_owned());
    }

    let mut out = File::create(out_path).map_err(|e| format!("Unable to create FLAC file: {e}"))?;
    out.write_all(FLAC_MAGIC)
        .map_err(|e| format!("Failed writing FLAC magic: {e}"))?;

    // STREAMINFO metadata block (is_last = 1, type = 0, length = 34).
    let min_block = (total_samples.min(DEFAULT_BLOCK_SIZE as u64)) as u16;
    let max_block = min_block;
    let mut streaminfo = [0u8; 38];
    streaminfo[0] = 0x80;
    streaminfo[1] = 0x00;
    streaminfo[2] = 0x00;
    streaminfo[3] = 34;
    streaminfo[4..6].copy_from_slice(&min_block.to_be_bytes());
    streaminfo[6..8].copy_from_slice(&max_block.to_be_bytes());
    // min_frame_size & max_frame_size left as 0 (unknown).
    let packed: u64 = ((sample_rate as u64 & 0xF_FFFF) << 44)
        | (((channels as u64 - 1) & 0x07) << 41)
        | (((bits_per_sample as u64 - 1) & 0x1F) << 36)
        | (total_samples & 0x000F_FFFF_FFFF);
    streaminfo[14..22].copy_from_slice(&packed.to_be_bytes());
    // Bytes 22..38 remain zeros (MD5 unset, valid per RFC 9639).
    out.write_all(&streaminfo)
        .map_err(|e| format!("Failed writing FLAC STREAMINFO: {e}"))?;

    let sample_size_code: u8 = match bits_per_sample {
        16 => 0x04,
        24 => 0x06,
        _ => 0x00,
    };

    let mut frame_buf = Vec::with_capacity(DEFAULT_BLOCK_SIZE * ch * 3 + 32);
    let mut frame_index = 0u64;
    let mut sample_offset = 0usize;

    while sample_offset < total_samples as usize {
        let block_size = (total_samples as usize - sample_offset).min(DEFAULT_BLOCK_SIZE);
        frame_buf.clear();

        // Frame header: fixed-blocksize sync (0xFFF8)
        frame_buf.push(0xFF);
        frame_buf.push(0xF8);
        // block_size_code = 0x07 (16-bit block_size - 1 follows), sample_rate_code = 0x00 (from STREAMINFO)
        frame_buf.push(0x70);
        // channel_assignment = channels - 1 (independent channels), sample_size_code, reserved 0
        frame_buf.push(((channels - 1) << 4) | (sample_size_code << 1));
        encode_flac_utf8(frame_index, &mut frame_buf);
        frame_buf.extend_from_slice(&((block_size - 1) as u16).to_be_bytes());

        let header_crc8 = flac_crc8(&frame_buf);
        frame_buf.push(header_crc8);

        // Subframes (verbatim, 0x02 header, byte-aligned 16-bit or 24-bit big-endian two's complement)
        for c in 0..ch {
            frame_buf.push(0x02);
            if bits_per_sample == 16 {
                for i in 0..block_size {
                    let s = interleaved_pcm[(sample_offset + i) * ch + c].clamp(-32_768, 32_767)
                        as i16;
                    frame_buf.extend_from_slice(&s.to_be_bytes());
                }
            } else {
                for i in 0..block_size {
                    let s = interleaved_pcm[(sample_offset + i) * ch + c]
                        .clamp(-8_388_608, 8_388_607);
                    frame_buf.push(((s >> 16) & 0xFF) as u8);
                    frame_buf.push(((s >> 8) & 0xFF) as u8);
                    frame_buf.push((s & 0xFF) as u8);
                }
            }
        }

        let frame_crc16 = flac_crc16(&frame_buf);
        frame_buf.extend_from_slice(&frame_crc16.to_be_bytes());

        out.write_all(&frame_buf)
            .map_err(|e| format!("Failed writing FLAC frame {frame_index}: {e}"))?;

        sample_offset += block_size;
        frame_index += 1;
    }

    out.flush()
        .map_err(|e| format!("Failed flushing FLAC output: {e}"))?;

    Ok(FlacStreamInfo {
        sample_rate,
        channels,
        bits_per_sample,
        total_samples,
        duration_ms: total_samples.saturating_mul(1_000) / u64::from(sample_rate),
        md5_present: false,
    })
}

/// Transcodes an audio file (Opus/AAC/WAV/ALAC/MP3) to a verified native FLAC
/// at compression level 5 (`16`- or `24`-bit), mirroring `FlacTranscoder.kt`.
pub fn transcode_to_flac(
    source: impl AsRef<Path>,
    target: impl AsRef<Path>,
    bits_per_sample: u8,
) -> Result<FlacStreamInfo, String> {
    let source = source.as_ref();
    let target = target.as_ref();
    if !source.is_file() {
        return Err(format!("Source file does not exist: {}", source.display()));
    }
    let ffmpeg = crate::decoder::find_ffmpeg_binary()
        .ok_or_else(|| "FFmpeg binary unavailable for FLAC transcoding".to_owned())?;
    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating FLAC target dir: {e}"))?;
    }
    let tmp = target.with_extension("flac.part");
    let sample_fmt = if bits_per_sample == 24 { "s32" } else { "s16" };
    let status = crate::decoder::ffmpeg_command(ffmpeg)
        .arg("-v")
        .arg("error")
        .arg("-y")
        .arg("-nostdin")
        .arg("-i")
        .arg(source)
        .arg("-vn")
        .arg("-c:a")
        .arg("flac")
        .arg("-compression_level")
        .arg("5")
        .arg("-sample_fmt")
        .arg(sample_fmt)
        .arg(&tmp)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .status()
        .map_err(|e| format!("Failed launching ffmpeg for FLAC transcode: {e}"))?;
    if !status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("FFmpeg FLAC transcode exited with {status}"));
    }
    let report = flac_verify_file(&tmp)?;
    if !report.valid {
        let _ = std::fs::remove_file(&tmp);
        return Err(report
            .error
            .unwrap_or_else(|| "Transcoded FLAC failed integrity check".to_owned()));
    }
    std::fs::rename(&tmp, target)
        .map_err(|e| format!("Failed finalizing FLAC output: {e}"))?;
    Ok(report.info)
}

fn encode_flac_utf8(val: u64, out: &mut Vec<u8>) {
    if val < 0x80 {
        out.push(val as u8);
    } else if val < 0x800 {
        out.push(0xC0 | ((val >> 6) as u8));
        out.push(0x80 | ((val & 0x3F) as u8));
    } else if val < 0x1_0000 {
        out.push(0xE0 | ((val >> 12) as u8));
        out.push(0x80 | (((val >> 6) & 0x3F) as u8));
        out.push(0x80 | ((val & 0x3F) as u8));
    } else if val < 0x20_0000 {
        out.push(0xF0 | ((val >> 18) as u8));
        out.push(0x80 | (((val >> 12) & 0x3F) as u8));
        out.push(0x80 | (((val >> 6) & 0x3F) as u8));
        out.push(0x80 | ((val & 0x3F) as u8));
    } else if val < 0x400_0000 {
        out.push(0xF8 | ((val >> 24) as u8));
        out.push(0x80 | (((val >> 18) & 0x3F) as u8));
        out.push(0x80 | (((val >> 12) & 0x3F) as u8));
        out.push(0x80 | (((val >> 6) & 0x3F) as u8));
        out.push(0x80 | ((val & 0x3F) as u8));
    } else {
        out.push(0xFC | ((val >> 30) as u8));
        out.push(0x80 | (((val >> 24) & 0x3F) as u8));
        out.push(0x80 | (((val >> 18) & 0x3F) as u8));
        out.push(0x80 | (((val >> 12) & 0x3F) as u8));
        out.push(0x80 | (((val >> 6) & 0x3F) as u8));
        out.push(0x80 | ((val & 0x3F) as u8));
    }
}

/// FLAC CRC-8: polynomial x^8 + x^2 + x + 1 (0x07).
fn flac_crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &byte in data {
        crc ^= byte;
        for _ in 0..8 {
            if crc & 0x80 != 0 {
                crc = (crc << 1) ^ 0x07;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

/// FLAC CRC-16: polynomial x^16 + x^15 + x^2 + 1 (0x8005).
fn flac_crc16(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            if crc & 0x8000 != 0 {
                crc = (crc << 1) ^ 0x8005;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AudioDecoder;
    use std::f32::consts::PI;

    #[test]
    fn flac_encode_probe_verify_and_decode_16bit_stereo_roundtrip() {
        let sr = 48_000u32;
        let frames = 5_000usize; // spans 2 FLAC blocks (4096 + 904)
        let mut pcm = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f32 / sr as f32;
            let l = ((2.0 * PI * 440.0 * t).sin() * 20_000.0).round() as i32;
            let r = ((2.0 * PI * 660.0 * t).sin() * 20_000.0).round() as i32;
            pcm.push(l);
            pcm.push(r);
        }
        let path = std::env::temp_dir().join("obsidian_test_roundtrip_16.flac");
        let encoded = flac_encode_pcm(&pcm, sr, 2, 16, &path).expect("encode 16-bit FLAC");
        assert_eq!(encoded.sample_rate, sr);
        assert_eq!(encoded.channels, 2);
        assert_eq!(encoded.bits_per_sample, 16);
        assert_eq!(encoded.total_samples, frames as u64);

        let probed = flac_probe_format(&path).expect("probe FLAC");
        assert_eq!(probed, encoded);

        let report = flac_verify_file(&path).expect("verify FLAC");
        assert!(report.valid, "FLAC verification failed: {:?}", report.error);
        assert_eq!(report.frames_verified, 2);
        assert_eq!(report.samples_decoded, frames as u64);

        let mut decoder = AudioDecoder::open(&path).expect("Symphonia open encoded FLAC");
        assert_eq!(decoder.info().sample_rate, sr);
        assert_eq!(decoder.info().channels, 2);
        let decoded = decoder.read_frames(256).expect("decode first chunk");
        assert_eq!(decoded.len(), 512);
        let expected_0 = pcm[0] as f32 / 32_768.0;
        assert!((decoded[0] - expected_0).abs() < 1e-4);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn flac_encode_and_verify_24bit_stereo_roundtrip() {
        let sr = 96_000u32;
        let frames = 5_000usize; // spans 2 FLAC blocks (4096 + 904)
        let mut pcm = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f32 / sr as f32;
            let s = ((2.0 * PI * 1_000.0 * t).sin() * 4_000_000.0).round() as i32;
            pcm.push(s);
            pcm.push(-s);
        }
        let path = std::env::temp_dir().join("obsidian_test_roundtrip_24.flac");
        let encoded = flac_encode_pcm(&pcm, sr, 2, 24, &path).expect("encode 24-bit FLAC");
        assert_eq!(encoded.bits_per_sample, 24);

        let report = flac_verify_file(&path).expect("verify 24-bit FLAC");
        assert!(report.valid, "24-bit FLAC verify failed: {:?}", report.error);
        assert_eq!(report.samples_decoded, frames as u64);

        let _ = std::fs::remove_file(&path);
    }
}
