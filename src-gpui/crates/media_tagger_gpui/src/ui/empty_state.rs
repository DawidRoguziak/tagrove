//! `EmptyState`: consistent Precision Studio empty-state stack
//! (`docs/design-v3/components.md` §12): `44×44` icon tile (`bg_elevated`, `border_subtle`,
//! `RADII.md`, `20px` icon in `text_secondary`), `section_title` (`15/20 600`), 1-line
//! `body_sm` description (`12/17 400`, `text_secondary`), and at most one CTA.

use gpui::{div, prelude::*, px, AnyElement, App, SharedString, Window};
use media_tagger_client::{
    icons::IconName,
    theme::{Theme, RADII, TYPOGRAPHY},
};

use super::{
    fonts,
    icon::Icon,
    theme::{self, color, weight},
};

/// Icon tile edge (`44 × 44 px`).
pub const ICON_TILE_SIZE: f32 = 44.0;
/// Icon side inside the tile (`20 px`).
pub const ICON_SIZE: f32 = 20.0;
/// Maximum width of the centered stack (`340 px`).
pub const MAX_WIDTH: f32 = 340.0;

#[derive(IntoElement)]
pub struct EmptyState {
    icon: IconName,
    title: SharedString,
    description: SharedString,
    action: Option<AnyElement>,
    theme: Option<Theme>,
    debug_selector: Option<SharedString>,
}

impl EmptyState {
    pub fn new(
        icon: IconName,
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
    ) -> Self {
        Self {
            icon,
            title: title.into(),
            description: description.into(),
            action: None,
            theme: None,
            debug_selector: None,
        }
    }

    /// Optional single primary/secondary CTA below the description (max 1 CTA).
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    pub fn theme(mut self, theme: impl Into<Theme>) -> Self {
        self.theme = Some(theme.into());
        self
    }

    pub fn debug_selector(mut self, selector: impl Into<SharedString>) -> Self {
        self.debug_selector = Some(selector.into());
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        let roles = &theme.tokens().roles;
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .text_center()
            .w_full()
            .max_w(px(MAX_WIDTH))
            .mx_auto()
            .px(px(24.))
            .py(px(48.))
            .gap(px(10.))
            .when_some(self.debug_selector, |root, selector| {
                root.debug_selector(move || selector.to_string())
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(ICON_TILE_SIZE))
                    .mb(px(4.))
                    .rounded(px(RADII.md))
                    .border_1()
                    .border_color(color(roles.border_subtle))
                    .bg(color(roles.bg_elevated))
                    .child(
                        Icon::new(self.icon)
                            .size(ICON_SIZE)
                            .color(color(roles.text_secondary)),
                    ),
            )
            .child(
                div()
                    .font_family(fonts::SANS)
                    .text_size(px(TYPOGRAPHY.section_title.size))
                    .line_height(px(TYPOGRAPHY.section_title.line_height_px()))
                    .font_weight(weight(TYPOGRAPHY.heading_weight))
                    .text_color(color(roles.text_primary))
                    .child(self.title),
            )
            .child(
                div()
                    .mb(px(6.))
                    .font_family(fonts::SANS)
                    .text_size(px(TYPOGRAPHY.body_sm.size))
                    .line_height(px(TYPOGRAPHY.body_sm.line_height_px()))
                    .text_color(color(roles.text_secondary))
                    .child(self.description),
            )
            .children(self.action)
    }
}
