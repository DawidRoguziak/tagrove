//! The window's own decorations (`WindowControls.tsx`): the
//! minimise, maximise/restore and close buttons, the eight resize edges and the drag
//! surface of the header. The Tauri window is frameless and draws these itself; the
//! GPUI window asks for client-side decorations and draws the same.
//!
//! This module decides what is shown and what a gesture asks for; the GPUI adapter
//! draws it and calls the window. Measures are CSS pixels of `src/styles.css`.

use crate::{
    icons::IconName,
    theme::{Rgba, ThemeTokens},
};

/// The accessible names of the controls (`window.*` in the locale files).
pub const CONTROLS_LABEL_KEY: &str = "window.controls";
pub const MINIMIZE_LABEL_KEY: &str = "window.minimize";
pub const MAXIMIZE_LABEL_KEY: &str = "window.maximize";
pub const RESTORE_LABEL_KEY: &str = "window.restore";
pub const CLOSE_LABEL_KEY: &str = "window.close";

/// The window buttons at the end of the docked header (Design v3.1, D10): 28 × 28
/// rounded-rectangle (`RADII.sm` 6 px) ghost buttons with 14 px icons, 2 px apart,
/// separated from the Settings button by a 1 × 16 px vertical divider (`mx: 6px`).
pub const CONTROL_SIZE: f32 = 28.0;
pub const CONTROL_ICON_SIZE: f32 = 14.0;
pub const CONTROLS_GAP: f32 = 2.0;
pub const CONTROL_RADIUS: f32 = crate::theme::RADII.sm;
pub const DIVIDER_WIDTH: f32 = 1.0;
pub const DIVIDER_HEIGHT: f32 = 16.0;
pub const DIVIDER_MARGIN_X: f32 = 6.0;

/// The radius of the corners of a window that is neither maximised, fullscreen nor
/// tiled, and the margin around it where the window draws its own shadow and its
/// resize grips (ADR 0070).
pub const CORNER_RADIUS: f32 = 12.0;
pub const CLIENT_INSET: f32 = 10.0;

/// The thickness of an edge and the size of a corner of the resize frame.
pub const EDGE_THICKNESS: f32 = 4.0;
pub const CORNER_SIZE: f32 = 8.0;

/// What the window looks like now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WindowState {
    pub maximized: bool,
    pub fullscreen: bool,
}

impl WindowState {
    /// The resize edges exist only for a window that can be resized by them: neither
    /// maximised nor fullscreen.
    pub fn shows_resize_edges(self) -> bool {
        !self.maximized && !self.fullscreen
    }

    /// The middle button: restore a maximised window, else maximise it. A fullscreen
    /// window that is not maximised still offers to maximise, as in Tauri.
    pub fn maximize_control(self) -> MaximizeControl {
        if self.maximized {
            MaximizeControl {
                label_key: RESTORE_LABEL_KEY,
                icon: IconName::WindowRestore,
            }
        } else {
            MaximizeControl {
                label_key: MAXIMIZE_LABEL_KEY,
                icon: IconName::WindowMaximize,
            }
        }
    }
}

/// The outline of the window: rounded with a shadow margin around it, or a plain
/// rectangle that fills the window's surface.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WindowShape {
    /// The radius of the corners.
    pub radius: f32,
    /// The transparent margin between the surface's edge and the window's outline.
    pub inset: f32,
}

impl WindowShape {
    pub const SQUARE: Self = Self {
        radius: 0.0,
        inset: 0.0,
    };
    pub const ROUNDED: Self = Self {
        radius: CORNER_RADIUS,
        inset: CLIENT_INSET,
    };

    /// The shape of a window in `state`. `client_decorations`: the platform let the
    /// window draw its own frame (it does not on X11 without a compositor, where
    /// transparent pixels would show black); `tiled`: an edge of the window lies
    /// against a tile or a screen edge. Only a free floating window is rounded.
    pub fn of(state: WindowState, client_decorations: bool, tiled: bool) -> Self {
        if client_decorations && !tiled && state.shows_resize_edges() {
            Self::ROUNDED
        } else {
            Self::SQUARE
        }
    }

    pub fn is_rounded(self) -> bool {
        self.radius > 0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaximizeControl {
    pub label_key: &'static str,
    pub icon: IconName,
}

/// The three buttons, in the order they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowControl {
    Minimize,
    ToggleMaximize,
    Close,
}

impl WindowControl {
    pub const ALL: [Self; 3] = [Self::Minimize, Self::ToggleMaximize, Self::Close];

    pub fn label_key(self, state: WindowState) -> &'static str {
        match self {
            Self::Minimize => MINIMIZE_LABEL_KEY,
            Self::ToggleMaximize => state.maximize_control().label_key,
            Self::Close => CLOSE_LABEL_KEY,
        }
    }

    pub fn icon(self, state: WindowState) -> IconName {
        match self {
            Self::Minimize => IconName::WindowMinimize,
            Self::ToggleMaximize => state.maximize_control().icon,
            Self::Close => IconName::Close,
        }
    }

    /// Background and icon colour: a ghost button, except that close turns red under
    /// the pointer (`.window-close:hover`).
    pub fn colors(self, tokens: &ThemeTokens, hovered: bool) -> ControlColors {
        let roles = &tokens.roles;
        match (self, hovered) {
            (Self::Close, true) => ControlColors {
                background: roles.danger_solid,
                foreground: roles.on_danger,
            },
            (_, true) => ControlColors {
                background: roles.bg_hover,
                foreground: roles.text_primary,
            },
            (_, false) => ControlColors {
                background: Rgba::TRANSPARENT,
                foreground: roles.text_secondary,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlColors {
    pub background: Rgba,
    pub foreground: Rgba,
}

/// Which edge or corner a resize grip pulls (`data-resize-direction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResizeDirection {
    North,
    South,
    East,
    West,
    NorthEast,
    NorthWest,
    SouthEast,
    SouthWest,
}

/// Where a grip lies, as the CSS insets of `.window-resize-edges`: a side set to
/// `Some` is that far from the window's side, a size set to `Some` is fixed.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EdgeRect {
    pub top: Option<f32>,
    pub right: Option<f32>,
    pub bottom: Option<f32>,
    pub left: Option<f32>,
    pub width: Option<f32>,
    pub height: Option<f32>,
}

impl ResizeDirection {
    /// In the order of `WindowControls.tsx`; the corners are drawn last, above the
    /// edges.
    pub const ALL: [Self; 8] = [
        Self::North,
        Self::South,
        Self::East,
        Self::West,
        Self::NorthEast,
        Self::NorthWest,
        Self::SouthEast,
        Self::SouthWest,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::North => "North",
            Self::South => "South",
            Self::East => "East",
            Self::West => "West",
            Self::NorthEast => "NorthEast",
            Self::NorthWest => "NorthWest",
            Self::SouthEast => "SouthEast",
            Self::SouthWest => "SouthWest",
        }
    }

    pub fn rect(self) -> EdgeRect {
        self.rect_with_inset(0.0)
    }

    /// The grip of a window whose outline lies `inset` inside its surface: the
    /// grip covers the margin and reaches as far into the window as without one.
    pub fn rect_with_inset(self, inset: f32) -> EdgeRect {
        let (edge, corner) = (Some(inset + EDGE_THICKNESS), Some(inset + CORNER_SIZE));
        let zero = Some(0.0);
        match self {
            Self::North => EdgeRect {
                top: zero,
                left: corner,
                right: corner,
                height: edge,
                ..EdgeRect::default()
            },
            Self::South => EdgeRect {
                bottom: zero,
                left: corner,
                right: corner,
                height: edge,
                ..EdgeRect::default()
            },
            Self::East => EdgeRect {
                right: zero,
                top: corner,
                bottom: corner,
                width: edge,
                ..EdgeRect::default()
            },
            Self::West => EdgeRect {
                left: zero,
                top: corner,
                bottom: corner,
                width: edge,
                ..EdgeRect::default()
            },
            Self::NorthEast => EdgeRect {
                top: zero,
                right: zero,
                width: corner,
                height: corner,
                ..EdgeRect::default()
            },
            Self::NorthWest => EdgeRect {
                top: zero,
                left: zero,
                width: corner,
                height: corner,
                ..EdgeRect::default()
            },
            Self::SouthEast => EdgeRect {
                bottom: zero,
                right: zero,
                width: corner,
                height: corner,
                ..EdgeRect::default()
            },
            Self::SouthWest => EdgeRect {
                bottom: zero,
                left: zero,
                width: corner,
                height: corner,
                ..EdgeRect::default()
            },
        }
    }

    /// The cursor over the grip (`n-resize` … `sw-resize`).
    pub fn cursor(self) -> ResizeCursor {
        match self {
            Self::North | Self::South => ResizeCursor::UpDown,
            Self::East | Self::West => ResizeCursor::LeftRight,
            Self::NorthWest | Self::SouthEast => ResizeCursor::UpLeftDownRight,
            Self::NorthEast | Self::SouthWest => ResizeCursor::UpRightDownLeft,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeCursor {
    UpDown,
    LeftRight,
    UpLeftDownRight,
    UpRightDownLeft,
}

/// The grips to draw in `state`.
pub fn resize_edges(state: WindowState) -> &'static [ResizeDirection] {
    if state.shows_resize_edges() {
        &ResizeDirection::ALL
    } else {
        &[]
    }
}

/// What a gesture on the drag surface asks the window for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragAction {
    /// The window manager moves the window from here on.
    StartMove,
    /// A double click maximises or restores, as on a native title bar.
    ToggleMaximize,
}

/// How far the pointer travels with the primary button held before the window moves,
/// in window pixels on either axis (the drag threshold of a native title bar).
pub const DRAG_THRESHOLD: f32 = 4.0;

/// The drag surface of a header (`data-tauri-drag-region`). The move starts when the
/// pointer moves more than [`DRAG_THRESHOLD`] with the primary button held, not on the
/// press itself: a click (and a double click) on the surface stays a click even when
/// the hand trembles, and the window manager never takes the pointer away between the
/// two clicks of a double click.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DragSurface {
    armed: bool,
    origin: (f32, f32),
}

impl DragSurface {
    /// The primary button went down on the surface at `(x, y)`; `click_count` counts the
    /// clicks of a multi-click.
    pub fn press(&mut self, click_count: usize, x: f32, y: f32) -> Option<DragAction> {
        if click_count >= 2 {
            self.armed = false;
            return Some(DragAction::ToggleMaximize);
        }
        self.armed = true;
        self.origin = (x, y);
        None
    }

    /// The pointer moved to `(x, y)`; `primary_held` says whether the primary button is
    /// still down.
    pub fn moved(&mut self, x: f32, y: f32, primary_held: bool) -> Option<DragAction> {
        if !self.armed {
            return None;
        }
        if !primary_held {
            self.armed = false;
            return None;
        }
        let (origin_x, origin_y) = self.origin;
        if (x - origin_x).abs() <= DRAG_THRESHOLD && (y - origin_y).abs() <= DRAG_THRESHOLD {
            return None;
        }
        self.armed = false;
        Some(DragAction::StartMove)
    }

    pub fn release(&mut self) {
        self.armed = false;
    }

    pub fn is_armed(&self) -> bool {
        self.armed
    }
}

#[cfg(test)]
mod tests {
    use super::{
        resize_edges, DragAction, DragSurface, ResizeCursor, ResizeDirection, WindowControl,
        WindowShape, WindowState, CLIENT_INSET, DRAG_THRESHOLD,
    };
    use crate::{
        icons::IconName,
        theme::{Theme, ThemeName},
    };

    const NORMAL: WindowState = WindowState {
        maximized: false,
        fullscreen: false,
    };
    const MAXIMIZED: WindowState = WindowState {
        maximized: true,
        fullscreen: false,
    };
    const FULLSCREEN: WindowState = WindowState {
        maximized: false,
        fullscreen: true,
    };

    #[test]
    fn the_maximize_button_follows_the_window_state() {
        assert_eq!(
            WindowControl::ToggleMaximize.label_key(NORMAL),
            "window.maximize"
        );
        assert_eq!(
            WindowControl::ToggleMaximize.icon(NORMAL),
            IconName::WindowMaximize
        );
        assert_eq!(
            WindowControl::ToggleMaximize.label_key(MAXIMIZED),
            "window.restore"
        );
        assert_eq!(
            WindowControl::ToggleMaximize.icon(MAXIMIZED),
            IconName::WindowRestore
        );
        assert_eq!(
            WindowControl::ToggleMaximize.label_key(FULLSCREEN),
            "window.maximize"
        );
        assert_eq!(
            WindowControl::Minimize.label_key(MAXIMIZED),
            "window.minimize"
        );
        assert_eq!(WindowControl::Close.icon(NORMAL), IconName::Close);
    }

    #[test]
    fn only_a_free_floating_window_with_its_own_frame_is_rounded() {
        assert_eq!(WindowShape::of(NORMAL, true, false), WindowShape::ROUNDED);
        assert!(WindowShape::ROUNDED.is_rounded());
        assert!(!WindowShape::SQUARE.is_rounded());
        for (state, client, tiled) in [
            (MAXIMIZED, true, false),
            (FULLSCREEN, true, false),
            (NORMAL, true, true),
            (NORMAL, false, false),
        ] {
            assert_eq!(
                WindowShape::of(state, client, tiled),
                WindowShape::SQUARE,
                "{state:?} client {client} tiled {tiled}"
            );
        }
    }

    /// The window's shadow is clipped at the surface's edge, `CLIENT_INSET` outside the
    /// outline. Taking `blur` as the Gaussian's sigma (the stricter reading; CSS takes it
    /// as twice the sigma), at two sigmas past the shadow's offset edge less than 3 % of its alpha is left: no visible cut (ADR 0090).
    #[test]
    fn the_window_shadow_fades_out_inside_the_shadow_margin() {
        for theme in Theme::ALL {
            for shadow in theme.tokens().shadows.window {
                assert!(!shadow.inset, "{theme:?}");
                let offset = shadow.offset_x.abs().max(shadow.offset_y.abs());
                assert!(
                    offset + shadow.spread + 2.0 * shadow.blur <= CLIENT_INSET,
                    "{theme:?}: {shadow:?} reaches past the {CLIENT_INSET} px margin"
                );
            }
        }
    }

    #[test]
    fn grips_of_a_rounded_window_cover_its_shadow_margin() {
        let north = ResizeDirection::North.rect_with_inset(CLIENT_INSET);
        assert_eq!(north.top, Some(0.0));
        assert_eq!(north.height, Some(CLIENT_INSET + 4.0));
        assert_eq!(north.left, Some(CLIENT_INSET + 8.0));
        let corner = ResizeDirection::SouthWest.rect_with_inset(CLIENT_INSET);
        assert_eq!((corner.width, corner.height), (Some(18.0), Some(18.0)));
        assert_eq!(
            ResizeDirection::East.rect(),
            ResizeDirection::East.rect_with_inset(0.0)
        );
    }

    #[test]
    fn resize_edges_exist_only_for_a_normal_window() {
        assert_eq!(resize_edges(NORMAL).len(), 8);
        assert!(resize_edges(MAXIMIZED).is_empty());
        assert!(resize_edges(FULLSCREEN).is_empty());
    }

    #[test]
    fn grips_follow_the_stylesheet() {
        let north = ResizeDirection::North.rect();
        assert_eq!(
            (north.top, north.left, north.right, north.height),
            (Some(0.0), Some(8.0), Some(8.0), Some(4.0))
        );
        let south_east = ResizeDirection::SouthEast.rect();
        assert_eq!(
            (
                south_east.bottom,
                south_east.right,
                south_east.width,
                south_east.height
            ),
            (Some(0.0), Some(0.0), Some(8.0), Some(8.0))
        );
        assert_eq!(ResizeDirection::West.cursor(), ResizeCursor::LeftRight);
        assert_eq!(
            ResizeDirection::NorthEast.cursor(),
            ResizeCursor::UpRightDownLeft
        );
        let names: Vec<_> = ResizeDirection::ALL.iter().map(|d| d.name()).collect();
        assert_eq!(
            names,
            [
                "North",
                "South",
                "East",
                "West",
                "NorthEast",
                "NorthWest",
                "SouthEast",
                "SouthWest"
            ]
        );
    }

    /// The grip rules of the Solid stylesheet, as they stood at the cutover (E22):
    /// `.window-resize-edges [data-resize-direction="<name>"] { … }` with these lengths
    /// (`top, right, bottom, left, width, height`; `None`: not declared).
    #[test]
    fn grips_match_the_stylesheet_rules() {
        type Lengths = [Option<f32>; 6];
        const RULES: [(&str, Lengths); 8] = [
            (
                "North",
                [Some(0.0), Some(8.0), None, Some(8.0), None, Some(4.0)],
            ),
            (
                "South",
                [None, Some(8.0), Some(0.0), Some(8.0), None, Some(4.0)],
            ),
            (
                "East",
                [Some(8.0), Some(0.0), Some(8.0), None, Some(4.0), None],
            ),
            (
                "West",
                [Some(8.0), None, Some(8.0), Some(0.0), Some(4.0), None],
            ),
            (
                "NorthEast",
                [Some(0.0), Some(0.0), None, None, Some(8.0), Some(8.0)],
            ),
            (
                "NorthWest",
                [Some(0.0), None, None, Some(0.0), Some(8.0), Some(8.0)],
            ),
            (
                "SouthEast",
                [None, Some(0.0), Some(0.0), None, Some(8.0), Some(8.0)],
            ),
            (
                "SouthWest",
                [None, None, Some(0.0), Some(0.0), Some(8.0), Some(8.0)],
            ),
        ];
        for (direction, (name, lengths)) in ResizeDirection::ALL.into_iter().zip(RULES) {
            assert_eq!(direction.name(), name);
            let rect = direction.rect();
            assert_eq!(
                [
                    rect.top,
                    rect.right,
                    rect.bottom,
                    rect.left,
                    rect.width,
                    rect.height
                ],
                lengths,
                "{name}"
            );
        }
    }

    #[test]
    fn close_turns_red_only_under_the_pointer() {
        let tokens = Theme::from(ThemeName::Dark).tokens();
        let close = WindowControl::Close.colors(tokens, true);
        assert_eq!(close.background, tokens.roles.danger_solid);
        assert_eq!(close.foreground, tokens.roles.on_danger);
        let minimize = WindowControl::Minimize.colors(tokens, true);
        assert_eq!(minimize.background, tokens.roles.bg_hover);
        assert_ne!(minimize.background, tokens.roles.danger_solid);
        assert_eq!(
            WindowControl::Close.colors(tokens, false),
            WindowControl::Minimize.colors(tokens, false)
        );
    }

    #[test]
    fn a_press_and_a_move_start_the_window_move_once() {
        let mut surface = DragSurface::default();
        assert_eq!(surface.moved(50.0, 50.0, true), None, "no press, no move");

        assert_eq!(surface.press(1, 10.0, 10.0), None);
        assert_eq!(surface.moved(30.0, 10.0, true), Some(DragAction::StartMove));
        assert_eq!(
            surface.moved(40.0, 10.0, true),
            None,
            "the window manager owns the move now"
        );

        surface.press(1, 10.0, 10.0);
        surface.release();
        assert_eq!(surface.moved(30.0, 30.0, true), None, "a click is no move");

        surface.press(1, 10.0, 10.0);
        assert_eq!(
            surface.moved(30.0, 30.0, false),
            None,
            "the button was let go elsewhere"
        );
        assert!(!surface.is_armed());
    }

    /// A trembling click is no move: the window moves only once the pointer has left
    /// the threshold around the press, on either axis.
    #[test]
    fn a_move_within_the_threshold_keeps_the_press_a_click() {
        let mut surface = DragSurface::default();
        surface.press(1, 100.0, 20.0);
        assert_eq!(surface.moved(103.0, 17.0, true), None);
        assert_eq!(surface.moved(100.0 + DRAG_THRESHOLD, 20.0, true), None);
        assert!(surface.is_armed(), "still a click");
        assert_eq!(
            surface.moved(100.0, 20.0 - DRAG_THRESHOLD - 1.0, true),
            Some(DragAction::StartMove)
        );
    }

    #[test]
    fn a_double_click_toggles_maximize() {
        let mut surface = DragSurface::default();
        surface.press(1, 10.0, 10.0);
        // The hand trembles between the clicks: still no move.
        assert_eq!(surface.moved(12.0, 11.0, true), None);
        surface.release();
        assert_eq!(
            surface.press(2, 12.0, 11.0),
            Some(DragAction::ToggleMaximize)
        );
        assert!(!surface.is_armed());
        assert_eq!(surface.moved(40.0, 40.0, true), None);
    }
}
