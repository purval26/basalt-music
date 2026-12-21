use rusqlite::Connection;

use crate::DbResult;

pub const SCHEMA_VERSION: u32 = 16;

pub const TABLE_NAMES: &[&str] = &[
    "history",
    "playlists",
    "playlist_tracks",
    "tracks",
    "playlist_track_cross_ref",
    "downloads",
    "search_history",
    "home_shelves",
    "home_tracks",
    "analysis_cache",
];

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS history (
    videoId TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    uploader TEXT NOT NULL,
    thumbnailUrl TEXT NOT NULL,
    timestampMs INTEGER NOT NULL,
    timestampStr TEXT NOT NULL,
    playCount INTEGER NOT NULL DEFAULT 1,
    lastSource TEXT NOT NULL DEFAULT 'home'
);

CREATE TABLE IF NOT EXISTS playlists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    isLikedSongs INTEGER NOT NULL DEFAULT 0,
    isDownloadFolder INTEGER NOT NULL DEFAULT 0,
    coverArtUrl TEXT,
    trackCount INTEGER NOT NULL DEFAULT 0,
    spotifyPlaylistId TEXT,
    syncState TEXT NOT NULL DEFAULT 'IDLE',
    syncProgress INTEGER NOT NULL DEFAULT 0,
    syncTotal INTEGER NOT NULL DEFAULT 0,
    lastPlayedTimestamp INTEGER NOT NULL DEFAULT 0,
    customCoverUri TEXT
);

CREATE TABLE IF NOT EXISTS playlist_tracks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    playlistId INTEGER NOT NULL,
    videoId TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    thumbnailUrl TEXT NOT NULL,
    timestamp INTEGER NOT NULL,
    occurrence INTEGER NOT NULL DEFAULT 0,
    sourcePosition INTEGER NOT NULL DEFAULT 2147483647,
    recordingLanguage TEXT,
    FOREIGN KEY(playlistId) REFERENCES playlists(id) ON DELETE CASCADE,
    UNIQUE(playlistId, videoId, occurrence)
);

CREATE INDEX IF NOT EXISTS idx_playlist_tracks_playlistId
    ON playlist_tracks(playlistId);

CREATE TABLE IF NOT EXISTS tracks (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    thumbnailUrl TEXT NOT NULL,
    spotifyTrackId TEXT UNIQUE,
    videoId TEXT
);

CREATE TABLE IF NOT EXISTS playlist_track_cross_ref (
    playlistId INTEGER NOT NULL,
    trackId TEXT NOT NULL,
    orderIndex INTEGER NOT NULL,
    PRIMARY KEY(playlistId, trackId),
    FOREIGN KEY(playlistId) REFERENCES playlists(id) ON DELETE CASCADE,
    FOREIGN KEY(trackId) REFERENCES tracks(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_playlist_track_cross_ref_playlistId
    ON playlist_track_cross_ref(playlistId);

CREATE INDEX IF NOT EXISTS idx_playlist_track_cross_ref_trackId
    ON playlist_track_cross_ref(trackId);

CREATE TABLE IF NOT EXISTS downloads (
    videoId TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    thumbnailUrl TEXT NOT NULL,
    localArtworkPath TEXT,
    localFilePath TEXT,
    progress REAL NOT NULL DEFAULT 0.0,
    status TEXT NOT NULL,
    addedAt INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS search_history (
    videoId TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    uploader TEXT NOT NULL,
    thumbnailUrl TEXT NOT NULL,
    timestampMs INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS home_shelves (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    subtitle TEXT NOT NULL DEFAULT '',
    displayOrder INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS home_tracks (
    videoId TEXT NOT NULL,
    shelfId TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    thumbnailUrl TEXT NOT NULL,
    durationSeconds INTEGER NOT NULL DEFAULT 0,
    isOfficial INTEGER NOT NULL DEFAULT 0,
    type TEXT NOT NULL DEFAULT 'song',
    browseId TEXT,
    displayOrder INTEGER NOT NULL,
    PRIMARY KEY(videoId, shelfId)
);

CREATE TABLE IF NOT EXISTS analysis_cache (
    trackId TEXT PRIMARY KEY,
    payload TEXT NOT NULL,
    updatedAt INTEGER NOT NULL
);
"#;

pub fn init_schema(conn: &Connection) -> DbResult<()> {
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
    conn.execute_batch(SCHEMA_SQL)?;
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    seed_liked_songs(conn)?;
    Ok(())
}

fn seed_liked_songs(conn: &Connection) -> DbResult<()> {
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM playlists WHERE isLikedSongs = 1",
        [],
        |row| row.get(0),
    )?;
    if exists == 0 {
        conn.execute(
            "INSERT INTO playlists (name, isLikedSongs) VALUES (?1, 1)",
            ["Liked Songs"],
        )?;
    }
    Ok(())
}
