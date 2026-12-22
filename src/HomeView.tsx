import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { TrackArt } from "./TrackArt";

type HistoryTrack = {
  video_id: string;
  title: string;
  uploader: string;
  play_count: number;
  last_source: string;
  timestamp_ms: number;
};

type HomeShelf = {
  id: string;
  title: string;
  subtitle: string;
  tracks: HistoryTrack[];
};

type Props = {
  onPlayTrack: (videoId: string, title: string, artist: string, source: string) => void;
  onPlayLocalFile: (filePath: string) => void;
  onGoSearch: (initialQuery?: string) => void;
  onGoLibrary: () => void;
};

export function HomeView({ onPlayTrack, onPlayLocalFile, onGoSearch, onGoLibrary }: Props) {
  const [shelves, setShelves] = useState<HomeShelf[]>([]);
  const [loading, setLoading] = useState(true);
  const [quickQuery, setQuickQuery] = useState("");

  useEffect(() => {
    let active = true;
    invoke<HomeShelf[]>("get_home_shelves")
      .then((data) => {
        if (active) setShelves(data);
      })
      .catch(() => {})
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, []);

  return (
    <div className="home-view">
      <div className="home-hero glass-card">
        <div className="home-hero-copy">
          <span className="eyebrow">OBSIDIAN DESKTOP · BIT-PERFECT ENGINE</span>
          <h1>Welcome back</h1>
          <p>Stream lossless catalogs, browse local FLAC folders, and shape sound with JadOO DSP.</p>
        </div>
        <div className="home-hero-search">
          <input
            value={quickQuery}
            onChange={(e) => setQuickQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && quickQuery.trim()) onGoSearch(quickQuery.trim());
            }}
            placeholder="Search songs, artists, albums, or playlists…"
          />
          <button
            className="primary-button"
            onClick={() => onGoSearch(quickQuery.trim() || undefined)}
          >
            Search
          </button>
        </div>
      </div>

      {loading && <p className="home-empty">Loading your shelves…</p>}

      {!loading && shelves.length === 0 && (
        <div className="glass-card home-empty-card">
          <h3>Your shelves will appear here</h3>
          <p>Play a few tracks from Search or scan a local music folder in Library to build Jump back in and On repeat.</p>
          <div className="home-empty-actions">
            <button className="primary-button" onClick={() => onGoSearch()}>
              Explore Search
            </button>
            <button className="secondary-button" onClick={onGoLibrary}>
              Open Library
            </button>
          </div>
        </div>
      )}

      {shelves.map((shelf) => (
        <section className="home-shelf" key={shelf.id}>
          <div className="shelf-header">
            <div>
              <h2>{shelf.title}</h2>
              <small>{shelf.subtitle}</small>
            </div>
          </div>
          <div className="shelf-grid">
            {shelf.tracks.map((track) => (
              <button
                key={`${shelf.id}:${track.video_id}`}
                className="shelf-card"
                onClick={() =>
                  track.last_source === "local"
                    ? onPlayLocalFile(track.video_id)
                    : onPlayTrack(track.video_id, track.title, track.uploader, track.last_source)
                }
              >
                <div className="shelf-card-art">
                    <TrackArt
                      videoId={track.video_id}
                      source={track.last_source}
                      title={track.title}
                      className="shelf-card-img"
                      placeholderClassName="shelf-card-letter"
                    />
                  </div>
                <strong title={track.title}>{track.title}</strong>
                <small title={track.uploader}>
                  {track.uploader || "Unknown"} · {track.play_count}×
                </small>
              </button>
            ))}
          </div>
        </section>
      ))}
    </div>
  );
}
