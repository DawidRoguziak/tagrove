//! Loading spinners: the small arc beside a status text and the ring of a gallery tile,
//! optionally shown only after a delay (`.thumbnail-loader`).

use std::time::Duration;

use gpui::{
    div, percentage, prelude::*, px, svg, Animation, AnimationExt as _, App, Context, ElementId,
    Hsla, Pixels, Task, Transformation, Window,
};
use media_tagger_client::{
    controls::{spinner_visuals, DelayedReveal, SpinnerSize},
    theme::Theme,
};

use super::theme::{self, color};

/// One-shot delay gate stored in GPUI's keyed element state. While `ready` is false,
/// no animation or spinner is mounted, so normal thumbnail/image loads under the reveal
/// delay trigger zero `request_animation_frame` loops. Dropped automatically when the
/// loading element leaves the tree, cancelling the timer.
struct DelayGate {
    ready: bool,
    _timer: Option<Task<()>>,
}

impl DelayGate {
    fn new(delay: Duration, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let timer = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update_in(cx, |gate, window, _| {
                gate.ready = true;
                gate._timer = None;
                window.refresh();
            })
            .ok();
        });
        Self {
            ready: false,
            _timer: Some(timer),
        }
    }
}

/// Returns `true` once `delay` has elapsed since `id` first mounted in `window`.
pub fn delayed_reveal_ready(
    id: ElementId,
    delay: Duration,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if delay.is_zero() {
        return true;
    }
    let gate = window.use_keyed_state((id, "delay-gate"), cx, |window, cx| {
        DelayGate::new(delay, window, cx)
    });
    gate.read(cx).ready
}

/// Full-size loading veil + centered [`Spinner`] whose animation and paint wait until
/// `reveal.delay` elapses (preventing invisible 60 fps rAF loops during fast loads).
#[derive(IntoElement)]
pub struct DelayedVeil {
    id: ElementId,
    reveal: DelayedReveal,
    bg: Hsla,
    radius: Option<Pixels>,
    theme: Theme,
    size: SpinnerSize,
    debug_selector: Option<String>,
}

impl DelayedVeil {
    pub fn new(
        id: impl Into<ElementId>,
        reveal: DelayedReveal,
        bg: Hsla,
        size: SpinnerSize,
        theme: Theme,
    ) -> Self {
        Self {
            id: id.into(),
            reveal,
            bg,
            radius: None,
            theme,
            size,
            debug_selector: None,
        }
    }

    pub fn rounded(mut self, radius: Pixels) -> Self {
        self.radius = Some(radius);
        self
    }

    pub fn debug_selector(mut self, selector: impl Into<String>) -> Self {
        self.debug_selector = Some(selector.into());
        self
    }
}

impl RenderOnce for DelayedVeil {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let reveal = self
            .reveal
            .with_reduce_motion(super::motion::effective_reduce_motion(cx));
        let ready = delayed_reveal_ready(self.id.clone(), reveal.delay, window, cx);
        let mut base = div().absolute().top_0().left_0().size_full();
        if let Some(selector) = self.debug_selector {
            base = base.debug_selector(move || selector.clone());
        }
        if !ready {
            return base.into_any_element();
        }
        let veil = base
            .flex()
            .items_center()
            .justify_center()
            .when_some(self.radius, |veil, radius| veil.rounded(radius))
            .bg(self.bg)
            .child(Spinner::new(self.id.clone(), self.size).theme(self.theme));
        if reveal.fade.is_zero() {
            veil.into_any_element()
        } else {
            let easing = reveal.easing;
            veil.with_animation(
                (self.id, "veil"),
                Animation::new(reveal.fade),
                move |veil, progress| veil.opacity(easing.sample(progress)),
            )
            .into_any_element()
        }
    }
}

/// The arc of DaisyUI's `loading-spinner` mask: a circle of radius 9.5 drawn for 42 of
/// its length, with round caps.
const SMALL_ARC: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9.5" fill="none" stroke="black" stroke-width="3" stroke-linecap="round" stroke-dasharray="42 150"/></svg>"#;
/// The top quarter of the tile ring (`border-t-primary` of a 26px circle with a 3px border).
const TILE_ARC: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 26 26"><path d="M4.868 4.868 A11.5 11.5 0 0 1 21.132 4.868" fill="none" stroke="black" stroke-width="3"/></svg>"#;

#[derive(IntoElement)]
pub struct Spinner {
    id: ElementId,
    size: SpinnerSize,
    reveal: Option<DelayedReveal>,
    color: Option<Hsla>,
    theme: Option<Theme>,
    still: bool,
}

impl Spinner {
    pub fn new(id: impl Into<ElementId>, size: SpinnerSize) -> Self {
        Self {
            id: id.into(),
            size,
            reveal: None,
            color: None,
            theme: None,
            still: false,
        }
    }

    /// Draws the arc at rest instead of turning: the `kit` board, whose window must
    /// settle for the window driver.
    pub fn still(mut self, still: bool) -> Self {
        self.still = still;
        self
    }

    /// Invisible for the reveal's delay after it is first drawn, then fading in.
    pub fn reveal(mut self, reveal: DelayedReveal) -> Self {
        self.reveal = Some(reveal);
        self
    }

    /// The arc's colour where the size has none of its own (the small spinner takes the
    /// text colour around it otherwise).
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    pub fn theme(mut self, theme: impl Into<Theme>) -> Self {
        self.theme = Some(theme.into());
        self
    }
}

impl RenderOnce for Spinner {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        let visuals = spinner_visuals(theme.tokens(), self.size);
        let size = px(visuals.size);
        let reveal = self
            .reveal
            .map(|r| r.with_reduce_motion(super::motion::effective_reduce_motion(cx)));
        if let Some(reveal) = reveal {
            if !delayed_reveal_ready(self.id.clone(), reveal.delay, window, cx) {
                return div()
                    .id(self.id)
                    .relative()
                    .flex_none()
                    .size(size)
                    .into_any_element();
            }
        }
        let arc_color = visuals
            .arc
            .map(color)
            .or(self.color)
            .unwrap_or_else(|| window.text_style().color);
        let arc = svg()
            .data(match self.size {
                SpinnerSize::ExtraSmall => SMALL_ARC,
                SpinnerSize::Tile | SpinnerSize::Stage => TILE_ARC,
            })
            .absolute()
            .top_0()
            .left_0()
            .size(size)
            .text_color(arc_color);
        let arc = if self.still {
            arc.into_any_element()
        } else {
            arc.with_animation(
                (self.id.clone(), "spin"),
                Animation::new(visuals.period).repeat(),
                |arc, turn| arc.with_transformation(Transformation::rotate(percentage(turn))),
            )
            .into_any_element()
        };
        let spinner = div()
            .id(self.id.clone())
            .relative()
            .flex_none()
            .size(size)
            .when(visuals.track.a > 0, |spinner| {
                spinner.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_full()
                        .border_3()
                        .border_color(color(visuals.track)),
                )
            })
            .child(arc);
        match reveal {
            Some(reveal) if !reveal.fade.is_zero() => {
                let easing = reveal.easing;
                spinner
                    .with_animation(
                        (self.id, "reveal"),
                        Animation::new(reveal.fade),
                        move |spinner, progress| spinner.opacity(easing.sample(progress)),
                    )
                    .into_any_element()
            }
            _ => spinner.into_any_element(),
        }
    }
}
