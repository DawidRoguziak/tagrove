//! What the shared controls of `src/ui/controls` look like and how they respond, from
//! the theme tokens, without a GUI: buttons, icon buttons, chips, alerts, the progress
//! bar, the slider, the segmented control, the switch, the loading spinner, the
//! tooltip (with the list of the Solid interface's `title` attributes and what a press
//! does to it), the overlay scrollbar of the scrollers besides the gallery (with the
//! geometry every bar shares) and when a focus ring shows (`FocusVisible`, WebKit's
//! `:focus-visible`). The GPUI adapter (`media_tagger_gpui::ui`) draws these
//! values and routes input to the state machines here.
//!
//! Each value names the Tailwind class or the stylesheet rule it comes from. The rules
//! of DaisyUI that the Solid controls inherit (`btn`, `toggle`, `progress`,
//! `loading`) are resolved here for the classes the controls use; tests read
//! `src/styles.css` and the control sources and fail when a copied rule changes.

mod alert;
mod button;
mod chip;
mod focus_visible;
mod progress;
pub mod scrollbar;
mod segmented;
mod slider;
mod spinner;
mod switch;
mod tooltip;

pub use alert::{alert_visuals, AlertTone, AlertVisuals};
pub use button::{
    button_visuals, icon_button_visuals, ButtonState, ButtonVariant, ButtonVisuals, IconButtonKind,
    ICON_BUTTON_ICON_SIZE, ICON_BUTTON_SIZE,
};
pub use chip::{chip_visuals, ChipTone, ChipVisuals};
pub use focus_visible::{FocusKey, FocusVisible};
pub use progress::{progress_visuals, ProgressValue, ProgressVisuals};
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
pub use tooltip::{
    tooltip_text, tooltip_visuals, TooltipMark, TooltipPresses, TooltipSite, TooltipText,
    TooltipVisuals, TITLE_PROPERTIES_THAT_ARE_NOT_TOOLTIPS, TOOLTIP_SHOW_DELAY, TOOLTIP_SITES,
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
            color: tokens.colors.primary,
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
        assert_eq!(ring.color, DARK.colors.primary);
        assert_eq!((ring.width, ring.offset, ring.outset()), (2.0, 3.0, 5.0));
    }
}
