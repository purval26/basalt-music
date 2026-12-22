import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { TrackArt } from "./TrackArt";
import { IconLibrary, IconMusicNote, IconPlay, IconSearch, IconUser } from "./Icons";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
  ObsidianGlassTabs,
} from "@/components/liquid-glass/ObsidianGlass";
import { GlassSearch, type GlassSearchLayer } from "@/components/liquid-glass/glass-search";

type HistoryTrack = {
  video_id: string;
  title: string;
  uploader: string;
  thumbnail_url?: string;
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
  currentTrackId?: string | null;
  isPlaying?: boolean;
  onPlayTrack: (videoId: string, title: string, artist: string, source: string, thumbnailUrl?: string) => void;
  onPlayLocalFile: (filePath: string) => void;
  onGoSearch: (initialQuery?: string) => void;
  onGoLibrary: () => void;
  onGoProfile: () => void;
};

// Exact 11 default categories from reference-android HomeViewModel.kt:65-77
const HOME_CATEGORIES = [
  { name: "All", query: "" },
  { name: "Energize", query: "energize upbeat hits" },
  { name: "Workout", query: "workout gym energy" },
  { name: "Relax", query: "chill relax lofi" },
  { name: "Focus", query: "focus instrumental study" },
  { name: "Commute", query: "drive commute vibes" },
  { name: "Feel good", query: "feel good happy songs" },
  { name: "Party", query: "party dance hits" },
  { name: "Romance", query: "romantic love songs" },
  { name: "Sad", query: "sad emotional songs" },
  { name: "Sleep", query: "sleep ambient calm" },
];

function chunkIntoFours<T>(items: T[]): T[][] {
  const out: T[][] = [];
  for (let i = 0; i < items.length; i += 4) {
    out.push(items.slice(i, i + 4));
  }
  return out;
}

function SearchPlayingBars({ active }: { active: boolean }) {
  return (
    <span className={`home-eq-bars${active ? " playing" : ""}`} aria-hidden="true">
      <i />
      <i />
      <i />
    </span>
  );
}

export function HomeView({
  currentTrackId,
  isPlaying = false,
  onPlayTrack,
  onPlayLocalFile,
  onGoSearch,
  onGoLibrary,
  onGoProfile,
}: Props) {
  const [shelves, setShelves] = useState<HomeShelf[]>([]);
  const [loading, setLoading] = useState(true);
  const [selectedCategory, setSelectedCategory] = useState("All");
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
    else onPlayTrack(track.video_id, track.title, track.uploader, track.last_source, track.thumbnail_url);
  };

  const recentTracks = shelves[0]?.tracks ?? [];
  const heroTracks = recentTracks.slice(0, 8);
  const quickPickColumns = chunkIntoFours(recentTracks.slice(0, 12));
  const repeatTracks = shelves[1]?.tracks ?? [];

  const searchLayers: GlassSearchLayer[] = [
    {
      value: "tracks",
      label: "Tracks",
      icon: <IconMusicNote size={16} />,
      items: recentTracks.map((t) => ({
        value: `track:${t.video_id}`,
        label: t.title,
        description: t.uploader || "Track",
        keywords: [t.title, t.uploader],
      })),
    },
    {
      value: "catalog",
      label: "Catalog",
      icon: <IconSearch size={16} />,
      search: async (q) => {
        const trimmed = q.trim();
        if (!trimmed) return [];
        return [
          {
            value: `query:${trimmed}`,
            label: `Search "${trimmed}"`,
            description: "Search Addon, Monochrome, JioSaavn & YouTube",
          },
        ];
      },
    },
    {
      value: "library",
      label: "Library",
      icon: <IconLibrary size={16} />,
      items: repeatTracks.map((t) => ({
        value: `repeat:${t.video_id}`,
        label: t.title,
        description: t.uploader || "On repeat",
        keywords: [t.title, t.uploader],
      })),
    },
  ];

  return (
    <div className="home-ref">
      {/* Top Bar matching HomeScreen.kt: Dotted Obsidian Wordmark + GlassSearch + Profile avatar */}
      <header className="home-ref-topbar">
        <div className="home-wordmark" aria-label="Obsidian">
          <span className="home-wordmark-dot" />
          <span className="home-wordmark-text">OBSIDIAN</span>
        </div>

        <div className="home-ref-actions">
          <div className="home-glass-search-wrap">
            <GlassSearch
              label="Search tracks and artists"
              placeholder="Search tracks, artists…"
              layers={searchLayers}
              tint={0.28}
              blur={8}
              tempo="quick"
              className="w-[300px] max-w-full"
              onQueryChange={(q) => setQuickQuery(q)}
              onAction={(item) => {
                if (item.value.startsWith("track:") || item.value.startsWith("repeat:")) {
                  const vid = item.value.split(":").slice(1).join(":");
                  const found = [...recentTracks, ...repeatTracks].find((t) => t.video_id === vid);
                  if (found) {
                    handlePlay(found);
                    return;
                  }
                }
                const target = item.value.startsWith("query:")
                  ? item.value.slice(6)
                  : quickQuery.trim() || item.label;
                if (target) onGoSearch(target);
              }}
            />
          </div>
          <ObsidianGlassButton
            className="home-avatar-btn !h-9 !w-9 !min-w-0 !rounded-full !p-0"
            onClick={onGoProfile}
            title="Profile & Settings"
            aria-label="Open Profile and Settings"
          >
            <IconUser size={16} />
          </ObsidianGlassButton>
        </div>
      </header>

      {/* HomeCategoryChips with Progressive Horizontal Edge Fog */}
      <div className="home-chips-fog">
        <div className="home-ref-chips" aria-label="Home categories">
          <ObsidianGlassTabs<string>
            aria-label="Home categories"
            size="sm"
            value={selectedCategory}
            options={HOME_CATEGORIES.map((cat) => ({
              value: cat.name,
              label: cat.name,
            }))}
            onValueChange={(name) => {
              setSelectedCategory(name);
              const found = HOME_CATEGORIES.find((c) => c.name === name);
              if (found?.query) onGoSearch(found.query);
            }}
          />
        </div>
      </div>

      {/* Empty State */}
      {!loading && shelves.length === 0 && (
        <ObsidianGlassCard className="p-6">
          <div className="home-empty-state" style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}>
            <h2>Start listening</h2>
            <p>Search Monochrome, JioSaavn, or YouTube Music, or scan a local lossless folder to populate your Obsidian Home shelves.</p>
            <div className="home-empty-actions">
              <ObsidianGlassButton onClick={() => onGoSearch()}>
                Explore Search
              </ObsidianGlassButton>
              <ObsidianGlassButton onClick={onGoLibrary}>
                Open Local Library
              </ObsidianGlassButton>
            </div>
          </div>
        </ObsidianGlassCard>
      )}

      {/* 1. HeroShelfSection — 0.92 aspect ratio, 18px corners, bottom gradient scrim */}
      {heroTracks.length > 0 && (
        <section className="home-ref-section">
          <div className="home-ref-heading">
            <h2>Jump back in</h2>
            <span>Recently played</span>
          </div>
          <div className="home-hero-row">
            {heroTracks.map((track) => {
              const isCurrent = Boolean(currentTrackId && track.video_id === currentTrackId);
              return (
                <button
                  key={`hero-${track.video_id}`}
                  className="home-hero-card"
                  onClick={() => handlePlay(track)}
                >
                  <TrackArt
                    src={track.thumbnail_url}
                    videoId={track.video_id}
                    source={track.last_source}
                    title={track.title}
                    className="home-hero-img"
                    placeholderClassName="home-hero-fallback"
                  />
                  {isCurrent && (
                    <span className="home-hero-eq">
                      <SearchPlayingBars active={isPlaying} />
                    </span>
                  )}
                  <div className="home-hero-scrim">
                    <strong className={isCurrent ? "is-playing" : ""}>{track.title}</strong>
                    {track.uploader && <small>{track.uploader}</small>}
                  </div>
                </button>
              );
            })}
          </div>
        </section>
      )}

      {/* 2. RecentShelfSection — 4-to-a-column horizontal pager of CompactTrackRow */}
      {quickPickColumns.length > 0 && (
        <section className="home-ref-section">
          <div className="home-ref-heading">
            <h2>Quick picks</h2>
            <span>Listen now</span>
          </div>
          <div className="home-qp-columns">
            {quickPickColumns.map((col, colIdx) => (
              <div className="home-qp-col" key={`qp-col-${colIdx}`}>
                {col.map((track) => {
                  const isCurrent = Boolean(currentTrackId && track.video_id === currentTrackId);
                  return (
                    <button
                      key={`qp-${track.video_id}`}
                      className={`home-compact-row${isCurrent ? " current" : ""}`}
                      onClick={() => handlePlay(track)}
                    >
                      <div className="home-compact-art">
                        <TrackArt
                          src={track.thumbnail_url}
                          videoId={track.video_id}
                          source={track.last_source}
                          title={track.title}
                          className="home-compact-img"
                          placeholderClassName="home-compact-fallback"
                        />
                        {isCurrent && (
                          <span className="home-compact-overlay">
                            <SearchPlayingBars active={isPlaying} />
                          </span>
                        )}
                      </div>
                      <div className="home-compact-text">
                        <strong>{track.title}</strong>
                        <small>{track.uploader}</small>
                      </div>
                      <span className="home-compact-play" aria-hidden="true">
                        <IconPlay size={14} />
                      </span>
                    </button>
                  );
                })}
              </div>
            ))}
          </div>
        </section>
      )}

      {/* 3. StandardShelfSection — 148x148 square artwork horizontal row */}
      {repeatTracks.length > 0 && (
        <section className="home-ref-section">
          <div className="home-ref-heading">
            <h2>{shelves[1]?.title || "On repeat"}</h2>
            <span>{shelves[1]?.subtitle || "Most played in your library"}</span>
          </div>
          <div className="home-std-row">
            {repeatTracks.map((track) => {
              const isCurrent = Boolean(currentTrackId && track.video_id === currentTrackId);
              return (
                <button
                  key={`std-${track.video_id}`}
                  className="home-std-card"
                  onClick={() => handlePlay(track)}
                >
                  <div className="home-std-art">
                    <TrackArt
                      src={track.thumbnail_url}
                      videoId={track.video_id}
                      source={track.last_source}
                      title={track.title}
                      className="home-std-img"
                      placeholderClassName="home-std-fallback"
                    />
                    {isCurrent && (
                      <span className="home-std-eq">
                        <SearchPlayingBars active={isPlaying} />
                      </span>
                    )}
                    <span className="square-play-fab" aria-hidden="true">
                      <IconPlay size={16} />
                    </span>
                  </div>
                  <strong className={isCurrent ? "is-playing" : ""}>{track.title}</strong>
                  <small>{track.uploader}</small>
                </button>
              );
            })}
          </div>
        </section>
      )}
    </div>
  );
}
