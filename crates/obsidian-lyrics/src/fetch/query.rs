use std::sync::LazyLock;

use regex::Regex;

static WHITESPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid regex"));

static CREDITS: LazyLock<[Regex; 4]> = LazyLock::new(|| {
    [
        // Bracketed credits: (feat. X), [ft. X], (with X).
        Regex::new(r"(?i)\s*[(\[]\s*(?:feat|ft|featuring|with)\b[^)\]]*[)\]]")
            .expect("valid regex"),
        // The same, unbracketed and running to the end of the title.
        Regex::new(r"(?i)\s+(?:feat|ft|featuring)\.?\s+.*$").expect("valid regex"),
        // How the upload was labelled, not what was recorded.
        Regex::new(
            r"(?i)\s*[(\[]\s*(?:official\s*)?(?:music\s*)?(?:video|audio|visuali[sz]er|lyrics?\s*video|lyrics?|m/?v|hd|hq|4k|full\s*song)\s*[)\]]",
        )
        .expect("valid regex"),
        Regex::new(r"(?i)\s*[(\[]\s*official\s*[)\]]").expect("valid regex"),
    ]
});

/// Normalizes a YouTube/track title for lyrics database search.
///
/// Only credits and packaging are stripped. Anything that names a different
/// recording stays — "(Remix)", "(Acoustic)", "(Live)", "(Remastered 2011)", "(Sped Up)".
pub fn for_lyrics_search(title: &str) -> String {
    let mut name = title.to_string();
    for pattern in CREDITS.iter() {
        name = pattern.replace_all(&name, " ").into_owned();
    }
    let cleaned = WHITESPACE.replace_all(&name, " ");
    let trimmed = cleaned
        .trim()
        .trim_end_matches(|c: char| matches!(c, ',' | '-' | '\u{2013}' | '\u{2014}'))
        .trim();
    if trimmed.is_empty() {
        title.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

/// Trims " - Topic" off an auto-generated channel name.
pub fn artist_for_lyrics_search(artist: &str) -> String {
    let trimmed = artist
        .strip_suffix(" - Topic")
        .unwrap_or(artist)
        .trim();
    if trimmed.is_empty() {
        artist.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_credits_and_upload_labels_but_keeps_recording_variants() {
        assert_eq!(
            for_lyrics_search("Blinding Lights (Official Music Video)"),
            "Blinding Lights"
        );
        assert_eq!(
            for_lyrics_search("STAY (feat. Justin Bieber) [Official Audio]"),
            "STAY"
        );
        assert_eq!(
            for_lyrics_search("Track Name (Acoustic) (Lyrics)"),
            "Track Name (Acoustic)"
        );
        assert_eq!(
            for_lyrics_search("Song (Remix) feat. Someone"),
            "Song (Remix)"
        );
        assert_eq!(
            for_lyrics_search("Song (Live) -"),
            "Song (Live)"
        );
        assert_eq!(
            artist_for_lyrics_search("The Weeknd - Topic"),
            "The Weeknd"
        );
        assert_eq!(artist_for_lyrics_search("Adele"), "Adele");
    }
}
