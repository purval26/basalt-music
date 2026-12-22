pub mod clock;
pub mod fetch;
pub mod lookup;
pub mod lrc;
pub mod models;
pub mod provider;
pub mod runs;
pub mod translation;
pub mod translation_languages;
pub mod ttml;

pub use clock::AnchorClock;
pub use fetch::{
    artist_for_lyrics_search, for_lyrics_search, BetterLyrics, BiniLyrics, LrcLib, LrcRed,
    LyricsPlus, LyricsRepository, LyricsRequest, LyricsResult, YouTubeMusicLyrics,
    YouTubeTranscriptLyrics, SUPPORTED_SOURCES,
};
pub use lookup::LyricLineLookup;
pub use lrc::{decode_entities, karaoke, parse_enhanced_lrc, parse_lrc};
pub use models::{
    line_alignments, with_background_vocals, with_instrumental_gaps, LyricAlignment, LyricLine,
    LyricSyllable, LyricWord, LyricsDocument, LyricsSource, MIN_GAP_MS,
};
pub use provider::{parse as parse_provider_lyrics, parse_document as parse_provider_document};
pub use runs::{words_from_runs, TimedRun};
pub use translation::{LyricsTranslator, TranslationResult};
pub use translation_languages::{
    translation_language_name, TranslationLanguage, TRANSLATION_LANGUAGES,
};
pub use ttml::{parse as parse_ttml, parse_document as parse_ttml_document, parse_time};

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn anchor_clock_extrapolates_scales_speed_and_clamps_stall() {
        let clock = AnchorClock::new(0);
        clock.re_anchor(10_000, 1.5, true, 1_000_000_000);
        assert_eq!(clock.position_at(1_200_000_000), 10_300);
        // Stall > 1s is clamped to 1_000 ms * speed.
        assert_eq!(clock.position_at(6_000_000_000), 11_500);
        // Paused clock freezes at anchor.
        clock.re_anchor(12_000, 1.0, false, 7_000_000_000);
        assert_eq!(clock.position_at(9_000_000_000), 12_000);
    }

    #[test]
    fn lyric_line_lookup_binary_searches_and_skips_excluded() {
        let lines = vec![
            LyricLine::plain(1_000, "first"),
            LyricLine::gap(2_000),
            LyricLine::plain(3_000, "second"),
            LyricLine::plain(5_000, "third"),
        ];
        let lookup = LyricLineLookup::build(&lines, |l| l.time_ms, |l| l.is_gap());
        assert_eq!(lookup.active_index_at(500), None);
        assert_eq!(lookup.active_index_at(1_000), Some(0));
        assert_eq!(lookup.active_index_at(2_500), Some(0));
        assert_eq!(lookup.active_index_at(3_000), Some(2));
        assert_eq!(lookup.active_index_at(99_000), Some(3));
    }

    #[test]
    fn words_from_runs_splits_unspaced_cjk_and_glues_english_syllables() {
        let eng = vec![
            TimedRun { start_ms: 0, end_ms: 100, raw: "hel".into() },
            TimedRun { start_ms: 100, end_ms: 250, raw: "lo ".into() },
            TimedRun { start_ms: 250, end_ms: 400, raw: "world".into() },
        ];
        let words = words_from_runs(&eng, false);
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "hello");
        assert_eq!(words[0].syllables.len(), 2);
        assert_eq!(words[1].text, "world");

        let cjk = vec![
            TimedRun { start_ms: 0, end_ms: 100, raw: "歌".into() },
            TimedRun { start_ms: 100, end_ms: 200, raw: "詞".into() },
        ];
        let cjk_words = words_from_runs(&cjk, true);
        assert_eq!(cjk_words.len(), 2);
        assert_eq!(cjk_words[0].text, "歌");
        assert_eq!(cjk_words[1].text, "詞");
    }

    #[test]
    fn parses_standard_and_enhanced_lrc_with_alignment_and_gaps() {
        let lrc = "[00:05.00]<R>Hello world\n[00:12.50]Next line\n";
        let lines = parse_lrc(lrc);
        assert!(lines[0].is_gap());
        assert_eq!(lines[1].alignment, LyricAlignment::End);
        assert_eq!(lines[1].text, "Hello world");
        assert_eq!(lines[2].time_ms, 12_500);

        let elrc = "[00:01.00]<00:01.00>Hi <00:01.50>there &amp; all\n[00:08.00]<00:08.00>Bye\n";
        let elines = parse_enhanced_lrc(elrc);
        assert!(elines.iter().any(|l| l.is_word_synced()));
        assert!(elines.iter().any(|l| l.text.contains("there & all")));
    }

    #[test]
    fn parses_karaoke_qrc_and_yrc_formats() {
        let yrc = "[1000,2000](1000,500,0)Hel(1500,500,0)lo (2000,1000,0)world\n";
        assert!(karaoke::looks_like(yrc));
        let lines = karaoke::parse(yrc);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Hello world");
        assert!(lines[0].is_word_synced());
    }

    #[test]
    fn parses_unified_ttml_with_songwriters_translations_and_background() {
        let xml = r#"
<tt xmlns="http://www.w3.org/ns/ttml"
    xmlns:ttm="http://www.w3.org/ns/ttml#metadata"
    xmlns:itunes="http://music.apple.com/lyric-ttml-internal"
    itunes:timing="Word">
  <head>
    <metadata>
      <ttm:agent xml:id="v1" type="person"/>
      <ttm:agent xml:id="v2" type="person"/>
      <itunes:metadata>
        <songwriters><songwriter>Abel Tesfaye</songwriter></songwriters>
        <translations>
          <translation xml:lang="en">
            <text for="L1">Hello night</text>
          </translation>
          <translation xml:lang="ja-Latn">
            <text for="L1">Konbanwa</text>
          </translation>
        </translations>
      </itunes:metadata>
    </metadata>
  </head>
  <body>
    <div>
      <p begin="00:05.00" end="00:07.00" ttm:agent="v1" itunes:key="L1">
        <span begin="00:05.00" end="00:05.50">Hel</span><span begin="00:05.50" end="00:06.00">lo </span>
        <span begin="00:06.00" end="00:07.00">night</span>
        <span ttm:role="x-bg"><span begin="00:06.20" end="00:06.80">ooh</span></span>
      </p>
      <p begin="00:07.50" end="00:08.50" ttm:agent="v2">Reply</p>
    </div>
  </body>
</tt>"#;
        let doc = parse_ttml_document(xml);
        assert_eq!(doc.declared_timing.as_deref(), Some("Word"));
        assert_eq!(doc.songwriters, vec!["Abel Tesfaye"]);
        assert!(doc.lines[0].is_gap()); // leading 5s >= 4s instrumental gap
        let first = &doc.lines[1];
        assert_eq!(first.text, "Hello night");
        assert_eq!(first.words.len(), 2);
        assert_eq!(first.words[0].syllables.len(), 2);
        assert_eq!(first.alignment, LyricAlignment::Start);
        assert_eq!(first.background.as_deref().unwrap().text, "ooh");
        assert_eq!(first.translation.as_deref(), Some("Hello night"));
        assert_eq!(first.romanization.as_deref(), Some("Konbanwa"));
        assert_eq!(doc.lines[2].alignment, LyricAlignment::End);
    }

    #[test]
    fn provider_payload_unwraps_json_and_rejects_errors() {
        let json = r#"{"ok":true,"data":{"lyrics":"[00:01.00]One line"}}"#;
        let doc = parse_provider_document(json).expect("valid lyrics");
        assert_eq!(doc.lines[0].text, "One line");

        assert!(parse_provider_document(r#"{"isError":true,"lyrics":"[00:01.00]nope"}"#).is_none());
        assert!(parse_provider_document("Lyrics not found").is_none());
    }

    #[test]
    fn lyrics_source_fixes_word_synced_flags_and_hides_megalobiz() {
        assert!(LyricsSource::Megalobiz.hidden());
        assert!(!LyricsSource::offered().contains(&LyricsSource::Megalobiz));
        assert!(LyricsSource::Musixmatch.word_synced());
        assert!(LyricsSource::PaxsenixSpotify.word_synced());

        let ordered = LyricsSource::ordered(&[LyricsSource::Megalobiz, LyricsSource::Lrclib]);
        assert!(!ordered.contains(&LyricsSource::Megalobiz));
        // Matches Kotlin LyricsSource.ordered: missing sources slot in right after their declared predecessor.
        assert_eq!(ordered[0], LyricsSource::LrcRed);
        assert_eq!(ordered[12], LyricsSource::Lrclib);
        assert_eq!(ordered.len(), 15);
    }

    #[test]
    fn line_alignments_flips_mostly_right_duet() {
        let types = HashMap::from([("v2".to_owned(), "other".to_owned())]);
        let sides = line_alignments(&[Some("v2"), Some("v2"), Some("v2")], &types);
        assert_eq!(
            sides,
            vec![
                LyricAlignment::Start,
                LyricAlignment::Start,
                LyricAlignment::Start
            ]
        );
    }

    #[test]
    fn with_background_vocals_splits_trailing_parenthetical() {
        let lines = with_background_vocals(vec![LyricLine::plain(1_000, "Hello world (oh yeah)")]);
        assert_eq!(lines[0].text, "Hello world");
        assert_eq!(
            lines[0].background.as_deref().map(|b| b.text.as_str()),
            Some("(oh yeah)")
        );
    }
}
