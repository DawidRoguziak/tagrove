//! `UiChip`: a pill label (the media kind on a gallery tile).

use gpui::{div, prelude::*, px, App, SharedString, Window};
use media_tagger_client::{
    controls::{chip_visuals, ChipTone},
    theme::Theme,
};

use super::{
    fonts,
    theme::{self, color, weight},
};

#[derive(IntoElement)]
pub struct Chip {
    label: SharedString,
    tone: ChipTone,
    theme: Option<Theme>,
}

impl Chip {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            tone: ChipTone::default(),
            theme: None,
        }
    }

    pub fn tone(mut self, tone: ChipTone) -> Self {
        self.tone = tone;
        self
    }

    pub fn theme(mut self, theme: impl Into<Theme>) -> Self {
        self.theme = Some(theme.into());
        self
    }
}

impl RenderOnce for Chip {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        let visuals = chip_visuals(theme.tokens(), self.tone);
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(visuals.height))
            .border_1()
            .border_color(color(visuals.border))
            .bg(color(visuals.background))
            .text_color(color(visuals.text))
            .px(px(visuals.padding_x))
            .py(px(visuals.padding_y))
            .rounded(px(visuals.radius))
            .font_family(if visuals.mono {
                fonts::MONO
            } else {
                fonts::SANS
            })
            .text_size(px(visuals.font_size))
            .line_height(px(visuals.line_height))
            .font_weight(weight(visuals.font_weight))
            .whitespace_nowrap()
            .child(if visuals.uppercase {
                SharedString::from(self.label.to_uppercase())
            } else {
                self.label
            })
    }
}
