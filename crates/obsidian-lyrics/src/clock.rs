use std::sync::RwLock;

/// Immutable playback timing anchor matching `core/music/lyrics/AnchorClock.kt`.
#[derive(Clone, Copy, Debug)]
struct Anchor {
    position_ms: i64,
    at_nanos: u64,
    speed: f32,
    playing: bool,
}

/// Authoritative lyric position clock extrapolated from player anchors.
/// Clamps elapsed extrapolation to `0..=1_000 ms` so OS stalls never jump lyrics.
pub struct AnchorClock {
    anchor: RwLock<Anchor>,
}

impl Default for AnchorClock {
    fn default() -> Self {
        Self::new(0)
    }
}

impl AnchorClock {
    pub fn new(initial_nanos: u64) -> Self {
        Self {
            anchor: RwLock::new(Anchor {
                position_ms: 0,
                at_nanos: initial_nanos,
                speed: 1.0,
                playing: false,
            }),
        }
    }

    pub fn re_anchor(&self, position_ms: i64, speed: f32, playing: bool, now_nanos: u64) {
        if let Ok(mut guard) = self.anchor.write() {
            *guard = Anchor {
                position_ms: position_ms.max(0),
                at_nanos: now_nanos,
                speed: if speed > 0.001 && speed.is_finite() {
                    speed
                } else {
                    1.0
                },
                playing,
            };
        }
    }

    pub fn is_playing(&self) -> bool {
        self.anchor.read().map(|a| a.playing).unwrap_or(false)
    }

    pub fn anchored_position_ms(&self) -> i64 {
        self.anchor.read().map(|a| a.position_ms).unwrap_or(0)
    }

    pub fn position_at(&self, now_nanos: u64) -> i64 {
        let a = match self.anchor.read() {
            Ok(guard) => *guard,
            Err(_) => return 0,
        };
        if !a.playing {
            return a.position_ms;
        }
        let elapsed_ms = (now_nanos.saturating_sub(a.at_nanos) / 1_000_000) as i64;
        let clamped_elapsed = elapsed_ms.clamp(0, 1_000);
        a.position_ms + (clamped_elapsed as f32 * a.speed) as i64
    }
}
