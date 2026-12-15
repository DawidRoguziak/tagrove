//! Which visible tiles of the gallery transitioned from unselected to selected by the
//! user, so only those run the selection mount animation. Pure state, no GUI.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// Duration during which a freshly selected tile runs its 90ms/80ms mount fade-in.
/// Slightly longer than the 90ms selection ring animation so the settled non-animated
/// branch takes over only after the animation has reached opacity 1.0.
pub const SELECTION_ANIMATION_WINDOW: Duration = Duration::from_millis(100);

/// Tracks which visible tiles transitioned from unselected to selected via user
/// interaction, so already-selected tiles entering the viewport during scrolling,
/// `SelectAll`, fast-scroll pause, or reduced motion render settled without mounting
/// fresh `AnimationElement`s.
#[derive(Default)]
pub struct SelectionTransitions {
    last_visible: HashMap<i64, bool>,
    animating_until: HashMap<i64, Instant>,
    last_selection_count: usize,
    suppress_until_settled: bool,
}

impl SelectionTransitions {
    pub fn reset(&mut self) {
        self.last_visible.clear();
        self.animating_until.clear();
        self.last_selection_count = 0;
        self.suppress_until_settled = false;
    }

    pub fn suppress_select_all(&mut self) {
        self.last_visible.clear();
        self.animating_until.clear();
        self.suppress_until_settled = true;
    }

    pub fn begin_frame(
        &mut self,
        now: Instant,
        allow_animation: bool,
        selection_count: usize,
        total: usize,
        selection_busy: bool,
    ) -> (HashMap<i64, bool>, bool) {
        // Bulk SelectAll triggered outside `GalleryView::select_all` (e.g. BulkDock
        // button) jumps selection count straight to `total` across multiple items.
        let jumped_to_all = total > 1
            && selection_count == total
            && selection_count > self.last_selection_count.saturating_add(1);
        self.last_selection_count = selection_count;
        if jumped_to_all {
            self.last_visible.clear();
            self.animating_until.clear();
        }
        let suppress = self.suppress_until_settled || jumped_to_all;
        if self.suppress_until_settled && !selection_busy {
            self.last_visible.clear();
            self.animating_until.clear();
            self.suppress_until_settled = false;
        }
        let frame_anim = allow_animation && !suppress;
        if !frame_anim {
            self.animating_until.clear();
        } else {
            self.animating_until.retain(|_, expires| *expires > now);
        }
        (HashMap::with_capacity(self.last_visible.len()), frame_anim)
    }

    pub fn observe_tile(
        &mut self,
        next_visible: &mut HashMap<i64, bool>,
        asset_id: i64,
        is_selected: bool,
        now: Instant,
        allow_animation: bool,
    ) -> bool {
        next_visible.insert(asset_id, is_selected);
        if !is_selected || !allow_animation {
            self.animating_until.remove(&asset_id);
            return false;
        }
        if self.last_visible.get(&asset_id) == Some(&false) {
            self.animating_until
                .insert(asset_id, now + SELECTION_ANIMATION_WINDOW);
        }
        self.animating_until
            .get(&asset_id)
            .is_some_and(|&expires| expires > now)
    }

    pub fn finish_frame(&mut self, next_visible: HashMap<i64, bool>) {
        self.animating_until
            .retain(|id, _| next_visible.get(id) == Some(&true));
        self.last_visible = next_visible;
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{SelectionTransitions, SELECTION_ANIMATION_WINDOW};

    #[test]
    fn selection_transitions_animates_only_direct_toggles_and_skips_scroll_in_select_all_and_pause()
    {
        let mut tracker = SelectionTransitions::default();
        let t0 = Instant::now();

        // Frame 0: tiles 1, 2, 3 visible; tile 1 is ALREADY selected (e.g. returned from Settings).
        // None were previously visible-unselected, so none animate.
        let (mut next, allow) = tracker.begin_frame(t0, true, 1, 10, false);
        assert!(!tracker.observe_tile(&mut next, 1, true, t0, allow));
        assert!(!tracker.observe_tile(&mut next, 2, false, t0, allow));
        assert!(!tracker.observe_tile(&mut next, 3, false, t0, allow));
        tracker.finish_frame(next);

        // Frame 1: user clicks tile 2 (false -> true while visible) -> tile 2 animates, tile 1 stays settled.
        let t1 = t0 + Duration::from_millis(16);
        let (mut next, allow) = tracker.begin_frame(t1, true, 2, 10, false);
        assert!(!tracker.observe_tile(&mut next, 1, true, t1, allow));
        assert!(tracker.observe_tile(&mut next, 2, true, t1, allow));
        assert!(!tracker.observe_tile(&mut next, 3, false, t1, allow));
        tracker.finish_frame(next);

        // Frame 2 (mid-animation, 50ms later): tile 2 keeps animating, and tile 4 scrolls into
        // view ALREADY selected -> tile 4 does NOT animate.
        let t2 = t1 + Duration::from_millis(50);
        let (mut next, allow) = tracker.begin_frame(t2, true, 3, 10, false);
        assert!(tracker.observe_tile(&mut next, 2, true, t2, allow));
        assert!(!tracker.observe_tile(&mut next, 4, true, t2, allow));
        assert!(!tracker.observe_tile(&mut next, 3, false, t2, allow));
        tracker.finish_frame(next);

        // Frame 3 (after animation window): tile 2 is now settled.
        let t3 = t1 + SELECTION_ANIMATION_WINDOW + Duration::from_millis(1);
        let (mut next, allow) = tracker.begin_frame(t3, true, 3, 10, false);
        assert!(!tracker.observe_tile(&mut next, 2, true, t3, allow));
        assert!(!tracker.observe_tile(&mut next, 3, false, t3, allow));
        tracker.finish_frame(next);

        // Frame 4: fast-scroll pause disables selection mount animations completely.
        let t4 = t3 + Duration::from_millis(16);
        let (mut next, allow) = tracker.begin_frame(t4, false, 4, 10, false);
        assert!(!tracker.observe_tile(&mut next, 3, true, t4, allow));
        tracker.finish_frame(next);

        // Frame 5: Ctrl+A (`SelectAll`) suppresses animations across pending async range read
        // and the settled frame where all tiles become selected.
        let t5 = t4 + Duration::from_millis(16);
        let (mut next, allow) = tracker.begin_frame(t5, true, 0, 10, false);
        assert!(!tracker.observe_tile(&mut next, 5, false, t5, allow));
        assert!(!tracker.observe_tile(&mut next, 6, false, t5, allow));
        tracker.finish_frame(next);

        tracker.suppress_select_all();
        // Busy frame while ReadIdRange is in flight:
        let t6 = t5 + Duration::from_millis(16);
        let (mut next, allow) = tracker.begin_frame(t6, true, 0, 10, true);
        assert!(!tracker.observe_tile(&mut next, 5, false, t6, allow));
        assert!(!tracker.observe_tile(&mut next, 6, false, t6, allow));
        tracker.finish_frame(next);
        // Settled frame when SelectAll completes:
        let t7 = t6 + Duration::from_millis(16);
        let (mut next, allow) = tracker.begin_frame(t7, true, 10, 10, false);
        assert!(!tracker.observe_tile(&mut next, 5, true, t7, allow));
        assert!(!tracker.observe_tile(&mut next, 6, true, t7, allow));
        tracker.finish_frame(next);
    }
}
