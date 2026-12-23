import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
  ObsidianGlassInput,
} from "@/components/liquid-glass/ObsidianGlass";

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
  const [customPlaylistName, setCustomPlaylistName] = useState("");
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
        playlistName: customPlaylistName.trim() || null,
      });
      setLastResult(res);
      setSpotifyUrl("");
      setCustomPlaylistName("");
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
        playlistName: customPlaylistName.trim() || null,
      });
      setLastResult(res);
      setYoutubeUrl("");
      setCustomPlaylistName("");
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
      <section
        className="import-panel"
        aria-label="Import playlists"
        style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}
      >
        <div className="jadoo-header">
          <span className="eyebrow">PLAYLIST IMPORT</span>
        </div>

        <div className="auth-row">
          <ObsidianGlassInput
            size="sm"
            className="flex-1"
            aria-label="Optional custom playlist name"
            value={customPlaylistName}
            onValueChange={setCustomPlaylistName}
            placeholder="Optional custom playlist name (defaults to source title)"
            disabled={busy !== null}
          />
        </div>

        <div className="auth-row">
          <ObsidianGlassInput
            size="sm"
            className="flex-1"
            aria-label="Spotify playlist or album URL"
            value={spotifyUrl}
            onValueChange={setSpotifyUrl}
            placeholder="Spotify playlist or album URL / URI"
            disabled={busy !== null}
            spellCheck={false}
          />
          <ObsidianGlassButton
            onClick={() => void runSpotifyImport()}
            disabled={!spotifyUrl.trim() || busy !== null}
          >
            {busy === "spotify" ? "Importing…" : "Import Spotify"}
          </ObsidianGlassButton>
        </div>

        <div className="auth-row">
          <ObsidianGlassInput
            size="sm"
            className="flex-1"
            aria-label="YouTube Music playlist URL or ID"
            value={youtubeUrl}
            onValueChange={setYoutubeUrl}
            placeholder="YouTube Music playlist URL or ID (PL… / VL…)"
            disabled={busy !== null}
            spellCheck={false}
          />
          <ObsidianGlassButton
            onClick={() => void runYoutubeImport()}
            disabled={!youtubeUrl.trim() || busy !== null}
          >
            {busy === "youtube" ? "Importing…" : "Import YouTube"}
          </ObsidianGlassButton>
        </div>

        {error && <p className="auth-message err">{error}</p>}

        {lastResult && r && (
          <div className="import-summary">
            <div className="import-summary-title">{lastResult.playlistName}</div>
            <div className="import-badges">
              <span className="status-chip active">
                <span className="status-dot ok" />
                Imported {r.imported}/{r.source}
              </span>
              {r.alreadyExisting > 0 && (
                <span className="status-chip">Existing {r.alreadyExisting}</span>
              )}
              {r.unresolved > 0 && (
                <span className="status-chip warn">Unresolved {r.unresolved}</span>
              )}
              {r.unavailable > 0 && (
                <span className="status-chip warn">Unavailable {r.unavailable}</span>
              )}
              {r.failed > 0 && (
                <span className="status-chip err">Failed {r.failed}</span>
              )}
              {unaccounted > 0 && (
                <span className="status-chip">Unaccounted {unaccounted}</span>
              )}
            </div>
          </div>
        )}
      </section>
    </ObsidianGlassCard>
  );
}
