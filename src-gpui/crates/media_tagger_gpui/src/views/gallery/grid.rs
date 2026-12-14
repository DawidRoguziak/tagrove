//! What the gallery draws below its header: the tiles of the rendered rows, the status
//! footer and the load error banner (`GalleryGrid.tsx`, `GalleryTile.tsx`,
//! `GalleryStatusFooter.tsx`).
//!
//! Everything here is drawing: where a tile is and what it asks for are decided by
//! `media_tagger_client::gallery` (the scroll state, the geometry, the thumbnail
//! demand). A tile is a button named after its file; videos show their static
//! thumbnail with a chip, and an animated picture (a GIF with its chip, an animated
//! WebP or APNG) plays in place of its thumbnail once its animation has a frame
//! (`crate::animations`, epic E20).

use std::{cell::Cell, rc::Rc};

use gpui::{
    actions, canvas, div, img, point, prelude::*, px, size, Animation, AnimationExt as _,
    AnyElement, App, Bounds, ClickEvent, Corners, Div, ElementId, KeyBinding, MouseButton,
    ObjectFit, Pixels, Role, SharedString, Stateful, Toggled, Window,
};
use media_tagger_client::{
    controls::{
        button_visuals, ButtonState, ButtonVariant, FocusRing, SpinnerSize, TooltipContent,
        TooltipPlacement, THUMBNAIL_LOADER,
    },
    gallery::layout::{
        end_of_results_line, error_banner, footer, placeholder_pulse_opacity, tile as tile_layout,
        MediaBadge, PLACEHOLDER_PULSE,
    },
    i18n::{I18n, Params},
    icons::IconName,
    shortcuts::{ShortcutCommand, SHORTCUTS},
    theme::{Shadow, Theme, MOTION, RADII, TYPOGRAPHY},
};
use media_tagger_core::models::AssetSummary;

use crate::ui::focus_visible;
use crate::{
    animations::DrawFrame,
    thumbs::TilePicture,
    ui::{
        button::keyed_focus_handle,
        chip::Chip,
        fonts,
        icon::Icon,
        motion::effective_reduce_motion,
        spinner::Spinner,
        theme::{box_shadow, color, focus_ring, weight, RingBorder},
        tooltip::TooltipExt,
    },
    views::lightbox::texture_bounds,
};

/// Debug selectors (`VisualTestContext::debug_bounds`).
pub const VIEWPORT_SELECTOR: &str = "gallery-scroll";
pub const FOOTER_SELECTOR: &str = "gallery-end-state";
pub const LOAD_ERROR_SELECTOR: &str = "gallery-load-error";
pub const LOAD_RETRY_ID: &str = "gallery-load-retry";
/// The rectangle of a drag selection (`data-testid="gallery-selection-rectangle"`).
pub const SELECTION_RECTANGLE_SELECTOR: &str = "gallery-selection-rectangle";

/// The debug selector of the tile at global index `index`.
pub fn tile_selector(index: usize) -> String {
    format!("gallery-tile-{index}")
}

/// The debug selector of the slot at `index` whose asset is not loaded.
pub fn placeholder_selector(index: usize) -> String {
    format!("gallery-placeholder-{index}")
}

/// The debug selector of the picture in the tile at `index`.
pub fn picture_selector(index: usize) -> String {
    format!("gallery-tile-picture-{index}")
}

/// The debug selector of the animation playing in the tile at `index`.
pub fn animation_selector(index: usize) -> String {
    format!("gallery-tile-animation-{index}")
}

/// The debug selector of the loader in the tile at `index`.
pub fn loader_selector(index: usize) -> String {
    format!("gallery-tile-loader-{index}")
}

/// The debug selector of the media chip in the tile at `index`.
pub fn chip_selector(index: usize) -> String {
    format!("gallery-tile-chip-{index}")
}

/// The debug selector of the check mark on the selected tile at `index`
/// (`.gallery-selection-mark`).
pub fn selection_mark_selector(index: usize) -> String {
    format!("gallery-selection-mark-{index}")
}

/// The debug selector of the top-left hover selection checkbox on the tile at `index`.
pub fn tile_checkbox_selector(index: usize) -> String {
    format!("gallery-tile-checkbox-{index}")
}

/// The debug selector of the top-right hover favorite button on the tile at `index`.
pub fn tile_favorite_selector(index: usize) -> String {
    format!("gallery-tile-favorite-{index}")
}

/// The debug selector of the persistent favorite indicator on a favorited tile at `index`.
pub fn favorite_indicator_selector(index: usize) -> String {
    format!("gallery-tile-favorite-indicator-{index}")
}

/// The debug selector of the media-group backplate whose first tile is at `index`.
pub fn group_plate_selector(index: usize) -> String {
    format!("gallery-group-plate-{index}")
}

actions!(
    gallery,
    [
        /// Home: the start of the result.
        ScrollStart,
        /// End: the end of the result.
        ScrollEnd,
        PageUp,
        PageDown,
        /// Arrow up: a short step.
        LineUp,
        /// Arrow down: a short step.
        LineDown,
        /// Ctrl+A: every result of the query, in selection mode.
        SelectAll,
    ]
);

/// The gallery's entries of the shortcut registry as GPUI bindings.
pub fn key_bindings() -> Vec<KeyBinding> {
    SHORTCUTS
        .iter()
        .filter_map(|shortcut| {
            let context = Some(shortcut.context.name());
            Some(match shortcut.command {
                ShortcutCommand::GalleryScrollStart => {
                    KeyBinding::new(shortcut.keystroke, ScrollStart, context)
                }
                ShortcutCommand::GalleryScrollEnd => {
                    KeyBinding::new(shortcut.keystroke, ScrollEnd, context)
                }
                ShortcutCommand::GalleryPageUp => {
                    KeyBinding::new(shortcut.keystroke, PageUp, context)
                }
                ShortcutCommand::GalleryPageDown => {
                    KeyBinding::new(shortcut.keystroke, PageDown, context)
                }
                ShortcutCommand::GalleryLineUp => {
                    KeyBinding::new(shortcut.keystroke, LineUp, context)
                }
                ShortcutCommand::GalleryLineDown => {
                    KeyBinding::new(shortcut.keystroke, LineDown, context)
                }
                ShortcutCommand::GallerySelectAll => {
                    KeyBinding::new(shortcut.keystroke, SelectAll, context)
                }
                // The shell's (`views::search`) and the lightbox's (`views::lightbox`).
                ShortcutCommand::FocusSearch
                | ShortcutCommand::LightboxPrevious
                | ShortcutCommand::LightboxNext
                | ShortcutCommand::LightboxToggleFullscreen
                | ShortcutCommand::LightboxResetZoom
                | ShortcutCommand::LightboxZoomIn
                | ShortcutCommand::LightboxZoomOut
                | ShortcutCommand::VideoSeekBackward
                | ShortcutCommand::VideoSeekForward
                | ShortcutCommand::TutorialPrevious
                | ShortcutCommand::TutorialNext => return None,
            })
        })
        .collect()
}

/// Binds the gallery's keys. Part of `views::init`.
pub fn init(cx: &mut App) {
    cx.bind_keys(key_bindings());
}

/// What the gallery asks of whoever shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryEvent {
    /// A tile was activated outside selection mode, or held for a long press in it:
    /// open this asset in the lightbox (epic E16). `index` is its global index in the
    /// result at that moment.
    OpenAsset { asset_id: i64, index: usize },
}

/// The ring of a selected tile or slot: 2px of `primary` around it.
fn selection_ring(theme: Theme) -> Shadow {
    Shadow::ring(
        false,
        tile_layout::SELECTION_RING_WIDTH,
        theme.tokens().roles.accent,
    )
}

/// The rectangle a picture of `pixels` covers `bounds` with, centred and cut on the
/// longer side (`object-fit: cover`).
pub fn cover_bounds(bounds: Bounds<Pixels>, pixels: (u32, u32)) -> Bounds<Pixels> {
    if pixels.0 == 0 || pixels.1 == 0 {
        return bounds;
    }
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let scale = (width / pixels.0 as f32).max(height / pixels.1 as f32);
    let (drawn_width, drawn_height) = (pixels.0 as f32 * scale, pixels.1 as f32 * scale);
    Bounds {
        origin: point(
            bounds.origin.x + px((width - drawn_width) / 2.0),
            bounds.origin.y + px((height - drawn_height) / 2.0),
        ),
        size: size(px(drawn_width), px(drawn_height)),
    }
}

/// Callback fired when a tile's hover state changes.
pub type HoverHandler = Box<dyn Fn(&bool, &mut Window, &mut App)>;

/// Static per-frame i18n labels hoisted once before iterating gallery rows so tiles and
/// media-group plates do not repeat `I18n::t` lookups across every tile every frame.
pub struct TileTexts {
    pub deselect_item: SharedString,
    pub select_item: SharedString,
    pub select_item_hint: SharedString,
    pub favorite_add: SharedString,
    pub favorite_remove: SharedString,
    pub media_group_hint: SharedString,
}

impl TileTexts {
    pub fn from_i18n(i18n: &I18n<'_>) -> Self {
        Self {
            deselect_item: SharedString::from(i18n.t("tooltips.deselectItem")),
            select_item: SharedString::from(i18n.t("tooltips.selectItem")),
            select_item_hint: SharedString::from(i18n.t("tooltips.selectItemHint")),
            favorite_add: SharedString::from(i18n.t("lightbox.favorite.add")),
            favorite_remove: SharedString::from(i18n.t("lightbox.favorite.remove")),
            media_group_hint: SharedString::from(i18n.t("tooltips.mediaGroupHint")),
        }
    }
}

/// Parameters for rendering one 1:1 gallery tile (Design System v3.1, D11).
pub struct TileParams<'a> {
    pub asset: &'a AssetSummary,
    pub index: usize,
    pub size: f32,
    pub picture: TilePicture,
    pub animation: Option<DrawFrame>,
    pub selected: bool,
    /// Whether selection overlays (ring, wash, check) should animate in on this frame.
    /// `true` only for tiles that just transitioned from unselected to selected via user
    /// interaction under normal motion; `false` for scroll-in, `SelectAll`, fast-scroll
    /// pause, and reduced motion.
    pub animate_selection: bool,
    /// Whether this tile is inside the visible viewport rows (`visible_first..=visible_last`).
    /// Off-screen overscan rows keep their visual geometry/badges but skip interactive
    /// listeners and `TitleKeeper` tooltips clipped by the viewport.
    pub interactive: bool,
    pub hovered: bool,
    pub hover_generation: u64,
    /// Non-interactive opacity (`0.0..=1.0`) while quick-action controls fade out over
    /// `80ms` after pointer leave (`None` when settled).
    pub hover_exit_opacity: Option<f32>,
    pub i18n: &'a I18n<'a>,
    pub texts: &'a TileTexts,
    pub theme: Theme,
    pub on_hover: Option<HoverHandler>,
    pub on_click: Option<ClickHandler>,
    pub on_checkbox_click: Option<ClickHandler>,
    pub on_favorite_click: Option<ClickHandler>,
}

/// One 1:1 square tile (Design System v3.1, D11): `RADII.md (8px)` on `bg_surface` with
/// a 1px `border_subtle` edge that turns `accent` on hover or selection. Holds the
/// thumbnail/animation, persistent bottom-right media badge (`GIF` / `VIDEO 0:42`),
/// persistent top-right favorite badge when favorited, and `80ms` opacity-only hover
/// quick actions (top-left checkbox `20×20` and top-right heart `24×24`).
pub fn tile(params: TileParams<'_>, cx: &App) -> Stateful<Div> {
    let TileParams {
        asset,
        index,
        size,
        picture,
        animation,
        selected,
        animate_selection,
        interactive,
        hovered,
        hover_generation,
        hover_exit_opacity,
        i18n,
        texts,
        theme,
        on_hover,
        on_click,
        on_checkbox_click,
        on_favorite_click,
    } = params;
    let tokens = theme.tokens();
    let roles = &tokens.roles;
    let overlay = tile_layout::overlay_colors(theme);
    let radius = tile_layout::RADIUS;
    let inner_radius = (radius - 1.0).max(0.0);
    let hover_edge = color(roles.accent);
    let reduce_motion = effective_reduce_motion(cx);
    let tile = div()
        .id(("gallery-tile", index))
        .debug_selector(move || tile_selector(index))
        .role(Role::Button)
        // Suppress the underlying `group_plate` tooltip over the visible tile interior
        // without blocking `TooltipFrameStart` or marquee selection listeners.
        .when(interactive, |tile| tile.suppress_ancestor_tooltip(cx))
        // The file name only: `preview_path` is the full source path of videos, GIFs and
        // animated WebP and APNG pictures.
        .aria_label(SharedString::from(asset.file_name.clone()))
        // `aria-pressed`: whether the tile is selected.
        .aria_toggled(if selected {
            Toggled::True
        } else {
            Toggled::False
        })
        .absolute()
        .size(px(size))
        .rounded(px(radius))
        .border_1()
        .border_color(color(roles.border_subtle))
        .bg(color(roles.bg_surface))
        .cursor_pointer()
        .when_some(on_hover, |tile, on_hover| tile.on_hover(on_hover))
        .when_some(on_click, |tile, on_click| tile.on_click(on_click));
    // A selected tile has the accent edge and 2px ring around it (animating in over 90ms
    // ease-out per motion.md when freshly selected); unselected tiles show the accent border on hover.
    let tile = if selected {
        let tile = tile.border_color(hover_edge);
        if !animate_selection {
            tile.shadow(vec![box_shadow(&selection_ring(theme))])
        } else {
            let ring = div()
                .absolute()
                .top(px(-(tile_layout::SELECTION_RING_WIDTH + 1.0)))
                .left(px(-(tile_layout::SELECTION_RING_WIDTH + 1.0)))
                .right(px(-(tile_layout::SELECTION_RING_WIDTH + 1.0)))
                .bottom(px(-(tile_layout::SELECTION_RING_WIDTH + 1.0)))
                .rounded(px(radius + tile_layout::SELECTION_RING_WIDTH))
                .border_2()
                .border_color(hover_edge);
            tile.child(
                ring.with_animation(
                    ("gallery-tile-select-ring", asset.id as u64),
                    Animation::new(std::time::Duration::from_millis(90))
                        .with_easing(|t| MOTION.easings.out.sample(t)),
                    |el, progress| el.opacity(progress),
                ),
            )
        }
    } else {
        tile.hover(move |style| style.border_color(hover_edge))
    };
    // Once the tile's animation has a frame, the frame alone shows, on the tile's
    // fill as on the lightbox's stage: the thumbnail is its first frame flattened to
    // opaque pixels, and would show through the transparent parts of every later one.
    // Before the first frame and after a failure the thumbnail (or its loader) shows.
    let picture = if animation.is_some() {
        TilePicture::Empty
    } else {
        picture
    };
    let tile = match picture {
        TilePicture::Ready(picture) => tile.child(
            img(picture)
                .debug_selector(move || picture_selector(index))
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .rounded(px(inner_radius))
                .object_fit(ObjectFit::Cover),
        ),
        // Invisible for a moment, so a picture that is already cached never flashes
        // a spinner. The id is the asset's: a slot that scrolls to another asset
        // starts the delay again.
        TilePicture::Loading => {
            let loader = ElementId::NamedInteger("gallery-tile-loader".into(), asset.id as u64);
            let veil = div()
                .debug_selector(move || loader_selector(index))
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(inner_radius))
                .bg(color(
                    roles
                        .bg_input
                        .with_alpha_percent(tile_layout::LOADER_VEIL_PERCENT),
                ))
                .child(Spinner::new(loader.clone(), SpinnerSize::Tile).theme(theme));
            let reveal =
                THUMBNAIL_LOADER.with_reduce_motion(crate::ui::motion::effective_reduce_motion(cx));
            tile.child(veil.with_animation(
                (loader, "veil"),
                Animation::new(reveal.total()),
                move |veil, progress| veil.opacity(reveal.opacity_at_progress(progress)),
            ))
        }
        TilePicture::Empty => tile,
    };
    // The frame of the tile's animation takes the thumbnail's place, cut to the tile
    // as the thumbnail is (`object-fit: cover`).
    let tile = match animation {
        Some(frame) => tile.child(
            div()
                .debug_selector(move || animation_selector(index))
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            let cover = cover_bounds(bounds, frame.pixels);
                            let texture = texture_bounds(cover, frame.pixels, frame.border);
                            window
                                .paint_image(
                                    bounds,
                                    texture,
                                    Corners::all(px(inner_radius)),
                                    frame.picture.clone(),
                                    frame.index,
                                    false,
                                )
                                .ok();
                        },
                    )
                    .size_full(),
                ),
        ),
        None => tile,
    };
    // Subtle 10% accent wash over selected tiles (80ms ease-out when freshly selected).
    let tile = if selected {
        let wash = div()
            .absolute()
            .inset_0()
            .rounded(px(inner_radius))
            .bg(color(
                roles
                    .accent
                    .with_alpha_percent(tile_layout::SELECTION_WASH_PERCENT),
            ));
        if !animate_selection {
            tile.child(wash)
        } else {
            tile.child(
                wash.with_animation(
                    ("gallery-tile-select-wash", asset.id as u64),
                    Animation::new(MOTION.durations.micro)
                        .with_easing(|t| MOTION.easings.out.sample(t)),
                    |el, progress| el.opacity(progress),
                ),
            )
        }
    } else {
        tile
    };

    // Top-left 20×20 checkbox quick action (persistent when selected; mounted when
    // selected, hovered, or fading out over `80ms` after hover leave; off-screen overscan
    // and fading-out elements carry no hitboxes or tooltips).
    let checkbox: Option<AnyElement> = if selected || hovered {
        let checkbox_label = if selected {
            texts.deselect_item.clone()
        } else {
            texts.select_item.clone()
        };
        let checkbox_base = div()
            .debug_selector(move || tile_checkbox_selector(index))
            .absolute()
            .left(px(tile_layout::SELECTION_MARK_INSET))
            .top(px(tile_layout::SELECTION_MARK_INSET))
            .size(px(tile_layout::SELECTION_MARK_SIZE))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(tile_layout::SELECTION_MARK_RADIUS))
            .map(|box_el| {
                if selected {
                    let fill = div()
                        .absolute()
                        .inset_0()
                        .rounded(px(tile_layout::SELECTION_MARK_RADIUS))
                        .bg(color(roles.accent))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .debug_selector(move || selection_mark_selector(index))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Check)
                                        .size(tile_layout::SELECTION_MARK_ICON_SIZE)
                                        .color(color(roles.on_accent)),
                                ),
                        );
                    if !animate_selection {
                        box_el.child(fill)
                    } else {
                        box_el.bg(color(overlay.checkbox_scrim)).child(
                            fill.with_animation(
                                ("gallery-tile-select-check", asset.id as u64),
                                Animation::new(MOTION.durations.micro)
                                    .with_easing(|t| MOTION.easings.out.sample(t)),
                                |el, progress| el.opacity(progress),
                            ),
                        )
                    }
                } else {
                    box_el
                        .bg(color(overlay.checkbox_scrim))
                        .border_1()
                        .border_color(color(overlay.checkbox_border))
                        .hover(move |style| style.border_color(color(roles.accent)))
                }
            });
        Some(if interactive {
            let checkbox_box = checkbox_base
                .id(("gallery-tile-checkbox", index))
                .role(Role::CheckBox)
                .aria_label(checkbox_label.clone())
                .aria_toggled(if selected {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .cursor_pointer()
                .tooltip_content(
                    TooltipContent::tier2(checkbox_label.as_ref(), texts.select_item_hint.as_ref()),
                    TooltipPlacement::Top,
                    cx,
                )
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                })
                .when_some(on_checkbox_click, |el, on_checkbox_click| {
                    el.on_click(move |event, window, cx| {
                        cx.stop_propagation();
                        on_checkbox_click(event, window, cx);
                    })
                });
            if selected || reduce_motion {
                checkbox_box.opacity(1.0).into_any_element()
            } else {
                checkbox_box
                    .with_animation(
                        ("gallery-tile-checkbox-hover", hover_generation),
                        Animation::new(MOTION.durations.micro)
                            .with_easing(|t| MOTION.easings.out.sample(t)),
                        |el, progress| el.opacity(progress),
                    )
                    .into_any_element()
            }
        } else {
            checkbox_base.opacity(1.0).into_any_element()
        })
    } else {
        hover_exit_opacity.map(|fade| {
            div()
                .absolute()
                .left(px(tile_layout::SELECTION_MARK_INSET))
                .top(px(tile_layout::SELECTION_MARK_INSET))
                .size(px(tile_layout::SELECTION_MARK_SIZE))
                .rounded(px(tile_layout::SELECTION_MARK_RADIUS))
                .bg(color(overlay.checkbox_scrim))
                .border_1()
                .border_color(color(overlay.checkbox_border))
                .opacity(fade)
                .into_any_element()
        })
    };

    // Top-right 24×24 favorite button quick action (persistent filled heart when favorited;
    // mounted when favorited, hovered, or fading out over `80ms` after hover leave; off-screen
    // overscan tiles omit interactive listeners and tooltips).
    let is_favorite = asset.is_favorite;
    let favorite: Option<AnyElement> = if is_favorite || hovered {
        let favorite_label = if is_favorite {
            texts.favorite_remove.clone()
        } else {
            texts.favorite_add.clone()
        };
        let favorite_icon = Icon::new(IconName::Heart)
            .size(tile_layout::FAVORITE_ICON_SIZE)
            .filled(is_favorite)
            .color(color(if is_favorite {
                overlay.favorite_active_icon
            } else {
                overlay.favorite_idle_icon
            }));
        let favorite_base = div()
            .debug_selector(move || tile_favorite_selector(index))
            .absolute()
            .right(px(tile_layout::CHIP_INSET))
            .top(px(tile_layout::CHIP_INSET))
            .size(px(tile_layout::FAVORITE_BUTTON_SIZE))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(tile_layout::FAVORITE_BUTTON_RADIUS))
            .bg(color(overlay.favorite_scrim))
            .child(if is_favorite {
                div()
                    .debug_selector(move || favorite_indicator_selector(index))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(favorite_icon)
            } else {
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(favorite_icon)
            });
        Some(if interactive {
            let favorite_button = favorite_base
                .id(("gallery-tile-favorite", index))
                .role(Role::Button)
                .aria_label(favorite_label.clone())
                .aria_toggled(if is_favorite {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .cursor_pointer()
                .hover(move |style| style.bg(color(overlay.favorite_scrim_hover)))
                .tooltip_content(
                    TooltipContent::tier1(favorite_label.as_ref()),
                    TooltipPlacement::Top,
                    cx,
                )
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                })
                .when_some(on_favorite_click, |el, on_favorite_click| {
                    el.on_click(move |event, window, cx| {
                        cx.stop_propagation();
                        on_favorite_click(event, window, cx);
                    })
                });
            if is_favorite || reduce_motion {
                favorite_button.opacity(1.0).into_any_element()
            } else {
                favorite_button
                    .with_animation(
                        ("gallery-tile-favorite-hover", hover_generation),
                        Animation::new(MOTION.durations.micro)
                            .with_easing(|t| MOTION.easings.out.sample(t)),
                        |el, progress| el.opacity(progress),
                    )
                    .into_any_element()
            }
        } else {
            favorite_base.opacity(1.0).into_any_element()
        })
    } else {
        hover_exit_opacity.map(|fade| {
            div()
                .absolute()
                .right(px(tile_layout::CHIP_INSET))
                .top(px(tile_layout::CHIP_INSET))
                .size(px(tile_layout::FAVORITE_BUTTON_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(tile_layout::FAVORITE_BUTTON_RADIUS))
                .bg(color(overlay.favorite_scrim))
                .opacity(fade)
                .child(
                    Icon::new(IconName::Heart)
                        .size(tile_layout::FAVORITE_ICON_SIZE)
                        .filled(false)
                        .color(color(overlay.favorite_idle_icon)),
                )
                .into_any_element()
        })
    };

    let tile = tile.children(checkbox).children(favorite);

    match MediaBadge::of_kind(&asset.kind) {
        Some(badge) => tile.child(
            div()
                .debug_selector(move || chip_selector(index))
                .absolute()
                .right(px(tile_layout::CHIP_INSET))
                .bottom(px(tile_layout::CHIP_INSET))
                .child(
                    Chip::new(badge.label_for(i18n, asset.duration_ms))
                        .tone(badge.tone())
                        .theme(theme),
                ),
        ),
        None => tile,
    }
}

/// A slot whose asset is not loaded yet. It pulses unless fast scrolling paused
/// demand, when nothing is on its way. It is a tile's shape (`RADII.md`) on
/// `bg_elevated`; inside a selected range it has the ring of a selected tile.
pub fn placeholder(
    index: usize,
    size: f32,
    pulsing: bool,
    selected: bool,
    theme: Theme,
) -> AnyElement {
    let roles = &theme.tokens().roles;
    let radius = tile_layout::RADIUS;
    let slot = div()
        .debug_selector(move || placeholder_selector(index))
        .absolute()
        .size(px(size))
        .rounded(px(radius))
        .bg(color(roles.bg_elevated))
        // A ring around the slot, not a shadow: GPUI draws a shadow beneath the whole
        // element, and the slot's fill lets it through.
        .when(selected, |slot| {
            slot.child(focus_ring(
                FocusRing {
                    color: roles.accent,
                    width: tile_layout::SELECTION_RING_WIDTH,
                    offset: 0.0,
                },
                radius,
                RingBorder::NONE,
            ))
        });
    if pulsing {
        slot.with_animation(
            ("gallery-placeholder", index),
            Animation::new(PLACEHOLDER_PULSE).repeat_synced(),
            |slot, progress| slot.opacity(placeholder_pulse_opacity(progress)),
        )
        .into_any_element()
    } else {
        slot.into_any_element()
    }
}

/// The size of a media group as far as the loaded rows tell: `at_least` when its scan
/// stopped on a row that is not loaded, so the group may hold more items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupCount {
    pub items: usize,
    pub at_least: bool,
}

impl GroupCount {
    /// A count that ends on both sides at a row of another group or the result's end.
    pub fn exact(items: usize) -> Self {
        Self {
            items,
            at_least: false,
        }
    }

    /// The plate tooltip's title: `Media group (N items)`, or `(N+ items)` for a lower
    /// bound.
    pub fn title_key(self) -> &'static str {
        if self.at_least {
            "tooltips.mediaGroupCountAtLeast"
        } else {
            "tooltips.mediaGroupCount"
        }
    }
}

/// The backplate behind a run of `lanes` adjacent tiles of one media group: `+4px` outset,
/// `r=12px` (`RADII.lg`), `accent_subtle` fill + `1px accent_border`, with Tier 2 tooltip
/// on the exposed rim (`docs/design/tooltips.md` §6.3) when `interactive` (visible or
/// outset-adjacent to the viewport).
#[allow(clippy::too_many_arguments)]
pub fn group_plate(
    first_index: usize,
    lanes: usize,
    group_total: GroupCount,
    size: f32,
    gap: f32,
    interactive: bool,
    i18n: &I18n<'_>,
    texts: &TileTexts,
    theme: Theme,
    cx: &App,
) -> Stateful<Div> {
    let roles = &theme.tokens().roles;
    let outset = tile_layout::GROUP_PLATE_OUTSET;
    let width = lanes as f32 * size + lanes.saturating_sub(1) as f32 * gap + 2.0 * outset;
    let plate = div()
        .id(("gallery-group-plate", first_index))
        .debug_selector(move || group_plate_selector(first_index))
        .absolute()
        .w(px(width))
        .h(px(size + 2.0 * outset))
        .rounded(px(tile_layout::GROUP_PLATE_RADIUS))
        .bg(color(roles.accent_subtle))
        .border_1()
        .border_color(color(roles.accent_border));
    if interactive {
        let title = i18n.t_with(
            group_total.title_key(),
            &Params::new().with("count", group_total.items.to_string()),
        );
        plate.tooltip_content(
            TooltipContent::tier2(title, texts.media_group_hint.as_ref()),
            TooltipPlacement::Top,
            cx,
        )
    } else {
        plate
    }
}

/// The quiet single-line footer at the end of the gallery (`End of results · N items`).
pub fn status_footer(total: usize, i18n: &I18n<'_>, theme: Theme) -> Div {
    let roles = &theme.tokens().roles;
    let rule = || {
        div()
            .h(px(1.0))
            .flex_1()
            .min_w_0()
            .bg(color(roles.border_subtle))
    };
    div()
        .debug_selector(|| FOOTER_SELECTOR.to_owned())
        .absolute()
        .left_0()
        .right_0()
        .h(px(footer::HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .px(px(footer::PADDING_X))
        .child(
            div()
                .flex()
                .items_center()
                .w_full()
                .max_w(px(footer::RULE_MAX_WIDTH))
                .gap(px(footer::GAP))
                .child(rule())
                .child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .font_family(fonts::MONO)
                        .text_size(px(footer::TEXT.size))
                        .line_height(px(footer::TEXT.line_height_px()))
                        .text_color(color(roles.text_muted))
                        .child(end_of_results_line(i18n, total)),
                )
                .child(rule()),
        )
}

/// The rectangle of a drag selection, `width` by `height`: a `primary` edge on
/// `primary` at 20 %. It takes no input.
pub fn selection_rectangle(width: f32, height: f32, theme: Theme) -> Div {
    let accent = theme.tokens().roles.accent;
    div()
        .debug_selector(|| SELECTION_RECTANGLE_SELECTOR.to_owned())
        .absolute()
        .w(px(width))
        .h(px(height))
        .border_1()
        .border_color(color(accent))
        .bg(color(accent.with_alpha_percent(
            tile_layout::SELECTION_RECTANGLE_FILL_PERCENT,
        )))
}

/// The banner of a failed load with its Retry button (`role="alert"`).
/// `control_pressed` is set when a primary press lands on the button: the gallery
/// starts no selection gesture from a press on a control.
pub fn load_error_banner(
    i18n: &I18n<'_>,
    theme: Theme,
    control_pressed: Rc<Cell<bool>>,
    on_retry: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let roles = &theme.tokens().roles;
    div()
        .id("gallery-load-error")
        .debug_selector(|| LOAD_ERROR_SELECTOR.to_owned())
        .role(Role::Alert)
        .h(px(error_banner::HEIGHT))
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(error_banner::GAP))
        .px(px(error_banner::PADDING_X))
        .rounded(px(RADII.md))
        .border_1()
        .border_color(color(roles.danger_border))
        .bg(color(roles.danger_subtle))
        .text_color(color(roles.danger))
        .text_size(px(TYPOGRAPHY.body_sm.size))
        .line_height(px(TYPOGRAPHY.body_sm.line_height_px()))
        .child(i18n.t("gallery.loadError"))
        .child(RetryButton {
            label: SharedString::from(i18n.t("gallery.retry")),
            theme,
            control_pressed,
            on_click: Box::new(on_retry),
        })
}

pub type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The banner's Retry button: a secondary pill, 28 px high. Like the kit's buttons it is a
/// tab stop that Enter and Space activate (GPUI's keyboard click), with the focus
/// handle in its element state and the button outline while the keyboard focused it.
#[derive(IntoElement)]
struct RetryButton {
    label: SharedString,
    theme: Theme,
    control_pressed: Rc<Cell<bool>>,
    on_click: ClickHandler,
}

impl RenderOnce for RetryButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = self.theme.tokens();
        let rest = button_visuals(tokens, ButtonVariant::Secondary, ButtonState::default());
        let hover = button_visuals(
            tokens,
            ButtonVariant::Secondary,
            ButtonState {
                hovered: true,
                ..ButtonState::default()
            },
        );
        let id = ElementId::from(LOAD_RETRY_ID);
        let focus_handle = keyed_focus_handle(&id, window, cx);
        let focus_visible = focus_visible::ring_shows(&focus_handle, window, cx);
        div()
            .id(id)
            .debug_selector(|| LOAD_RETRY_ID.to_owned())
            .role(Role::Button)
            .track_focus(&focus_handle)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(error_banner::BUTTON_HEIGHT))
            .px(px(rest.padding_x))
            .rounded(px(RADII.sm))
            .border_1()
            .border_color(color(rest.border))
            .bg(color(rest.background))
            .text_color(color(rest.text))
            .text_size(px(rest.font_size))
            .font_weight(weight(rest.font_weight))
            .cursor_pointer()
            .hover(move |style| style.bg(color(hover.background)))
            // Seen before the viewport's own press handler, which lies beneath.
            .on_mouse_down(MouseButton::Left, {
                let control_pressed = self.control_pressed;
                move |_, _, _| control_pressed.set(true)
            })
            .on_click(self.on_click)
            .when(focus_visible, |button| {
                button.child(focus_ring(
                    rest.focus_ring,
                    RADII.sm,
                    RingBorder::all(rest.border_width),
                ))
            })
            .child(self.label)
    }
}
