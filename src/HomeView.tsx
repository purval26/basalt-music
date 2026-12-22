import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { TrackArt } from "./TrackArt";
import { IconPlay, IconSearch } from "./Icons";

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

const MOOD_CHIPS = [
  { id: "all", label: "All", query: "" },
  { id: "relax", label: "Relax", query: "chill lofi relax" },
  { id: "focus", label: "Focus", query: "focus instrumental study" },
  { id: "workout", label: "Workout", query: "workout gym energy" },
  { id: "commute", label: "Commute", query: "drive night vibes" },
  { id: "party", label: "Party", query: "dance party hits" },
];

function getGreeting(): string {
  const h = new Date().getHours();
  if (h < 12) return "Good morning";
  if (h < 18) return "Good afternoon";
  return "Good evening";
}

export function HomeView({ onPlayTrack, onPlayLocalFile, onGoSearch, onGoLibrary }: Props) {
  const [shelves, setShelves] = useState<HomeShelf[]>([]);
  const [loading, setLoading] = useState(true);
  const [activeChip, setActiveChip] = useState("all");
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

  const handlePlay = (track: HistoryTrack) => {
    if (track.last_source === "local") onPlayLocalFile(track.video_id);
    else onPlayTrack(track.video_id, track.title, track.uploader, track.last_source);
  };

  const quickPicks = shelves[0]?.tracks.slice(0, 6) ?? [];

  return (
    <div className="home-view">
      <div className="home-top-header">
        <div className="home-greeting">
          <h1>{getGreeting()}</h1>
          <p>Pure OLED playback · Float32 audio engine</p>
        </div>
        <div className="home-inline-search">
          <IconSearch size={15} className="home-search-icon" />
          <input
            value={quickQuery}
            onChange={(e) => setQuickQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && quickQuery.trim()) onGoSearch(quickQuery.trim());
            }}
            placeholder="Search songs, artists, albums…"
          />
        </div>
      </div>

      <div className="home-chips" role="tablist" aria-label="Discover mood">
        {MOOD_CHIPS.map((chip) => (
          <button
            key={chip.id}
            className={`home-chip${activeChip === chip.id ? " active" : ""}`}
            onClick={() => {
              setActiveChip(chip.id);
              if (chip.query) onGoSearch(chip.query);
            }}
          >
            {chip.label}
          </button>
        ))}
      </div>

      {!loading && quickPicks.length > 0 && (
        <section className="home-quick-grid" aria-label="Quick picks">
          {quickPicks.map((track) => (
            <button key={`qp-${track.video_id}`} className="quick-pick-card" onClick={() => handlePlay(track)}>
              <div className="qp-art-wrap">
                <TrackArt
                  videoId={track.video_id}
                  source={track.last_source}
                  title={track.title}
                  className="qp-art-img"
                  placeholderClassName="qp-art-fallback"
                />
              </div>
              <div className="qp-meta">
                <strong>{track.title}</strong>
                <small>{track.uploader}</small>
              </div>
              <span className="qp-play-hover" aria-hidden="true">
                <IconPlay size={14} />
              </span>
            </button>
          ))}
        </section>
      )}

      {!loading && shelves.length === 0 && (
        <div className="home-empty-state">
          <h2>Start listening</h2>
          <p>Search Monochrome, JioSaavn, or YouTube Music, or scan a local lossless folder to build your shelves.</p>
          <div className="home-empty-actions">
            <button className="obsidian-btn-primary" onClick={() => onGoSearch()}>
              Explore Search
            </button>
            <button className="obsidian-btn-secondary" onClick={onGoLibrary}>
              Open Local Library
            </button>
          </div>
        </div>
      )}

      {shelves.map((shelf) => (
        <section className="home-shelf" key={shelf.id}>
          <div className="shelf-header">
            <div>
              <h2>{shelf.title}</h2>
              <span>{shelf.subtitle}</span>
            </div>
          </div>
          <div className="shelf-square-grid">
            {shelf.tracks.map((track) => (
              <button
                key={`${shelf.id}-${track.video_id}`}
                className="square-card"
                onClick={() => handlePlay(track)}
              >
                <div className="square-card-art">
                  <TrackArt
                    videoId={track.video_id}
                    source={track.last_source}
                    title={track.title}
                    className="square-card-img"
                    placeholderClassName="square-card-fallback"
                  />
                  <span className="square-play-fab" aria-hidden="true">
                    <IconPlay size={16} />
                  </span>
                </div>
                <strong>{track.title}</strong>
                <small>{track.uploader}</small>
              </button>
            ))}
          </div>
        </section>
      ))}
    </div>
  );
}
