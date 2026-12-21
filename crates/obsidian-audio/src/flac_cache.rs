use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::flac::flac_probe_format;

/// ~2 GB lossless disk cache budget (mirrors Android FlacCacheManager.kt).
pub const FLAC_CACHE_MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Maximum age for any cached FLAC entry regardless of total size (30 days).
pub const FLAC_CACHE_MAX_AGE_MS: u64 = 30 * 24 * 60 * 60 * 1000;

/// Bump when the encoder output contract changes so legacy files are purged once.
pub const FLAC_CACHE_FORMAT_VERSION: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlacCacheStats {
    pub entry_count: usize,
    pub total_bytes: u64,
    pub max_bytes: u64,
    pub format_version: u32,
    pub cache_dir: String,
}

#[derive(Debug, Clone)]
pub struct FlacCacheManager {
    base_dir: PathBuf,
}

impl FlacCacheManager {
    pub fn new(base_dir: impl Into<PathBuf>) -> Self {
        let base_dir = base_dir.into();
        let _ = fs::create_dir_all(base_dir.join("lossless_cache"));
        Self { base_dir }
    }

    pub fn cache_dir(&self) -> PathBuf {
        let dir = self.base_dir.join("lossless_cache");
        let _ = fs::create_dir_all(&dir);
        dir
    }

    /// 16-bit keeps `<id>.flac`; 24-bit uses `<id>_24.flac` so variants never collide.
    pub fn file_name(video_id: &str, bit_depth: u8) -> String {
        let safe = sanitize_id(video_id);
        if bit_depth == 24 {
            format!("{safe}_24.flac")
        } else {
            format!("{safe}.flac")
        }
    }

    pub fn destination(&self, video_id: &str, bit_depth: u8) -> PathBuf {
        self.cache_dir().join(Self::file_name(video_id, bit_depth))
    }

    /// One-time purge of caches written by an older encoder format version.
    pub fn purge_legacy_format_if_needed(&self) -> usize {
        let marker_name = format!("lossless_cache_format_v{FLAC_CACHE_FORMAT_VERSION}");
        let marker_path = self.base_dir.join(&marker_name);
        if marker_path.exists() {
            return 0;
        }
        if let Ok(entries) = fs::read_dir(&self.base_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name.starts_with("lossless_cache_format_v") {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        let purged = self.clear();
        let _ = fs::create_dir_all(&self.base_dir);
        let _ = fs::write(&marker_path, b"");
        purged
    }

    /// Returns the cached FLAC path if present and non-empty.
    pub fn get(&self, video_id: &str, bit_depth: u8) -> Option<PathBuf> {
        if video_id.trim().is_empty() {
            return None;
        }
        let path = self.destination(video_id, bit_depth);
        let meta = fs::metadata(&path).ok()?;
        if meta.is_file() && meta.len() > 0 {
            Some(path)
        } else {
            None
        }
    }

    /// Probes the temp file to confirm it is a valid FLAC, promotes it atomically
    /// into the cache, and trims expired/over-budget entries.
    pub fn promote_temp(&self, temp: &Path, video_id: &str, bit_depth: u8) -> Result<PathBuf, String> {
        let meta = fs::metadata(temp).map_err(|e| format!("Temp FLAC missing: {e}"))?;
        if !meta.is_file() || meta.len() == 0 {
            let _ = fs::remove_file(temp);
            return Err("Temp FLAC file is empty".to_owned());
        }
        flac_probe_format(temp).map_err(|e| {
            let _ = fs::remove_file(temp);
            format!("Refusing to cache invalid FLAC: {e}")
        })?;

        let dest = self.destination(video_id, bit_depth);
        if fs::rename(temp, &dest).is_err() {
            fs::copy(temp, &dest).map_err(|e| {
                let _ = fs::remove_file(temp);
                format!("Failed to promote temp FLAC: {e}")
            })?;
            let _ = fs::remove_file(temp);
        }
        let _ = self.trim();
        Ok(dest)
    }

    pub fn delete(&self, video_id: &str, bit_depth: u8) -> bool {
        let path = self.destination(video_id, bit_depth);
        fs::remove_file(path).is_ok()
    }

    pub fn clear(&self) -> usize {
        let mut removed = 0usize;
        if let Ok(entries) = fs::read_dir(self.cache_dir()) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() && fs::remove_file(&path).is_ok() {
                    removed += 1;
                }
            }
        }
        removed
    }

    pub fn stats(&self) -> FlacCacheStats {
        let dir = self.cache_dir();
        let mut entry_count = 0usize;
        let mut total_bytes = 0u64;
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file()
                    && path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("flac"))
                {
                    if let Ok(meta) = entry.metadata() {
                        entry_count += 1;
                        total_bytes = total_bytes.saturating_add(meta.len());
                    }
                }
            }
        }
        FlacCacheStats {
            entry_count,
            total_bytes,
            max_bytes: FLAC_CACHE_MAX_BYTES,
            format_version: FLAC_CACHE_FORMAT_VERSION,
            cache_dir: dir.to_string_lossy().into_owned(),
        }
    }

    /// Evicts oldest FLAC files until size fits `FLAC_CACHE_MAX_BYTES` and age fits `FLAC_CACHE_MAX_AGE_MS`.
    pub fn trim(&self) -> usize {
        let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total = 0u64;
        if let Ok(entries) = fs::read_dir(self.cache_dir()) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file()
                    || !path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("flac"))
                {
                    continue;
                }
                if let Ok(meta) = entry.metadata() {
                    let len = meta.len();
                    let modified = meta.modified().unwrap_or(UNIX_EPOCH);
                    total = total.saturating_add(len);
                    files.push((path, len, modified));
                }
            }
        }
        files.sort_by_key(|(_, _, m)| *m);
        let now = SystemTime::now();
        let max_age = Duration::from_millis(FLAC_CACHE_MAX_AGE_MS);
        let mut evicted = 0usize;
        for (path, len, modified) in files {
            let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
            if total <= FLAC_CACHE_MAX_BYTES && age <= max_age {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
                evicted += 1;
            }
        }
        evicted
    }
}

fn sanitize_id(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flac::flac_encode_pcm;

    fn temp_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "obsidian_flac_cache_{name}_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or(Duration::ZERO)
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&p);
        p
    }

    #[test]
    fn file_name_separates_16_and_24_bit() {
        assert_eq!(FlacCacheManager::file_name("abc123", 16), "abc123.flac");
        assert_eq!(FlacCacheManager::file_name("abc123", 24), "abc123_24.flac");
        assert_eq!(FlacCacheManager::file_name("a/b:c", 16), "a_b_c.flac");
    }

    #[test]
    fn promote_verify_get_delete_clear_round_trip() {
        let base = temp_dir("roundtrip");
        let mgr = FlacCacheManager::new(&base);
        let tmp = base.join("temp.flac");
        let pcm: Vec<i32> = (0..256).map(|i| (i * 64) as i32).collect();
        flac_encode_pcm(&pcm, 44_100, 2, 16, &tmp).expect("encode temp flac");

        let promoted = mgr.promote_temp(&tmp, "track_1", 16).expect("promote");
        assert!(promoted.exists());
        assert!(!tmp.exists());
        assert_eq!(mgr.get("track_1", 16).as_deref(), Some(promoted.as_path()));
        assert!(mgr.get("track_1", 24).is_none());

        let stats = mgr.stats();
        assert_eq!(stats.entry_count, 1);
        assert!(stats.total_bytes > 0);
        assert_eq!(stats.format_version, FLAC_CACHE_FORMAT_VERSION);

        assert!(mgr.delete("track_1", 16));
        assert!(mgr.get("track_1", 16).is_none());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn promote_rejects_corrupt_flac_and_cleans_temp() {
        let base = temp_dir("corrupt");
        let mgr = FlacCacheManager::new(&base);
        let tmp = base.join("bad.flac");
        fs::write(&tmp, b"not a real flac file").unwrap();

        assert!(mgr.promote_temp(&tmp, "bad", 16).is_err());
        assert!(!tmp.exists());
        assert!(mgr.get("bad", 16).is_none());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn purge_legacy_format_removes_old_files_and_writes_marker() {
        let base = temp_dir("purge");
        let old_marker = base.join("lossless_cache_format_v2");
        fs::write(&old_marker, b"").unwrap();
        let mgr = FlacCacheManager::new(&base);
        fs::write(mgr.cache_dir().join("old.flac"), b"legacy").unwrap();

        let purged = mgr.purge_legacy_format_if_needed();
        assert_eq!(purged, 1);
        assert!(!old_marker.exists());
        assert!(base
            .join(format!("lossless_cache_format_v{FLAC_CACHE_FORMAT_VERSION}"))
            .exists());
        assert_eq!(mgr.purge_legacy_format_if_needed(), 0);
        let _ = fs::remove_dir_all(&base);
    }
}
