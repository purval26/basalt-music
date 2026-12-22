import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type LocalAudioEntry = {
  path: string;
  title: string;
  artist: string;
  album: string;
  extension: string;
  fileSizeBytes: number;
  durationMs: number;
};

type Props = {
  onPlayLocalFile: (filePath: string) => void;
};

function formatBytes(bytes: number): string {
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function LocalLibraryPanel({ onPlayLocalFile }: Props) {
  const [folderPath, setFolderPath] = useState("");
  const [entries, setEntries] = useState<LocalAudioEntry[]>([]);
  const [scanning, setScanning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<LocalAudioEntry | null>(null);
  const [tagTitle, setTagTitle] = useState("");
  const [tagArtist, setTagArtist] = useState("");
  const [tagAlbum, setTagAlbum] = useState("");
  const [tagStatus, setTagStatus] = useState<string | null>(null);

  async function scanFolder() {
    if (!folderPath.trim() || scanning) return;
    setScanning(true);
    setError(null);
    try {
      const found = await invoke<LocalAudioEntry[]>("scan_local_music_folder", {
        folderPath: folderPath.trim(),
        maxFiles: 500,
      });
      setEntries(found);
    } catch (e) {
      setError(String(e));
    } finally {
      setScanning(false);
    }
  }

  function startEditTags(entry: LocalAudioEntry) {
    setEditing(entry);
    setTagTitle(entry.title);
    setTagArtist(entry.artist);
    setTagAlbum(entry.album);
    setTagStatus(null);
  }

  async function saveTags() {
    if (!editing) return;
    setTagStatus("Writing tags…");
    try {
      await invoke("write_audio_file_tags", {
        filePath: editing.path,
        title: tagTitle.trim(),
        artist: tagArtist.trim(),
        album: tagAlbum.trim() || null,
        year: null,
        trackNumber: null,
      });
      setEntries((prev) =>
        prev.map((e) =>
          e.path === editing.path
            ? { ...e, title: tagTitle.trim(), artist: tagArtist.trim(), album: tagAlbum.trim() }
            : e
        )
      );
      setTagStatus("Tags saved.");
      setEditing(null);
    } catch (e) {
      setTagStatus(`Failed: ${String(e)}`);
    }
  }

  return (
    <div className="local-library-panel">
      <div className="path-row">
        <input
          value={folderPath}
          onChange={(e) => setFolderPath(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") void scanFolder();
          }}
          placeholder="C:\Users\You\Music"
          spellCheck={false}
        />
        <button
          className="primary-button"
          onClick={() => void scanFolder()}
          disabled={!folderPath.trim() || scanning}
        >
          {scanning ? "Scanning…" : "Scan Folder"}
        </button>
      </div>
      {error && <p className="error-message">{error}</p>}
      {tagStatus && <p className="import-status">{tagStatus}</p>}

      {editing && (
        <div className="glass-card tag-editor-box">
          <strong>Edit Tags · {editing.extension.toUpperCase()}</strong>
          <div className="tag-editor-grid">
            <input value={tagTitle} onChange={(e) => setTagTitle(e.target.value)} placeholder="Title" />
            <input value={tagArtist} onChange={(e) => setTagArtist(e.target.value)} placeholder="Artist" />
            <input value={tagAlbum} onChange={(e) => setTagAlbum(e.target.value)} placeholder="Album" />
          </div>
          <div className="entity-detail-actions">
            <button className="primary-button" onClick={() => void saveTags()}>
              Save Tags
            </button>
            <button className="secondary-button" onClick={() => setEditing(null)}>
              Cancel
            </button>
          </div>
        </div>
      )}

      {entries.length === 0 ? (
        <p className="library-empty">
          Enter a local music folder path to recursively index FLAC, MP3, M4A, WAV, OGG, or Opus files.
        </p>
      ) : (
        <div className="library-list">
          {entries.map((entry) => (
            <div className="library-row library-row-actions" key={entry.path}>
              <button className="result-play" onClick={() => onPlayLocalFile(entry.path)}>
                <span>
                  <strong>{entry.title}</strong>
                  <small>
                    {entry.artist} · {entry.album} · {entry.extension.toUpperCase()} ·{" "}
                    {formatBytes(entry.fileSizeBytes)}
                  </small>
                </span>
                <span>PLAY →</span>
              </button>
              {(entry.extension === "flac" || entry.extension === "mp3") && (
                <button
                  className="result-queue"
                  title="Edit FLAC/MP3 metadata tags"
                  onClick={() => startEditTags(entry)}
                >
                  TAG
                </button>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
