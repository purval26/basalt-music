/// O(log n) timestamp -> original line index lookup matching `LyricLineLookup.kt`.
#[derive(Clone, Debug)]
pub struct LyricLineLookup {
    start_times: Vec<i64>,
    original_indices: Vec<usize>,
}

impl LyricLineLookup {
    pub fn build<T>(
        lines: &[T],
        start_time_ms_of: impl Fn(&T) -> i64,
        is_skip: impl Fn(&T) -> bool,
    ) -> Self {
        let mut entries: Vec<(i64, usize)> = Vec::with_capacity(lines.len());
        for (idx, line) in lines.iter().enumerate() {
            if is_skip(line) {
                continue;
            }
            let t = start_time_ms_of(line);
            if t < 0 {
                continue;
            }
            entries.push((t, idx));
        }
        // Stable sort by timestamp so unsorted input degrades safely while breaking ties by order.
        entries.sort_by_key(|&(t, _)| t);
        let mut start_times = Vec::with_capacity(entries.len());
        let mut original_indices = Vec::with_capacity(entries.len());
        for (t, idx) in entries {
            start_times.push(t);
            original_indices.push(idx);
        }
        Self {
            start_times,
            original_indices,
        }
    }

    pub fn len(&self) -> usize {
        self.start_times.len()
    }

    pub fn is_empty(&self) -> bool {
        self.start_times.is_empty()
    }

    /// Returns the index in the original slice of the latest non-skipped line with
    /// `start_time_ms <= position_ms`, or `None` if before the first line.
    pub fn active_index_at(&self, position_ms: i64) -> Option<usize> {
        let mut low = 0usize;
        let mut high = self.start_times.len();
        let mut result: Option<usize> = None;
        while low < high {
            let mid = low + (high - low) / 2;
            if self.start_times[mid] <= position_ms {
                result = Some(mid);
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        result.map(|idx| self.original_indices[idx])
    }
}
