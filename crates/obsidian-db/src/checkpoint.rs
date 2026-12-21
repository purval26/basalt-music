use std::{collections::HashSet, io::Write, path::Path};

use serde::{Deserialize, Deserializer, Serialize};
use tempfile::NamedTempFile;

use crate::{queue::generate_entry_id, DbError, DbResult};

/// Deserializes `selectedRow` as bool while remaining compatible with legacy integer checkpoints.
fn deserialize_bool_or_legacy_int<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum BoolOrInt {
        Bool(bool),
        Int(i64),
    }
    match BoolOrInt::deserialize(deserializer)? {
        BoolOrInt::Bool(b) => Ok(b),
        BoolOrInt::Int(n) => Ok(n != 0),
    }
}

fn default_rank() -> i32 {
    -1
}

/// Strips query parameters and fragments from HTTP/HTTPS artwork URLs (matches `QueueCheckpoint.kt`).
pub fn sanitize_art_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let no_frag = trimmed.split('#').next().unwrap_or(trimmed);
        return no_frag.split('?').next().unwrap_or(no_frag).to_owned();
    }
    trimmed.to_owned()
}

/// Matches `core/playback/QueueCheckpoint.kt::SavedEntry` plus optional desktop provider fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedQueueEntry {
    #[serde(default = "generate_entry_id")]
    pub entry: String,
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub art: String,
    #[serde(default = "default_rank")]
    pub rank: i32,
    #[serde(default)]
    pub video: bool,
    #[serde(default)]
    pub downloaded: bool,
    #[serde(default)]
    pub manual: bool,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub duration_seconds: i32,
    #[serde(default)]
    pub album_id: Option<String>,
    #[serde(default)]
    pub artist_id: Option<String>,
    #[serde(default)]
    pub source_kind: String,
    #[serde(default)]
    pub provider_id: String,
    #[serde(default)]
    pub video_id: Option<String>,
}

/// Matches `core/playback/QueueCheckpoint.kt::SavedQueue`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedQueue {
    #[serde(rename = "type")]
    pub queue_type: String,
    #[serde(default)]
    pub source_id: Option<String>,
    #[serde(default)]
    pub shuffled: bool,
    #[serde(default)]
    pub entries: Vec<SavedQueueEntry>,
    #[serde(default, deserialize_with = "deserialize_bool_or_legacy_int")]
    pub selected_row: bool,
    #[serde(default)]
    pub video_mode: bool,
    #[serde(default)]
    pub current_entry: Option<String>,
    #[serde(default)]
    pub position_ms: u64,
    #[serde(default)]
    pub repeat_mode: u8,
}

impl Default for SavedQueue {
    fn default() -> Self {
        Self {
            queue_type: "SINGLE_TRACK".to_owned(),
            source_id: None,
            shuffled: false,
            entries: Vec::new(),
            selected_row: false,
            video_mode: false,
            current_entry: None,
            position_ms: 0,
            repeat_mode: 0,
        }
    }
}

impl SavedQueue {
    /// Returns the index of `entry_id` only if non-blank and every entry ID in the queue is unique.
    /// Exact match to `QueueCheckpoint.kt::SavedQueue.indexOfEntry`.
    pub fn index_of_entry(&self, entry_id: Option<&str>) -> Option<usize> {
        let target = entry_id?.trim();
        if target.is_empty() {
            return None;
        }
        let mut seen = HashSet::with_capacity(self.entries.len());
        if self
            .entries
            .iter()
            .any(|row| row.entry.trim().is_empty() || !seen.insert(row.entry.as_str()))
        {
            return None;
        }
        self.entries.iter().position(|row| row.entry == target)
    }

    /// Indices of original source entries (`rank >= 0`), sorted ascending by `rank`.
    pub fn source_indices(&self) -> Vec<usize> {
        let mut indices: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(idx, row)| (row.rank >= 0).then_some(idx))
            .collect();
        indices.sort_by_key(|&idx| self.entries[idx].rank);
        indices
    }
}

/// Lightweight progress checkpoint keyed by queue occurrence UUID (`entry`),
/// matching Android's `queue-position` SharedPreferences.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedProgress {
    pub entry: String,
    pub position_ms: u64,
    pub repeat_mode: u8,
}

/// Exact match to `QueueCheckpoint.kt::canRestoreQueue`.
pub const fn can_restore_queue(
    connected: bool,
    count: usize,
    expected_gen: u64,
    current_gen: u64,
) -> bool {
    connected && count == 0 && expected_gen == current_gen
}

fn write_atomic_json<T: Serialize>(path: &Path, value: &T) -> DbResult<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let bytes = serde_json::to_vec_pretty(value)?;
    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(&bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| DbError::Io(e.error))?;
    Ok(())
}

/// Atomically writes `queue` to `path` via a temp file in the same directory + rename.
pub fn save_checkpoint(path: impl AsRef<Path>, queue: &SavedQueue) -> DbResult<()> {
    write_atomic_json(path.as_ref(), queue)
}

/// Loads `SavedQueue` from `path`, returning `Ok(None)` if no checkpoint exists yet.
pub fn load_checkpoint(path: impl AsRef<Path>) -> DbResult<Option<SavedQueue>> {
    let path = path.as_ref();
    if !path.exists() {
        return Ok(None);
    }
    let bytes = std::fs::read(path)?;
    let queue = serde_json::from_slice(&bytes)?;
    Ok(Some(queue))
}

/// Atomically writes lightweight playback progress keyed by occurrence UUID.
pub fn save_progress(path: impl AsRef<Path>, progress: &SavedProgress) -> DbResult<()> {
    let clamped = SavedProgress {
        entry: progress.entry.clone(),
        position_ms: progress.position_ms,
        repeat_mode: progress.repeat_mode.min(2),
    };
    write_atomic_json(path.as_ref(), &clamped)
}

/// Loads `SavedProgress` from `path`, returning `Ok(None)` if absent.
pub fn load_progress(path: impl AsRef<Path>) -> DbResult<Option<SavedProgress>> {
    let path = path.as_ref();
    if !path.exists() {
        return Ok(None);
    }
    let bytes = std::fs::read(path)?;
    let mut progress: SavedProgress = serde_json::from_slice(&bytes)?;
    progress.repeat_mode = progress.repeat_mode.min(2);
    Ok(Some(progress))
}
