//! A status badge (`docs/design/components.md` §12): `22px` height, `RADII.xs` (4 px),
//! `mono_sm` (`11/15 500`), `bg_elevated`, `1px border_subtle`, `text_secondary`, with an
//! optional `6px` semantic dot or `12px` leading icon. Visuals live in
//! `media_tagger_client::controls::badge_visuals`.

use gpui::{div, prelude::*, px, App, SharedString, Window};
use media_tagger_client::{
    controls::{badge_visuals, BadgeTone},
    icons::IconName,
    theme::Theme,
};

use super::{
    fonts,
    icon::Icon,
    theme::{self, color, weight},
};

/// The icon's side, in pixels (`12px`).
pub const ICON_SIZE: f32 = 12.0;

#[derive(IntoElement)]
pub struct Badge {
    label: SharedString,
    icon: Option<IconName>,
    dot: Option<BadgeTone>,
    theme: Option<Theme>,
    debug_selector: Option<SharedString>,
    truncate: bool,
}

impl Badge {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            dot: None,
            theme: None,
            debug_selector: None,
            truncate: false,
        }
    }

    /// A `12px` icon before the label.
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// An optional `6px` circular semantic dot before the label (`success` / `warning` /
    /// `danger` / `accent`).
    pub fn dot(mut self, tone: BadgeTone) -> Self {
        self.dot = Some(tone);
        self
    }

    pub fn theme(mut self, theme: impl Into<Theme>) -> Self {
        self.theme = Some(theme.into());
        self
    }

    /// Lets the badge shrink below its label's width and end the label with an ellipsis,
    /// for a label of unbounded length (a file name). The caller bounds its width.
    pub fn truncate(mut self) -> Self {
        self.truncate = true;
        self
    }

    /// Names the badge for window tests (`debug_bounds`).
    pub fn debug_selector(mut self, selector: impl Into<SharedString>) -> Self {
        self.debug_selector = Some(selector.into());
        self
    }
}

impl RenderOnce for Badge {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        let visuals = badge_visuals(theme.tokens(), self.dot);
        let ink = color(visuals.text);
        div()
            .flex()
            .when(!self.truncate, |badge| badge.flex_none())
            .when(self.truncate, |badge| badge.min_w_0().overflow_hidden())
            .items_center()
            .h(px(visuals.height))
            .gap(px(visuals.gap))
            .px(px(visuals.padding_x))
            .rounded(px(visuals.radius))
            .border_1()
            .border_color(color(visuals.border))
            .bg(color(visuals.background))
            .text_color(ink)
            .font_family(fonts::MONO)
            .text_size(px(visuals.font_size))
            .line_height(px(visuals.line_height))
            .font_weight(weight(visuals.font_weight))
            .whitespace_nowrap()
            .when_some(self.debug_selector, |badge, selector| {
                badge.debug_selector(move || selector.to_string())
            })
            .when_some(visuals.dot, |badge, dot| {
                badge.child(
                    div()
                        .flex_none()
                        .size(px(visuals.dot_size))
                        .rounded_full()
                        .bg(color(dot)),
                )
            })
            .when_some(self.icon, |badge, icon| {
                badge.child(Icon::new(icon).size(visuals.icon_size).color(ink))
            })
            .map(|badge| {
                if self.truncate {
                    badge.child(div().min_w_0().truncate().child(self.label))
                } else {
                    badge.child(self.label)
                }
            })
    }
}
