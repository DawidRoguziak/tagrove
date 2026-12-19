//! The hand-over of rendered frames from the player's render thread to the UI thread.
//!
//! The render thread [`FrameSlot::publish`]es every frame it renders; the UI thread
//! [`FrameSlot::take`]s the newest one when it draws. At most one frame waits: a
//! frame the UI thread did not take in time is replaced by the newer one and dropped.
//! The wake that tells the UI thread a frame waits is raised once and not again
//! before the frame was taken, so a burst of frames costs the UI thread one wake and
//! one redraw, and never floods its queue ahead of the runtime's replies or the
//! user's input (ADR 0012 for the Tauri surface, ADR 0057 here).

use std::{
    fmt::{Debug, Formatter},
    sync::{Arc, Mutex, MutexGuard},
};

/// One rendered frame: `width` x `height` pixels of the video inside a border of
/// `border` pixels on every side that repeats the pixel of the edge it lies at; four
/// bytes a pixel in the order blue, green, red, alpha, rows top to bottom without
/// padding, alpha always 0xff. The border keeps a frame drawn larger than its pixels
/// from sampling a neighbour on a shared texture page (ADR 0050, ADR 0057).
#[derive(Clone, PartialEq, Eq)]
pub struct VideoFrame {
    /// The player session the frame belongs to.
    pub session: u64,
    /// The video's pixels, without the border.
    pub width: u32,
    pub height: u32,
    /// Pixels of border on every side; `bgra` holds `texture_size` pixels.
    pub border: u32,
    pub bgra: Vec<u8>,
}

impl VideoFrame {
    /// A frame of one colour, for tests and diagnostics.
    pub fn filled(session: u64, width: u32, height: u32, bgra: [u8; 4]) -> Self {
        let count = width as usize * height as usize;
        let mut bytes = Vec::with_capacity(count * 4);
        for _ in 0..count {
            bytes.extend_from_slice(&bgra);
        }
        Self {
            session,
            width,
            height,
            border: 0,
            bgra: bytes,
        }
    }

    /// The pixels of the frame's bytes: the video's and its border on every side.
    pub fn texture_size(&self) -> (u32, u32) {
        let border = self.border.saturating_mul(2);
        (
            self.width.saturating_add(border),
            self.height.saturating_add(border),
        )
    }

    /// Whether the byte count fits the size and the border.
    pub fn is_well_formed(&self) -> bool {
        let (width, height) = self.texture_size();
        self.width > 0
            && self.height > 0
            && (width as usize)
                .checked_mul(height as usize)
                .and_then(|pixels| pixels.checked_mul(4))
                == Some(self.bgra.len())
    }
}

impl Debug for VideoFrame {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoFrame")
            .field("session", &self.session)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("border", &self.border)
            .field("bytes", &self.bgra.len())
            .finish()
    }
}

type Wake = Arc<dyn Fn() + Send + Sync>;

const FRAME_BUFFER_POOL_LIMIT: usize = 3;

#[derive(Default)]
struct SlotState {
    frame: Option<VideoFrame>,
    /// Up to [`FRAME_BUFFER_POOL_LIMIT`] recycled BGRA buffers from frames that never
    /// became a `gpui::RenderImage` (untaken frames replaced in the slot during UI lag
    /// or bursts, and discarded stale-session frames). Displayed frames move their
    /// `Vec<u8>` into `gpui::RenderImage`, which does not expose buffer extraction.
    pool: Vec<Vec<u8>>,
    /// A wake was raised for the waiting frame and it has not been taken since.
    wake_owed: bool,
    wake: Option<Wake>,
    published: u64,
    replaced: u64,
    wakes: u64,
}

impl SlotState {
    fn recycle(&mut self, buf: Vec<u8>) {
        if buf.capacity() > 0 && self.pool.len() < FRAME_BUFFER_POOL_LIMIT {
            self.pool.push(buf);
        }
    }
}

/// "Latest wins" slot of rendered frames. Cloning it shares the slot.
#[derive(Clone, Default)]
pub struct FrameSlot {
    state: Arc<Mutex<SlotState>>,
}

impl FrameSlot {
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, SlotState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// What wakes the UI thread when a frame waits; called on the publishing thread,
    /// outside the slot's lock. Replaces the wake before it.
    pub fn set_wake(&self, wake: impl Fn() + Send + Sync + 'static) {
        self.state().wake = Some(Arc::new(wake));
    }

    /// Hands over `frame`, replacing one that waits. Returns whether the wake was
    /// raised: only for the first frame since the last [`Self::take`].
    pub fn publish(&self, frame: VideoFrame) -> bool {
        let wake = {
            let mut state = self.state();
            state.published += 1;
            if let Some(replaced) = state.frame.replace(frame) {
                state.replaced += 1;
                state.recycle(replaced.bgra);
            }
            if state.wake_owed {
                None
            } else {
                state.wake_owed = true;
                state.wakes += 1;
                Some(state.wake.clone())
            }
        };
        match wake {
            Some(wake) => {
                if let Some(wake) = wake {
                    wake();
                }
                true
            }
            None => false,
        }
    }

    /// The newest frame, if one waits; the next published frame wakes again.
    pub fn take(&self) -> Option<VideoFrame> {
        let mut state = self.state();
        state.wake_owed = false;
        state.frame.take()
    }

    /// Whether a frame waits.
    pub fn has_frame(&self) -> bool {
        self.state().frame.is_some()
    }

    /// Drops a waiting frame of a session other than `session`.
    /// When `session` is `None` (playback closed), drops any waiting frame without
    /// recycling and clears the buffer pool so idle sessions do not pin memory.
    pub fn retain_session(&self, session: Option<u64>) {
        let mut state = self.state();
        if session.is_none() {
            state.frame = None;
            state.pool.clear();
            return;
        }
        if state
            .frame
            .as_ref()
            .is_some_and(|frame| Some(frame.session) != session)
        {
            if let Some(dropped) = state.frame.take() {
                state.recycle(dropped.bgra);
            }
        }
    }

    /// Checks out a pooled buffer sized for at least `min_capacity` bytes (and at most
    /// `2 * min_capacity`), or returns an empty `Vec` after clearing mismatched pooled
    /// buffers if none fit.
    pub fn checkout_buffer(&self, min_capacity: usize) -> Vec<u8> {
        let mut state = self.state();
        let max_capacity = min_capacity.saturating_mul(2);
        if let Some(pos) = state
            .pool
            .iter()
            .position(|buf| buf.capacity() >= min_capacity && buf.capacity() <= max_capacity)
        {
            return state.pool.swap_remove(pos);
        }
        // Discard stale buffers from a different resolution (either undersized or
        // oversized) so we do not pin old allocations or block new sizes from pooling.
        state.pool.clear();
        Vec::new()
    }

    /// Returns an unused BGRA buffer (for example from a discarded stale-session frame)
    /// to the bounded pool.
    pub fn recycle_buffer(&self, buf: Vec<u8>) {
        self.state().recycle(buf);
    }

    /// Frames published, frames replaced before they were taken, and wakes raised.
    pub fn counts(&self) -> (u64, u64, u64) {
        let state = self.state();
        (state.published, state.replaced, state.wakes)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    use super::{FrameSlot, VideoFrame};

    fn frame(session: u64, shade: u8) -> VideoFrame {
        VideoFrame::filled(session, 2, 1, [shade, shade, shade, 0xff])
    }

    #[test]
    fn the_newest_frame_wins_and_a_burst_raises_one_wake() {
        let slot = FrameSlot::new();
        let wakes = Arc::new(AtomicUsize::new(0));
        let counted = wakes.clone();
        slot.set_wake(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        });
        assert!(slot.publish(frame(1, 1)));
        for shade in 2..=100 {
            assert!(!slot.publish(frame(1, shade)));
        }
        assert_eq!(wakes.load(Ordering::SeqCst), 1);
        assert_eq!(slot.take(), Some(frame(1, 100)));
        assert_eq!(slot.take(), None);
        assert_eq!(slot.counts(), (100, 99, 1));

        // Taken: the next frame wakes again, once.
        assert!(slot.publish(frame(1, 101)));
        assert!(!slot.publish(frame(1, 102)));
        assert_eq!(wakes.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_take_of_an_empty_slot_still_lets_the_next_frame_wake() {
        let slot = FrameSlot::new();
        assert!(slot.publish(frame(1, 1)));
        assert!(slot.take().is_some());
        assert!(slot.take().is_none());
        assert!(slot.publish(frame(1, 2)));
    }

    #[test]
    fn a_waiting_frame_of_another_session_is_dropped() {
        let slot = FrameSlot::new();
        slot.publish(frame(1, 1));
        slot.retain_session(Some(1));
        assert!(slot.has_frame());
        slot.retain_session(Some(2));
        assert!(!slot.has_frame());
        slot.publish(frame(2, 1));
        slot.retain_session(None);
        assert!(!slot.has_frame());
    }

    #[test]
    fn a_frame_knows_whether_its_bytes_fit_its_size() {
        assert!(frame(1, 0).is_well_formed());
        let mut broken = frame(1, 0);
        broken.bgra.pop();
        assert!(!broken.is_well_formed());
        assert!(!VideoFrame::filled(1, 0, 4, [0; 4]).is_well_formed());
        // A border of one pixel: the bytes hold the video's 2 x 1 pixels and the
        // border around them, 4 x 3.
        let mut bordered = VideoFrame::filled(1, 4, 3, [0, 0, 0, 0xff]);
        bordered.width = 2;
        bordered.height = 1;
        assert!(!bordered.is_well_formed(), "the bytes are more than 2 x 1");
        bordered.border = 1;
        assert_eq!(bordered.texture_size(), (4, 3));
        assert!(bordered.is_well_formed());
    }

    #[test]
    fn a_frame_without_a_pixel_row_is_not_well_formed() {
        let no_rows = VideoFrame::filled(1, 3, 0, [0; 4]);
        assert!(no_rows.bgra.is_empty());
        assert!(!no_rows.is_well_formed());
        assert!(!VideoFrame::filled(1, 0, 3, [0; 4]).is_well_formed());
        assert!(VideoFrame::filled(1, 3, 1, [0; 4]).is_well_formed());
    }

    #[test]
    fn checkout_buffer_evicts_oversized_buffers_on_downsize() {
        let slot = FrameSlot::new();
        // 4K vs 720p is a 9x pixel ratio; use scaled capacities with the same ratio.
        let large_cap = 9 * 4096;
        let small_cap = 4096;
        for _ in 0..super::FRAME_BUFFER_POOL_LIMIT {
            slot.recycle_buffer(Vec::with_capacity(large_cap));
        }

        // Downsizing misses the oversized buffers and evicts all of them.
        let miss = slot.checkout_buffer(small_cap);
        assert_eq!(miss.capacity(), 0);
        assert!(slot.state().pool.is_empty());

        // Subsequent smaller buffers can now enter the pool and be reused.
        let small = Vec::with_capacity(small_cap);
        let small_ptr = small.as_ptr();
        slot.recycle_buffer(small);
        let reused = slot.checkout_buffer(small_cap);
        assert_eq!(reused.as_ptr(), small_ptr);

        // Large min_capacity values must not overflow min_capacity * 2.
        slot.recycle_buffer(Vec::with_capacity(small_cap));
        assert_eq!(slot.checkout_buffer(usize::MAX).capacity(), 0);
        assert!(slot.state().pool.is_empty());
    }

    #[test]
    fn retain_session_none_drops_waiting_frame_without_recycling_and_clears_pool() {
        let slot = FrameSlot::new();
        slot.recycle_buffer(Vec::with_capacity(8192));
        slot.publish(VideoFrame::filled(1, 16, 16, [1, 2, 3, 0xff]));
        assert!(slot.has_frame());

        slot.retain_session(None);

        assert!(!slot.has_frame());
        assert!(slot.state().pool.is_empty());
        assert_eq!(slot.checkout_buffer(1024).capacity(), 0);
    }
}
