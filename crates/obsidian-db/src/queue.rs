use std::{
    collections::HashMap,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

/// Generates a unique instance UUID v4-formatted identifier for each queued item
/// so duplicate tracks in a queue are distinctly identified.
pub fn generate_entry_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = u64::from(std::process::id());
    let hi = splitmix64(nanos ^ seq.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let lo = splitmix64(pid ^ seq ^ nanos.rotate_left(17));
    let time_low = (hi >> 32) as u32;
    let time_mid = ((hi >> 16) & 0xffff) as u16;
    let time_hi_and_version = ((hi & 0x0fff) as u16) | 0x4000;
    let clock_seq = (((lo >> 48) & 0x3fff) as u16) | 0x8000;
    let node = lo & 0xffff_ffff_ffff;
    format!("{time_low:08x}-{time_mid:04x}-{time_hi_and_version:04x}-{clock_seq:04x}-{node:012x}")
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Explicit identity of the queue a playback session was started from.
/// Mirrors `core/playback/QueueContext.kt::QueueSourceType` declaration order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum QueueSourceType {
    Playlist,
    LikedSongs,
    Album,
    Artist,
    Folder,
    Search,
    RemotePlaylist,
    SingleTrack,
    HomeFeed,
}

impl QueueSourceType {
    pub const fn ordinal(self) -> i64 {
        self as i64
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Playlist => "PLAYLIST",
            Self::LikedSongs => "LIKED_SONGS",
            Self::Album => "ALBUM",
            Self::Artist => "ARTIST",
            Self::Folder => "FOLDER",
            Self::Search => "SEARCH",
            Self::RemotePlaylist => "REMOTE_PLAYLIST",
            Self::SingleTrack => "SINGLE_TRACK",
            Self::HomeFeed => "HOME_FEED",
        }
    }

    /// Playlist/Liked-Song/Album/Artist/Folder sources stay bounded until their last entry ends.
    /// `SINGLE_TRACK`, `SEARCH`, and `HOME_FEED` are unbounded continuous AutoPlay sessions.
    pub const fn is_bounded(self) -> bool {
        !matches!(self, Self::SingleTrack | Self::Search | Self::HomeFeed)
    }

    /// Strict parse matching Kotlin `QueueSourceType.valueOf`, with optional legacy desktop aliases.
    pub fn parse_loose(raw: &str) -> Self {
        match raw.trim().to_ascii_uppercase().as_str() {
            "PLAYLIST" => Self::Playlist,
            "LIKED_SONGS" => Self::LikedSongs,
            "ALBUM" => Self::Album,
            "ARTIST" => Self::Artist,
            "FOLDER" | "LOCAL" => Self::Folder,
            "SEARCH" => Self::Search,
            "REMOTE_PLAYLIST" => Self::RemotePlaylist,
            "HOME_FEED" => Self::HomeFeed,
            _ => Self::SingleTrack,
        }
    }
}

/// Immutable description of a playback source, authored at queue-start time.
/// Mirrors `core/playback/QueueContext.kt::QueueContext`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueContext {
    pub source_type: QueueSourceType,
    pub source_id: Option<String>,
    pub ordered_media_ids: Vec<String>,
    pub start_index: usize,
    pub session_nonce: i64,
    pub is_video: bool,
    pub selected_row: bool,
}

impl QueueContext {
    pub fn new(source_type: QueueSourceType, ordered_media_ids: Vec<String>) -> Self {
        Self {
            source_type,
            source_id: None,
            ordered_media_ids,
            start_index: 0,
            session_nonce: 0,
            is_video: false,
            selected_row: false,
        }
    }

    pub fn continues_after_playlist(&self) -> bool {
        !self.is_video
            && matches!(
                self.source_type,
                QueueSourceType::Playlist | QueueSourceType::RemotePlaylist
            )
    }

    pub fn may_append_radio(
        &self,
        ended: bool,
        repeating: bool,
        index: usize,
        count: usize,
        on_radio: bool,
    ) -> bool {
        !repeating
            && index < count
            && (!self.source_type.is_bounded()
                || (self.continues_after_playlist()
                    && (on_radio || (ended && index + 1 == count))))
    }

    pub fn size(&self) -> usize {
        self.ordered_media_ids.len()
    }

    pub fn media_id_at(&self, index: usize) -> Option<&str> {
        self.ordered_media_ids.get(index).map(String::as_str)
    }
}

/// Matches `kotlin.random.XorWowRandom` seeded by a 64-bit `Long` (exact 32-bit split & warmup).
#[derive(Clone, Debug)]
struct XorWowRandom {
    x: i32,
    y: i32,
    z: i32,
    w: i32,
    v: i32,
    addend: i32,
}

impl XorWowRandom {
    fn from_seed(seed: i64) -> Self {
        let seed1 = seed as i32;
        let seed2 = (seed >> 32) as i32;
        let mut x = seed1;
        let mut y = seed2;
        let mut z = 0i32;
        let mut w = 0i32;
        let mut v = !seed1;
        let mut addend = (seed1 << 10) ^ (seed2.wrapping_shr(4));
        if (x | y | z | w | v) == 0 {
            // Avoid invalid all-zero state (same guard as Kotlin XorWowRandom).
            x = -1;
            y = -1;
            z = -1;
            w = -1;
            v = -1;
            addend = 1;
        }
        let mut rng = Self {
            x,
            y,
            z,
            w,
            v,
            addend,
        };
        for _ in 0..64 {
            rng.next_i32();
        }
        rng
    }

    fn next_i32(&mut self) -> i32 {
        let mut t = self.x;
        t ^= (t as u32 >> 2) as i32;
        self.x = self.y;
        self.y = self.z;
        self.z = self.w;
        let v0 = self.v;
        self.w = v0;
        t = (t ^ (t << 1)) ^ v0 ^ (v0 << 4);
        self.v = t;
        self.addend = self.addend.wrapping_add(362_437);
        t.wrapping_add(self.addend)
    }

    /// Matches Kotlin `Random.nextInt(until: Int)` for positive `until`.
    fn next_int(&mut self, until: usize) -> usize {
        debug_assert!(until > 0);
        let bound = until as u32;
        if bound.is_power_of_two() {
            let bits = (bound - 1).count_ones();
            return ((self.next_i32() as u32) >> (32 - bits)) as usize;
        }
        loop {
            let bits = (self.next_i32() as u32) >> 1;
            let val = bits % bound;
            if bits.wrapping_sub(val).wrapping_add(bound - 1) <= (i32::MAX as u32) {
                return val as usize;
            }
        }
    }
}

/// Java `String.hashCode()` over UTF-16 code units.
fn java_string_hash(s: &str) -> i32 {
    let mut h: i32 = 0;
    for unit in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    h
}

/// Java `List<String>.hashCode()` matching Kotlin's `orderedMediaIds.hashCode()`.
fn java_string_list_hash(items: &[String]) -> i32 {
    let mut h: i32 = 1;
    for item in items {
        h = h.wrapping_mul(31).wrapping_add(java_string_hash(item));
    }
    h
}

/// Pure, deterministic shuffle-session helpers matching `core/playback/QueueContext.kt::QueueSession`.
pub struct QueueSession;

impl QueueSession {
    pub fn starting_at<T: Clone>(source: &[T], index: usize) -> Vec<T> {
        if index == 0 || source.is_empty() {
            return source.to_vec();
        }
        let split = index.min(source.len());
        let mut out = Vec::with_capacity(source.len());
        out.extend_from_slice(&source[split..]);
        out.extend_from_slice(&source[..split]);
        out
    }

    /// Permutes only surviving source occurrences; user-queued items keep their exact slots.
    pub fn pending_order<T: Clone>(
        pending: &[T],
        ranks: &HashMap<String, usize>,
        shuffle: bool,
        seed: i64,
        key: impl Fn(&T) -> &str,
    ) -> Vec<T> {
        let slots: Vec<usize> = pending
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| ranks.contains_key(key(item)).then_some(idx))
            .collect();
        if slots.len() < 2 {
            return pending.to_vec();
        }
        let order: Vec<usize> = if shuffle {
            let perm = Self::shuffle_order(slots.len(), seed);
            let mut shuffled: Vec<usize> = perm.into_iter().map(|i| slots[i]).collect();
            if shuffled == slots {
                shuffled = Self::starting_at(&slots, 1);
            }
            shuffled
        } else {
            let mut sorted = slots.clone();
            sorted.sort_by_key(|&idx| ranks.get(key(&pending[idx])).copied().unwrap_or(usize::MAX));
            sorted
        };
        let mut out = pending.to_vec();
        for (i, &slot) in slots.iter().enumerate() {
            out[slot] = pending[order[i]].clone();
        }
        out
    }

    /// Deterministic Fisher-Yates permutation of `0..count`.
    pub fn shuffle_order(count: usize, seed: i64) -> Vec<usize> {
        if count <= 1 {
            return (0..count).collect();
        }
        let mut order: Vec<usize> = (0..count).collect();
        let effective_seed = if seed == 0 {
            0x6a09_e667_f3bc_c908_u64 as i64
        } else {
            seed
        };
        let mut rng = XorWowRandom::from_seed(effective_seed);
        for i in (1..count).rev() {
            let j = rng.next_int(i + 1);
            order.swap(i, j);
        }
        order
    }

    /// Stable session seed derived from context identity (matches `QueueSession.seedFor`).
    pub fn seed_for(context: &QueueContext) -> i64 {
        let mut h: i64 = 1_125_899_906_842_597;
        h = h.wrapping_mul(31).wrapping_add(context.source_type.ordinal());
        h = h.wrapping_mul(31).wrapping_add(
            context
                .source_id
                .as_deref()
                .map(|id| i64::from(java_string_hash(id)))
                .unwrap_or(0),
        );
        h = h
            .wrapping_mul(31)
            .wrapping_add(i64::from(java_string_list_hash(&context.ordered_media_ids)));
        h = h.wrapping_mul(31).wrapping_add(context.session_nonce);
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_type_boundedness_and_ordinals_match_kotlin() {
        assert_eq!(QueueSourceType::Playlist.ordinal(), 0);
        assert_eq!(QueueSourceType::LikedSongs.ordinal(), 1);
        assert_eq!(QueueSourceType::Album.ordinal(), 2);
        assert_eq!(QueueSourceType::Artist.ordinal(), 3);
        assert_eq!(QueueSourceType::Folder.ordinal(), 4);
        assert_eq!(QueueSourceType::Search.ordinal(), 5);
        assert_eq!(QueueSourceType::RemotePlaylist.ordinal(), 6);
        assert_eq!(QueueSourceType::SingleTrack.ordinal(), 7);
        assert_eq!(QueueSourceType::HomeFeed.ordinal(), 8);

        assert!(QueueSourceType::Playlist.is_bounded());
        assert!(QueueSourceType::LikedSongs.is_bounded());
        assert!(QueueSourceType::Album.is_bounded());
        assert!(QueueSourceType::Artist.is_bounded());
        assert!(QueueSourceType::Folder.is_bounded());
        assert!(QueueSourceType::RemotePlaylist.is_bounded());
        assert!(!QueueSourceType::Search.is_bounded());
        assert!(!QueueSourceType::SingleTrack.is_bounded());
        assert!(!QueueSourceType::HomeFeed.is_bounded());
    }

    #[test]
    fn may_append_radio_matches_kotlin_rules() {
        let playlist = QueueContext::new(QueueSourceType::Playlist, vec!["a".into(), "b".into()]);
        assert!(!playlist.may_append_radio(false, false, 0, 2, false));
        assert!(playlist.may_append_radio(true, false, 1, 2, false));
        assert!(!playlist.may_append_radio(true, true, 1, 2, false));
        assert!(playlist.may_append_radio(false, false, 0, 2, true));

        let mut video_playlist = playlist.clone();
        video_playlist.is_video = true;
        assert!(!video_playlist.may_append_radio(true, false, 1, 2, false));

        let liked = QueueContext::new(QueueSourceType::LikedSongs, vec!["a".into()]);
        assert!(!liked.may_append_radio(true, false, 0, 1, false));

        let search = QueueContext::new(QueueSourceType::Search, vec!["a".into()]);
        assert!(search.may_append_radio(false, false, 0, 1, false));
        assert!(!search.may_append_radio(false, true, 0, 1, false));
    }

    #[test]
    fn shuffle_order_is_deterministic_bijection_and_seed_decorrelates() {
        let a = QueueSession::shuffle_order(20, 0);
        let b = QueueSession::shuffle_order(20, 0);
        let c = QueueSession::shuffle_order(20, 12345);
        assert_eq!(a, b);
        assert_ne!(a, c);
        let mut sorted = a.clone();
        sorted.sort();
        assert_eq!(sorted, (0..20).collect::<Vec<_>>());

        let ctx1 = QueueContext {
            source_type: QueueSourceType::Playlist,
            source_id: Some("pl-1".into()),
            ordered_media_ids: vec!["x".into(), "y".into(), "z".into()],
            start_index: 0,
            session_nonce: 0,
            is_video: false,
            selected_row: false,
        };
        let mut ctx2 = ctx1.clone();
        ctx2.session_nonce = 1;
        assert_eq!(QueueSession::seed_for(&ctx1), QueueSession::seed_for(&ctx1));
        assert_ne!(QueueSession::seed_for(&ctx1), QueueSession::seed_for(&ctx2));
    }

    #[test]
    fn pending_order_preserves_user_queued_slots() {
        let pending = vec!["s0", "MANUAL_1", "s1", "s2", "MANUAL_2", "s3"];
        let ranks = HashMap::from([
            ("s0".to_owned(), 0usize),
            ("s1".to_owned(), 1usize),
            ("s2".to_owned(), 2usize),
            ("s3".to_owned(), 3usize),
        ]);
        let shuffled = QueueSession::pending_order(&pending, &ranks, true, 42, |s| s);
        assert_eq!(shuffled[1], "MANUAL_1");
        assert_eq!(shuffled[4], "MANUAL_2");
        assert_ne!(shuffled, pending);

        let restored = QueueSession::pending_order(&shuffled, &ranks, false, 42, |s| s);
        assert_eq!(restored, pending);
    }

    #[test]
    fn generate_entry_id_produces_unique_uuid_like_strings() {
        let id1 = generate_entry_id();
        let id2 = generate_entry_id();
        assert_ne!(id1, id2);
        assert_eq!(id1.len(), 36);
        assert_eq!(id1.chars().nth(14), Some('4'));
    }
}
