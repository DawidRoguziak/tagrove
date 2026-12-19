//! The video of the lightbox on the UI thread: the client's [`VideoModel`] with its
//! driver, and the textures of the frames it shows.
//!
//! Two things wake the UI thread, and both raise one [`WakeSignal`] (coalesced, as
//! the runtime's): a reply or a player event in the model's inbox, and a frame in the
//! player's [`FrameSlot`]. The task that waits on the signal applies every waiting
//! input, takes the newest frame (an older one was replaced in the slot: "latest
//! wins") and asks for one redraw. A burst of frames so costs one redraw, and the
//! runtime's replies and the user's input are never queued behind frames.
//!
//! A frame becomes a texture without another copy of its pixels. GPUI never frees
//! a texture by itself: the frame drawn before is retired when a newer one is shown
//! and dropped with the window at the next render ([`VideoPlayback::release_textures`]).
//! A frame that no render of the window reached is dropped at once when a newer one
//! replaces it: it was never painted, so it has no texture in the atlas. The pump runs
//! whether or not the window draws (a minimised window, or one on another workspace,
//! is offered no frame while the video plays on), so without that the frames would
//! pile up until the window draws again. So at most three frames live at once, drawn
//! or not: the one waiting in the slot, the one shown and the one retired.

use std::sync::Arc;

use gpui::{App, Context, RenderImage, Task, Window};
use media_tagger_client::{
    backend::Backend,
    exec::Executor,
    lightbox::video::{FrameSlot, VideoFrame, VideoInput, VideoModel, VideoPlayer, VideoRunner},
    model::Driver,
};

use crate::runtime::WakeSignal;

/// The texture of a frame.
pub type Picture = Arc<RenderImage>;

/// The texture of `frame`, its bytes moved, not copied, with the frame's border of
/// its own edge pixels. `None` for a frame whose bytes do not fit its size.
pub fn picture_of(frame: VideoFrame) -> Option<Picture> {
    if !frame.is_well_formed() {
        return None;
    }
    let (width, height) = frame.texture_size();
    let buffer = image::RgbaImage::from_raw(width, height, frame.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// A frame made a texture.
#[derive(Clone)]
pub struct ShownFrame {
    pub picture: Picture,
    pub session: u64,
    /// The pixels of the video in the texture, without its border.
    pub width: u32,
    pub height: u32,
    /// The texture's border of edge pixels on every side ([`VideoFrame::border`]).
    pub border: u32,
}

/// The textures of the video: the one drawn and the ones to drop with the window.
#[derive(Default)]
pub struct VideoTextures {
    shown: Option<ShownFrame>,
    retired: Vec<Picture>,
    /// A frame was shown that no frame of the window has drawn yet.
    fresh: bool,
    made: u64,
    released: u64,
}

impl VideoTextures {
    /// Makes `frame` the one drawn; the one before is retired, or dropped when no
    /// render reached it. Returns whether it was taken.
    pub fn show(&mut self, frame: VideoFrame) -> bool {
        let (session, width, height, border) =
            (frame.session, frame.width, frame.height, frame.border);
        let Some(picture) = picture_of(frame) else {
            return false;
        };
        self.made += 1;
        self.put_away_shown();
        self.shown = Some(ShownFrame {
            picture,
            session,
            width,
            height,
            border,
        });
        self.fresh = true;
        true
    }

    /// No frame is drawn any more.
    pub fn clear(&mut self) {
        self.put_away_shown();
        self.fresh = false;
    }

    /// The frame shown goes: retired to be dropped from the atlas with the window, or,
    /// when no render of the window reached it, dropped now (it was never painted, so
    /// the atlas holds no texture of it).
    fn put_away_shown(&mut self) {
        let Some(shown) = self.shown.take() else {
            return;
        };
        if self.fresh {
            self.released += 1;
        } else {
            self.retired.push(shown.picture);
        }
    }

    pub fn shown(&self) -> Option<&ShownFrame> {
        self.shown.as_ref()
    }

    /// Whether the frame shown was not drawn yet; the call counts it as drawn.
    pub fn take_fresh(&mut self) -> bool {
        std::mem::take(&mut self.fresh)
    }

    /// Drops the retired textures from the window's atlas.
    pub fn release(&mut self, window: &mut Window, cx: &mut App) {
        for picture in self.retired.drain(..) {
            self.released += 1;
            cx.drop_image(picture, Some(window));
        }
    }

    /// Textures alive now: the one drawn and the ones not dropped yet.
    pub fn live(&self) -> usize {
        usize::from(self.shown.is_some()) + self.retired.len()
    }

    /// Textures made and dropped so far.
    pub fn counts(&self) -> (u64, u64) {
        (self.made, self.released)
    }
}

/// The video entity of the lightbox.
pub struct VideoPlayback {
    driver: Driver<VideoModel, VideoRunner>,
    frames: FrameSlot,
    textures: VideoTextures,
    /// The model or the frame changed since the view last drew.
    changed: bool,
    _pump: Task<()>,
}

impl VideoPlayback {
    pub fn new(
        backend: Arc<dyn Backend>,
        executor: Arc<dyn Executor>,
        player: Arc<dyn VideoPlayer>,
        cx: &mut Context<Self>,
    ) -> Self {
        let signal = WakeSignal::new();
        let frames = player.frames();
        {
            let wake = signal.clone();
            frames.set_wake(move || wake.raise());
        }
        let wake = signal.clone();
        let driver = Driver::with_wake(
            VideoModel::new(),
            VideoRunner::new(backend, player),
            executor,
            move || wake.raise(),
        );
        let pump = cx.spawn(async move |this, cx| loop {
            signal.wait().await;
            if this.update(cx, |playback, cx| playback.pump(cx)).is_err() {
                break;
            }
        });
        Self {
            driver,
            frames,
            textures: VideoTextures::default(),
            changed: false,
            _pump: pump,
        }
    }

    pub fn model(&self) -> &VideoModel {
        self.driver.model()
    }

    /// Applies an input and starts what it asks for.
    pub fn send(&mut self, input: VideoInput, cx: &mut Context<Self>) {
        self.driver.handle(input);
        self.sync_frames();
        cx.notify();
    }

    /// Applies every waiting input and takes the newest frame; one redraw if
    /// anything changed. Returns whether it did.
    pub fn pump(&mut self, cx: &mut Context<Self>) -> bool {
        let applied = self.driver.pump();
        let framed = self.take_frame();
        self.sync_frames();
        if applied > 0 || framed {
            self.changed = true;
            cx.notify();
            true
        } else {
            false
        }
    }

    /// Takes the newest frame of the slot, if it is the session's.
    ///
    /// Stale-session or malformed frames return their BGRA buffer to the slot's pool;
    /// displayed frames move `frame.bgra` into `gpui::RenderImage`, which does not
    /// expose buffer extraction for normal-playback recycling.
    fn take_frame(&mut self) -> bool {
        let Some(frame) = self.frames.take() else {
            return false;
        };
        let current = self.driver.model().session();
        if Some(frame.session) != current || !frame.is_well_formed() {
            self.frames.recycle_buffer(frame.bgra);
            return false;
        }
        self.textures.show(frame)
    }

    /// A frame of a session that is no longer the model's is not drawn.
    fn sync_frames(&mut self) {
        let session = self.driver.model().session();
        self.frames.retain_session(session);
        if self
            .textures
            .shown()
            .is_some_and(|shown| Some(shown.session) != session)
        {
            self.textures.clear();
        }
    }

    /// The frame to draw.
    pub fn shown(&self) -> Option<&ShownFrame> {
        self.textures.shown()
    }

    pub fn textures(&self) -> &VideoTextures {
        &self.textures
    }

    /// Called by the view while it renders. Returns whether the video changed since
    /// the last render by itself: a new frame, or what the player reported (the time
    /// of a playing video changes with every frame). The E2E surface counts such a
    /// frame of the window as one drawn for the video (`IdleWatch`). A new frame that
    /// is drawn for the first time also tells the model of its first frame.
    pub fn frame_drawn(&mut self) -> bool {
        let fresh = self.textures.take_fresh();
        if fresh {
            let session = self.textures.shown().map(|shown| shown.session);
            if let Some(session) = session {
                if !self.driver.model().first_frame_shown() {
                    self.driver.handle(VideoInput::FrameShown { session });
                }
            }
        }
        std::mem::take(&mut self.changed) || fresh
    }

    /// Drops the textures of the frames no longer drawn.
    pub fn release_textures(&mut self, window: &mut Window, cx: &mut App) {
        self.textures.release(window, cx);
    }

    /// Whether an input waits in the model's inbox (the E2E surface).
    pub fn has_waiting(&self) -> bool {
        self.driver.has_waiting()
    }
}

#[cfg(test)]
mod tests {
    use media_tagger_client::lightbox::video::VideoFrame;

    use super::VideoTextures;

    fn frame(shade: u8) -> VideoFrame {
        VideoFrame::filled(1, 4, 2, [shade, shade, shade, 0xff])
    }

    /// Frames the window never drew (it was minimised, or on another workspace, while
    /// the video played on) do not pile up: each one is dropped when the next replaces
    /// it, and only a frame that was drawn waits to be dropped from the atlas.
    #[test]
    fn frames_no_render_reached_are_dropped_when_replaced() {
        let mut textures = VideoTextures::default();
        assert!(textures.show(frame(0)));
        assert!(textures.take_fresh(), "the first frame is drawn");
        for shade in 1..=200 {
            assert!(textures.show(frame(shade)));
            assert!(
                textures.live() <= 2,
                "{} textures after {shade} frames without a render",
                textures.live()
            );
        }
        assert_eq!(textures.live(), 2, "the one shown and the one drawn before");
        assert_eq!(textures.counts(), (201, 199));
        textures.clear();
        assert_eq!(
            textures.live(),
            1,
            "only the drawn frame waits for the atlas"
        );
    }

    /// A frame that was drawn is retired, not dropped: its texture lies in the atlas
    /// until the window drops it.
    #[test]
    fn a_drawn_frame_is_retired_for_the_window() {
        let mut textures = VideoTextures::default();
        for shade in 0..5 {
            assert!(textures.show(frame(shade)));
            assert!(textures.take_fresh());
        }
        assert_eq!(textures.live(), 5, "the window has not dropped any yet");
        assert_eq!(textures.counts(), (5, 0));
    }

    /// A frame with a border is a texture of its size and the border, and a frame whose
    /// bytes do not fit is refused.
    #[test]
    fn a_bordered_frame_becomes_a_texture_with_its_border() {
        let mut bordered = VideoFrame::filled(1, 6, 4, [9, 9, 9, 0xff]);
        bordered.width = 4;
        bordered.height = 2;
        bordered.border = 1;
        let picture = super::picture_of(bordered).expect("a texture");
        let size = picture.size(0);
        assert_eq!((size.width.0, size.height.0), (6, 4));
        let mut broken = frame(1);
        broken.border = 1;
        assert!(super::picture_of(broken).is_none());
    }
}
