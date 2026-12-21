use std::{
    collections::{HashMap, VecDeque},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    checkpoint::{SavedProgress, SavedQueue, SavedQueueEntry},
    queue::{generate_entry_id, QueueContext, QueueSession, QueueSourceType},
};

/// Media3-aligned repeat mode constants (matches `QueueCheckpoint.kt` `coerceIn(0, 2)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RepeatMode {
    Off = 0,
    One = 1,
    All = 2,
}

impl RepeatMode {
    pub const fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::One,
            2 => Self::All,
            _ => Self::Off,
        }
    }

    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Matches `PlaybackController.kt::toggleRepeatMode`: Off -> All -> One -> Off.
    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

/// Outcome of a listening event for radio affinity feedback (`QueueManager.kt:61-71`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListeningOutcome {
    AutoTransition,
    EarlySeek,
    Other,
}

/// Result of `QueueManager::advance_previous`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviousAction {
    Restart,
    Play(SavedQueueEntry),
    None,
}

const FEEDBACK_MAX: usize = 80;
const SEEN_MAX: usize = 80;
const SEEN_RETAIN: usize = 30;
const PREV_RESTART_THRESHOLD_MS: u64 = 3_000;
const CYCLE_SEED_STRIDE: i64 = 1_000_003;

/// Java `String.hashCode()` over UTF-16 code units (used for fallback cycle seed parity).
fn java_string_hash(s: &str) -> i32 {
    let mut h: i32 = 0;
    for unit in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    h
}

fn push_bounded_unique(store: &mut VecDeque<String>, value: String) {
    if value.trim().is_empty() {
        return;
    }
    if store.iter().any(|existing| existing == &value) {
        return;
    }
    store.push_back(value);
    if store.len() > SEEN_MAX {
        let drop_count = store.len() - SEEN_RETAIN;
        store.drain(..drop_count);
    }
}

fn now_seed() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(1)
}

/// Single source of truth for the active desktop playback queue session.
///
/// Mirrors `core/playback/QueueManager.kt` + queue-mutation rules from `PlaybackController.kt`:
/// the materialized `entries` vector IS the display and playback order (no separate shuffled
/// index space). Every entry carries a unique `entry` occurrence UUID so duplicates stay distinct.
#[derive(Clone, Debug)]
pub struct QueueManager {
    queue: SavedQueue,
    source_items: Vec<SavedQueueEntry>,
    active_context: Option<QueueContext>,
    cycle_count: i64,
    session_generation: u64,
    /// Insertion-ordered LRU `(track_id, artist, score)` capped at `FEEDBACK_MAX` (80).
    feedback: VecDeque<(String, String, i32)>,
    seen_track_ids: VecDeque<String>,
    seen_canonical_ids: VecDeque<String>,
    continuation_token: Option<String>,
    current_seed_id: Option<String>,
    is_radio_mode: bool,
    is_video_mode: bool,
}

impl Default for QueueManager {
    fn default() -> Self {
        Self::new()
    }
}

impl QueueManager {
    pub fn new() -> Self {
        Self {
            queue: SavedQueue::default(),
            source_items: Vec::new(),
            active_context: None,
            cycle_count: 0,
            session_generation: 0,
            feedback: VecDeque::new(),
            seen_track_ids: VecDeque::new(),
            seen_canonical_ids: VecDeque::new(),
            continuation_token: None,
            current_seed_id: None,
            is_radio_mode: false,
            is_video_mode: false,
        }
    }

    /// Restores a previously saved checkpoint into a live `QueueManager`.
    /// Validates `current_entry` uniqueness via `SavedQueue::index_of_entry`.
    pub fn from_saved(mut saved: SavedQueue) -> Self {
        saved.repeat_mode = RepeatMode::from_u8(saved.repeat_mode).as_u8();
        let mut mgr = Self::new();
        if saved.entries.is_empty() {
            mgr.queue = saved;
            return mgr;
        }
        let valid_idx = saved
            .index_of_entry(saved.current_entry.as_deref())
            .or_else(|| {
                saved
                    .index_of_entry(Some(saved.entries[0].entry.as_str()))
            });
        let Some(start_index) = valid_idx else {
            // Duplicate or blank occurrence IDs: regenerate cleanly so queue remains usable.
            for entry in &mut saved.entries {
                entry.entry = generate_entry_id();
            }
            saved.current_entry = Some(saved.entries[0].entry.clone());
            let source_type = QueueSourceType::parse_loose(&saved.queue_type);
            let ctx = QueueContext {
                source_type,
                source_id: saved.source_id.clone(),
                ordered_media_ids: saved.entries.iter().map(|e| e.id.clone()).collect(),
                start_index: 0,
                session_nonce: 0,
                is_video: saved.video_mode,
                selected_row: saved.selected_row,
            };
            mgr.source_items = saved.entries.clone();
            mgr.queue = saved;
            mgr.active_context = Some(ctx);
            return mgr;
        };
        saved.current_entry = Some(saved.entries[start_index].entry.clone());
        let source_indices = saved.source_indices();
        let source_items: Vec<SavedQueueEntry> = if source_indices.is_empty() {
            saved.entries.clone()
        } else {
            source_indices
                .into_iter()
                .map(|i| saved.entries[i].clone())
                .collect()
        };
        let source_type = QueueSourceType::parse_loose(&saved.queue_type);
        let ctx = QueueContext {
            source_type,
            source_id: saved.source_id.clone(),
            ordered_media_ids: saved.entries.iter().map(|e| e.id.clone()).collect(),
            start_index,
            session_nonce: 0,
            is_video: saved.video_mode,
            selected_row: saved.selected_row,
        };
        mgr.set_context(ctx, saved.shuffled, source_items);
        mgr.queue = saved;
        mgr
    }

    /// Establishes a brand-new session, invalidating prior context, shuffle cycle, and radio state.
    /// Returns the new generation token.
    pub fn set_context(
        &mut self,
        context: QueueContext,
        shuffle: bool,
        source: Vec<SavedQueueEntry>,
    ) -> u64 {
        self.session_generation = self.session_generation.wrapping_add(1);
        self.is_video_mode = context.is_video;
        self.is_radio_mode = !context.source_type.is_bounded() || context.continues_after_playlist();
        self.cycle_count = 0;
        self.feedback.clear();
        self.seen_track_ids.clear();
        self.seen_canonical_ids.clear();
        self.continuation_token = None;
        self.current_seed_id = None;
        if self.is_radio_mode {
            for id in &context.ordered_media_ids {
                push_bounded_unique(&mut self.seen_track_ids, id.clone());
            }
            if let Some(seed) = context.media_id_at(context.start_index) {
                self.current_seed_id = Some(seed.to_owned());
                push_bounded_unique(&mut self.seen_track_ids, seed.to_owned());
            }
        }
        self.queue.queue_type = context.source_type.as_str().to_owned();
        self.queue.source_id = context.source_id.clone();
        self.queue.shuffled = shuffle;
        self.queue.video_mode = context.is_video;
        self.queue.selected_row = context.selected_row;
        self.source_items = source;
        self.active_context = Some(context);
        self.session_generation
    }

    /// Starts a single-track session (matches `PlaybackController.kt::playMediaItem`).
    pub fn play_single(&mut self, mut entry: SavedQueueEntry) -> SavedQueueEntry {
        if entry.entry.trim().is_empty() {
            entry.entry = generate_entry_id();
        }
        entry.rank = 0;
        entry.manual = false;
        let ctx = QueueContext {
            source_type: QueueSourceType::SingleTrack,
            source_id: Some(entry.id.clone()),
            ordered_media_ids: vec![entry.id.clone()],
            start_index: 0,
            session_nonce: 0,
            is_video: entry.video,
            selected_row: true,
        };
        self.set_context(ctx, false, vec![entry.clone()]);
        self.queue.current_entry = Some(entry.entry.clone());
        self.queue.entries = vec![entry.clone()];
        self.queue.position_ms = 0;
        entry
    }

    /// Starts a multi-item session (playlist, album, artist, folder, search, liked songs).
    /// Returns the first entry to play, or `None` if `entries` is empty.
    pub fn play_collection(
        &mut self,
        entries: Vec<SavedQueueEntry>,
        start_index: usize,
        source_type: QueueSourceType,
        source_id: Option<String>,
        shuffle: bool,
        selected_row: bool,
    ) -> Option<SavedQueueEntry> {
        if entries.is_empty() {
            return None;
        }
        let tagged: Vec<SavedQueueEntry> = entries
            .into_iter()
            .enumerate()
            .map(|(idx, mut e)| {
                e.entry = generate_entry_id();
                e.rank = idx as i32;
                e.manual = false;
                e
            })
            .collect();
        let first = start_index.min(tagged.len() - 1);
        let ctx = QueueContext {
            source_type,
            source_id,
            ordered_media_ids: tagged.iter().map(|e| e.id.clone()).collect(),
            start_index: first,
            session_nonce: now_seed(),
            is_video: tagged[first].video,
            selected_row,
        };
        self.set_context(ctx, shuffle, tagged.clone());
        let traversal = if shuffle && !selected_row {
            let order = self.current_cycle_order(tagged.len());
            order.into_iter().map(|i| tagged[i].clone()).collect()
        } else if shuffle && selected_row {
            let chosen = tagged[first].clone();
            let mut rest: Vec<SavedQueueEntry> = tagged
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != first)
                .map(|(_, e)| e.clone())
                .collect();
            let order = self.current_cycle_order(rest.len());
            rest = order.into_iter().map(|i| rest[i].clone()).collect();
            let mut out = Vec::with_capacity(tagged.len());
            out.push(chosen);
            out.extend(rest);
            out
        } else {
            QueueSession::starting_at(&tagged, first)
        };
        let head = traversal.first()?.clone();
        self.queue.current_entry = Some(head.entry.clone());
        self.queue.entries = traversal;
        self.queue.position_ms = 0;
        Some(head)
    }

    pub fn invalidate(&mut self) {
        self.session_generation = self.session_generation.wrapping_add(1);
        self.active_context = None;
        self.source_items.clear();
        self.queue = SavedQueue::default();
        self.cycle_count = 0;
        self.feedback.clear();
        self.seen_track_ids.clear();
        self.seen_canonical_ids.clear();
        self.continuation_token = None;
        self.current_seed_id = None;
        self.is_radio_mode = false;
        self.is_video_mode = false;
    }

    // ── Read accessors ───────────────────────────────────────────────────────

    pub fn snapshot(&self) -> SavedQueue {
        self.queue.clone()
    }

    pub fn progress(&self) -> Option<SavedProgress> {
        self.queue.current_entry.as_ref().map(|entry| SavedProgress {
            entry: entry.clone(),
            position_ms: self.queue.position_ms,
            repeat_mode: self.queue.repeat_mode.min(2),
        })
    }

    pub fn current_index(&self) -> Option<usize> {
        self.queue
            .index_of_entry(self.queue.current_entry.as_deref())
    }

    pub fn current_entry(&self) -> Option<&SavedQueueEntry> {
        let idx = self.current_index()?;
        self.queue.entries.get(idx)
    }

    pub fn entry_at(&self, index: usize) -> Option<&SavedQueueEntry> {
        self.queue.entries.get(index)
    }

    pub fn peek_next(&self) -> Option<&SavedQueueEntry> {
        let cur = self.current_index()?;
        if cur + 1 < self.queue.entries.len() {
            return self.queue.entries.get(cur + 1);
        }
        if self.repeat_mode() == RepeatMode::All {
            return self.queue.entries.first();
        }
        None
    }

    pub fn len(&self) -> usize {
        self.queue.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.entries.is_empty()
    }

    pub fn session_generation(&self) -> u64 {
        self.session_generation
    }

    pub fn has_context(&self) -> bool {
        self.active_context.is_some()
    }

    pub fn current_context(&self) -> Option<&QueueContext> {
        self.active_context.as_ref()
    }

    pub fn is_shuffle_enabled(&self) -> bool {
        self.queue.shuffled
    }

    pub fn repeat_mode(&self) -> RepeatMode {
        RepeatMode::from_u8(self.queue.repeat_mode)
    }

    pub fn is_radio_mode(&self) -> bool {
        self.is_radio_mode
    }

    pub fn is_video_mode(&self) -> bool {
        self.is_video_mode
    }

    pub fn set_position_ms(&mut self, position_ms: u64) {
        self.queue.position_ms = position_ms;
    }

    // ── Shuffle cycle ────────────────────────────────────────────────────────

    pub fn set_shuffle_enabled(&mut self, enabled: bool) {
        self.queue.shuffled = enabled;
        self.cycle_count = 0;
    }

    pub fn current_cycle_order(&self, count: usize) -> Vec<usize> {
        QueueSession::shuffle_order(count, self.cycle_seed(count))
    }

    pub fn increment_cycle(&mut self) {
        self.cycle_count = self.cycle_count.wrapping_add(1);
    }

    pub fn cycle_seed(&self, count: usize) -> i64 {
        let base = self
            .active_context
            .as_ref()
            .map(QueueSession::seed_for)
            .unwrap_or_else(|| {
                self.current_seed_id
                    .as_deref()
                    .map(|s| i64::from(java_string_hash(s)))
                    .unwrap_or(0)
            });
        base.wrapping_add(self.cycle_count.wrapping_mul(CYCLE_SEED_STRIDE))
            .wrapping_add(count as i64)
    }

    /// Toggles shuffle for upcoming entries only (`PlaybackController.kt::shuffleUpcoming`).
    /// Never replaces the currently playing item or disturbs user-queued slots.
    pub fn shuffle_upcoming(&mut self, seed: i64) -> bool {
        let enabled = !self.queue.shuffled;
        self.set_shuffle_enabled(enabled);
        let Some(cur) = self.current_index() else {
            return enabled;
        };
        let first = cur + 1;
        if first + 1 >= self.queue.entries.len() {
            return enabled;
        }
        let ranks: HashMap<String, usize> = self
            .source_items
            .iter()
            .enumerate()
            .map(|(i, item)| (item.entry.clone(), i))
            .collect();
        let pending = &self.queue.entries[first..];
        let ordered = QueueSession::pending_order(pending, &ranks, enabled, seed, |e| e.entry.as_str());
        self.queue.entries.splice(first.., ordered);
        enabled
    }

    // ── Repeat mode ──────────────────────────────────────────────────────────

    pub fn set_repeat_mode(&mut self, mode: RepeatMode) {
        self.queue.repeat_mode = mode.as_u8();
    }

    pub fn toggle_repeat_mode(&mut self) -> RepeatMode {
        let next = self.repeat_mode().next();
        self.set_repeat_mode(next);
        next
    }

    // ── Queue mutations ──────────────────────────────────────────────────────

    fn as_manual_entry(mut entry: SavedQueueEntry) -> SavedQueueEntry {
        entry.entry = generate_entry_id();
        entry.rank = -1;
        entry.manual = true;
        entry
    }

    /// Appends FIFO after the last consecutive user-queued item following the current item
    /// (matches `PlaybackController.kt::addToQueue`).
    pub fn add_to_queue(&mut self, entry: SavedQueueEntry) -> SavedQueueEntry {
        let tagged = Self::as_manual_entry(entry);
        let count = self.queue.entries.len();
        let target = match self.current_index() {
            Some(cur) => {
                let mut pos = cur + 1;
                for i in (cur + 1)..count {
                    if self.queue.entries[i].manual {
                        pos = i + 1;
                    } else {
                        break;
                    }
                }
                pos.min(count)
            }
            None => count,
        };
        self.queue.entries.insert(target, tagged.clone());
        if self.queue.current_entry.is_none() {
            self.queue.current_entry = Some(tagged.entry.clone());
        }
        tagged
    }

    /// Inserts immediately after the currently playing item
    /// (matches `PlaybackController.kt::addToQueueNext`).
    pub fn add_to_queue_next(&mut self, entry: SavedQueueEntry) -> SavedQueueEntry {
        let tagged = Self::as_manual_entry(entry);
        let next_idx = match self.current_index() {
            Some(cur) => (cur + 1).min(self.queue.entries.len()),
            None => 0,
        };
        self.queue.entries.insert(next_idx, tagged.clone());
        if self.queue.current_entry.is_none() {
            self.queue.current_entry = Some(tagged.entry.clone());
        }
        tagged
    }

    /// Appends generated radio recommendations without marking them as manual entries.
    /// Returns the number of new entries accepted into the active radio session.
    pub fn append_radio_entries(&mut self, entries: Vec<SavedQueueEntry>) -> usize {
        if !self.is_radio_mode || entries.is_empty() {
            return 0;
        }
        let mut added = 0;
        for mut entry in entries {
            if entry.id.trim().is_empty()
                || self.queue.entries.iter().any(|queued| queued.id == entry.id)
            {
                continue;
            }
            entry.entry = generate_entry_id();
            entry.rank = self.queue.entries.len() as i32;
            entry.manual = false;
            self.source_items.push(entry.clone());
            self.queue.entries.push(entry);
            added += 1;
        }
        added
    }

    /// Moves an item within the materialized queue; `current_entry` stays pinned by UUID.
    pub fn move_item(&mut self, from_index: usize, to_index: usize) -> bool {
        let count = self.queue.entries.len();
        if from_index >= count || to_index >= count || from_index == to_index {
            return false;
        }
        let item = self.queue.entries.remove(from_index);
        self.queue.entries.insert(to_index, item);
        true
    }

    /// Removes the item at `index` unless it is the currently playing item.
    pub fn remove_item(&mut self, index: usize) -> Option<SavedQueueEntry> {
        let count = self.queue.entries.len();
        if index >= count || self.current_index() == Some(index) {
            return None;
        }
        Some(self.queue.entries.remove(index))
    }

    /// Removes the first upcoming occurrence matching `track_id` after the current item
    /// (matches `PlaybackController.kt::removeFromQueue`).
    pub fn remove_upcoming_by_track_id(&mut self, track_id: &str) -> Option<SavedQueueEntry> {
        let start = self.current_index().map(|i| i + 1).unwrap_or(0);
        let offset = self.queue.entries[start..]
            .iter()
            .position(|e| e.id == track_id)?;
        Some(self.queue.entries.remove(start + offset))
    }

    /// Jumps directly to `index` and sets it as the active occurrence.
    pub fn jump_to(&mut self, index: usize) -> Option<SavedQueueEntry> {
        let entry = self.queue.entries.get(index)?.clone();
        self.queue.current_entry = Some(entry.entry.clone());
        self.queue.position_ms = 0;
        if self.is_radio_mode {
            push_bounded_unique(&mut self.seen_track_ids, entry.id.clone());
        }
        Some(entry)
    }

    // ── Transport navigation ─────────────────────────────────────────────────

    /// Advances to the next queue entry obeying repeat mode and shuffle cycle exhaustion.
    pub fn advance_next(&mut self, auto_transition: bool) -> Option<SavedQueueEntry> {
        if self.queue.entries.is_empty() {
            return None;
        }
        let cur = self.current_index().unwrap_or(0);
        if auto_transition && self.repeat_mode() == RepeatMode::One {
            self.queue.position_ms = 0;
            return self.queue.entries.get(cur).cloned();
        }
        if cur + 1 < self.queue.entries.len() {
            let next = self.queue.entries[cur + 1].clone();
            self.queue.current_entry = Some(next.entry.clone());
            self.queue.position_ms = 0;
            if auto_transition {
                if let Some(prev) = self.queue.entries.get(cur) {
                    let prev_id = prev.id.clone();
                    let prev_artist = prev.artist.clone();
                    self.record_listening_outcome(
                        &prev_id,
                        &prev_artist,
                        0,
                        ListeningOutcome::AutoTransition,
                    );
                }
            }
            if self.is_radio_mode {
                push_bounded_unique(&mut self.seen_track_ids, next.id.clone());
            }
            return Some(next);
        }
        if self.repeat_mode() == RepeatMode::All {
            if self.queue.shuffled && !self.source_items.is_empty() {
                self.increment_cycle();
                let order = self.current_cycle_order(self.source_items.len());
                let mut next_entries = Vec::with_capacity(order.len());
                for i in order {
                    let new_id = generate_entry_id();
                    self.source_items[i].entry = new_id.clone();
                    next_entries.push(self.source_items[i].clone());
                }
                self.queue.entries = next_entries;
            }
            let first = self.queue.entries.first()?.clone();
            self.queue.current_entry = Some(first.entry.clone());
            self.queue.position_ms = 0;
            return Some(first);
        }
        None
    }

    /// Navigates to the previous track or restarts the current one
    /// (matches `PlaybackController.kt::skipToPrevious` 3-second threshold + rapid-click override).
    pub fn advance_previous(&mut self, position_ms: u64, rapid_click: bool) -> PreviousAction {
        if self.queue.entries.is_empty() {
            return PreviousAction::None;
        }
        if !rapid_click && position_ms > PREV_RESTART_THRESHOLD_MS {
            self.queue.position_ms = 0;
            return PreviousAction::Restart;
        }
        let cur = self.current_index().unwrap_or(0);
        if cur > 0 {
            let prev = self.queue.entries[cur - 1].clone();
            self.queue.current_entry = Some(prev.entry.clone());
            self.queue.position_ms = 0;
            return PreviousAction::Play(prev);
        }
        if self.repeat_mode() == RepeatMode::All {
            let last = match self.queue.entries.last().cloned() {
                Some(entry) => entry,
                None => return PreviousAction::None,
            };
            self.queue.current_entry = Some(last.entry.clone());
            self.queue.position_ms = 0;
            return PreviousAction::Play(last);
        }
        self.queue.position_ms = 0;
        PreviousAction::Restart
    }

    // ── Radio feedback & seen history ────────────────────────────────────────

    /// Records a track outcome in the LRU(80) feedback map (`QueueManager.kt:61-71`).
    pub fn record_listening_outcome(
        &mut self,
        track_id: &str,
        artist: &str,
        position_ms: u64,
        outcome: ListeningOutcome,
    ) {
        if !self.is_radio_mode || track_id.trim().is_empty() {
            return;
        }
        let score = match outcome {
            ListeningOutcome::AutoTransition => 1,
            ListeningOutcome::EarlySeek if position_ms <= 30_000 => -2,
            _ => return,
        };
        if let Some(pos) = self.feedback.iter().position(|(id, _, _)| id == track_id) {
            self.feedback.remove(pos);
        }
        self.feedback
            .push_back((track_id.to_owned(), artist.to_owned(), score));
        if self.feedback.len() > FEEDBACK_MAX {
            self.feedback.pop_front();
        }
    }

    pub fn feedback_entries(&self) -> Vec<(String, String, i32)> {
        self.feedback.iter().cloned().collect()
    }

    pub fn record_seen(&mut self, track_id: &str, canonical_id: Option<&str>) {
        if !self.is_radio_mode {
            return;
        }
        push_bounded_unique(&mut self.seen_track_ids, track_id.to_owned());
        if let Some(cid) = canonical_id {
            push_bounded_unique(&mut self.seen_canonical_ids, cid.to_owned());
        }
    }

    pub fn has_seen_track(&self, track_id: &str) -> bool {
        self.seen_track_ids.iter().any(|id| id == track_id)
    }

    pub fn continuation_token(&self) -> Option<&str> {
        self.continuation_token.as_deref()
    }

    pub fn set_continuation_token(&mut self, token: Option<String>) {
        self.continuation_token = token;
    }

    pub fn current_seed_id(&self) -> Option<&str> {
        self.current_seed_id.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_entry(id: &str, title: &str) -> SavedQueueEntry {
        SavedQueueEntry {
            entry: String::new(),
            id: id.to_owned(),
            title: title.to_owned(),
            artist: format!("Artist {id}"),
            art: String::new(),
            rank: -1,
            video: false,
            downloaded: false,
            manual: false,
            album: None,
            language: None,
            duration_seconds: 180,
            album_id: None,
            artist_id: None,
            source_kind: "you_tube".to_owned(),
            provider_id: id.to_owned(),
            video_id: Some(id.to_owned()),
        }
    }

    #[test]
    fn repeat_mode_cycles_off_all_one_off() {
        assert_eq!(RepeatMode::Off.next(), RepeatMode::All);
        assert_eq!(RepeatMode::All.next(), RepeatMode::One);
        assert_eq!(RepeatMode::One.next(), RepeatMode::Off);
        assert_eq!(RepeatMode::from_u8(99), RepeatMode::Off);
    }

    #[test]
    fn add_to_queue_is_fifo_after_manual_and_next_inserts_first() {
        let mut mgr = QueueManager::new();
        mgr.play_collection(
            vec![make_entry("a", "A"), make_entry("b", "B"), make_entry("c", "C")],
            0,
            QueueSourceType::Playlist,
            Some("pl".into()),
            false,
            false,
        );
        mgr.add_to_queue(make_entry("m1", "M1"));
        mgr.add_to_queue(make_entry("m2", "M2"));
        mgr.add_to_queue_next(make_entry("n0", "N0"));

        let snap = mgr.snapshot();
        let ids: Vec<&str> = snap.entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "n0", "m1", "m2", "b", "c"]);
    }

    #[test]
    fn radio_recommendations_append_without_manual_flag_or_duplicate_ids() {
        let mut mgr = QueueManager::new();
        mgr.play_collection(
            vec![make_entry("seed", "Seed")],
            0,
            QueueSourceType::Search,
            None,
            false,
            true,
        );
        let first = make_entry("next", "Next");
        let duplicate = make_entry("seed", "Duplicate seed");
        assert_eq!(mgr.append_radio_entries(vec![first.clone(), duplicate]), 1);
        let snapshot = mgr.snapshot();
        assert_eq!(snapshot.entries.len(), 2);
        assert!(!snapshot.entries[1].manual);
        assert_eq!(snapshot.entries[1].id, "next");
    }

    #[test]
    fn shuffle_upcoming_preserves_current_and_manual_slots() {
        let mut mgr = QueueManager::new();
        mgr.play_collection(
            vec![
                make_entry("s0", "S0"),
                make_entry("s1", "S1"),
                make_entry("s2", "S2"),
                make_entry("s3", "S3"),
                make_entry("s4", "S4"),
            ],
            0,
            QueueSourceType::Playlist,
            Some("pl".into()),
            false,
            false,
        );
        mgr.add_to_queue_next(make_entry("manual", "Manual"));
        let current_before = mgr.current_entry().unwrap().entry.clone();

        assert!(mgr.shuffle_upcoming(42));
        assert_eq!(mgr.current_entry().unwrap().entry, current_before);
        let after = mgr.snapshot();
        assert_eq!(after.entries[1].id, "manual");
        assert!(after.entries[1].manual);

        assert!(!mgr.shuffle_upcoming(42));
        let restored_snap = mgr.snapshot();
        let restored: Vec<&str> = restored_snap.entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(restored, vec!["s0", "manual", "s1", "s2", "s3", "s4"]);
    }

    #[test]
    fn move_and_remove_preserve_current_entry_identity() {
        let mut mgr = QueueManager::new();
        mgr.play_collection(
            vec![make_entry("a", "A"), make_entry("b", "B"), make_entry("c", "C")],
            1,
            QueueSourceType::Playlist,
            None,
            false,
            false,
        );
        // starting_at(1) -> [b, c, a], current = b at index 0
        let cur_id = mgr.current_entry().unwrap().entry.clone();
        assert!(mgr.move_item(0, 2));
        assert_eq!(mgr.current_index(), Some(2));
        assert_eq!(mgr.current_entry().unwrap().entry, cur_id);

        // Cannot remove the currently playing item.
        assert!(mgr.remove_item(2).is_none());
        assert_eq!(mgr.remove_item(0).unwrap().id, "c");
        assert_eq!(mgr.current_index(), Some(1));
    }

    #[test]
    fn advance_next_and_previous_obey_repeat_and_thresholds() {
        let mut mgr = QueueManager::new();
        mgr.play_collection(
            vec![make_entry("a", "A"), make_entry("b", "B")],
            0,
            QueueSourceType::LikedSongs,
            None,
            false,
            false,
        );
        // Over 3s restarts instead of skipping back.
        assert_eq!(mgr.advance_previous(5_000, false), PreviousAction::Restart);
        assert_eq!(mgr.current_entry().unwrap().id, "a");

        // Advance to b, end with RepeatMode::Off returns None.
        assert_eq!(mgr.advance_next(false).unwrap().id, "b");
        assert!(mgr.advance_next(true).is_none());

        // Repeat One replays b on auto_transition, advances on manual skip.
        mgr.set_repeat_mode(RepeatMode::One);
        assert_eq!(mgr.advance_next(true).unwrap().id, "b");

        // Rapid previous skips even past 3s.
        match mgr.advance_previous(10_000, true) {
            PreviousAction::Play(entry) => assert_eq!(entry.id, "a"),
            other => panic!("expected Play(a), got {other:?}"),
        }

        // Repeat All wraps forward and backward.
        mgr.set_repeat_mode(RepeatMode::All);
        match mgr.advance_previous(0, false) {
            PreviousAction::Play(entry) => assert_eq!(entry.id, "b"),
            other => panic!("expected Play(b), got {other:?}"),
        }
        assert_eq!(mgr.advance_next(true).unwrap().id, "a");
    }

    #[test]
    fn repeat_all_shuffle_advances_to_new_cycle_and_preserves_duplicates() {
        let mut mgr = QueueManager::new();
        mgr.play_collection(
            vec![
                make_entry("x", "X1"),
                make_entry("x", "X2"),
                make_entry("y", "Y"),
                make_entry("z", "Z"),
            ],
            0,
            QueueSourceType::Playlist,
            Some("dup".into()),
            true,
            false,
        );
        let cycle0_ids: Vec<String> = mgr.snapshot().entries.iter().map(|e| e.entry.clone()).collect();
        let unique: std::collections::HashSet<_> = cycle0_ids.iter().collect();
        assert_eq!(unique.len(), 4);

        mgr.set_repeat_mode(RepeatMode::All);
        assert!(mgr.advance_next(true).is_some());
        assert!(mgr.advance_next(true).is_some());
        assert!(mgr.advance_next(true).is_some());
        // Exhausting item 3 triggers cycle 1 with fresh occurrence IDs.
        assert!(mgr.advance_next(true).is_some());
        assert_eq!(mgr.cycle_count, 1);
    }

    #[test]
    fn radio_feedback_and_seen_windows_are_bounded() {
        let mut mgr = QueueManager::new();
        mgr.play_single(make_entry("seed", "Seed"));
        assert!(mgr.is_radio_mode());
        for i in 0..95 {
            let id = format!("t{i}");
            mgr.record_listening_outcome(&id, "Artist", 5_000, ListeningOutcome::EarlySeek);
            mgr.record_seen(&id, Some(&format!("c{i}")));
        }
        assert_eq!(mgr.feedback_entries().len(), FEEDBACK_MAX);
        assert!(mgr.seen_track_ids.len() <= SEEN_MAX);
        assert_eq!(mgr.feedback_entries().last().unwrap().2, -2);
    }
}
