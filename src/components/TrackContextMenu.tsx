import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { TrackArt } from "../TrackArt";
import { useGlassMode } from "./liquid-glass/ObsidianGlass";

export type ContextMenuTrack = {
  id: string;
  title: string;
  artist: string;
  album: string;
  duration_ms: number;
  source_kind: "addon" | "monochrome" | "jio_saavn" | "you_tube";
  provider_id: string;
  video_id: string | null;
  thumbnail_url?: string | null;
  item_type?: string | null;
  views?: number;
  album_id?: string | null;
  artist_id?: string | null;
};

export type TrackContextMenuState = {
  track: ContextMenuTrack;
  x: number;
  y: number;
};

type Props = {
  state: TrackContextMenuState | null;
  onClose: () => void;
  onPlayNow: (track: ContextMenuTrack) => void;
  onPlayNext: (track: ContextMenuTrack) => void;
  onAddToQueue: (track: ContextMenuTrack) => void;
  onAddToPlaylist: (track: ContextMenuTrack) => void;
  onStartRadio: (track: ContextMenuTrack) => void;
  onGoToArtist?: (track: ContextMenuTrack) => void;
  onGoToAlbum?: (track: ContextMenuTrack) => void;
  onToggleLike: (track: ContextMenuTrack) => void;
  onDownload: (track: ContextMenuTrack) => void;
};

export function TrackContextMenu({
  state,
  onClose,
  onPlayNow,
  onPlayNext,
  onAddToQueue,
  onAddToPlaylist,
  onStartRadio,
  onGoToArtist,
  onGoToAlbum,
  onToggleLike,
  onDownload,
}: Props) {
  const glassMode = useGlassMode();
  const menuRef = useRef<HTMLDivElement | null>(null);
  const [pos, setPos] = useState<{ left: number; top: number }>({ left: 0, top: 0 });

  useLayoutEffect(() => {
    if (!state) return;
    const margin = 12;
    const estW = menuRef.current?.offsetWidth || 248;
    const estH = menuRef.current?.offsetHeight || 360;
    const maxLeft = Math.max(margin, window.innerWidth - estW - margin);
    const maxTop = Math.max(margin, window.innerHeight - estH - margin);
    setPos({
      left: Math.min(Math.max(margin, state.x), maxLeft),
      top: Math.min(Math.max(margin, state.y), maxTop),
    });
  }, [state]);

  useEffect(() => {
    if (!state) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    const onPointerDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const onScroll = () => onClose();
    window.addEventListener("keydown", onKey);
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("scroll", onScroll, true);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [state, onClose]);

  if (!state) return null;
  const { track } = state;

  const run = (fn: () => void) => {
    onClose();
    fn();
  };

  return (
    <div
      ref={menuRef}
      className={`obs-ctx-menu obs-mode-${glassMode}`}
      role="menu"
      aria-label={`Actions for ${track.title}`}
      style={{ left: `${pos.left}px`, top: `${pos.top}px` }}
      onClick={(e) => e.stopPropagation()}
    >
      <div className="obs-ctx-header">
        <TrackArt
          src={track.thumbnail_url}
          videoId={track.video_id || track.provider_id}
          source={track.source_kind}
          title={track.title}
          className="obs-ctx-art"
        />
        <div className="obs-ctx-meta">
          <strong>{track.title}</strong>
          <small>{track.artist}</small>
        </div>
      </div>

      <div className="obs-ctx-sep" />

      <button type="button" role="menuitem" className="obs-ctx-item" onClick={() => run(() => onPlayNow(track))}>
        <span className="obs-ctx-ico">▶</span>
        <span>Play Now</span>
      </button>
      <button type="button" role="menuitem" className="obs-ctx-item" onClick={() => run(() => onPlayNext(track))}>
        <span className="obs-ctx-ico">⏭</span>
        <span>Play Next</span>
      </button>
      <button type="button" role="menuitem" className="obs-ctx-item" onClick={() => run(() => onAddToQueue(track))}>
        <span className="obs-ctx-ico">+</span>
        <span>Add to Queue</span>
      </button>
      <button type="button" role="menuitem" className="obs-ctx-item" onClick={() => run(() => onStartRadio(track))}>
        <span className="obs-ctx-ico">◎</span>
        <span>Start Radio</span>
      </button>

      <div className="obs-ctx-sep" />

      <button type="button" role="menuitem" className="obs-ctx-item" onClick={() => run(() => onAddToPlaylist(track))}>
        <span className="obs-ctx-ico">☰</span>
        <span>Add to Playlist…</span>
      </button>
      <button type="button" role="menuitem" className="obs-ctx-item" onClick={() => run(() => onToggleLike(track))}>
        <span className="obs-ctx-ico">♥</span>
        <span>Like / Unlike</span>
      </button>
      <button type="button" role="menuitem" className="obs-ctx-item" onClick={() => run(() => onDownload(track))}>
        <span className="obs-ctx-ico">↓</span>
        <span>Download Offline</span>
      </button>

      {(onGoToArtist && (track.artist_id || track.artist)) || (onGoToAlbum && track.album_id) ? (
        <>
          <div className="obs-ctx-sep" />
          {onGoToArtist && (track.artist_id || track.artist) && (
            <button type="button" role="menuitem" className="obs-ctx-item" onClick={() => run(() => onGoToArtist(track))}>
              <span className="obs-ctx-ico">◈</span>
              <span>Go to Artist</span>
            </button>
          )}
          {onGoToAlbum && track.album_id && (
            <button type="button" role="menuitem" className="obs-ctx-item" onClick={() => run(() => onGoToAlbum(track))}>
              <span className="obs-ctx-ico">◉</span>
              <span>Go to Album</span>
            </button>
          )}
        </>
      ) : null}
    </div>
  );
}
