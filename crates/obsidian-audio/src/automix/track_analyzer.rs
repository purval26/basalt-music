use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::automix::analyzer::analyze_file_with_limit;
use crate::automix::TrackAnalysis;

const MAX_MEMORY_ANALYSES: usize = 48;

/// CPU budget for AutoMix's background PCM analysis and transition processing.
/// Mirrors `core/audio/AutomixPerformanceMode.kt`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomixPerformanceMode {
    /// 1 thread • lowest heat and battery use; yields to playback.
    #[serde(alias = "low_power", alias = "EFFICIENT")]
    Efficient,
    /// 2 threads • recommended balance of speed, heat, and battery.
    #[default]
    #[serde(alias = "BALANCED")]
    Balanced,
    /// 4 threads • fastest / full-duration analysis.
    #[serde(alias = "high_accuracy", alias = "PERFORMANCE")]
    Performance,
}

impl AutomixPerformanceMode {
    pub const fn inference_threads(self) -> usize {
        match self {
            Self::Efficient => 1,
            Self::Balanced => 2,
            Self::Performance => 4,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Efficient => "Efficient",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::Efficient => "1 thread • lowest heat and battery use",
            Self::Balanced => "2 threads • recommended balance of speed, heat and battery",
            Self::Performance => "4 threads • fastest analysis • higher heat and battery use",
        }
    }

    /// Whether background analysis should yield to playback rather than compete with it.
    pub const fn yields_to_playback(self) -> bool {
        matches!(self, Self::Efficient)
    }

    /// Maximum audio duration (seconds) decoded per track for DSP analysis.
    pub const fn max_analysis_seconds(self) -> f64 {
        match self {
            Self::Efficient => 180.0,
            Self::Balanced => 360.0,
            Self::Performance => 600.0,
        }
    }

    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "efficient" | "low_power" | "lowpower" => Self::Efficient,
            "performance" | "high_accuracy" | "highaccuracy" => Self::Performance,
            _ => Self::Balanced,
        }
    }

    const fn as_u8(self) -> u8 {
        match self {
            Self::Efficient => 0,
            Self::Balanced => 1,
            Self::Performance => 2,
        }
    }

    const fn from_u8(val: u8) -> Self {
        match val {
            0 => Self::Efficient,
            2 => Self::Performance,
            _ => Self::Balanced,
        }
    }
}

/// Thread-safe background track analyzer cache with 48-entry LRU eviction,
/// in-flight deduplication, and `AutomixPerformanceMode` scaling.
/// Mirrors `core/playback/TrackAnalyzer.kt`.
pub struct TrackAnalyzer {
    mode: AtomicU8,
    results: Mutex<VecDeque<(String, TrackAnalysis)>>,
    running: Mutex<HashSet<String>>,
}

impl Default for TrackAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl TrackAnalyzer {
    pub fn new() -> Self {
        Self::with_mode(AutomixPerformanceMode::Balanced)
    }

    pub fn with_mode(mode: AutomixPerformanceMode) -> Self {
        Self {
            mode: AtomicU8::new(mode.as_u8()),
            results: Mutex::new(VecDeque::with_capacity(MAX_MEMORY_ANALYSES)),
            running: Mutex::new(HashSet::new()),
        }
    }

    pub fn performance_mode(&self) -> AutomixPerformanceMode {
        AutomixPerformanceMode::from_u8(self.mode.load(Ordering::Acquire))
    }

    pub fn set_performance_mode(&self, mode: AutomixPerformanceMode) {
        self.mode.store(mode.as_u8(), Ordering::Release);
    }

    pub fn is_analyzing(&self, track_id: &str) -> bool {
        let id = track_id.trim();
        if id.is_empty() {
            return false;
        }
        self.running
            .lock()
            .map(|set| set.contains(id))
            .unwrap_or(false)
    }

    /// Look up a cached real DSP analysis, invalidating if `duration_ms` drifts > 5s.
    pub fn get_cached(&self, track_id: &str, duration_ms: i64) -> Option<TrackAnalysis> {
        let id = track_id.trim();
        if id.is_empty() {
            return None;
        }
        let duration_sec = (duration_ms.max(0) as f64) / 1_000.0;
        let mut cache = self.results.lock().ok()?;
        let pos = cache.iter().position(|(k, _)| k == id)?;
        let entry = cache.remove(pos)?;
        let matches = duration_sec <= 0.0
            || entry.1.duration <= 0.0
            || (entry.1.duration - duration_sec).abs() <= 5.0;
        if !matches {
            return None;
        }
        let analysis = entry.1.clone();
        cache.push_back(entry);
        Some(analysis)
    }

    /// Store an analysis in the bounded 48-entry LRU cache.
    pub fn register(&self, track_id: &str, analysis: TrackAnalysis) {
        let id = track_id.trim();
        if id.is_empty() {
            return;
        }
        if let Ok(mut cache) = self.results.lock() {
            if let Some(pos) = cache.iter().position(|(k, _)| k == id) {
                cache.remove(pos);
            } else if cache.len() >= MAX_MEMORY_ANALYSES {
                cache.pop_front();
            }
            cache.push_back((id.to_owned(), analysis));
        }
    }

    /// Decode and analyze real PCM for `file_path` under the active `AutomixPerformanceMode`.
    /// Returns `Ok(None)` if this track is already being analyzed on another worker.
    pub fn analyze_and_cache(
        &self,
        track_id: &str,
        file_path: impl AsRef<Path>,
    ) -> Result<Option<TrackAnalysis>, String> {
        let id = track_id.trim();
        if id.is_empty() {
            return Err("Track ID must not be empty".to_owned());
        }
        {
            let mut running = self
                .running
                .lock()
                .map_err(|_| "TrackAnalyzer lock poisoned".to_owned())?;
            if !running.insert(id.to_owned()) {
                return Ok(None);
            }
        }

        let mode = self.performance_mode();
        if mode.yields_to_playback() {
            std::thread::yield_now();
        }
        let result = analyze_file_with_limit(id, file_path, mode.max_analysis_seconds());

        if let Ok(mut running) = self.running.lock() {
            running.remove(id);
        }

        let analysis = result?;
        self.register(id, analysis.clone());
        Ok(Some(analysis))
    }

    pub fn trim_memory(&self) {
        if let Ok(mut cache) = self.results.lock() {
            cache.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automix_performance_mode_matches_reference_budgets() {
        assert_eq!(AutomixPerformanceMode::Efficient.inference_threads(), 1);
        assert!(AutomixPerformanceMode::Efficient.yields_to_playback());
        assert_eq!(AutomixPerformanceMode::Balanced.inference_threads(), 2);
        assert!(!AutomixPerformanceMode::Balanced.yields_to_playback());
        assert_eq!(AutomixPerformanceMode::Performance.inference_threads(), 4);
        assert!(!AutomixPerformanceMode::Performance.yields_to_playback());

        assert_eq!(
            AutomixPerformanceMode::from_name("low_power"),
            AutomixPerformanceMode::Efficient
        );
        assert_eq!(
            AutomixPerformanceMode::from_name("high_accuracy"),
            AutomixPerformanceMode::Performance
        );
        assert_eq!(
            AutomixPerformanceMode::from_name("unknown"),
            AutomixPerformanceMode::Balanced
        );
    }

    #[test]
    fn track_analyzer_lru_evicts_oldest_and_checks_duration() {
        let analyzer = TrackAnalyzer::new();
        for i in 0..=MAX_MEMORY_ANALYSES {
            let id = format!("t{i}");
            let mut a = TrackAnalysis::default();
            a.track_id = id.clone();
            a.duration = 120.0;
            analyzer.register(&id, a);
        }
        // Oldest entry t0 should have been evicted.
        assert!(analyzer.get_cached("t0", 120_000).is_none());
        // Newest entry present and matches duration.
        assert!(analyzer.get_cached("t48", 120_000).is_some());
        // Drifted duration > 5s invalidates cache entry.
        assert!(analyzer.get_cached("t48", 140_000).is_none());
    }
}
