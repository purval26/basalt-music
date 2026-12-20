pub mod checkpoint;
pub mod db;
pub mod repo;
pub mod schema;

pub use checkpoint::{load_checkpoint, save_checkpoint, SavedQueue, SavedQueueEntry};
pub use db::{default_data_dir, Database};
pub use repo::{
    DownloadRecord, DownloadStatus, HistoryEntry, Playlist, PlaylistTrack, SearchHistoryEntry,
    TrackInput,
};
pub use schema::{SCHEMA_VERSION, TABLE_NAMES};

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("database lock poisoned")]
    Poisoned,
    #[error("not found: {0}")]
    NotFound(String),
}

pub type DbResult<T> = Result<T, DbError>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn initializes_all_nine_tables_and_seeds_liked_songs() {
        let db = Database::open_in_memory().expect("open in-memory db");
        let conn = db.lock().expect("lock db");
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
            .expect("query tables");
        let tables: HashSet<String> = stmt
            .query_map([], |row| row.get(0))
            .expect("map rows")
            .collect::<rusqlite::Result<_>>()
            .expect("collect table names");
        for expected in TABLE_NAMES {
            assert!(tables.contains(*expected), "missing table: {expected}");
        }
        assert_eq!(tables.len(), 9);
        let version: u32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("read user_version");
        assert_eq!(version, SCHEMA_VERSION);
        drop(stmt);
        drop(conn);

        let playlists = db.list_playlists().expect("list playlists");
        assert_eq!(playlists.len(), 1);
        assert!(playlists[0].is_liked_songs);
        assert_eq!(playlists[0].name, "Liked Songs");
    }

    #[test]
    fn deleting_playlist_cascades_playlist_tracks() {
        let db = Database::open_in_memory().expect("open db");
        let playlist = db.create_playlist("Road Trip").expect("create playlist");
        let track = TrackInput {
            video_id: "vid12345678".into(),
            title: "Track One".into(),
            artist: "Artist A".into(),
            thumbnail_url: String::new(),
            source: "youtube".into(),
        };
        db.add_track_to_playlist(playlist.id, &track)
            .expect("add track");
        assert_eq!(db.get_playlist_tracks(playlist.id).unwrap().len(), 1);

        assert!(db.delete_playlist(playlist.id).expect("delete playlist"));
        let remaining: i64 = db
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM playlist_tracks WHERE playlistId = ?1",
                [playlist.id],
                |row| row.get(0),
            )
            .expect("count remaining");
        assert_eq!(remaining, 0);
        let remaining_xref: i64 = db
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM playlist_track_cross_ref WHERE playlistId = ?1",
                [playlist.id],
                |row| row.get(0),
            )
            .expect("count remaining xref");
        assert_eq!(remaining_xref, 0);
    }

    #[test]
    fn record_play_increments_play_count_and_updates_recent() {
        let db = Database::open_in_memory().expect("open db");
        db.record_play("abc", "Song A", "Artist A", "", "youtube")
            .unwrap();
        db.record_play("abc", "Song A", "Artist A", "", "youtube")
            .unwrap();
        db.record_play("abc", "Song A", "Artist A", "", "monochrome")
            .unwrap();
        let history = db.get_recent_history(10).expect("get history");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].video_id, "abc");
        assert_eq!(history[0].play_count, 3);
        assert_eq!(history[0].last_source, "monochrome");
    }

    #[test]
    fn atomic_queue_checkpoint_round_trips() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("playback-queue-v1.json");
        let saved = SavedQueue {
            queue_type: "search".into(),
            source_id: Some("karan aujla".into()),
            shuffled: true,
            entries: vec![SavedQueueEntry {
                id: "Brtv3u22m2I".into(),
                title: "Straight Up".into(),
                artist: "Karan Aujla".into(),
                source_kind: "you_tube".into(),
                provider_id: "Brtv3u22m2I".into(),
                video_id: Some("Brtv3u22m2I".into()),
            }],
            selected_row: 0,
            video_mode: false,
            position_ms: 42_500,
        };
        save_checkpoint(&path, &saved).expect("save checkpoint");
        let loaded = load_checkpoint(&path)
            .expect("load checkpoint")
            .expect("checkpoint should exist");
        assert_eq!(loaded, saved);
    }

    #[test]
    fn toggle_liked_song_and_downloads_crud() {
        let db = Database::open_in_memory().expect("open db");
        let track = TrackInput {
            video_id: "dl_vid_1".into(),
            title: "Offline Track".into(),
            artist: "Artist B".into(),
            thumbnail_url: String::new(),
            source: "youtube".into(),
        };
        assert!(db.toggle_liked_song(&track).unwrap());
        let liked = db.list_playlists().unwrap()[0].id;
        assert_eq!(db.get_playlist_tracks(liked).unwrap().len(), 1);
        assert!(!db.toggle_liked_song(&track).unwrap());
        assert_eq!(db.get_playlist_tracks(liked).unwrap().len(), 0);

        db.upsert_download(
            &track.video_id,
            &track.title,
            &track.artist,
            "",
            None,
            0.0,
            DownloadStatus::Pending,
        )
        .unwrap();
        db.update_download_progress(
            &track.video_id,
            1.0,
            DownloadStatus::Completed,
            Some("C:\\Music\\dl_vid_1.m4a"),
        )
        .unwrap();
        let done = db
            .get_completed_download(&track.video_id)
            .unwrap()
            .expect("completed download");
        assert_eq!(done.status, DownloadStatus::Completed);
        assert_eq!(
            done.local_file_path.as_deref(),
            Some("C:\\Music\\dl_vid_1.m4a")
        );
        let removed_path = db.delete_download(&track.video_id).unwrap();
        assert_eq!(removed_path.as_deref(), Some("C:\\Music\\dl_vid_1.m4a"));
        assert!(db.list_downloads().unwrap().is_empty());
    }
}
