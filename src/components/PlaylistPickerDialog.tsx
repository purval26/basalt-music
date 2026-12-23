import { useEffect, useState } from "react";
import {
  ObsidianGlassButton,
  ObsidianGlassDialog,
  ObsidianGlassDialogClose,
  ObsidianGlassDialogContent,
  ObsidianGlassDialogTitle,
  ObsidianGlassInput,
} from "./liquid-glass/ObsidianGlass";
import { TrackArt } from "../TrackArt";
import { IconHeart, IconMusicNote } from "../Icons";

export type PickerPlaylist = {
  id: number;
  name: string;
  is_liked_songs: boolean;
  track_count: number;
};

export type PickerTrack = {
  id: string;
  title: string;
  artist: string;
  album?: string;
  source_kind: "addon" | "monochrome" | "jio_saavn" | "you_tube";
  provider_id: string;
  video_id: string | null;
  thumbnail_url?: string | null;
};

type Props = {
  track: PickerTrack | null;
  playlists: PickerPlaylist[];
  onClose: () => void;
  onAddToPlaylist: (playlistId: number, track: PickerTrack) => Promise<void>;
  onCreateAndAdd: (name: string, track: PickerTrack) => Promise<void>;
};

export function PlaylistPickerDialog({
  track,
  playlists,
  onClose,
  onAddToPlaylist,
  onCreateAndAdd,
}: Props) {
  const [newName, setNewName] = useState("");
  const [busyId, setBusyId] = useState<number | "create" | null>(null);
  const [addedIds, setAddedIds] = useState<Set<number>>(new Set());
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setNewName("");
    setBusyId(null);
    setAddedIds(new Set());
    setError(null);
  }, [track]);

  const handlePick = async (playlistId: number) => {
    if (!track) return;
    setBusyId(playlistId);
    setError(null);
    try {
      await onAddToPlaylist(playlistId, track);
      setAddedIds((prev) => new Set(prev).add(playlistId));
    } catch (err) {
      setError(String(err));
    } finally {
      setBusyId(null);
    }
  };

  const handleCreate = async () => {
    if (!track) return;
    const trimmed = newName.trim();
    if (!trimmed) return;
    setBusyId("create");
    setError(null);
    try {
      await onCreateAndAdd(trimmed, track);
      setNewName("");
      onClose();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusyId(null);
    }
  };

  return (
    <ObsidianGlassDialog
      open={Boolean(track)}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      {track && (
        <ObsidianGlassDialogContent className="obs-picker-dialog max-w-[440px]">
          <div className="obs-picker-header">
            <div className="obs-picker-track">
              <TrackArt
                src={track.thumbnail_url}
                videoId={track.video_id || track.provider_id}
                source={track.source_kind}
                title={track.title}
                className="obs-picker-art"
              />
              <div className="obs-picker-meta">
                <span className="obs-picker-eyebrow">ADD TO PLAYLIST</span>
                <ObsidianGlassDialogTitle className="!text-[15px] !leading-tight truncate">
                  {track.title}
                </ObsidianGlassDialogTitle>
                <small>{track.artist}</small>
              </div>
            </div>
            <ObsidianGlassDialogClose aria-label="Close playlist picker" />
          </div>

          <div className="obs-picker-create">
            <ObsidianGlassInput
              size="sm"
              className="flex-1"
              aria-label="New playlist name"
              value={newName}
              onValueChange={setNewName}
              onKeyDown={(e) => {
                if (e.key === "Enter") void handleCreate();
              }}
              placeholder="Create new playlist…"
            />
            <ObsidianGlassButton
              size="sm"
              variant="tinted"
              active={Boolean(newName.trim())}
              onClick={() => void handleCreate()}
              disabled={!newName.trim() || busyId === "create"}
            >
              {busyId === "create" ? "Creating…" : "Create & Add"}
            </ObsidianGlassButton>
          </div>

          {error && <div className="obs-picker-error">{error}</div>}

          <div className="obs-picker-list">
            {playlists.length === 0 ? (
              <p className="obs-picker-empty">No playlists yet. Create one above.</p>
            ) : (
              playlists.map((pl) => {
                const isAdded = addedIds.has(pl.id);
                const isBusy = busyId === pl.id;
                return (
                  <button
                    key={pl.id}
                    type="button"
                    className={`obs-picker-row${isAdded ? " is-added" : ""}`}
                    disabled={isBusy}
                    onClick={() => void handlePick(pl.id)}
                  >
                    <span className="obs-picker-row-icon" aria-hidden="true">
                      {pl.is_liked_songs ? (
                        <IconHeart filled size={15} />
                      ) : (
                        <IconMusicNote size={15} />
                      )}
                    </span>
                    <span className="obs-picker-row-text">
                      <strong>{pl.name}</strong>
                      <small>
                        {pl.track_count} {pl.track_count === 1 ? "track" : "tracks"}
                      </small>
                    </span>
                    <span className="obs-picker-row-status">
                      {isBusy ? "Adding…" : isAdded ? "Added" : "+ Add"}
                    </span>
                  </button>
                );
              })
            )}
          </div>
        </ObsidianGlassDialogContent>
      )}
    </ObsidianGlassDialog>
  );
}
