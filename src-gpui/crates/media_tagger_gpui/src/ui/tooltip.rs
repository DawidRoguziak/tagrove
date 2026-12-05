//! The tooltip: what the Solid interface sets with `title` and WebKitGTK shows as GTK's
//! tooltip. Its look is the application's (`media_tagger_client::controls::tooltip_visuals`),
//! in the active theme.
//!
//! [`TooltipExt::text_tooltip`] gives an element one; [`Button::tooltip`] does it for a
//! button. GPUI shows it once the pointer has rested on the element for
//! [`TOOLTIP_SHOW_DELAY`], beside the pointer and inside the window, and takes it away
//! when the pointer leaves, on a wheel turn and when the element is no longer drawn. A
//! tooltip has no hitbox and no focus handle: it never takes the focus and a press goes
//! to what lies under it.
//!
//! Three things GPUI leaves to the tooltip. The first [`Tooltip`] does by reading its
//! text from the element, the other two by drawing nothing from then on:
//!
//! - **The text.** GPUI makes the tooltip with what the element handed it in the frame
//!   in which the pointer came to rest, and keeps that view while it shows; a title
//!   that changes in between (the reply to a write, another language, the next file)
//!   would show as it was. The element keeps its title in a cell that lives as long
//!   as the element is drawn (`TitleKeeper`) and writes it there in every frame; the
//!   tooltip reads the cell when it appears and each time it is drawn, so it never
//!   shows a text its element no longer has.
//! - **A press.** GPUI takes away only a tooltip that shows, and not that one while the
//!   pointer is over the tooltip's own area; one that waits for its delay shows
//!   afterwards. The element counts the presses on it, with any button
//!   ([`TooltipPresses`], one for the application's pointer), and its tooltip shows
//!   only when none has happened since the element was drawn and no button is held.
//!   After a press the tooltip is back once the pointer has moved with no button held
//!   and rested again. Where GPUI holds a tooltip that draws nothing, it starts no
//!   other until the pointer has left the element and come back: the tooltip that
//!   waited at the press, the one pressed with the pointer over its own area, and the
//!   one whose delay ran out while a button was held.
//! - **A key.** GPUI hides a tooltip with the next frame after a key press, and a key
//!   that changes nothing draws no frame; a modifier pressed and released alone is not
//!   even a key press to it. [`Tooltip`] listens for the next keystroke, which GPUI
//!   makes of a lone modifier as well.
//!
//! An element inside another with a tooltip shows its own; one without shows the outer
//! element's, as a `title` is inherited.
//!
//! [`Button::tooltip`]: super::button::Button::tooltip

use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
};

use gpui::{
    div, prelude::*, px, AnyView, App, Bounds, Context, Display, Element, ElementId, Global,
    GlobalElementId, InspectorElementId, LayoutId, Pixels, SharedString,
    StatefulInteractiveElement, Style, Subscription, TextStyle, Window,
};
use media_tagger_client::controls::{
    tooltip_text, tooltip_visuals, TooltipMark, TooltipPresses, TOOLTIP_SHOW_DELAY,
};

use super::{
    fonts,
    theme::{self, box_shadows, color, weight},
};
use crate::control::hooks;

/// The debug selector of a shown tooltip: the area from the pointer to the far corner
/// of its panel.
pub const TOOLTIP_SELECTOR: &str = "tooltip";

/// The debug selector of the panel of a shown tooltip with this text.
pub fn tooltip_selector(text: &str) -> String {
    format!("tooltip:{text}")
}

/// The presses on elements with a tooltip. The application has one pointer, so one
/// value serves every element and window.
#[derive(Default)]
struct PointerPresses(TooltipPresses);

impl Global for PointerPresses {}

fn presses(cx: &App) -> TooltipPresses {
    cx.try_global::<PointerPresses>()
        .map(|presses| presses.0)
        .unwrap_or_default()
}

/// Applies `change`; a pointer move that changes nothing writes nothing.
fn update_presses(cx: &mut App, change: impl FnOnce(&mut TooltipPresses)) {
    let before = presses(cx);
    let mut after = before;
    change(&mut after);
    if after != before {
        cx.set_global(PointerPresses(after));
    }
}

/// The title of one element, in the element's own state: there as long as the element
/// is drawn, whatever the frame.
#[derive(Clone, Default)]
struct KeptTitle(Rc<RefCell<SharedString>>);

/// What a tooltip knows of its element's title.
#[derive(Clone)]
struct Title {
    /// The title in the frame the tooltip's builder was made in.
    drawn: SharedString,
    /// The element's cell, from the moment that frame is laid out.
    kept: Rc<OnceCell<KeptTitle>>,
}

impl Title {
    fn new(drawn: SharedString) -> Self {
        Self {
            drawn,
            kept: Rc::default(),
        }
    }

    /// The title the element has now. Before the element is laid out for the first
    /// time no pointer can rest on it; the title of the frame stands in then.
    fn current(&self) -> SharedString {
        match self.kept.get() {
            Some(kept) => kept.0.borrow().clone(),
            None => self.drawn.clone(),
        }
    }

    /// What tells the element of this title from every other element that is drawn,
    /// also from one with the same text: where its cell is. The cell stays where it
    /// is while the element is drawn, so every frame of the element and its tooltip
    /// give the same value. For the E2E control surface (ADR 0053); no other build
    /// asks.
    #[cfg(any(e2e_profile, test))]
    fn element(&self) -> Option<usize> {
        self.kept.get().map(|kept| Rc::as_ptr(&kept.0).addr())
    }
}

/// A child of an element with a tooltip that takes no room and paints nothing: it
/// writes the title of its frame into the element's cell and hands the cell to the
/// tooltip's builder of that frame.
///
/// The cell is element state under the element's whole path of ids, so two elements
/// with the same id in different rows keep their own, and GPUI drops it with the first
/// frame the element is not drawn in.
struct TitleKeeper(Title);

impl Element for TitleKeeper {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::Name("tooltip-title".into()))
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        if let Some(id) = id {
            let kept = window.with_element_state(id, |kept: Option<KeptTitle>, _| {
                let kept = kept.unwrap_or_default();
                (kept.clone(), kept)
            });
            kept.0.replace(self.0.drawn.clone());
            // Every frame makes its own `Title`, so the cell is set once.
            self.0.kept.get_or_init(|| kept);
        }
        let style = Style {
            display: Display::None,
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }
}

/// Gives an element a tooltip.
pub trait TooltipExt: StatefulInteractiveElement + ParentElement + Sized {
    /// Shows `text` while the pointer rests on the element (`title`). An empty text
    /// shows nothing. A press on the element, with any button, takes the tooltip away,
    /// also the one that has not shown yet. The tooltip shows the text of the frame it
    /// is drawn in: one that waits or shows while the text changes never keeps the
    /// old one.
    ///
    /// The element gets a child that takes no room (the keeper of its title).
    fn text_tooltip(self, text: impl Into<SharedString>, cx: &App) -> Self {
        let text = text.into();
        // Without a title GPUI drops the tooltip that shows and the one that waits.
        if tooltip_text(&text).is_none() {
            return self;
        }
        let title = Title::new(text);
        // In the capture phase, so a press that an element inside consumes counts too.
        self.capture_any_mouse_down(|_, window, cx| {
            hooks::tooltip_cancelled();
            update_presses(cx, TooltipPresses::press);
            // A tooltip that shows draws itself again and finds its mark stale, and
            // every element takes a new mark.
            window.refresh();
        })
        .on_mouse_move({
            // The E2E control surface is told which element the pointer moves over
            // (ADR 0053). No other build keeps the title for that: its listener
            // holds nothing.
            #[cfg(any(e2e_profile, test))]
            let title = title.clone();
            move |event, _, cx| {
                let held = event.pressed_button.is_some();
                #[cfg(any(e2e_profile, test))]
                hooks::tooltip_may_show(held, TOOLTIP_SHOW_DELAY, title.element());
                update_presses(cx, |presses| presses.pointer_moved(held));
            }
        })
        .tooltip(Tooltip::builder(title.clone(), cx))
        .tooltip_show_delay(TOOLTIP_SHOW_DELAY)
        .child(TitleKeeper(title))
    }
}

impl<E: StatefulInteractiveElement + ParentElement + Sized> TooltipExt for E {}

/// The view GPUI draws for a tooltip while it shows.
pub struct Tooltip {
    title: Title,
    /// The presses when the element this tooltip belongs to was drawn.
    mark: TooltipMark,
    /// A key or a button of the pointer was pressed since: the tooltip draws nothing
    /// until GPUI drops it.
    dismissed: bool,
    _keystrokes: Subscription,
}

impl Tooltip {
    /// What `StatefulInteractiveElement::tooltip` takes: makes the view of a tooltip
    /// that shows `title`. GPUI keeps the builder of the frame in which the pointer came
    /// to rest and calls it after the delay, whatever happened in between, so the
    /// builder carries the mark of that frame, and the way to the element's title
    /// instead of a text.
    fn builder(title: Title, cx: &App) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let mark = presses(cx).mark();
        move |_, cx| {
            let title = title.clone();
            cx.new(|cx| Self::new(title, mark, cx)).into()
        }
    }

    fn new(title: Title, mark: TooltipMark, cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        // Before the keystroke is dispatched, so a key some handler consumes counts too.
        let keystrokes = cx.intercept_keystrokes(move |_, window, cx| {
            if let Some(this) = this.upgrade() {
                this.update(cx, |tooltip, _| tooltip.dismissed = true);
                window.refresh();
            }
        });
        Self {
            title,
            mark,
            dismissed: false,
            _keystrokes: keystrokes,
        }
    }
}

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A press since the element was drawn, or a button that is held: for good, as a
        // press takes a tooltip away until the pointer has rested again.
        self.dismissed |= !presses(cx).allows(self.mark);
        // The element was laid out before its tooltip is drawn, so this is the title
        // of this frame.
        let text = self.title.current();
        if self.dismissed || tooltip_text(&text).is_none() {
            return div().into_any_element();
        }
        let visuals = tooltip_visuals(theme::active(cx).tokens());
        // GPUI lays a tooltip out at its smallest width, where text wraps after every
        // word; the panel is given the width of its text on one line instead, up to the
        // widest a tooltip gets. A tooltip is drawn outside every element, so it names
        // its whole text style itself.
        let text_width = text
            .lines()
            .map(|line| {
                let run = TextStyle {
                    font_family: fonts::SANS.into(),
                    font_weight: weight(visuals.font_weight),
                    ..TextStyle::default()
                }
                .to_run(line.len());
                let line = window.text_system().shape_line(
                    SharedString::from(line.to_owned()),
                    px(visuals.font_size),
                    &[run],
                    None,
                );
                f32::from(line.width())
            })
            .fold(0.0, f32::max);
        let selector = tooltip_selector(&text);
        let frame = div()
            .debug_selector(|| TOOLTIP_SELECTOR.to_owned())
            // GPUI puts the tooltip's corner at the pointer; the panel starts clear of
            // the arrow.
            .pl(px(visuals.offset_x))
            .pt(px(visuals.offset_y));
        // GPUI renders a tooltip's view to measure it and only then decides whether the
        // tooltip still shows (`Window::prepaint_tooltip`); it is prepainted only when it
        // does. The E2E control surface is told there (ADR 0053); no other build has
        // the listener.
        #[cfg(any(e2e_profile, test))]
        let frame = {
            let shown = text.clone();
            let element = self.title.element();
            frame.on_children_prepainted(move |_, _, _| hooks::tooltip_drawn(&shown, element))
        };
        frame
            .child(
                div()
                    .debug_selector(move || selector)
                    .w(px(visuals.width_for(text_width)))
                    .px(px(visuals.padding_x))
                    .py(px(visuals.padding_y))
                    .border_1()
                    .border_color(color(visuals.border))
                    .rounded(px(visuals.radius))
                    .bg(color(visuals.background))
                    .shadow(box_shadows(visuals.shadows))
                    .font_family(fonts::SANS)
                    .font_weight(weight(visuals.font_weight))
                    .text_size(px(visuals.font_size))
                    .line_height(px(visuals.line_height))
                    .text_color(color(visuals.text))
                    .child(text),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeSet,
        path::{Path, PathBuf},
    };

    use gpui::SharedString;
    use media_tagger_client::controls::TOOLTIP_SITES;

    use super::{KeptTitle, Title};

    #[test]
    fn a_tooltip_reads_the_title_its_element_keeps() {
        let title = Title::new(SharedString::from("Favorite"));
        assert_eq!(
            title.current(),
            "Favorite",
            "before the element is laid out"
        );

        let kept = KeptTitle::default();
        kept.0.replace(SharedString::from("Favorite"));
        title.kept.get_or_init(|| kept.clone());
        // The builder GPUI keeps for the delay is a clone.
        let waiting = title.clone();
        assert_eq!(waiting.current(), "Favorite");

        // A later frame of the element writes its title into the same cell.
        kept.0.replace(SharedString::from("Unfavorite"));
        assert_eq!(waiting.current(), "Unfavorite");
        assert_eq!(title.current(), "Unfavorite");
    }

    /// What the E2E control surface tells elements by: the cell, not the text.
    #[test]
    fn a_title_names_its_element_by_the_cell_and_not_by_the_text() {
        let first = Title::new(SharedString::from("holiday"));
        assert_eq!(first.element(), None, "before the element is laid out");

        let cell = KeptTitle::default();
        first.kept.get_or_init(|| cell.clone());
        // The tooltip's builder, and the element's title in a later frame.
        let waiting = first.clone();
        let later = Title::new(SharedString::from("holidays"));
        later.kept.get_or_init(|| cell.clone());
        assert!(first.element().is_some());
        assert_eq!(waiting.element(), first.element());
        assert_eq!(later.element(), first.element());

        // Another element with the same text.
        let second = Title::new(SharedString::from("holiday"));
        second.kept.get_or_init(KeptTitle::default);
        assert!(second.element().is_some());
        assert_ne!(second.element(), first.element());
    }

    fn sources() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
    }

    fn sets_a_tooltip(source: &str) -> bool {
        source.contains(".tooltip(") || source.contains(".text_tooltip(")
    }

    /// The views that set a tooltip, by their path below `src`.
    fn views_with_tooltips() -> BTreeSet<String> {
        fn walk(dir: &Path, root: &Path, found: &mut BTreeSet<String>) {
            for entry in std::fs::read_dir(dir).expect("a source directory") {
                let path = entry.expect("a directory entry").path();
                if path.is_dir() {
                    walk(&path, root, found);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    let source = std::fs::read_to_string(&path).expect("a source");
                    if super::tests::sets_a_tooltip(&source) {
                        let relative = path.strip_prefix(root).expect("below src");
                        found.insert(relative.to_string_lossy().replace('\\', "/"));
                    }
                }
            }
        }
        let root = sources();
        let mut found = BTreeSet::new();
        walk(&root.join("views"), &root, &mut found);
        found
    }

    /// The views whose tooltips are not a Solid `title`: the video's control bar
    /// (epic E21) has the tooltips GTK gave the native controls of the Tauri player
    /// (`set_tooltip_text`), which the Solid
    /// sources do not have, so `TOOLTIP_SITES` does not list them.
    const NATIVE_TOOLTIP_VIEWS: &[&str] = &["views/lightbox/video.rs"];

    /// The views of tags v2 (ADR 0080) whose tooltips are new: the icon buttons carry
    /// their name and the "Belongs here" label of the tag modal its hint. The Solid
    /// interface has no such page.
    const ADDED_TOOLTIP_VIEWS: &[&str] = &["views/settings/tags.rs"];

    /// The other half of the guard in `media_tagger_client::controls`, which keeps the
    /// list in step with the Solid sources: every listed view sets a tooltip, and no
    /// view sets one that the Solid interface does not have (besides the native
    /// controls of [`NATIVE_TOOLTIP_VIEWS`] and the views of [`ADDED_TOOLTIP_VIEWS`]).
    #[test]
    fn the_views_with_tooltips_are_the_ones_the_inventory_names() {
        let listed: BTreeSet<String> = TOOLTIP_SITES
            .iter()
            .map(|site| site.gpui.to_owned())
            .collect();
        for file in &listed {
            let path = sources().join(file);
            let source =
                std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{file}: {error}"));
            assert!(sets_a_tooltip(&source), "{file} sets no tooltip");
        }
        let mut expected = listed;
        for view in NATIVE_TOOLTIP_VIEWS.iter().chain(ADDED_TOOLTIP_VIEWS) {
            let source = std::fs::read_to_string(sources().join(view)).expect("a source");
            assert!(sets_a_tooltip(&source), "{view} sets no tooltip");
            expected.insert((*view).to_owned());
        }
        assert_eq!(views_with_tooltips(), expected);
    }
}
