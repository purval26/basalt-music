pub mod checkpoint;
pub mod db;
pub mod normalizer;
pub mod queue;
pub mod queue_manager;
pub mod recommendation;
pub mod repo;
pub mod schema;

pub use checkpoint::{
    can_restore_queue, load_checkpoint, load_progress, sanitize_art_url, save_checkpoint,
    save_progress, SavedProgress, SavedQueue, SavedQueueEntry,
};
pub use db::{default_data_dir, Database};
pub use normalizer::{
    create_track_key, format_views, is_metadata_noise_token, normalize_artist, normalize_title,
    parse_subtitle_artist_and_views,
};
pub use queue::{generate_entry_id, QueueContext, QueueSession, QueueSourceType};
pub use queue_manager::{ListeningOutcome, PreviousAction, QueueManager, RepeatMode};
pub use recommendation::{RecommendationProfile, RecommendationTrack};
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
    fn removes_one_search_history_item() {
        let db = Database::open_in_memory().expect("open db");
        db.add_search_history("one", "First", "Artist", "").unwrap();
        db.add_search_history("two", "Second", "Artist", "").unwrap();
        assert!(db.remove_search_history("one").unwrap());
        assert!(!db.remove_search_history("one").unwrap());
        let remaining = db.get_search_history(10).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].video_id, "two");
    }

    #[test]
    fn atomic_queue_checkpoint_round_trips() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("playback-queue-v1.json");
        let progress_path = dir.path().join("queue-position.json");
        let saved = SavedQueue {
            queue_type: QueueSourceType::Search.as_str().into(),
            source_id: Some("karan aujla".into()),
            shuffled: true,
            entries: vec![
                SavedQueueEntry {
                    entry: "entry-1".into(),
                    id: "Brtv3u22m2I".into(),
                    title: "Straight Up".into(),
                    artist: "Karan Aujla".into(),
                    art: sanitize_art_url("https://i.ytimg.com/vi/Brtv3u22m2I/hqdefault.jpg?sqp=abc#frag"),
                    rank: 1,
                    video: false,
                    downloaded: false,
                    manual: false,
                    album: Some("Aujla Szn".into()),
                    language: Some("pa".into()),
                    duration_seconds: 215,
                    album_id: Some("alb-1".into()),
                    artist_id: Some("art-1".into()),
                    source_kind: "you_tube".into(),
                    provider_id: "Brtv3u22m2I".into(),
                    video_id: Some("Brtv3u22m2I".into()),
                },
                SavedQueueEntry {
                    entry: "entry-manual".into(),
                    id: "manual12345".into(),
                    title: "Queued Next".into(),
                    artist: "Artist".into(),
                    art: String::new(),
                    rank: -1,
                    video: false,
                    downloaded: true,
                    manual: true,
                    album: None,
                    language: None,
                    duration_seconds: 180,
                    album_id: None,
                    artist_id: None,
                    source_kind: "addon".into(),
                    provider_id: "manual12345".into(),
                    video_id: Some("manual12345".into()),
                },
                SavedQueueEntry {
                    entry: "entry-0".into(),
                    id: "first123456".into(),
                    title: "First".into(),
                    artist: "Artist".into(),
                    art: String::new(),
                    rank: 0,
                    video: false,
                    downloaded: false,
                    manual: false,
                    album: None,
                    language: None,
                    duration_seconds: 200,
                    album_id: None,
                    artist_id: None,
                    source_kind: "monochrome".into(),
                    provider_id: "first123456".into(),
                    video_id: None,
                },
            ],
            selected_row: true,
            video_mode: false,
            current_entry: Some("entry-1".into()),
            position_ms: 42_500,
            repeat_mode: 1,
        };
        save_checkpoint(&path, &saved).expect("save checkpoint");
        let loaded = load_checkpoint(&path)
            .expect("load checkpoint")
            .expect("checkpoint should exist");
        assert_eq!(loaded, saved);
        assert_eq!(
            loaded.entries[0].art,
            "https://i.ytimg.com/vi/Brtv3u22m2I/hqdefault.jpg"
        );
        assert_eq!(loaded.index_of_entry(Some("entry-1")), Some(0));
        assert_eq!(loaded.index_of_entry(Some("missing")), None);
        assert_eq!(loaded.source_indices(), vec![2, 0]);
        assert!(can_restore_queue(true, 0, 5, 5));
        assert!(!can_restore_queue(true, 1, 5, 5));
        assert!(!can_restore_queue(true, 0, 5, 6));

        // Duplicate entry IDs invalidate index_of_entry just like Kotlin.
        let mut dup = loaded.clone();
        dup.entries[1].entry = "entry-1".into();
        assert_eq!(dup.index_of_entry(Some("entry-1")), None);

        // Legacy JSON with integer selectedRow and snake_case source_kind still loads.
        let legacy_path = dir.path().join("legacy-queue.json");
        std::fs::write(
            &legacy_path,
            r#"{"type":"remote","shuffled":false,"entries":[{"id":"x:1","title":"Legacy","source_kind":"monochrome"}],"selectedRow":0,"videoMode":false,"positionMs":1234}"#,
        )
        .unwrap();
        let legacy = load_checkpoint(&legacy_path).unwrap().unwrap();
        assert!(!legacy.selected_row);
        assert_eq!(legacy.position_ms, 1234);
        assert!(!legacy.entries[0].entry.is_empty());
        assert_eq!(legacy.entries[0].rank, -1);

        // Lightweight atomic progress round-trip clamps repeat_mode to 0..=2.
        save_progress(
            &progress_path,
            &SavedProgress {
                entry: "entry-1".into(),
                position_ms: 99_000,
                repeat_mode: 9,
            },
        )
        .unwrap();
        let prog = load_progress(&progress_path).unwrap().unwrap();
        assert_eq!(prog.entry, "entry-1");
        assert_eq!(prog.position_ms, 99_000);
        assert_eq!(prog.repeat_mode, 2);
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
