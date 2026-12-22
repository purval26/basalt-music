import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ObsidianGlassButton, ObsidianGlassCard } from "@/components/liquid-glass/ObsidianGlass";

type ImportReconciliation = {
  source: number;
  processed: number;
  imported: number;
  alreadyExisting: number;
  unavailable: number;
  unresolved: number;
  failed: number;
  truncated: boolean;
  finalPlaylistCount: number | null;
  nonMusic: number;
};

type PlaylistImportResult = {
  playlistId: number;
  playlistName: string;
  reconciliation: ImportReconciliation;
};

type Props = {
  onImported: () => void;
};

export function ImportPanel({ onImported }: Props) {
  const [spotifyUrl, setSpotifyUrl] = useState("");
  const [youtubeUrl, setYoutubeUrl] = useState("");
  const [busy, setBusy] = useState<"spotify" | "youtube" | null>(null);
  const [lastResult, setLastResult] = useState<PlaylistImportResult | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function runSpotifyImport() {
    if (!spotifyUrl.trim() || busy) return;
    setBusy("spotify");
    setError(null);
    try {
      const res = await invoke<PlaylistImportResult>("import_spotify_playlist", {
        url: spotifyUrl.trim(),
        playlistName: null,
      });
      setLastResult(res);
      setSpotifyUrl("");
      onImported();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
    }
  }

  async function runYoutubeImport() {
    if (!youtubeUrl.trim() || busy) return;
    setBusy("youtube");
    setError(null);
    try {
      const res = await invoke<PlaylistImportResult>("import_youtube_playlist", {
        browseIdOrUrl: youtubeUrl.trim(),
        playlistName: null,
      });
      setLastResult(res);
      setYoutubeUrl("");
      onImported();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
    }
  }

  const r = lastResult?.reconciliation;
  const unaccounted = r
    ? r.processed -
      (r.imported + r.alreadyExisting + r.unavailable + r.unresolved + r.nonMusic + r.failed)
    : 0;

  return (
    <ObsidianGlassCard className="p-4">
      <section className="import-panel" aria-label="Import playlists" style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}>
        <div className="import-panel-title">Playlist import</div>
        <div className="path-row">
          <input
            value={spotifyUrl}
            onChange={(e) => setSpotifyUrl(e.target.value)}
            placeholder="Spotify playlist or album URL / URI"
            disabled={busy !== null}
          />
          <ObsidianGlassButton
            onClick={() => void runSpotifyImport()}
            disabled={!spotifyUrl.trim() || busy !== null}
          >
            {busy === "spotify" ? "Importing…" : "Import Spotify"}
          </ObsidianGlassButton>
        </div>
        <div className="path-row">
          <input
            value={youtubeUrl}
            onChange={(e) => setYoutubeUrl(e.target.value)}
            placeholder="YouTube Music playlist URL or ID (PL… / VL…)"
            disabled={busy !== null}
          />
          <ObsidianGlassButton
            onClick={() => void runYoutubeImport()}
            disabled={!youtubeUrl.trim() || busy !== null}
          >
            {busy === "youtube" ? "Importing…" : "Import YouTube"}
          </ObsidianGlassButton>
        </div>
        {error && <div className="import-status error">{error}</div>}
        {lastResult && r && (
          <div className="import-status">
            <strong>{lastResult.playlistName}</strong> · imported {r.imported}/{r.source} · existing{" "}
            {r.alreadyExisting} · unresolved {r.unresolved} · failed {r.failed} · unaccounted{" "}
            {unaccounted}
          </div>
        )}
      </section>
    </ObsidianGlassCard>
  );
}
