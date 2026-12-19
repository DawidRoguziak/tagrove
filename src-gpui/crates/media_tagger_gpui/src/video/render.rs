//! The render thread of the player: libmpv's software render API draws each frame
//! into memory, and the frame goes to the UI thread through the player's
//! [`FrameSlot`] (ADR 0057).
//!
//! The rules of ADR 0012, carried over:
//!
//! - Nothing here runs on the UI thread. The render context is used by this thread
//!   only, after it was created on the thread that starts the player.
//! - Every render passes `MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME = 0`: libmpv hands the
//!   frame over at once, and the player's `video-timing-offset=0` keeps the timing.
//! - This thread calls no synchronous function of libmpv's core
//!   (`mpv_get_property`, `mpv_command`): the core can wait for the render thread, so
//!   that would risk a deadlock. It calls `mpv_render_context_update` and
//!   `mpv_render_context_render` only. What it needs to know (the session, the size)
//!   it reads from [`RenderTarget`], which the playback worker and the UI thread
//!   write.
//! - libmpv's update callback only raises a flag and wakes this thread.
//!
//! A frame is rendered into a target of 64-byte aligned rows (a reused buffer, as the
//! API asks for fast scaling), in the `bgr0` format, and copied once into the
//! frame's own bytes with the fourth byte set to 0xff: the order of the bytes of a
//! picture in GPUI (`media.rs`). The same copy adds the border of its own edge pixels
//! that a frame small enough to share a texture page needs (`edge_border`, ADR 0050):
//! a frame of a video smaller than its rectangle is drawn larger than its pixels. The size is the one the view asks for (the
//! rectangle of the video in device pixels, never larger than the video); a change
//! of size renders the current frame again, also while the video is paused. Until a
//! session has a size, frames are rendered into a small target and dropped, so that
//! libmpv never waits for a frame nobody renders.

use std::{
    ffi::{c_int, c_void},
    ptr::NonNull,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::JoinHandle,
};

use libmpv2_sys as sys;
use media_tagger_client::lightbox::{
    edge_border,
    video::{FrameSlot, VideoFrame},
};

/// The size frames are rendered at before the view has asked for one.
const NO_SIZE_TARGET: (u32, u32) = (16, 16);
/// The alignment of the target's rows and of its start (`MPV_RENDER_PARAM_SW_STRIDE`).
const ALIGNMENT: usize = 64;
/// The largest side a frame is rendered at; a larger size is refused.
pub const MAX_RENDER_SIDE: u32 = 8192;

/// What the render thread is told by the others.
#[derive(Debug, Default)]
struct TargetState {
    /// libmpv asked for an update.
    update: bool,
    /// The size changed: the current frame is rendered again.
    resized: bool,
    stop: bool,
    /// The session whose frames are rendered, and the size it asked for.
    session: Option<u64>,
    size: Option<(u32, u32)>,
}

/// The state the render thread shares with the playback worker, the UI thread and
/// libmpv's update callback.
#[derive(Debug, Default)]
pub struct RenderTarget {
    state: Mutex<TargetState>,
    wake: Condvar,
}

impl RenderTarget {
    fn state(&self) -> MutexGuard<'_, TargetState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn change(&self, change: impl FnOnce(&mut TargetState)) {
        change(&mut self.state());
        self.wake.notify_one();
    }

    /// The frames from now on belong to `session` (or to none); its size is not
    /// known yet.
    pub fn set_session(&self, session: Option<u64>) {
        self.change(|state| {
            state.session = session;
            state.size = None;
        });
    }

    /// `session` asks for frames of `width` x `height`; another session's request
    /// changes nothing.
    pub fn set_size(&self, session: u64, width: u32, height: u32) {
        let size = (
            width.clamp(1, MAX_RENDER_SIDE),
            height.clamp(1, MAX_RENDER_SIDE),
        );
        self.change(|state| {
            if state.session == Some(session) && state.size != Some(size) {
                state.size = Some(size);
                state.resized = true;
            }
        });
    }

    /// libmpv's update callback: a flag and a wake, nothing else.
    fn updated(&self) {
        self.change(|state| state.update = true);
    }

    fn stop(&self) {
        self.change(|state| state.stop = true);
    }
}

/// Called by libmpv on any of its threads when the render context should be
/// updated. `data` is the [`RenderTarget`] the context was given, which outlives it.
unsafe extern "C" fn update_callback(data: *mut c_void) {
    // SAFETY: `data` is the pointer of an `Arc<RenderTarget>` that `RenderContext`
    // keeps alive until the callback was removed and the context freed.
    if let Some(target) = unsafe { data.cast::<RenderTarget>().as_ref() } {
        target.updated();
    }
}

/// A software render context of the player's core.
pub struct RenderContext {
    context: NonNull<sys::mpv_render_context>,
    target: Arc<RenderTarget>,
}

// SAFETY: the context is created on the thread that starts the player and used, and
// freed, by the render thread alone; libmpv allows a render context to be used from
// another thread than the one that created it as long as calls are not concurrent.
unsafe impl Send for RenderContext {}

impl RenderContext {
    /// Creates the software render context of `mpv`. Must happen before the first
    /// `loadfile`.
    pub fn new(mpv: &libmpv2::Mpv, target: Arc<RenderTarget>) -> Result<Self, String> {
        let mut params = [
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                data: sys::MPV_RENDER_API_TYPE_SW.as_ptr().cast_mut().cast(),
            },
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        let mut context = std::ptr::null_mut();
        // SAFETY: the core is live, the parameters outlive the call and end with
        // INVALID.
        let result = unsafe {
            sys::mpv_render_context_create(&mut context, mpv.ctx.as_ptr(), params.as_mut_ptr())
        };
        if result < 0 {
            return Err(format!(
                "libmpv render context initialization failed: {}",
                super::events::error_text(result)
            ));
        }
        let context = NonNull::new(context)
            .ok_or_else(|| "libmpv returned a null render context".to_string())?;
        // SAFETY: the target outlives the context: it is kept in `self`, and the
        // callback is removed before the context is freed.
        unsafe {
            sys::mpv_render_context_set_update_callback(
                context.as_ptr(),
                Some(update_callback),
                Arc::as_ptr(&target).cast_mut().cast(),
            );
        }
        Ok(Self { context, target })
    }

    /// Starts the render thread, which publishes into `frames`.
    pub fn spawn(self, frames: FrameSlot) -> Result<RenderThread, String> {
        let target = Arc::clone(&self.target);
        let handle = std::thread::Builder::new()
            .name("libmpv-render".into())
            .spawn(move || self.run(&frames))
            .map_err(|error| format!("libmpv render thread failed to start: {error}"))?;
        Ok(RenderThread {
            target,
            handle: Some(handle),
        })
    }

    fn run(self, frames: &FrameSlot) {
        let mut surface = Surface::default();
        loop {
            let (session, size, resized) = {
                let mut state = self.target.state();
                while !state.update && !state.resized && !state.stop {
                    state = self
                        .target
                        .wake
                        .wait(state)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                }
                if state.stop {
                    return;
                }
                let resized = std::mem::take(&mut state.resized);
                state.update = false;
                (state.session, state.size, resized)
            };
            // SAFETY: the context is live and used by this thread only.
            let flags = unsafe { sys::mpv_render_context_update(self.context.as_ptr()) };
            let new_frame =
                flags & u64::from(sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME) != 0;
            if !new_frame && !resized {
                continue;
            }
            let (width, height) = size.unwrap_or(NO_SIZE_TARGET);
            if let Err(error) = surface.render(self.context, width, height) {
                eprintln!("libmpv render failed: {error}");
                continue;
            }
            let (Some(session), Some(_)) = (session, size) else {
                continue;
            };
            frames.publish(surface.frame_into(frames, session, width, height));
        }
    }
}

impl Drop for RenderContext {
    fn drop(&mut self) {
        // SAFETY: the callback goes before the context, which goes before the core
        // (the core lives until the process ends).
        unsafe {
            sys::mpv_render_context_set_update_callback(
                self.context.as_ptr(),
                None,
                std::ptr::null_mut(),
            );
            sys::mpv_render_context_free(self.context.as_ptr());
        }
    }
}

/// The running render thread.
pub struct RenderThread {
    target: Arc<RenderTarget>,
    handle: Option<JoinHandle<()>>,
}

impl RenderThread {
    pub fn target(&self) -> &Arc<RenderTarget> {
        &self.target
    }

    /// Stops the thread and frees the render context (tests and diagnostics; the
    /// application's player lives until the process ends).
    pub fn stop(&mut self) {
        self.target.stop();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// The reused render target: 64-byte aligned rows in an over-allocated buffer.
#[derive(Default)]
struct Surface {
    buffer: Vec<u8>,
    stride: usize,
    offset: usize,
}

impl Surface {
    fn render(
        &mut self,
        context: NonNull<sys::mpv_render_context>,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let stride = row_stride(width);
        let bytes = stride * height as usize;
        if self.buffer.len() < bytes + ALIGNMENT || self.stride != stride {
            self.buffer = vec![0; bytes + ALIGNMENT];
            self.stride = stride;
        }
        self.offset = self.buffer.as_ptr().align_offset(ALIGNMENT);
        let mut size: [c_int; 2] = [width as c_int, height as c_int];
        let mut stride_value: usize = stride;
        let mut block: c_int = 0;
        let pointer = self.buffer[self.offset..].as_mut_ptr();
        let mut params = [
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
                data: size.as_mut_ptr().cast(),
            },
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
                data: c"bgr0".as_ptr().cast_mut().cast(),
            },
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
                data: (&mut stride_value as *mut usize).cast(),
            },
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
                data: pointer.cast(),
            },
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&mut block as *mut c_int).cast(),
            },
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        // SAFETY: the target holds `stride * height` bytes from an aligned start, and
        // every parameter outlives the call.
        let result =
            unsafe { sys::mpv_render_context_render(context.as_ptr(), params.as_mut_ptr()) };
        if result < 0 {
            Err(super::events::error_text(result))
        } else {
            Ok(())
        }
    }

    /// The rendered pixels as a frame: rows without padding, the fourth byte 0xff, and
    /// the border of edge pixels the frame's size asks for.
    #[cfg(test)]
    fn frame(&self, session: u64, width: u32, height: u32) -> VideoFrame {
        let border = edge_border(width, height);
        VideoFrame {
            session,
            width,
            height,
            border,
            bgra: opaque_rows(
                &self.buffer[self.offset..],
                self.stride,
                width as usize,
                height as usize,
                border as usize,
            ),
        }
    }

    /// Like [`Self::frame`], checking out a recycled buffer from `frames` when a
    /// replaced untaken or stale-session buffer is pooled (otherwise allocating fresh).
    fn frame_into(&self, frames: &FrameSlot, session: u64, width: u32, height: u32) -> VideoFrame {
        let border = edge_border(width, height);
        let needed =
            (width as usize + 2 * border as usize) * (height as usize + 2 * border as usize) * 4;
        let mut bgra = frames.checkout_buffer(needed);
        opaque_rows_into(
            &self.buffer[self.offset..],
            self.stride,
            width as usize,
            height as usize,
            border as usize,
            &mut bgra,
        );
        VideoFrame {
            session,
            width,
            height,
            border,
            bgra,
        }
    }
}

/// Bytes between two rows of a target `width` pixels wide: four a pixel, rounded up
/// to a multiple of [`ALIGNMENT`].
pub fn row_stride(width: u32) -> usize {
    (width as usize * 4).div_ceil(ALIGNMENT) * ALIGNMENT
}

/// Copies `src_pixels` into `dst_pixels` while setting every pixel's fourth byte
/// (alpha) to `0xff` in a single auto-vectorized `u32` OR pass.
#[inline]
fn copy_row_opaque(src: &[u8], dst: &mut [u8]) {
    const ALPHA_MASK: u32 = u32::from_ne_bytes([0, 0, 0, 0xff]);
    let src_px = src.as_chunks::<4>().0;
    let dst_px = dst.as_chunks_mut::<4>().0;
    for (s, d) in src_px.iter().zip(dst_px.iter_mut()) {
        *d = (u32::from_ne_bytes(*s) | ALPHA_MASK).to_ne_bytes();
    }
}

/// Fills `out` with `height` rows of `width` `bgr0` pixels, `stride` bytes apart, as
/// tight BGRA rows with the fourth byte `0xff`, inside a border of `border` pixels on
/// every side that repeats the edge pixel. Reuses `out`'s existing allocation.
pub fn opaque_rows_into(
    source: &[u8],
    stride: usize,
    width: usize,
    height: usize,
    border: usize,
    out: &mut Vec<u8>,
) {
    if width == 0 || height == 0 {
        out.clear();
        return;
    }
    let row = width * 4;
    let out_row = row + 8 * border;
    let total = out_row * (height + 2 * border);
    if out.capacity() < total {
        // Fresh allocation: `vec![0u8; total]` uses OS calloc zero-pages without eager memset.
        *out = vec![0u8; total];
    } else if out.len() != total {
        out.resize(total, 0);
    }

    if border == 0 {
        if stride == row {
            copy_row_opaque(&source[..row * height], &mut out[..row * height]);
        } else {
            for y in 0..height {
                let s = &source[y * stride..y * stride + row];
                let d = &mut out[y * row..(y + 1) * row];
                copy_row_opaque(s, d);
            }
        }
        return;
    }

    let rows = std::iter::repeat_n(0, border)
        .chain(0..height)
        .chain(std::iter::repeat_n(height - 1, border));
    for (dst_row_idx, y) in rows.enumerate() {
        let s = &source[y * stride..y * stride + row];
        let d = &mut out[dst_row_idx * out_row..(dst_row_idx + 1) * out_row];
        let left_px = [s[0], s[1], s[2], 0xff];
        let right_px = [s[row - 4], s[row - 3], s[row - 2], 0xff];
        let mut cursor = 0usize;
        for _ in 0..border {
            d[cursor..cursor + 4].copy_from_slice(&left_px);
            cursor += 4;
        }
        copy_row_opaque(s, &mut d[cursor..cursor + row]);
        cursor += row;
        for _ in 0..border {
            d[cursor..cursor + 4].copy_from_slice(&right_px);
            cursor += 4;
        }
    }
}

/// `height` rows of `width` `bgr0` pixels, `stride` bytes apart, as tight BGRA rows
/// with the fourth byte 0xff, inside a border of `border` pixels on every side that
/// repeats the pixel of the edge it lies at.
pub fn opaque_rows(
    source: &[u8],
    stride: usize,
    width: usize,
    height: usize,
    border: usize,
) -> Vec<u8> {
    let mut bytes = Vec::new();
    opaque_rows_into(source, stride, width, height, border, &mut bytes);
    bytes
}

#[cfg(test)]
mod tests {
    use super::{opaque_rows, row_stride, RenderTarget};

    #[test]
    fn rows_are_aligned_to_64_bytes() {
        assert_eq!(row_stride(1), 64);
        assert_eq!(row_stride(16), 64);
        assert_eq!(row_stride(17), 128);
        assert_eq!(row_stride(1920), 7680);
    }

    #[test]
    fn padded_rows_become_tight_opaque_rows() {
        // Two rows of two pixels, 16 bytes apart; the "0" byte is garbage.
        let mut source = vec![0xee; 32];
        source[..8].copy_from_slice(&[1, 2, 3, 0, 4, 5, 6, 9]);
        source[16..24].copy_from_slice(&[7, 8, 9, 0, 10, 11, 12, 0]);
        assert_eq!(
            opaque_rows(&source, 16, 2, 2, 0),
            [1, 2, 3, 0xff, 4, 5, 6, 0xff, 7, 8, 9, 0xff, 10, 11, 12, 0xff]
        );
    }

    /// A frame drawn larger than its pixels samples its own edge, not a neighbour on
    /// the texture page: the border repeats the edge pixels, corners included.
    #[test]
    fn a_border_repeats_the_edge_pixels() {
        let mut source = vec![0xee; 32];
        source[..8].copy_from_slice(&[1, 1, 1, 0, 2, 2, 2, 0]);
        source[16..24].copy_from_slice(&[3, 3, 3, 0, 4, 4, 4, 0]);
        let pixels: Vec<u8> = opaque_rows(&source, 16, 2, 2, 1)
            .chunks(4)
            .map(|pixel| {
                assert_eq!(pixel[3], 0xff);
                pixel[0]
            })
            .collect();
        assert_eq!(
            pixels,
            [
                1, 1, 2, 2, //
                1, 1, 2, 2, //
                3, 3, 4, 4, //
                3, 3, 4, 4,
            ]
        );
    }

    /// Small frames share a texture page and get a border; a frame of a page of its
    /// own does not (`edge_border`).
    #[test]
    fn a_frame_gets_a_border_when_it_shares_a_page() {
        let target = super::Surface {
            buffer: vec![0; super::row_stride(640) * 360 + super::ALIGNMENT],
            stride: super::row_stride(640),
            offset: 0,
        };
        let frame = target.frame(1, 640, 360);
        assert_eq!((frame.width, frame.height, frame.border), (640, 360, 1));
        assert_eq!(frame.texture_size(), (642, 362));
        assert!(frame.is_well_formed());
        let large = super::Surface {
            buffer: vec![0; super::row_stride(1920) * 1080 + super::ALIGNMENT],
            stride: super::row_stride(1920),
            offset: 0,
        };
        let frame = large.frame(1, 1920, 1080);
        assert_eq!(frame.border, 0);
        assert!(frame.is_well_formed());
    }

    #[test]
    fn a_size_counts_for_the_current_session_only() {
        let target = RenderTarget::default();
        target.set_size(1, 640, 360);
        assert_eq!(target.state().size, None);
        target.set_session(Some(1));
        target.set_size(1, 640, 360);
        assert_eq!(target.state().size, Some((640, 360)));
        assert!(target.state().resized);
        target.set_size(2, 10, 10);
        assert_eq!(target.state().size, Some((640, 360)));
        target.set_session(Some(2));
        assert_eq!(
            target.state().size,
            None,
            "a new session starts without one"
        );
        target.set_size(2, 0, 100_000);
        assert_eq!(target.state().size, Some((1, super::MAX_RENDER_SIDE)));
    }

    #[test]
    fn frame_slot_recycles_replaced_buffers_and_opaque_rows_into_reuses_capacity() {
        let slot = super::FrameSlot::new();
        let target = super::Surface {
            buffer: vec![0x33; super::row_stride(32) * 16 + super::ALIGNMENT],
            stride: super::row_stride(32),
            offset: 0,
        };
        let f1 = target.frame_into(&slot, 1, 32, 16);
        let ptr1 = f1.bgra.as_ptr();
        slot.publish(f1);
        // Replacing an untaken frame recycles its BGRA allocation into the pool.
        let f2 = target.frame_into(&slot, 1, 32, 16);
        slot.publish(f2);
        let f3 = target.frame_into(&slot, 1, 32, 16);
        assert_eq!(
            f3.bgra.as_ptr(),
            ptr1,
            "checked-out frame buffer should reuse the recycled allocation"
        );
        assert_eq!(f3.bgra[..4], [0x33, 0x33, 0x33, 0xff]);
    }
}
