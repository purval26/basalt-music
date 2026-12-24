use std::{
    sync::{
        atomic::{AtomicU32, AtomicU64, AtomicU8, Ordering},
        OnceLock,
    },
    time::Instant,
};

use serde::Serialize;

use crate::TrackInfo;

static CLOCK_START: OnceLock<Instant> = OnceLock::new();

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackState {
    Idle,
    Playing,
    Paused,
}

impl PlaybackState {
    fn as_u8(self) -> u8 {
        match self {
            Self::Idle => 0,
            Self::Playing => 1,
            Self::Paused => 2,
        }
    }

    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Playing,
            2 => Self::Paused,
            _ => Self::Idle,
        }
    }
}

pub(crate) struct PlaybackClock {
    state: AtomicU8,
    position_ms: AtomicU64,
    duration_ms: AtomicU64,
    anchor_nanos: AtomicU64,
    output_sample_rate: AtomicU32,
}

impl PlaybackClock {
    pub(crate) fn new(output_sample_rate: u32) -> Self {
        CLOCK_START.get_or_init(Instant::now);
        Self {
            state: AtomicU8::new(PlaybackState::Idle.as_u8()),
            position_ms: AtomicU64::new(0),
            duration_ms: AtomicU64::new(0),
            anchor_nanos: AtomicU64::new(now_nanos()),
            output_sample_rate: AtomicU32::new(output_sample_rate),
        }
    }

    pub(crate) fn begin(&self, duration_ms: u64) {
        self.position_ms.store(0, Ordering::Relaxed);
        self.duration_ms.store(duration_ms, Ordering::Relaxed);
        self.anchor_nanos.store(now_nanos(), Ordering::Relaxed);
        self.state
            .store(PlaybackState::Playing.as_u8(), Ordering::Release);
    }

    pub(crate) fn set_state(&self, state: PlaybackState) {
        if state != PlaybackState::Playing {
            self.position_ms
                .store(self.position_ms(), Ordering::Relaxed);
        }
        self.anchor_nanos.store(now_nanos(), Ordering::Relaxed);
        self.state.store(state.as_u8(), Ordering::Release);
    }

    pub(crate) fn seek(&self, position_ms: u64) {
        let duration = self.duration_ms.load(Ordering::Relaxed);
        self.position_ms.store(
            if duration == 0 {
                position_ms
            } else {
                position_ms.min(duration)
            },
            Ordering::Relaxed,
        );
        self.anchor_nanos.store(now_nanos(), Ordering::Relaxed);
    }

    pub(crate) fn set_output_sample_rate(&self, sample_rate: u32) {
        self.output_sample_rate
            .store(sample_rate, Ordering::Relaxed);
    }

    /// Called by the device callback for frames actually copied from the SPSC queue.
    pub(crate) fn advance_output_frames(&self, frames: u64) {
        if frames == 0 || self.state() != PlaybackState::Playing {
            return;
        }
        let rate = u64::from(self.output_sample_rate.load(Ordering::Relaxed).max(1));
        let delta_ms = frames.saturating_mul(1_000) / rate;
        let duration = self.duration_ms.load(Ordering::Relaxed);
        let old = self.position_ms.load(Ordering::Relaxed);
        let next = old.saturating_add(delta_ms);
        self.position_ms.store(
            if duration == 0 {
                next
            } else {
                next.min(duration)
            },
            Ordering::Relaxed,
        );
        self.anchor_nanos.store(now_nanos(), Ordering::Relaxed);
    }

    pub(crate) fn position_ms(&self) -> u64 {
        let position = self.position_ms.load(Ordering::Relaxed);
        if self.state() != PlaybackState::Playing {
            return position;
        }

        let elapsed_ns = now_nanos().saturating_sub(self.anchor_nanos.load(Ordering::Relaxed));
        // AnchorClock behavior: extrapolate only briefly past the last audio callback.
        let extrapolated = position.saturating_add((elapsed_ns / 1_000_000).min(1_000));
        let duration = self.duration_ms.load(Ordering::Relaxed);
        if duration == 0 {
            extrapolated
        } else {
            extrapolated.min(duration)
        }
    }

    pub(crate) fn state(&self) -> PlaybackState {
        PlaybackState::from_u8(self.state.load(Ordering::Acquire))
    }
}

fn now_nanos() -> u64 {
    CLOCK_START
        .get()
        .map(|start| start.elapsed().as_nanos().min(u64::MAX as u128) as u64)
        .unwrap_or_default()
}

#[derive(Clone, Debug, Serialize)]
pub struct PlaybackSnapshot {
    pub state: PlaybackState,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub track: Option<TrackInfo>,
    pub output_sample_rate: u32,
    pub output_channels: usize,
    pub volume: f32,
    pub error: Option<String>,
    pub standby_promotions: u64,
    pub standby_ready: bool,
    pub track_completions: u64,
    pub crossfading: bool,
    pub crossfade_progress: f32,
    pub crossfade_is_automix: bool,
}

impl PlaybackSnapshot {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        clock: &PlaybackClock,
        track: Option<TrackInfo>,
        output_sample_rate: u32,
        output_channels: usize,
        volume: f32,
        error: Option<String>,
        standby_promotions: u64,
        standby_ready: bool,
        track_completions: u64,
        crossfading: bool,
        crossfade_progress: f32,
        crossfade_is_automix: bool,
    ) -> Self {
        let duration_ms = track.as_ref().map_or(0, |track| track.duration_ms);
        Self {
            state: clock.state(),
            position_ms: clock.position_ms(),
            duration_ms,
            track,
            output_sample_rate,
            output_channels,
            volume,
            error,
            standby_promotions,
            standby_ready,
            track_completions,
            crossfading,
            crossfade_progress,
            crossfade_is_automix,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PlaybackClock, PlaybackState};

    #[test]
    fn playback_clock_pauses_and_seeks_atomically() {
        let clock = PlaybackClock::new(48_000);
        clock.begin(20_000);
        clock.advance_output_frames(4_800);
        assert_eq!(clock.position_ms(), 100);
        clock.set_state(PlaybackState::Paused);
        let paused_at = clock.position_ms();
        clock.seek(7_000);
        assert_eq!(clock.position_ms(), 7_000);
        assert!(paused_at >= 100);
    }
}
