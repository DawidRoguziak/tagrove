//! What the shared controls of `src/ui/controls` look like and how they respond, from
//! the theme tokens, without a GUI: buttons, icon buttons, chips, dialogs, alerts, the progress
//! bar, the slider, the segmented control, the switch, the loading spinner, the
//! tooltip (with the list of the Solid interface's `title` attributes and what a press
//! does to it), the overlay scrollbar of the scrollers besides the gallery (with the
//! geometry every bar shares) and when a focus ring shows (`FocusVisible`, WebKit's
//! `:focus-visible`). The GPUI adapter (`media_tagger_gpui::ui`) draws these
//! values and routes input to the state machines here.
//!
//! The looks follow design v2 (`docs/design/`, plan new-design-v2, E4): pills and
//! round icon buttons, Material-3 colour roles of the active palette, the radii
//! 6/12/16/24 and the named type steps. Behaviour (keys, focus, presses, timing) is
//! still that of the Solid controls the interface was ported from.

mod alert;
mod badge;
mod button;
mod chip;
pub mod color_picker;
mod dialog;
mod disclosure;
mod focus_visible;
mod progress;
pub mod scrollbar;
mod segmented;
mod slider;
mod spinner;
mod switch;
mod tag_chip;
mod tooltip;

pub use alert::{alert_visuals, AlertTone, AlertVisuals};
pub use badge::{badge_visuals, BadgeTone, BadgeVisuals};
pub use button::{
    button_visuals, button_visuals_for, icon_button_visuals, icon_button_visuals_for, ButtonSize,
    ButtonState, ButtonVariant, ButtonVisuals, IconButtonKind, BUTTON_DISABLED_OPACITY,
    ICON_BUTTON_ICON_SIZE, ICON_BUTTON_SIZE, ICON_BUTTON_SIZE_MEDIUM, ICON_BUTTON_SIZE_SMALL,
};
pub use chip::{chip_visuals, ChipTone, ChipVisuals};
pub use dialog::{dialog_visuals, DialogVisuals, SCRIM_PERCENT};
pub use disclosure::{
    disclosure_visuals, DisclosureMotion, DisclosurePresence, DisclosureStyle, DisclosureVisuals,
    CHEVRON_OPEN_TURN,
};
pub use focus_visible::{FocusKey, FocusVisible};
pub use progress::{
    progress_visuals, progress_visuals_for, ProgressTone, ProgressValue, ProgressVisuals,
};
pub use scrollbar::{
    overlay_bar_layout, overlay_scrollbar_visuals, BarRect, OverlayBarLayout, OverlayScrollbar,
    OverlayScrollbarVisuals, OverlayWake,
};
pub use segmented::{
    segmented_visuals, HighlightTrack, Measure, Rect, SegmentedKey, SegmentedVisuals,
};
pub use slider::{slider_visuals, SliderKey, SliderRange, SliderVisuals};
pub use spinner::{spinner_visuals, DelayedReveal, SpinnerSize, SpinnerVisuals, THUMBNAIL_LOADER};
pub use switch::{switch_visuals, SwitchState, SwitchVisuals};
pub use tag_chip::{
    category_badge_colors, default_tag_chip_colors, negated_tag_chip_colors, rgba_of,
    tag_chip_border, tag_chip_colors, text_candidates, TagChipColors, TagChipMetrics, TagChipSize,
    CATEGORY_BADGE_TINT_PERCENT, CUSTOM_CHIP_BORDER_DARK, CUSTOM_CHIP_BORDER_LIGHT,
};
pub use tooltip::{
    place_tooltip, tooltip_text, tooltip_visuals, PlacedTooltip, TooltipContent, TooltipMark,
    TooltipPlacement, TooltipPresses, TooltipRect, TooltipSite, TooltipSize, TooltipText,
    TooltipVisuals, TooltipWarmup, TooltipWarmupState, TOOLTIP_ANCHOR_GAP, TOOLTIP_COLD_DELAY,
    TOOLTIP_COOLDOWN, TOOLTIP_ENTER_DURATION, TOOLTIP_EXIT_DURATION, TOOLTIP_FOCUS_DELAY,
    TOOLTIP_MAX_WIDTH, TOOLTIP_MONO_MAX_WIDTH, TOOLTIP_SHOW_DELAY, TOOLTIP_SITES,
    TOOLTIP_SLIDE_DISTANCE, TOOLTIP_VIEWPORT_MARGIN, TOOLTIP_WARM_DELAY,
};

use crate::theme::{Rgba, ThemeTokens};

/// The outline of `:focus-visible`, drawn outside the element: `outline: <width>px solid
/// <color>; outline-offset: <offset>px`. The radius follows the element's own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FocusRing {
    pub color: Rgba,
    pub width: f32,
    pub offset: f32,
}

impl FocusRing {
    /// `:focus-visible { outline: 2px solid var(--color-primary); outline-offset: 3px; }`
    /// of the stylesheet's base layer.
    pub fn base(tokens: &ThemeTokens) -> Self {
        Self {
            color: tokens.roles.accent,
            width: 2.0,
            offset: 3.0,
        }
    }

    /// How far the outer edge of the ring is from the element's edge.
    pub fn outset(self) -> f32 {
        self.offset + self.width
    }
}

#[cfg(test)]
mod tests {
    use super::FocusRing;
    use crate::theme::DARK;

    /// The rule of the Solid stylesheet, frozen at the cutover (E22):
    /// `:focus-visible { outline: 2px solid var(--color-primary); outline-offset: 3px; }`.
    #[test]
    fn the_base_focus_ring_is_the_stylesheet_outline() {
        let ring = FocusRing::base(&DARK);
        assert_eq!(ring.color, DARK.roles.accent);
        assert_eq!((ring.width, ring.offset, ring.outset()), (2.0, 3.0, 5.0));
    }
}
