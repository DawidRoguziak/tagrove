//! `UiIcon`: one of the icons of `IconName`, drawn in the current text colour.

use gpui::{percentage, prelude::*, px, svg, App, Hsla, SharedString, Transformation, Window};
use media_tagger_client::icons::{IconName, IconVariant};

/// The default size: `h-5 w-5`.
pub const ICON_SIZE: f32 = 20.0;

#[derive(IntoElement)]
pub struct Icon {
    name: IconName,
    filled: bool,
    heavy: bool,
    size: f32,
    color: Option<Hsla>,
    /// The colour while the pointer is over the named group.
    group_hover: Option<(SharedString, Hsla)>,
    /// Clockwise rotation in full turns (`0.25` = 90°, `0.5` = 180°).
    rotation: f32,
}

impl Icon {
    pub fn new(name: IconName) -> Self {
        Self {
            name,
            filled: false,
            heavy: false,
            size: ICON_SIZE,
            color: None,
            group_hover: None,
            rotation: 0.0,
        }
    }

    /// `filled` of `UiIcon`: the shape is filled with the stroke colour.
    pub fn filled(mut self, filled: bool) -> Self {
        self.filled = filled;
        self
    }

    /// `[stroke-width:2.4]` in the icon's class: the heavier stroke of the remove and
    /// clear crosses. A filled icon stays filled.
    pub fn heavy(mut self, heavy: bool) -> Self {
        self.heavy = heavy;
        self
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// The colour; without one the icon takes the text colour around it (`currentColor`).
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// The colour while the pointer is over the element that names itself `group`
    /// (`.group(..)`): an icon takes the colour of its surroundings when it is drawn,
    /// so a hover style of its button does not reach it.
    pub fn group_hover_color(mut self, group: impl Into<SharedString>, color: Hsla) -> Self {
        self.group_hover = Some((group.into(), color));
        self
    }

    /// Draws the icon turned by half a turn (`rotate-180`): the left arrow points right.
    pub fn half_turn(mut self, half_turn: bool) -> Self {
        self.rotation = if half_turn { 0.5 } else { 0.0 };
        self
    }

    /// Draws the icon rotated clockwise by `turns` (e.g. `0.25` for 90°).
    pub fn rotate_turns(mut self, turns: f32) -> Self {
        self.rotation = turns;
        self
    }

    pub fn name(&self) -> IconName {
        self.name
    }
}

impl RenderOnce for Icon {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let color = self.color.unwrap_or_else(|| window.text_style().color);
        // An icon is decorative (aria-hidden) unless its owner names it.
        svg()
            .path(self.name.variant_asset_path(if self.filled {
                IconVariant::Filled
            } else if self.heavy {
                IconVariant::Heavy
            } else {
                IconVariant::Plain
            }))
            .size(px(self.size))
            .flex_none()
            .text_color(color)
            .when_some(self.group_hover, |icon, (group, hover)| {
                icon.group_hover(group, move |style| style.text_color(hover))
            })
            .when(self.rotation != 0.0, |icon| {
                icon.with_transformation(Transformation::rotate(percentage(self.rotation)))
            })
    }
}
