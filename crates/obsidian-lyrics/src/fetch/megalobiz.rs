use std::sync::LazyLock;

use regex::Regex;
use url::Url;

use crate::fetch::http::lyrics_get;
use crate::lrc::decode_entities;
use crate::lrc::parse_lrc;
use crate::models::LyricLine;

const BASE: &str = "https://www.megalobiz.com";

static LRC_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)href=["'](/lrc/maker/download/[^"']+)["']"#).expect("valid regex")
});
static LRC_BODY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)id=["']lrc_[^"']*_details["'][^>]*>(.*?)</span>"#).expect("valid regex")
});
static BR_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>").expect("valid regex"));
static ANY_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").expect("valid regex"));

/// Line-synced community LRC scraped from Megalobiz (1:1 port of `Megalobiz.kt`).
pub struct Megalobiz;

impl Megalobiz {
    pub async fn lyrics(title: &str, artist: &str) -> Option<Vec<LyricLine>> {
        let mut search = Url::parse(&format!("{BASE}/searchall")).ok()?;
        let qry = format!("{artist} {title}");
        search.query_pairs_mut().append_pair("qry", qry.trim());
        let results = lyrics_get(search.as_str()).await?;
        let path = extract_download_path(&results)?;
        let page_url = format!("{BASE}{}", path.replace("&amp;", "&"));
        let page = lyrics_get(&page_url).await?;
        let lrc = extract_lrc_body(&page)?;
        let lines = parse_lrc(&lrc);
        if lines.iter().any(|l| !l.text.trim().is_empty()) {
            Some(lines)
        } else {
            None
        }
    }
}

pub fn extract_download_path(html: &str) -> Option<String> {
    LRC_LINK
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

pub fn extract_lrc_body(html: &str) -> Option<String> {
    let raw = LRC_BODY.captures(html)?.get(1)?.as_str();
    let with_newlines = BR_TAG.replace_all(raw, "\n");
    let stripped = ANY_TAG.replace_all(&with_newlines, "");
    let decoded = decode_entities(&stripped);
    if decoded.trim().is_empty() {
        None
    } else {
        Some(decoded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_download_path_and_decodes_lrc_body() {
        let search_html = r#"<a href="/lrc/maker/download/12345?foo=1&amp;bar=2">Download</a>"#;
        assert_eq!(
            extract_download_path(search_html).as_deref(),
            Some("/lrc/maker/download/12345?foo=1&amp;bar=2")
        );
        let page_html = r#"<span id="lrc_99_details">[00:01.00]Hello &amp; world<br/>[00:05.00]<b>Bye</b></span>"#;
        let body = extract_lrc_body(page_html).expect("body");
        assert_eq!(body, "[00:01.00]Hello & world\n[00:05.00]Bye");
    }
}
