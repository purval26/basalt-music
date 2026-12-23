use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{Database, DbResult};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackInput {
    pub video_id: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub thumbnail_url: String,
    #[serde(default)]
    pub source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub video_id: String,
    pub title: String,
    pub uploader: String,
    pub thumbnail_url: String,
    pub timestamp_ms: i64,
    pub timestamp_str: String,
    pub play_count: i64,
    pub last_source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SearchHistoryEntry {
    pub video_id: String,
    pub title: String,
    pub uploader: String,
    pub thumbnail_url: String,
    pub timestamp_ms: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub is_liked_songs: bool,
    pub is_download_folder: bool,
    pub cover_art_url: Option<String>,
    pub track_count: i64,
    pub spotify_playlist_id: Option<String>,
    pub sync_state: String,
    pub sync_progress: i64,
    pub sync_total: i64,
    pub last_played_timestamp: i64,
    pub custom_cover_uri: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlaylistTrack {
    pub id: i64,
    pub playlist_id: i64,
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub thumbnail_url: String,
    pub timestamp: i64,
    pub occurrence: i64,
    pub source_position: i64,
    pub recording_language: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DownloadStatus {
    Pending,
    Downloading,
    Completed,
    Failed,
}

impl DownloadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Downloading => "DOWNLOADING",
            Self::Completed => "COMPLETED",
            Self::Failed => "FAILED",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value.to_ascii_uppercase().as_str() {
            "DOWNLOADING" => Self::Downloading,
            "COMPLETED" => Self::Completed,
            "FAILED" => Self::Failed,
            _ => Self::Pending,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloadRecord {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub thumbnail_url: String,
    pub local_artwork_path: Option<String>,
    pub local_file_path: Option<String>,
    pub progress: f32,
    pub status: DownloadStatus,
    pub added_at: i64,
}

impl Database {
    pub fn save_track_analysis(&self, track_id: &str, payload: &str) -> DbResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO analysis_cache (trackId, payload, updatedAt) VALUES (?1, ?2, ?3) ON CONFLICT(trackId) DO UPDATE SET payload = excluded.payload, updatedAt = excluded.updatedAt",
            params![track_id, payload, now_ms()],
        )?;
        Ok(())
    }

    pub fn get_track_analysis(&self, track_id: &str) -> DbResult<Option<String>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT payload FROM analysis_cache WHERE trackId = ?1",
            [track_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(Into::into)
    }

    // --- History & Search History ---

    pub fn record_play(
        &self,
        video_id: &str,
        title: &str,
        uploader: &str,
        thumbnail_url: &str,
        last_source: &str,
    ) -> DbResult<()> {
        let ts = now_ms();
        let ts_str = ts.to_string();
        let source = if last_source.is_empty() {
            "home"
        } else {
            last_source
        };
        let conn = self.lock()?;
        conn.execute(
            r#"
            INSERT INTO history (videoId, title, uploader, thumbnailUrl, timestampMs, timestampStr, playCount, lastSource)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7)
            ON CONFLICT(videoId) DO UPDATE SET
                title = excluded.title,
                uploader = excluded.uploader,
                thumbnailUrl = CASE WHEN excluded.thumbnailUrl != '' THEN excluded.thumbnailUrl ELSE history.thumbnailUrl END,
                timestampMs = excluded.timestampMs,
                timestampStr = excluded.timestampStr,
                playCount = history.playCount + 1,
                lastSource = excluded.lastSource
            "#,
            params![video_id, title, uploader, thumbnail_url, ts, ts_str, source],
        )?;
        Ok(())
    }

    pub fn get_recent_history(&self, limit: usize) -> DbResult<Vec<HistoryEntry>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            r#"
            SELECT videoId, title, uploader, thumbnailUrl, timestampMs, timestampStr, playCount, lastSource
            FROM history
            ORDER BY timestampMs DESC
            LIMIT ?1
            "#,
        )?;
        let rows = stmt.query_map([limit as i64], |row| {
            Ok(HistoryEntry {
                video_id: row.get(0)?,
                title: row.get(1)?,
                uploader: row.get(2)?,
                thumbnail_url: row.get(3)?,
                timestamp_ms: row.get(4)?,
                timestamp_str: row.get(5)?,
                play_count: row.get(6)?,
                last_source: row.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn clear_history(&self) -> DbResult<usize> {
        let conn = self.lock()?;
        let deleted = conn.execute("DELETE FROM history", [])?;
        Ok(deleted)
    }

    pub fn add_search_history(
        &self,
        video_id: &str,
        title: &str,
        uploader: &str,
        thumbnail_url: &str,
    ) -> DbResult<()> {
        let ts = now_ms();
        let conn = self.lock()?;
        conn.execute(
            r#"
            INSERT INTO search_history (videoId, title, uploader, thumbnailUrl, timestampMs)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(videoId) DO UPDATE SET
                title = excluded.title,
                uploader = excluded.uploader,
                thumbnailUrl = excluded.thumbnailUrl,
                timestampMs = excluded.timestampMs
            "#,
            params![video_id, title, uploader, thumbnail_url, ts],
        )?;
        Ok(())
    }

    pub fn get_search_history(&self, limit: usize) -> DbResult<Vec<SearchHistoryEntry>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            r#"
            SELECT videoId, title, uploader, thumbnailUrl, timestampMs
            FROM search_history
            ORDER BY timestampMs DESC
            LIMIT ?1
            "#,
        )?;
        let rows = stmt.query_map([limit as i64], |row| {
            Ok(SearchHistoryEntry {
                video_id: row.get(0)?,
                title: row.get(1)?,
                uploader: row.get(2)?,
                thumbnail_url: row.get(3)?,
                timestamp_ms: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn remove_search_history(&self, video_id: &str) -> DbResult<bool> {
        let conn = self.lock()?;
        let removed = conn.execute(
            "DELETE FROM search_history WHERE videoId = ?1",
            [video_id],
        )?;
        Ok(removed > 0)
    }

    pub fn clear_search_history(&self) -> DbResult<usize> {
        let conn = self.lock()?;
        let deleted = conn.execute("DELETE FROM search_history", [])?;
        Ok(deleted)
    }

    // --- Playlists & Liked Songs ---

    pub fn create_playlist(&self, name: &str) -> DbResult<Playlist> {
        let conn = self.lock()?;
        conn.execute("INSERT INTO playlists (name) VALUES (?1)", [name.trim()])?;
        let id = conn.last_insert_rowid();
        drop(conn);
        self.get_playlist(id)?
            .ok_or_else(|| crate::DbError::NotFound(format!("playlist {id} missing after insert")))
    }

    pub fn rename_playlist(&self, playlist_id: i64, new_name: &str) -> DbResult<bool> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Ok(false);
        }
        let conn = self.lock()?;
        let duplicate: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM playlists WHERE LOWER(TRIM(name)) = LOWER(?1) AND id != ?2 AND isLikedSongs = 0 AND isDownloadFolder = 0)",
            rusqlite::params![trimmed, playlist_id],
            |row| row.get(0),
        )?;
        if duplicate {
            return Ok(false);
        }
        let updated = conn.execute(
            "UPDATE playlists SET name = ?1 WHERE id = ?2 AND isLikedSongs = 0 AND isDownloadFolder = 0",
            rusqlite::params![trimmed, playlist_id],
        )?;
        Ok(updated > 0)
    }

    pub fn update_playlist_details(
        &self,
        playlist_id: i64,
        new_name: &str,
        custom_cover_uri: Option<&str>,
        reset_cover: bool,
    ) -> DbResult<bool> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Ok(false);
        }
        let conn = self.lock()?;
        let duplicate: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM playlists WHERE LOWER(TRIM(name)) = LOWER(?1) AND id != ?2 AND isLikedSongs = 0 AND isDownloadFolder = 0)",
            params![trimmed, playlist_id],
            |row| row.get(0),
        )?;
        if duplicate {
            return Ok(false);
        }
        let updated = if reset_cover {
            conn.execute(
                "UPDATE playlists SET name = ?1, customCoverUri = NULL WHERE id = ?2 AND isLikedSongs = 0 AND isDownloadFolder = 0",
                params![trimmed, playlist_id],
            )?
        } else {
            let cover = custom_cover_uri
                .map(str::trim)
                .filter(|s| !s.is_empty());
            conn.execute(
                "UPDATE playlists SET name = ?1, customCoverUri = ?2 WHERE id = ?3 AND isLikedSongs = 0 AND isDownloadFolder = 0",
                params![trimmed, cover, playlist_id],
            )?
        };
        Ok(updated > 0)
    }

    pub fn touch_playlist_played(&self, playlist_id: i64) -> DbResult<()> {
        let ts = now_ms();
        let conn = self.lock()?;
        conn.execute(
            "UPDATE playlists SET lastPlayedTimestamp = ?1 WHERE id = ?2",
            params![ts, playlist_id],
        )?;
        Ok(())
    }

    pub fn delete_playlist(&self, playlist_id: i64) -> DbResult<bool> {
        let conn = self.lock()?;
        let deleted = conn.execute(
            "DELETE FROM playlists WHERE id = ?1 AND isLikedSongs = 0 AND isDownloadFolder = 0",
            [playlist_id],
        )?;
        Ok(deleted > 0)
    }

    pub fn get_playlist(&self, playlist_id: i64) -> DbResult<Option<Playlist>> {
        let conn = self.lock()?;
        let row = conn
            .query_row(
                r#"
                SELECT id, name, isLikedSongs, isDownloadFolder, coverArtUrl, trackCount,
                       spotifyPlaylistId, syncState, syncProgress, syncTotal,
                       lastPlayedTimestamp, customCoverUri
                FROM playlists
                WHERE id = ?1
                "#,
                [playlist_id],
                map_playlist,
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_playlists(&self) -> DbResult<Vec<Playlist>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            r#"
            SELECT id, name, isLikedSongs, isDownloadFolder, coverArtUrl, trackCount,
                   spotifyPlaylistId, syncState, syncProgress, syncTotal,
                   lastPlayedTimestamp, customCoverUri
            FROM playlists
            WHERE isDownloadFolder = 0
            ORDER BY isLikedSongs DESC, lastPlayedTimestamp DESC, id DESC
            "#,
        )?;
        let rows = stmt.query_map([], map_playlist)?;
        let mut playlists = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        for pl in &mut playlists {
            if pl.track_count > 0 && pl.cover_art_url.is_none() {
                if let Ok(Some(urls)) = fetch_playlist_cover_urls(&conn, pl.id) {
                    let _ = conn.execute(
                        "UPDATE playlists SET coverArtUrl = ?1 WHERE id = ?2",
                        params![&urls, pl.id],
                    );
                    pl.cover_art_url = Some(urls);
                }
            }
        }
        Ok(playlists)
    }

    pub fn add_track_to_playlist(&self, playlist_id: i64, track: &TrackInput) -> DbResult<()> {
        let ts = now_ms();
        let conn = self.lock()?;
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            r#"
            INSERT INTO tracks (id, title, artist, thumbnailUrl, videoId)
            VALUES (?1, ?2, ?3, ?4, ?1)
            ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                artist = excluded.artist,
                thumbnailUrl = excluded.thumbnailUrl
            "#,
            params![track.video_id, track.title, track.artist, track.thumbnail_url],
        )?;
        tx.execute(
            r#"
            INSERT OR IGNORE INTO playlist_tracks (playlistId, videoId, title, artist, thumbnailUrl, timestamp, occurrence)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)
            "#,
            params![
                playlist_id,
                track.video_id,
                track.title,
                track.artist,
                track.thumbnail_url,
                ts
            ],
        )?;
        let order_index: i64 = tx.query_row(
            "SELECT COALESCE(MAX(orderIndex), -1) + 1 FROM playlist_track_cross_ref WHERE playlistId = ?1",
            [playlist_id],
            |row| row.get(0),
        )?;
        tx.execute(
            r#"
            INSERT OR IGNORE INTO playlist_track_cross_ref (playlistId, trackId, orderIndex)
            VALUES (?1, ?2, ?3)
            "#,
            params![playlist_id, track.video_id, order_index],
        )?;
        refresh_playlist_track_count(&tx, playlist_id)?;
        tx.commit()?;
        Ok(())
    }

    pub fn remove_track_from_playlist(&self, playlist_id: i64, video_id: &str) -> DbResult<bool> {
        let conn = self.lock()?;
        let removed = conn.execute(
            "DELETE FROM playlist_tracks WHERE playlistId = ?1 AND videoId = ?2",
            params![playlist_id, video_id],
        )?;
        conn.execute(
            "DELETE FROM playlist_track_cross_ref WHERE playlistId = ?1 AND trackId = ?2",
            params![playlist_id, video_id],
        )?;
        refresh_playlist_track_count(&conn, playlist_id)?;
        Ok(removed > 0)
    }

    pub fn get_playlist_tracks(&self, playlist_id: i64) -> DbResult<Vec<PlaylistTrack>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            r#"
            SELECT id, playlistId, videoId, title, artist, thumbnailUrl, timestamp,
                   occurrence, sourcePosition, recordingLanguage
            FROM playlist_tracks
            WHERE playlistId = ?1
            ORDER BY sourcePosition ASC, timestamp ASC, id ASC
            "#,
        )?;
        let rows = stmt.query_map([playlist_id], |row| {
            Ok(PlaylistTrack {
                id: row.get(0)?,
                playlist_id: row.get(1)?,
                video_id: row.get(2)?,
                title: row.get(3)?,
                artist: row.get(4)?,
                thumbnail_url: row.get(5)?,
                timestamp: row.get(6)?,
                occurrence: row.get(7)?,
                source_position: row.get(8)?,
                recording_language: row.get(9)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Toggles a track inside the default 'Liked Songs' playlist. Returns `true` if now liked.
    pub fn toggle_liked_song(&self, track: &TrackInput) -> DbResult<bool> {
        let liked_id: i64 = {
            let conn = self.lock()?;
            conn.query_row(
                "SELECT id FROM playlists WHERE isLikedSongs = 1 ORDER BY id ASC LIMIT 1",
                [],
                |row| row.get(0),
            )?
        };
        let already_liked: bool = {
            let conn = self.lock()?;
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM playlist_tracks WHERE playlistId = ?1 AND videoId = ?2",
                params![liked_id, track.video_id],
                |row| row.get(0),
            )?;
            count > 0
        };
        if already_liked {
            self.remove_track_from_playlist(liked_id, &track.video_id)?;
            Ok(false)
        } else {
            self.add_track_to_playlist(liked_id, track)?;
            Ok(true)
        }
    }

    // --- Downloads ---

    pub fn reset_interrupted_downloads(&self) -> DbResult<usize> {
        let conn = self.lock()?;
        let updated = conn.execute(
            "UPDATE downloads SET status = 'FAILED', progress = 0.0 WHERE status IN ('PENDING', 'DOWNLOADING')",
            [],
        )?;
        Ok(updated)
    }

    pub fn upsert_download(
        &self,
        video_id: &str,
        title: &str,
        artist: &str,
        thumbnail_url: &str,
        local_file_path: Option<&str>,
        progress: f32,
        status: DownloadStatus,
    ) -> DbResult<()> {
        let added_at = now_ms();
        let clear_path = status == DownloadStatus::Pending && local_file_path.is_none();
        let conn = self.lock()?;
        conn.execute(
            r#"
            INSERT INTO downloads (videoId, title, artist, thumbnailUrl, localFilePath, progress, status, addedAt)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(videoId) DO UPDATE SET
                title = excluded.title,
                artist = excluded.artist,
                thumbnailUrl = excluded.thumbnailUrl,
                localFilePath = CASE WHEN ?9 THEN NULL ELSE COALESCE(excluded.localFilePath, downloads.localFilePath) END,
                progress = excluded.progress,
                status = excluded.status
            "#,
            params![
                video_id,
                title,
                artist,
                thumbnail_url,
                local_file_path,
                progress.clamp(0.0, 1.0),
                status.as_str(),
                added_at,
                clear_path
            ],
        )?;
        Ok(())
    }

    pub fn update_download_progress(
        &self,
        video_id: &str,
        progress: f32,
        status: DownloadStatus,
        local_file_path: Option<&str>,
    ) -> DbResult<()> {
        let conn = self.lock()?;
        conn.execute(
            r#"
            UPDATE downloads
            SET progress = ?2,
                status = ?3,
                localFilePath = COALESCE(?4, localFilePath)
            WHERE videoId = ?1
            "#,
            params![
                video_id,
                progress.clamp(0.0, 1.0),
                status.as_str(),
                local_file_path
            ],
        )?;
        Ok(())
    }

    pub fn set_download_artwork(&self, video_id: &str, local_artwork_path: &str) -> DbResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE downloads SET localArtworkPath = ?2 WHERE videoId = ?1",
            params![video_id, local_artwork_path],
        )?;
        Ok(())
    }

    pub fn get_last_source(&self, video_id: &str) -> DbResult<Option<String>> {
        let conn = self.lock()?;
        let source = conn
            .query_row(
                "SELECT lastSource FROM history WHERE videoId = ?1",
                [video_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(source)
    }

    pub fn get_last_sources(
        &self,
        video_ids: &[String],
    ) -> DbResult<std::collections::HashMap<String, String>> {
        let mut out = std::collections::HashMap::new();
        if video_ids.is_empty() {
            return Ok(out);
        }
        let conn = self.lock()?;
        let placeholders = std::iter::repeat_n("?", video_ids.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT videoId, lastSource FROM history WHERE videoId IN ({placeholders})"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(video_ids.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (id, source) = row?;
            out.insert(id, source);
        }
        Ok(out)
    }

    pub fn get_completed_download(&self, video_id: &str) -> DbResult<Option<DownloadRecord>> {
        let conn = self.lock()?;
        let row = conn
            .query_row(
                r#"
                SELECT videoId, title, artist, thumbnailUrl, localArtworkPath, localFilePath,
                       progress, status, addedAt
                FROM downloads
                WHERE videoId = ?1 AND status = 'COMPLETED' AND localFilePath IS NOT NULL
                "#,
                [video_id],
                map_download,
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_downloads(&self) -> DbResult<Vec<DownloadRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            r#"
            SELECT videoId, title, artist, thumbnailUrl, localArtworkPath, localFilePath,
                   progress, status, addedAt
            FROM downloads
            ORDER BY addedAt DESC
            "#,
        )?;
        let rows = stmt.query_map([], map_download)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn delete_download(&self, video_id: &str) -> DbResult<Option<String>> {
        let (local_path, _) = self.delete_download_paths(video_id)?;
        Ok(local_path)
    }

    pub fn delete_download_paths(
        &self,
        video_id: &str,
    ) -> DbResult<(Option<String>, Option<String>)> {
        let conn = self.lock()?;
        let paths: Option<(Option<String>, Option<String>)> = conn
            .query_row(
                "SELECT localFilePath, localArtworkPath FROM downloads WHERE videoId = ?1",
                [video_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        conn.execute("DELETE FROM downloads WHERE videoId = ?1", [video_id])?;
        Ok(paths.unwrap_or((None, None)))
    }
}

fn map_playlist(row: &rusqlite::Row<'_>) -> rusqlite::Result<Playlist> {
    let is_liked: i64 = row.get(2)?;
    let is_download: i64 = row.get(3)?;
    Ok(Playlist {
        id: row.get(0)?,
        name: row.get(1)?,
        is_liked_songs: is_liked != 0,
        is_download_folder: is_download != 0,
        cover_art_url: row.get(4)?,
        track_count: row.get(5)?,
        spotify_playlist_id: row.get(6)?,
        sync_state: row.get(7)?,
        sync_progress: row.get(8)?,
        sync_total: row.get(9)?,
        last_played_timestamp: row.get(10)?,
        custom_cover_uri: row.get(11)?,
    })
}

fn map_download(row: &rusqlite::Row<'_>) -> rusqlite::Result<DownloadRecord> {
    let status: String = row.get(7)?;
    Ok(DownloadRecord {
        video_id: row.get(0)?,
        title: row.get(1)?,
        artist: row.get(2)?,
        thumbnail_url: row.get(3)?,
        local_artwork_path: row.get(4)?,
        local_file_path: row.get(5)?,
        progress: row.get(6)?,
        status: DownloadStatus::from_db(&status),
        added_at: row.get(8)?,
    })
}

fn fetch_playlist_cover_urls(conn: &rusqlite::Connection, playlist_id: i64) -> DbResult<Option<String>> {
    let mut stmt = conn.prepare(
        r#"
        SELECT thumbnailUrl
        FROM playlist_tracks
        WHERE playlistId = ?1 AND thumbnailUrl != ''
        ORDER BY sourcePosition ASC, timestamp ASC, id ASC
        "#,
    )?;
    let mut unique = Vec::new();
    let rows = stmt.query_map([playlist_id], |row| row.get::<_, String>(0))?;
    for url in rows.flatten() {
        let trimmed = url.trim();
        if !trimmed.is_empty() && !unique.iter().any(|u: &String| u == trimmed) {
            unique.push(trimmed.to_owned());
            if unique.len() >= 4 {
                break;
            }
        }
    }
    if unique.is_empty() {
        Ok(None)
    } else {
        Ok(Some(unique.join(",")))
    }
}

fn refresh_playlist_track_count(conn: &rusqlite::Connection, playlist_id: i64) -> DbResult<()> {
    let cover_art_url = fetch_playlist_cover_urls(conn, playlist_id)?;
    conn.execute(
        r#"
        UPDATE playlists
        SET trackCount = (SELECT COUNT(*) FROM playlist_tracks WHERE playlistId = ?1),
            coverArtUrl = ?2
        WHERE id = ?1
        "#,
        params![playlist_id, cover_art_url],
    )?;
    Ok(())
}
