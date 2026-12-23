import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
  ObsidianGlassInput,
} from "@/components/liquid-glass/ObsidianGlass";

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
        <ObsidianGlassInput
          size="sm"
          className="flex-1"
          aria-label="Local music folder path"
          value={folderPath}
          onValueChange={setFolderPath}
          onKeyDown={(e) => {
            if (e.key === "Enter") void scanFolder();
          }}
          placeholder="C:\Users\You\Music"
          spellCheck={false}
        />
        <ObsidianGlassButton
          size="sm"
          onClick={() => void scanFolder()}
          disabled={!folderPath.trim() || scanning}
        >
          {scanning ? "Scanning…" : "Scan Folder"}
        </ObsidianGlassButton>
      </div>
      {error && <p className="error-message">{error}</p>}
      {tagStatus && <p className="import-status">{tagStatus}</p>}

      {editing && (
        <ObsidianGlassCard className="p-4">
          <div className="tag-editor-box" style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}>
            <strong>Edit Tags · {editing.extension.toUpperCase()}</strong>
            <div className="tag-editor-grid">
              <ObsidianGlassInput
                size="sm"
                aria-label="Track title"
                value={tagTitle}
                onValueChange={setTagTitle}
                placeholder="Title"
              />
              <ObsidianGlassInput
                size="sm"
                aria-label="Track artist"
                value={tagArtist}
                onValueChange={setTagArtist}
                placeholder="Artist"
              />
              <ObsidianGlassInput
                size="sm"
                aria-label="Track album"
                value={tagAlbum}
                onValueChange={setTagAlbum}
                placeholder="Album"
              />
            </div>
            <div className="entity-detail-actions">
              <ObsidianGlassButton size="sm" variant="tinted" active onClick={() => void saveTags()}>
                Save Tags
              </ObsidianGlassButton>
              <ObsidianGlassButton size="sm" onClick={() => setEditing(null)}>
                Cancel
              </ObsidianGlassButton>
            </div>
          </div>
        </ObsidianGlassCard>
      )}

      {entries.length === 0 ? (
        <p className="library-empty">
          Enter a local music folder path to recursively index FLAC, MP3, M4A, WAV, OGG, or Opus files.
        </p>
      ) : (
        <div className="obs-track-list">
          {entries.map((entry) => (
            <div className="obs-track-row" key={entry.path}>
              <button
                type="button"
                className="obs-track-row-main"
                onClick={() => onPlayLocalFile(entry.path)}
              >
                <span className="obs-track-row-text">
                  <strong>{entry.title}</strong>
                  <small>
                    {entry.artist} · {entry.album} · {entry.extension.toUpperCase()} ·{" "}
                    {formatBytes(entry.fileSizeBytes)}
                  </small>
                </span>
              </button>
              {(entry.extension === "flac" || entry.extension === "mp3") && (
                <div className="obs-track-row-actions">
                  <ObsidianGlassButton
                    size="sm"
                    title="Edit FLAC/MP3 metadata tags"
                    onClick={() => startEditTags(entry)}
                  >
                    Tags
                  </ObsidianGlassButton>
                </div>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
