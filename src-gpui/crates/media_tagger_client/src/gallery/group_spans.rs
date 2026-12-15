//! The size of a media group across rows, from the rows the page cache holds: what the
//! plate tooltip of the gallery counts. Pure state, no GUI.

use std::collections::HashMap;

/// The size of a media group as far as the loaded rows tell: `at_least` when its scan
/// stopped on a row that is not loaded, so the group may hold more items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupCount {
    pub items: usize,
    pub at_least: bool,
}

impl GroupCount {
    /// A count that ends on both sides at a row of another group or the result's end.
    pub fn exact(items: usize) -> Self {
        Self {
            items,
            at_least: false,
        }
    }

    /// The plate tooltip's title: `Media group (N items)`, or `(N+ items)` for a lower
    /// bound.
    pub fn title_key(self) -> &'static str {
        if self.at_least {
            "tooltips.mediaGroupCountAtLeast"
        } else {
            "tooltips.mediaGroupCount"
        }
    }
}

/// Memoizes contiguous cached media-group spans `(left, right, partial)` per
/// `PageCache::version` and result count so `GalleryView::grid_body` never re-scans a
/// multi-row group on every rendered row or frame. `partial`: the scan stopped on a row
/// that is not loaded, so the group may go on beyond it.
#[derive(Default)]
pub struct GroupSpanCache {
    version: u64,
    count: usize,
    spans: HashMap<String, Vec<(usize, usize, bool)>>,
}

impl GroupSpanCache {
    pub fn group_total<'a>(
        &mut self,
        version: u64,
        count: usize,
        key: &str,
        run_start: usize,
        run_end: usize,
        mut group_at: impl FnMut(usize) -> Option<Option<&'a str>>,
    ) -> GroupCount {
        if self.version != version || self.count != count {
            self.version = version;
            self.count = count;
            self.spans.clear();
        }
        if let Some(runs) = self.spans.get(key) {
            if let Some(&(left, right, partial)) = runs
                .iter()
                .find(|&&(left, right, _)| left <= run_start && run_end <= right)
            {
                return GroupCount {
                    items: right - left + 1,
                    at_least: partial,
                };
            }
        }
        // `group_at` answers `None` for a row that is not loaded (the group may go on
        // behind it, so the count it ends is only a lower bound) and `Some(group)` for a
        // loaded one, whose other group or none ends the group for certain.
        let mut partial = false;
        let mut left = run_start;
        while left > 0 {
            match group_at(left - 1) {
                Some(Some(other)) if other == key => left -= 1,
                Some(_) => break,
                None => {
                    partial = true;
                    break;
                }
            }
        }
        let mut right = run_end;
        while right + 1 < count {
            match group_at(right + 1) {
                Some(Some(other)) if other == key => right += 1,
                Some(_) => break,
                None => {
                    partial = true;
                    break;
                }
            }
        }
        self.spans
            .entry(key.to_owned())
            .or_default()
            .push((left, right, partial));
        GroupCount {
            items: right - left + 1,
            at_least: partial,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GroupCount, GroupSpanCache};

    #[test]
    fn group_span_cache_deduplicates_rows_across_frames_and_invalidates_on_version() {
        let mut cache = GroupSpanCache::default();
        // A 12-item group spanning 3 rows of 4 items (indices 2..=13).
        let groups: Vec<Option<&str>> = (0..16)
            .map(|i| (2..=13).contains(&i).then_some("trip"))
            .collect();
        let mut probes = 0usize;

        // First row of the group (2..=3): scans once to find (2, 13) -> total 12.
        let total_row0 = cache.group_total(1, groups.len(), "trip", 2, 3, |idx| {
            probes += 1;
            Some(groups[idx])
        });
        assert_eq!(total_row0, GroupCount::exact(12));
        let probes_after_first = probes;
        assert!(probes_after_first > 0);

        // Subsequent rows in the same frame and subsequent frames hit cache with zero probes.
        for (start, end) in [(4, 7), (8, 11), (12, 13), (2, 3)] {
            let total = cache.group_total(1, groups.len(), "trip", start, end, |idx| {
                probes += 1;
                Some(groups[idx])
            });
            assert_eq!(total, GroupCount::exact(12));
        }
        assert_eq!(
            probes, probes_after_first,
            "memoized rows must not re-scan cached group spans"
        );

        // Bumping query version (e.g. a newly loaded page extending the group) invalidates cache.
        let extended: Vec<Option<&str>> = (0..20)
            .map(|i| (2..=17).contains(&i).then_some("trip"))
            .collect();
        let total_v2 = cache.group_total(2, extended.len(), "trip", 4, 7, |idx| {
            probes += 1;
            Some(extended[idx])
        });
        assert_eq!(total_v2, GroupCount::exact(16));
        assert!(probes > probes_after_first);
    }

    #[test]
    fn group_span_cache_counts_a_lower_bound_when_the_scan_meets_an_unloaded_row() {
        let mut cache = GroupSpanCache::default();
        // Group "trip" at 2..=13; rows 5 and 6 are not loaded (`None`), 0..=1 and 14..
        // belong to no group. The plate at 7..=9 sees 7..=13 and an unloaded row before.
        let rows: Vec<Option<Option<&str>>> = (0..16)
            .map(|i| match i {
                5 | 6 => None,
                2..=13 => Some(Some("trip")),
                _ => Some(None),
            })
            .collect();
        let after_gap = cache.group_total(1, rows.len(), "trip", 7, 9, |idx| rows[idx]);
        assert_eq!(
            after_gap,
            GroupCount {
                items: 7,
                at_least: true
            }
        );
        assert_eq!(after_gap.title_key(), "tooltips.mediaGroupCountAtLeast");
        // The cached span keeps the flag for the rows inside it.
        let memo = cache.group_total(1, rows.len(), "trip", 10, 13, |_| {
            panic!("a cached span is not scanned again")
        });
        assert_eq!(memo, after_gap);
        // The plate before the gap: ends at the unloaded row 5 on its right.
        let before_gap = cache.group_total(1, rows.len(), "trip", 2, 3, |idx| rows[idx]);
        assert_eq!(
            before_gap,
            GroupCount {
                items: 3,
                at_least: true
            }
        );

        // Once the pages arrive (a new version), the same group counts exactly.
        let loaded: Vec<Option<Option<&str>>> = (0..16)
            .map(|i| Some((2..=13).contains(&i).then_some("trip")))
            .collect();
        let whole = cache.group_total(2, loaded.len(), "trip", 7, 9, |idx| loaded[idx]);
        assert_eq!(whole, GroupCount::exact(12));
        assert_eq!(whole.title_key(), "tooltips.mediaGroupCount");
    }
}
