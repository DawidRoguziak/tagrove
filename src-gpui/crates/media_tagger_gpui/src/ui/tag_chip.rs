//! `TagChip`: the one view of a tag as a chip (plan "tags v2", stage 5). The search
//! field, the tag editor of the lightbox and of the bulk dock, the tag list window and
//! the suggestion rows draw their tags with it; the measures and the colours are
//! `media_tagger_client::controls::{TagChipSize, tag_chip_colors}`.
//!
//! The chip is a pill (a rounded box in the list's size class) with, in order, a round
//! icon, the label and a × the owner gives. [`TagChip::element`] returns the styled
//! `Stateful<Div>`: the owner adds what is its own (debug selector, key context, focus,
//! hover, click, tooltip, accessible name). A tag that has an icon always reserves the
//! icon's place, so the width of a chip does not change when its picture arrives: the
//! placeholder is a round disc until then, and stays when the picture cannot be had.
//!
//! Colours come from the tag's resolved style (its own colours, else its category's,
//! else the theme's look the place gives its chips); see
//! [`media_tagger_client::controls::tag_chip_colors`]. A view that draws chips reads the
//! look of each tag with [`look_of`], asks [`crate::tag_icons::show`] for the icons it
//! is about to draw and then takes the pictures with [`icon_of`].

use gpui::{
    canvas, div, point, prelude::*, px, AnyElement, App, Bounds, Corners, Div, ElementId, Entity,
    SharedString, Stateful, Window,
};
use media_tagger_client::{
    controls::{rgba_of, tag_chip_border, TagChipColors, TagChipSize},
    library::{KnownTags, TagStyle},
    theme::{Rgba, Theme},
};

use super::{
    fonts,
    theme::{color, weight},
};
use crate::{
    runtime::Runtime,
    tag_icons::{self, IconKey, TagIcons},
    thumbs::{Picture, TAG_ICON_BORDER},
};

/// What a chip draws for its icon.
#[derive(Clone)]
pub enum TagChipIcon {
    Picture(Picture),
    /// A disc in the icon's place: the picture is on its way or cannot be had.
    Placeholder,
}

/// How a tag looks: its resolved colours and the icon it asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TagLook {
    pub style: TagStyle,
    /// The tag's ID and the version of its icon.
    pub icon: Option<IconKey>,
}

/// The look of the tag named `name`; the theme's look, without an icon, for a name that
/// is not (yet) a known tag.
pub fn look_of(known: &KnownTags, name: &str) -> TagLook {
    match known.info_by_name(name) {
        Some(tag) => TagLook {
            style: known.style_of(tag),
            icon: tag.icon_version.map(|version| (tag.id, version)),
        },
        None => TagLook::default(),
    }
}

/// What a chip draws for the icon of `look`: its picture when decoded, else the
/// placeholder; nothing for a tag without an icon.
pub fn icon_of(look: &TagLook, icons: &TagIcons) -> Option<TagChipIcon> {
    let key = look.icon?;
    Some(
        icons
            .image(key)
            .cloned()
            .map_or(TagChipIcon::Placeholder, TagChipIcon::Picture),
    )
}

/// The round icon of a chip, `size` wide, covering its disc. `selector` is its debug
/// selector, for the window tests.
///
/// A picture is painted from its texture, which carries [`TAG_ICON_BORDER`] pixels of
/// repeated edge around the icon: the icon covers the chip's disc, and the border lies
/// outside it, so an enlarged icon's edge is sampled against itself and not against a
/// neighbour on the atlas page (ADR 0050, ADR 0081).
pub fn icon_element(
    icon: TagChipIcon,
    size: f32,
    theme: Theme,
    selector: Option<String>,
) -> AnyElement {
    let selector = selector.unwrap_or_default();
    match icon {
        TagChipIcon::Picture(picture) => div()
            .debug_selector(move || selector)
            .flex_none()
            .size(px(size))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let texture = picture.size(0);
                        let border = TAG_ICON_BORDER as f32;
                        let (across, down) = (
                            texture.width.0 as f32 - 2.0 * border,
                            texture.height.0 as f32 - 2.0 * border,
                        );
                        if across <= 0.0 || down <= 0.0 {
                            return;
                        }
                        // The border is as wide as a picture pixel is drawn.
                        let x = bounds.size.width / across * border;
                        let y = bounds.size.height / down * border;
                        let laid = Bounds {
                            origin: point(bounds.origin.x - x, bounds.origin.y - y),
                            size: gpui::size(
                                bounds.size.width + x * 2.0,
                                bounds.size.height + y * 2.0,
                            ),
                        };
                        // A texture the GPU does not take leaves the chip without
                        // its icon, as the placeholder does.
                        window
                            .paint_image(
                                bounds,
                                laid,
                                Corners::all(px(size / 2.0)),
                                picture.clone(),
                                0,
                                false,
                            )
                            .ok();
                    },
                )
                .size_full(),
            )
            .into_any_element(),
        TagChipIcon::Placeholder => div()
            .debug_selector(move || selector)
            .flex_none()
            .size(px(size))
            .rounded(px(size / 2.0))
            .bg(color(
                theme.tokens().roles.text_primary.with_alpha_percent(12),
            ))
            .into_any_element(),
    }
}

pub struct TagChip {
    id: ElementId,
    label: SharedString,
    size: TagChipSize,
    colors: TagChipColors,
    mono: bool,
    truncate: bool,
    icon: Option<TagChipIcon>,
    remove: Option<AnyElement>,
    border: Option<Rgba>,
    icon_selector: Option<String>,
    theme: Theme,
}

impl TagChip {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        size: TagChipSize,
        colors: TagChipColors,
        theme: Theme,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            size,
            colors,
            mono: false,
            truncate: false,
            icon: None,
            remove: None,
            border: None,
            icon_selector: None,
            theme,
        }
    }

    /// The label in the mono family (an operator of the search).
    pub fn mono(mut self, mono: bool) -> Self {
        self.mono = mono;
        self
    }

    /// Shrinks the chip inside a narrow flex row and ellipsizes its label instead of
    /// overflowing neighbours (used by the compact `460px` Tag Editor live header).
    pub fn truncate(mut self, truncate: bool) -> Self {
        self.truncate = truncate;
        self
    }

    pub fn icon(mut self, icon: Option<TagChipIcon>) -> Self {
        self.icon = icon;
        self
    }

    /// The × after the label: a button of the size class's `remove_size` that the owner
    /// built with its own accessible name, selector and handler.
    pub fn remove(mut self, remove: Option<AnyElement>) -> Self {
        self.remove = remove;
        self
    }

    /// The colour of the edge, in a size class that has one (the list's); the edge is
    /// transparent without it.
    pub fn border_color(mut self, border: Option<Rgba>) -> Self {
        self.border = border;
        self
    }

    /// The debug selector of the icon (the window tests find it by it).
    pub fn icon_selector(mut self, selector: impl Into<String>) -> Self {
        self.icon_selector = Some(selector.into());
        self
    }

    /// The styled chip.
    pub fn element(self) -> Stateful<Div> {
        let metrics = self.size.metrics();
        let has_icon = self.icon.is_some();
        let removable = self.remove.is_some();
        let theme = self.theme;
        let chip = div()
            .id(self.id)
            .flex()
            .when(self.truncate, |chip| chip.flex_shrink(1.0).min_w_0())
            .when(!self.truncate, |chip| chip.flex_none())
            .items_center()
            .min_h(px(metrics.height))
            .gap(px(metrics.gap))
            .pl(px(metrics.padding_left(has_icon)))
            .pr(px(metrics.padding_right(removable)))
            .py(px(metrics.padding_y(has_icon)))
            .rounded(px(metrics.radius))
            .bg(color(self.colors.background))
            .text_color(color(self.colors.text))
            .font_family(if self.mono { fonts::MONO } else { fonts::SANS })
            .text_size(px(metrics.font_size))
            .line_height(px(metrics.line_height))
            .font_weight(weight(metrics.font_weight));
        let chip = if metrics.border > 0.0 {
            let border = self
                .border
                .unwrap_or_else(|| tag_chip_border(theme.tokens(), self.colors.custom_background));
            chip.border_1().border_color(color(border))
        } else {
            chip
        };
        // A chip never outgrows the box it wraps in (the editor's and the list's rows),
        // except the search field's: its chips keep their natural width and the box that
        // holds them cuts its start (the label would overflow over the × otherwise).
        let chip = if self.size == TagChipSize::Search {
            chip
        } else {
            chip.max_w_full()
        };
        let selector = self.icon_selector;
        chip.children(
            self.icon
                .map(|icon| icon_element(icon, metrics.icon, theme, selector)),
        )
        .child(
            div()
                .min_w_0()
                .when(self.truncate, |label| label.truncate())
                .child(self.label),
        )
        .children(self.remove)
    }
}

/// What a suggestion row shows besides its text: the tag's icon, and a dot in its
/// colour.
#[derive(Clone, Default)]
pub struct OptionDecor {
    pub icon: Option<TagChipIcon>,
    pub dot: Option<Rgba>,
}

/// The looks of the tags named `names` for the rows of a suggestion list, with their
/// icons asked for ([`tag_icons::show`]). Call it from `render`.
pub fn option_decor<'a>(
    runtime: &Entity<Runtime>,
    names: impl IntoIterator<Item = &'a str>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<OptionDecor> {
    let looks = looks_of(runtime, names, cx);
    show_icons(runtime, &looks, window, cx);
    let icons = runtime.read(cx).tag_icon_images().clone();
    let icons = icons.read(cx);
    looks
        .iter()
        .map(|look| OptionDecor {
            icon: icon_of(look, icons),
            dot: look.style.bg_color.map(rgba_of),
        })
        .collect()
}

/// The looks of the tags named `names`, from the runtime's vocabulary.
pub fn looks_of<'a>(
    runtime: &Entity<Runtime>,
    names: impl IntoIterator<Item = &'a str>,
    cx: &App,
) -> Vec<TagLook> {
    let known = runtime.read(cx).model().library().vocabulary();
    names.into_iter().map(|name| look_of(known, name)).collect()
}

/// Asks [`tag_icons::show`] for the icons of `looks`.
pub fn show_icons(runtime: &Entity<Runtime>, looks: &[TagLook], window: &mut Window, cx: &mut App) {
    let wants: Vec<IconKey> = looks.iter().filter_map(|look| look.icon).collect();
    tag_icons::show(runtime, &wants, window, cx);
}
