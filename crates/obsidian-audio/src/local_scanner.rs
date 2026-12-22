use serde::{Deserialize, Serialize};
use std::path::Path;

const SUPPORTED_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "m4a", "mp4", "aac", "wav", "ogg", "opus", "alac", "aiff", "webm",
];

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalAudioEntry {
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub extension: String,
    pub file_size_bytes: u64,
    pub duration_ms: u64,
}

pub fn is_supported_audio_extension(ext: &str) -> bool {
    let lower = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    SUPPORTED_EXTENSIONS.contains(&lower.as_str())
}

/// Infer (artist, title) from a filename stem such as "Artist - Song Title".
pub fn infer_artist_title_from_stem(stem: &str) -> (String, String) {
    let cleaned = stem.trim().replace('_', " ");
    if let Some((artist, title)) = cleaned.split_once(" - ") {
        let a = artist.trim();
        let t = title.trim();
        if !a.is_empty() && !t.is_empty() {
            return (a.to_owned(), t.to_owned());
        }
    }
    ("Local".to_owned(), cleaned)
}

/// Recursively scan a folder for supported local audio files.
/// Skips hidden files/directories (names starting with '.'), sorts deterministically,
/// and caps results at `max_files`.
pub fn scan_local_folder(root: &Path, max_files: usize) -> Vec<LocalAudioEntry> {
    if max_files == 0 || !root.is_dir() {
        return Vec::new();
    }
    let mut stack = vec![root.to_path_buf()];
    let mut found = Vec::new();

    while let Some(dir) = stack.pop() {
        let Ok(read_dir) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<std::path::PathBuf> = read_dir
            .filter_map(|res| res.ok().map(|e| e.path()))
            .collect();
        children.sort();

        for path in children {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !is_supported_audio_extension(ext) {
                continue;
            }
            let file_size_bytes = path.metadata().map(|m| m.len()).unwrap_or(0);
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Untitled");
            let (artist, title) = infer_artist_title_from_stem(stem);
            let album = path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("Local Files")
                .to_owned();

            found.push(LocalAudioEntry {
                path: path.to_string_lossy().into_owned(),
                title,
                artist,
                album,
                extension: ext.to_ascii_lowercase(),
                file_size_bytes,
                duration_ms: 0,
            });
            if found.len() >= max_files {
                found.sort_by(|a, b| a.path.cmp(&b.path));
                return found;
            }
        }
    }

    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_supported_extensions_and_parses_filenames() {
        assert!(is_supported_audio_extension("FLAC"));
        assert!(is_supported_audio_extension(".mp3"));
        assert!(is_supported_audio_extension("m4a"));
        assert!(!is_supported_audio_extension("txt"));
        assert!(!is_supported_audio_extension("jpg"));

        let (a, t) = infer_artist_title_from_stem("The Weeknd - Blinding Lights");
        assert_eq!(a, "The Weeknd");
        assert_eq!(t, "Blinding Lights");

        let (a2, t2) = infer_artist_title_from_stem("demo_track_01");
        assert_eq!(a2, "Local");
        assert_eq!(t2, "demo track 01");
    }

    #[test]
    fn scans_nested_audio_files_and_skips_hidden_entries() {
        let dir = std::env::temp_dir().join(format!(
            "obsidian_scanner_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Album A")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        std::fs::write(dir.join("Album A").join("Artist - Track 1.flac"), b"1234").unwrap();
        std::fs::write(dir.join("Album A").join("notes.txt"), b"ignore").unwrap();
        std::fs::write(dir.join(".hidden").join("secret.mp3"), b"ignore").unwrap();

        let entries = scan_local_folder(&dir, 50);
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].artist, "Artist");
        assert_eq!(entries[0].title, "Track 1");
        assert_eq!(entries[0].album, "Album A");
        assert_eq!(entries[0].extension, "flac");
        assert_eq!(entries[0].file_size_bytes, 4);
    }
}
