pub mod better_lyrics;
pub mod bini_lyrics;
pub mod http;
pub mod lrc_red;
pub mod lrclib;
pub mod lyrics_plus;
pub mod query;
pub mod repository;
pub mod youtube_lyrics;

pub use better_lyrics::BetterLyrics;
pub use bini_lyrics::BiniLyrics;
pub use http::{lyrics_get, lyrics_get_bearer, SharedDocuments, LYRICS_AGENT};
pub use lrc_red::LrcRed;
pub use lrclib::LrcLib;
pub use lyrics_plus::LyricsPlus;
pub use query::{artist_for_lyrics_search, for_lyrics_search};
pub use repository::{LyricsRepository, LyricsRequest, LyricsResult, SUPPORTED_SOURCES};
pub use youtube_lyrics::{YouTubeMusicLyrics, YouTubeTranscriptLyrics};
