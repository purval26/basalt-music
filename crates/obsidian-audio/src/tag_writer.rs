use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AudioMetadata {
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub year: Option<String>,
    #[serde(default)]
    pub track_number: Option<String>,
}

/// Build a FLAC VORBIS_COMMENT metadata payload (without the 4-byte block header).
pub fn build_vorbis_comment_payload(meta: &AudioMetadata) -> Vec<u8> {
    let vendor = b"ObsidianMusicDesktop";
    let mut comments = Vec::new();
    if !meta.title.trim().is_empty() {
        comments.push(format!("TITLE={}", meta.title.trim()));
    }
    if !meta.artist.trim().is_empty() {
        comments.push(format!("ARTIST={}", meta.artist.trim()));
    }
    if !meta.album.trim().is_empty() {
        comments.push(format!("ALBUM={}", meta.album.trim()));
    }
    if let Some(y) = meta.year.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        comments.push(format!("DATE={y}"));
    }
    if let Some(t) = meta
        .track_number
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        comments.push(format!("TRACKNUMBER={t}"));
    }

    let mut out = Vec::new();
    out.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    out.extend_from_slice(vendor);
    out.extend_from_slice(&(comments.len() as u32).to_le_bytes());
    for c in comments {
        let bytes = c.as_bytes();
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(bytes);
    }
    out
}

/// Write or replace the VORBIS_COMMENT metadata block in a FLAC file atomically.
pub fn write_flac_tags(path: &Path, meta: &AudioMetadata) -> Result<(), String> {
    let data = std::fs::read(path).map_err(|e| format!("Failed to read FLAC: {e}"))?;
    if data.len() < 4 || &data[0..4] != b"fLaC" {
        return Err("Not a valid FLAC file (missing fLaC marker)".to_owned());
    }

    let mut blocks: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut offset = 4usize;
    loop {
        if offset + 4 > data.len() {
            return Err("Truncated FLAC metadata block header".to_owned());
        }
        let is_last = (data[offset] & 0x80) != 0;
        let block_type = data[offset] & 0x7F;
        let len = ((data[offset + 1] as usize) << 16)
            | ((data[offset + 2] as usize) << 8)
            | (data[offset + 3] as usize);
        offset += 4;
        if offset + len > data.len() {
            return Err("Truncated FLAC metadata block payload".to_owned());
        }
        // Skip existing VORBIS_COMMENT (type 4) — we will insert the updated one.
        if block_type != 4 {
            blocks.push((block_type, data[offset..offset + len].to_vec()));
        }
        offset += len;
        if is_last {
            break;
        }
    }

    let audio_frames = &data[offset..];
    blocks.push((4, build_vorbis_comment_payload(meta)));

    let mut out = Vec::with_capacity(data.len() + 256);
    out.extend_from_slice(b"fLaC");
    for (idx, (block_type, payload)) in blocks.iter().enumerate() {
        let is_last = idx + 1 == blocks.len();
        let len = payload.len();
        if len > 0x00FF_FFFF {
            return Err("FLAC metadata block exceeds 16 MiB limit".to_owned());
        }
        out.push((if is_last { 0x80 } else { 0x00 }) | (block_type & 0x7F));
        out.push(((len >> 16) & 0xFF) as u8);
        out.push(((len >> 8) & 0xFF) as u8);
        out.push((len & 0xFF) as u8);
        out.extend_from_slice(payload);
    }
    out.extend_from_slice(audio_frames);

    write_atomic(path, &out)
}

fn encode_synchsafe(mut value: u32) -> [u8; 4] {
    let b3 = (value & 0x7F) as u8;
    value >>= 7;
    let b2 = (value & 0x7F) as u8;
    value >>= 7;
    let b1 = (value & 0x7F) as u8;
    value >>= 7;
    let b0 = (value & 0x7F) as u8;
    [b0, b1, b2, b3]
}

fn decode_synchsafe(bytes: &[u8]) -> usize {
    ((bytes[0] as usize & 0x7F) << 21)
        | ((bytes[1] as usize & 0x7F) << 14)
        | ((bytes[2] as usize & 0x7F) << 7)
        | (bytes[3] as usize & 0x7F)
}

fn push_id3_text_frame(buf: &mut Vec<u8>, id: &[u8; 4], value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return;
    }
    // Encoding byte 0x03 = UTF-8 (widely supported) with ID3v2.3/2.4 compatible frame layout.
    // To stay strictly valid ID3v2.3, use UTF-16 with BOM (0x01, FF FE).
    let mut payload = vec![0x01, 0xFF, 0xFE];
    for unit in trimmed.encode_utf16() {
        payload.extend_from_slice(&unit.to_le_bytes());
    }
    buf.extend_from_slice(id);
    buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    buf.extend_from_slice(&[0x00, 0x00]); // flags
    buf.extend_from_slice(&payload);
}

/// Build a valid ID3v2.3 tag header + text frames.
pub fn build_id3v23_tag(meta: &AudioMetadata) -> Vec<u8> {
    let mut frames = Vec::new();
    push_id3_text_frame(&mut frames, b"TIT2", &meta.title);
    push_id3_text_frame(&mut frames, b"TPE1", &meta.artist);
    push_id3_text_frame(&mut frames, b"TALB", &meta.album);
    if let Some(y) = meta.year.as_deref() {
        push_id3_text_frame(&mut frames, b"TYER", y);
    }
    if let Some(t) = meta.track_number.as_deref() {
        push_id3_text_frame(&mut frames, b"TRCK", t);
    }
    let mut out = Vec::with_capacity(10 + frames.len());
    out.extend_from_slice(b"ID3");
    out.extend_from_slice(&[0x03, 0x00, 0x00]); // ID3v2.3.0, no flags
    out.extend_from_slice(&encode_synchsafe(frames.len() as u32));
    out.extend_from_slice(&frames);
    out
}

/// Strip any existing ID3v2 tag and prepend a fresh ID3v2.3 tag atomically.
pub fn write_mp3_tags(path: &Path, meta: &AudioMetadata) -> Result<(), String> {
    let data = std::fs::read(path).map_err(|e| format!("Failed to read MP3: {e}"))?;
    let audio_start = if data.len() >= 10 && &data[0..3] == b"ID3" {
        let size = decode_synchsafe(&data[6..10]);
        (10 + size).min(data.len())
    } else {
        0
    };
    let tag = build_id3v23_tag(meta);
    let mut out = Vec::with_capacity(tag.len() + data.len().saturating_sub(audio_start));
    out.extend_from_slice(&tag);
    out.extend_from_slice(&data[audio_start..]);
    write_atomic(path, &out)
}

/// Write metadata tags to supported local audio files (`.flac`, `.mp3`).
pub fn write_audio_tags(path: &Path, meta: &AudioMetadata) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "flac" => write_flac_tags(path, meta),
        "mp3" => write_mp3_tags(path, meta),
        _ => Err(format!("Tag writing not supported for .{ext} files")),
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_file_name(format!("{}.tmp.obsidian-tag", path.file_name().and_then(|n| n.to_str()).unwrap_or("audio")));
    std::fs::write(&tmp, bytes).map_err(|e| format!("Failed to write temp tag file: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Failed to replace audio file: {e}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_and_writes_flac_vorbis_comment_block() {
        let meta = AudioMetadata {
            title: "Starboy".into(),
            artist: "The Weeknd".into(),
            album: "Starboy".into(),
            year: Some("2016".into()),
            track_number: Some("1".into()),
        };
        let payload = build_vorbis_comment_payload(&meta);
        let text = String::from_utf8_lossy(&payload);
        assert!(text.contains("TITLE=Starboy"));
        assert!(text.contains("ARTIST=The Weeknd"));
        assert!(text.contains("DATE=2016"));
        assert!(text.contains("TRACKNUMBER=1"));

        // Minimal synthetic FLAC container (STREAMINFO last block + dummy frame)
        let mut fake_flac = b"fLaC".to_vec();
        fake_flac.push(0x80); // last=1, type=0 (STREAMINFO)
        fake_flac.extend_from_slice(&[0x00, 0x00, 0x04]); // len=4
        fake_flac.extend_from_slice(&[1, 2, 3, 4]); // STREAMINFO bytes
        fake_flac.extend_from_slice(b"AUDIO");

        let path = std::env::temp_dir().join(format!("obsidian_tag_test_{}.flac", std::process::id()));
        std::fs::write(&path, &fake_flac).unwrap();
        write_flac_tags(&path, &meta).unwrap();
        let written = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);

        assert!(written.starts_with(b"fLaC"));
        assert!(written.ends_with(b"AUDIO"));
        let wtext = String::from_utf8_lossy(&written);
        assert!(wtext.contains("TITLE=Starboy"));
        assert!(wtext.contains("ALBUM=Starboy"));
    }

    #[test]
    fn builds_and_writes_id3v23_tag_replacing_old_tag() {
        let meta = AudioMetadata {
            title: "Blinding Lights".into(),
            artist: "The Weeknd".into(),
            album: "After Hours".into(),
            year: Some("2020".into()),
            track_number: None,
        };
        let tag = build_id3v23_tag(&meta);
        assert_eq!(&tag[0..5], b"ID3\x03\x00");
        assert_eq!(decode_synchsafe(&tag[6..10]) + 10, tag.len());

        let path = std::env::temp_dir().join(format!("obsidian_tag_test_{}.mp3", std::process::id()));
        std::fs::write(&path, b"FAKE_MP3_FRAMES").unwrap();
        write_mp3_tags(&path, &meta).unwrap();
        let once = std::fs::read(&path).unwrap();
        assert!(once.starts_with(b"ID3"));
        assert!(once.ends_with(b"FAKE_MP3_FRAMES"));

        // Second write should strip first tag cleanly rather than doubling it.
        write_mp3_tags(&path, &meta).unwrap();
        let twice = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(once, twice);
    }
}
