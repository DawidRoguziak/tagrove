//! A badge: a small pill with a mono label and, optionally, a leading icon ("Media with
//! this tag: 1" in the header of the tag dialog, "12 total" on the tags page). Drawn
//! on `surface_container` with an `outline_variant` edge in the `label-sm` size.

use gpui::{div, prelude::*, px, App, SharedString, Window};
use media_tagger_client::{
    icons::IconName,
    theme::{Theme, RADII, TYPOGRAPHY},
};

use super::{
    fonts,
    icon::Icon,
    theme::{self, color, weight},
};

/// The icon's side, in pixels.
pub const ICON_SIZE: f32 = 14.0;

#[derive(IntoElement)]
pub struct Badge {
    label: SharedString,
    icon: Option<IconName>,
    theme: Option<Theme>,
    debug_selector: Option<SharedString>,
}

impl Badge {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            theme: None,
            debug_selector: None,
        }
    }

    /// An icon before the label.
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn theme(mut self, theme: impl Into<Theme>) -> Self {
        self.theme = Some(theme.into());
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
        let roles = &theme.tokens().roles;
        let ink = color(roles.on_surface_variant);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(3.))
            .rounded(px(RADII.full))
            .border_1()
            .border_color(color(roles.outline_variant))
            .bg(color(roles.surface_container))
            .text_color(ink)
            .font_family(fonts::MONO)
            .text_size(px(TYPOGRAPHY.label_sm.size))
            .line_height(px(TYPOGRAPHY.label_sm.line_height_px()))
            .font_weight(weight(TYPOGRAPHY.weight_medium))
            .whitespace_nowrap()
            .when_some(self.debug_selector, |badge, selector| {
                badge.debug_selector(move || selector.to_string())
            })
            .when_some(self.icon, |badge, icon| {
                badge.child(Icon::new(icon).size(ICON_SIZE).color(ink))
            })
            .child(self.label)
    }
}
