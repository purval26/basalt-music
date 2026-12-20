use std::{io::Write, path::Path};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::{DbError, DbResult};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedQueueEntry {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub source_kind: String,
    #[serde(default)]
    pub provider_id: String,
    #[serde(default)]
    pub video_id: Option<String>,
}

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
    #[serde(default)]
    pub selected_row: usize,
    #[serde(default)]
    pub video_mode: bool,
    #[serde(default)]
    pub position_ms: u64,
}

impl Default for SavedQueue {
    fn default() -> Self {
        Self {
            queue_type: "none".to_owned(),
            source_id: None,
            shuffled: false,
            entries: Vec::new(),
            selected_row: 0,
            video_mode: false,
            position_ms: 0,
        }
    }
}

/// Atomically writes `queue` to `path` via a temp file in the same directory + rename.
pub fn save_checkpoint(path: impl AsRef<Path>, queue: &SavedQueue) -> DbResult<()> {
    let path = path.as_ref();
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let bytes = serde_json::to_vec_pretty(queue)?;
    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(&bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| DbError::Io(e.error))?;
    Ok(())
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
