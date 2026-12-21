use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

use rusqlite::Connection;

use crate::{schema, DbError, DbResult};

/// Returns the default ObsidianMusic data directory (`%LOCALAPPDATA%\ObsidianMusic` on Windows).
pub fn default_data_dir() -> PathBuf {
    #[cfg(windows)]
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local_app_data).join("ObsidianMusic");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".local/share/ObsidianMusic");
    }
    std::env::temp_dir().join("ObsidianMusic")
}

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
    data_dir: PathBuf,
}

impl Database {
    pub fn open_default() -> DbResult<Self> {
        let dir = default_data_dir();
        Self::open(dir.join("obsidian.db"))
    }

    pub fn open(path: impl AsRef<Path>) -> DbResult<Self> {
        let path = path.as_ref();
        let data_dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(default_data_dir);
        std::fs::create_dir_all(&data_dir)?;
        let conn = Connection::open(path)?;
        schema::init_schema(&conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            data_dir,
        })
    }

    pub fn open_in_memory() -> DbResult<Self> {
        let conn = Connection::open_in_memory()?;
        schema::init_schema(&conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            data_dir: std::env::temp_dir().join("obsidian-db-memory"),
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn downloads_dir(&self) -> PathBuf {
        self.data_dir.join("downloads")
    }

    pub fn queue_checkpoint_path(&self) -> PathBuf {
        self.data_dir.join("playback-queue-v1.json")
    }

    pub fn queue_progress_path(&self) -> PathBuf {
        self.data_dir.join("queue-position-v1.json")
    }

    pub(crate) fn lock(&self) -> DbResult<MutexGuard<'_, Connection>> {
        self.conn.lock().map_err(|_| DbError::Poisoned)
    }
}
