//! `UiSegmentedControl`: a radio group drawn as segments with a highlight that slides
//! to the selected one.
//!
//! Controlled like the Solid control: a click, Space on a focused segment or an arrow key
//! ask the owner with [`SegmentedEvent::Change`], and the group draws the owner's value
//! until [`SegmentedControl::set_value`]. The selected segment is the group's one tab
//! stop; the arrows move the focus around the group (wrapping) and ask for the segment
//! they land on.

use std::{rc::Rc, time::Instant};

use gpui::{
    actions, div, prelude::*, px, App, Bounds, Context, EventEmitter, FocusHandle, KeyBinding,
    Pixels, Role, SharedString, Window,
};
use media_tagger_client::{
    controls::{segmented_visuals, HighlightTrack, Measure, Rect, SegmentedKey},
    theme::{Rgba, Theme, MOTION},
};

use super::focus_visible;
use super::theme::{self, color, focus_ring, shadows_beneath, weight, RingBorder};
use crate::control::hooks::{self, Target};

/// The key context of the group.
pub const KEY_CONTEXT: &str = "UiSegmented";

actions!(
    ui_segmented,
    [
        /// Arrow right and arrow down.
        Next,
        /// Arrow left and arrow up.
        Previous,
    ]
);

pub fn key_bindings() -> Vec<KeyBinding> {
    let context = Some(KEY_CONTEXT);
    vec![
        KeyBinding::new("right", Next, context),
        KeyBinding::new("down", Next, context),
        KeyBinding::new("left", Previous, context),
        KeyBinding::new("up", Previous, context),
    ]
}

pub fn init(cx: &mut App) {
    cx.bind_keys(key_bindings());
}

/// The edge of a segment's colour dot, in pixels, and the gap between it and the label.
const DOT_SIZE: f32 = 8.0;
const DOT_GAP: f32 = 6.0;

/// One segment: the value the owner gets and the label it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentedOption {
    pub value: SharedString,
    pub label: SharedString,
    /// A dot before the label: `Some(Some(colour))` is filled with the colour,
    /// `Some(None)` is an empty ring (the theme's look); `None` draws no dot.
    pub dot: Option<Option<Rgba>>,
    /// The E2E control id of the segment (`@control:<id>`); none by default.
    pub target: Option<SharedString>,
}

impl SegmentedOption {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            dot: None,
            target: None,
        }
    }

    /// Names the segment for the E2E control surface: `control:<id>`, with an id of
    /// lowercase letters, digits and dashes.
    pub fn target(mut self, id: impl Into<SharedString>) -> Self {
        self.target = Some(id.into());
        self
    }

    /// Draws a dot before the label: filled with `colour`, or an empty ring for `None`.
    pub fn dot(mut self, colour: Option<Rgba>) -> Self {
        self.dot = Some(colour);
        self
    }
}

/// A segment's content: its dot, when it has one, and its label.
fn segment_content(
    option: &SegmentedOption,
    theme: Theme,
    index: usize,
    visible: bool,
) -> gpui::Div {
    let edge = theme.tokens().roles.border_default;
    div()
        .flex()
        .items_center()
        .gap(px(DOT_GAP))
        .when_some(option.dot, |content, fill| {
            let dot = div()
                .flex_none()
                .size(px(DOT_SIZE))
                .rounded_full()
                .border_1()
                .border_color(color(edge))
                .when_some(fill, |dot, fill| dot.bg(color(fill)));
            // Only the visible copy is a selector target: the other one is a measure.
            content.child(if visible {
                dot.debug_selector(move || format!("segment-dot-{index}"))
            } else {
                dot
            })
        })
        .child(option.label.clone())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SegmentedEvent {
    /// The value a click or a key asks for (`onChange`).
    Change(SharedString),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Highlight {
    Hidden,
    At(Rect),
    Sliding {
        from: Rect,
        to: Rect,
        started_at: Instant,
        generation: u64,
    },
}

impl Highlight {
    fn sample(self, now: Instant, reduce_motion: bool) -> Option<(Rect, bool)> {
        match self {
            Self::Hidden => None,
            Self::At(rect) => Some((rect, false)),
            Self::Sliding {
                from,
                to,
                started_at,
                ..
            } => {
                if reduce_motion || MOTION.durations.snappy.is_zero() {
                    return Some((to, false));
                }
                let elapsed = now.saturating_duration_since(started_at);
                let raw =
                    (elapsed.as_secs_f32() / MOTION.durations.snappy.as_secs_f32()).clamp(0.0, 1.0);
                let eased = MOTION.easings.out.sample(raw);
                Some((from.lerp(to, eased), raw < 1.0))
            }
        }
    }
}

pub struct SegmentedControl {
    options: Vec<SegmentedOption>,
    value: Option<SharedString>,
    label: SharedString,
    height: Option<f32>,
    theme: Option<Theme>,
    handles: Vec<FocusHandle>,
    track: HighlightTrack,
    highlight: Highlight,
    /// The selection or the options changed since the last measurement.
    changed: bool,
    slides: u64,
}

impl EventEmitter<SegmentedEvent> for SegmentedControl {}

impl SegmentedControl {
    /// `label` names the group (its `legend`).
    pub fn new(
        label: impl Into<SharedString>,
        options: Vec<SegmentedOption>,
        value: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut control = Self {
            options: Vec::new(),
            value,
            label: label.into(),
            height: None,
            theme: None,
            handles: Vec::new(),
            track: HighlightTrack::new(),
            highlight: Highlight::Hidden,
            changed: true,
            slides: 0,
        };
        control.set_options(options, cx);
        control
    }

    pub fn value(&self) -> Option<&SharedString> {
        self.value.as_ref()
    }

    pub fn options(&self) -> &[SegmentedOption] {
        &self.options
    }

    /// The selected segment, if the value is one of the options.
    pub fn selected(&self) -> Option<usize> {
        let value = self.value.as_ref()?;
        self.options
            .iter()
            .position(|option| &option.value == value)
    }

    /// The focus handle of segment `index`.
    pub fn focus_handle(&self, index: usize) -> Option<&FocusHandle> {
        self.handles.get(index)
    }

    /// The owner's value; the highlight slides to it.
    pub fn set_value(&mut self, value: Option<SharedString>, cx: &mut Context<Self>) {
        if self.value != value {
            self.value = value;
            self.changed = true;
            cx.notify();
        }
    }

    pub fn set_options(&mut self, options: Vec<SegmentedOption>, cx: &mut Context<Self>) {
        self.handles
            .resize_with(options.len(), || cx.focus_handle());
        self.options = options;
        self.changed = true;
        cx.notify();
    }

    pub fn set_label(&mut self, label: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.label = label.into();
        cx.notify();
    }

    pub fn set_height(&mut self, height: Option<f32>, cx: &mut Context<Self>) {
        if self.height != height {
            self.height = height;
            self.changed = true;
            cx.notify();
        }
    }

    pub fn set_theme(&mut self, theme: Option<Theme>, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    /// Asks for segment `index` unless it is the selected one, as a radio only fires
    /// `change` when it becomes checked.
    fn request(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.selected() == Some(index) {
            return;
        }
        if let Some(option) = self.options.get(index) {
            cx.emit(SegmentedEvent::Change(option.value.clone()));
        }
    }

    fn arrow(&mut self, key: SegmentedKey, window: &mut Window, cx: &mut Context<Self>) {
        let from = self
            .handles
            .iter()
            .position(|handle| handle.is_focused(window))
            .or_else(|| self.selected())
            .unwrap_or(0);
        let Some(target) = key.target(from, self.options.len()) else {
            return;
        };
        window.focus(&self.handles[target], cx);
        self.request(target, cx);
        cx.notify();
    }

    fn measured(
        &mut self,
        children: &[Bounds<Pixels>],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Children: the anchor at the group's origin, the highlight, then the segments.
        let Some(anchor) = children.first() else {
            return;
        };
        let rects: Vec<Rect> = children
            .iter()
            .skip(2)
            .map(|bounds| Rect {
                x: f32::from(bounds.origin.x - anchor.origin.x),
                y: f32::from(bounds.origin.y - anchor.origin.y),
                width: f32::from(bounds.size.width),
                height: f32::from(bounds.size.height),
            })
            .collect();
        let labels: Vec<&str> = self
            .options
            .iter()
            .map(|option| option.label.as_ref())
            .collect();
        let selected = self.selected();
        let reduce_motion = super::motion::effective_reduce_motion(cx);
        let now = cx.background_executor().now();
        let current = self
            .highlight
            .sample(now, reduce_motion)
            .map(|(rect, _)| rect);
        let animate = std::mem::take(&mut self.changed) && !reduce_motion;
        let next = match self
            .track
            .measure_from(&rects, &labels, selected, animate, current)
        {
            Measure::Unchanged => return,
            Measure::Hidden => Highlight::Hidden,
            Measure::Snap(rect) => Highlight::At(rect),
            Measure::Slide { from, to } => {
                self.slides += 1;
                Highlight::Sliding {
                    from,
                    to,
                    started_at: now,
                    generation: self.slides,
                }
            }
        };
        if next != self.highlight {
            self.highlight = next;
            // Measured while the frame is prepainted, where a notify does not mark the
            // window dirty (`WindowInvalidator::invalidate_view` outside
            // `DrawPhase::None`): draw the new highlight with the next frame.
            let view = cx.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(view));
        }
    }
}

fn place(element: gpui::Div, rect: Rect) -> gpui::Div {
    element
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(rect.width))
        .h(px(rect.height))
}

impl Render for SegmentedControl {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| theme::active(cx));
        let visuals = segmented_visuals(theme.tokens());
        let selected = self.selected();
        let tab_stop = selected.unwrap_or(0);
        for (index, handle) in self.handles.iter_mut().enumerate() {
            *handle = handle.clone().tab_stop(index == tab_stop);
        }
        let keyboard = focus_visible::is_visible(window, cx);

        let reduce_motion = super::motion::effective_reduce_motion(cx);
        let now = cx.background_executor().now();
        let highlight_base = div()
            .debug_selector(|| "segmented-highlight".into())
            .absolute()
            .rounded(px(visuals.label_radius))
            .border_1()
            .border_color(color(visuals.highlight_border))
            .bg(color(visuals.highlight))
            .shadow(shadows_beneath(
                visuals.highlight_shadows,
                visuals.highlight,
                1.0,
            ));
        let highlight = match self.highlight.sample(now, reduce_motion) {
            None => div().absolute().size_0().into_any_element(),
            Some((rect, still_sliding)) => {
                if still_sliding {
                    let view = cx.entity_id();
                    window.on_next_frame(move |_, cx| cx.notify(view));
                } else if let Highlight::Sliding { to, .. } = self.highlight {
                    self.highlight = Highlight::At(to);
                }
                place(highlight_base, rect).into_any_element()
            }
        };

        let container_height = self.height.unwrap_or(visuals.height);
        let segment_height = (container_height - 2.0 * visuals.padding - 2.0).max(16.0);
        let segments = self.options.iter().enumerate().map(|(index, option)| {
            let checked = selected == Some(index);
            let handle = &self.handles[index];
            let focus_visible = keyboard && handle.is_focused(window);
            let segment = div()
                .id(("segment", index))
                .role(Role::RadioButton)
                .aria_label(option.label.clone())
                .aria_toggled(if checked {
                    gpui::Toggled::True
                } else {
                    gpui::Toggled::False
                })
                .aria_position_in_set(index + 1)
                .aria_size_of_set(self.options.len())
                .track_focus(handle)
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .h(px(segment_height))
                .px(px(visuals.label_padding_x))
                .py(px(visuals.label_padding_y))
                .rounded(px(visuals.label_radius))
                .cursor_pointer()
                .text_size(px(visuals.font_size))
                .line_height(px(visuals.line_height))
                .font_weight(weight(visuals.selected_weight))
                .text_color(color(if checked {
                    visuals.selected_text
                } else {
                    visuals.text
                }))
                .when(!checked, |segment| {
                    segment.hover(|style| {
                        style
                            .bg(color(visuals.hover_background))
                            .text_color(color(visuals.hover_text))
                    })
                })
                // The hidden copy reserves the bold width of its dot and label.
                .child(segment_content(option, theme, index, false).invisible())
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_weight(weight(if checked {
                            visuals.selected_weight
                        } else {
                            visuals.label_weight
                        }))
                        .child(segment_content(option, theme, index, true)),
                )
                .when(focus_visible, |segment| {
                    segment.child(focus_ring(
                        visuals.focus_ring,
                        visuals.label_radius,
                        RingBorder::NONE,
                    ))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.request(index, cx)));
            match &option.target {
                Some(id) => hooks::target(Target::Control(id), segment).into_any_element(),
                None => segment.into_any_element(),
            }
        });

        let entity = cx.entity().downgrade();
        let measured = Rc::new(
            move |children: Vec<Bounds<Pixels>>, window: &mut Window, cx: &mut App| {
                entity
                    .update(cx, |this, cx| this.measured(&children, window, cx))
                    .ok();
            },
        );
        div()
            .on_children_prepainted(move |children, window, cx| measured(children, window, cx))
            .id("segmented")
            .role(Role::RadioGroup)
            .aria_label(self.label.clone())
            .key_context(KEY_CONTEXT)
            .relative()
            .flex()
            .flex_wrap()
            .items_center()
            .min_w_0()
            .min_h(px(container_height))
            .gap(px(visuals.gap))
            .p(px(visuals.padding))
            .rounded(px(visuals.radius))
            .border_1()
            .border_color(color(visuals.ring))
            .bg(color(visuals.background))
            .on_action(
                cx.listener(|this, _: &Next, window, cx| {
                    this.arrow(SegmentedKey::Next, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &Previous, window, cx| {
                this.arrow(SegmentedKey::Previous, window, cx)
            }))
            .child(div().absolute().top_0().left_0().size_0())
            .child(highlight)
            .children(segments)
    }
}
