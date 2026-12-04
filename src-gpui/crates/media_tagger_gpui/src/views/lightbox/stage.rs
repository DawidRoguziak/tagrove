//! The media column of the lightbox (`LightboxMediaStage.tsx`,
//! `LightboxActionRail.tsx` and what `LightboxModal.tsx` floats over them): the stage
//! with the picture, the notices that take its place, the reopen and close buttons,
//! the failure alerts, the navigation notice and the action rail.
//!
//! An image is drawn from its decoded pixels at the rectangle the session's viewer
//! gives (fit, zoom and pan), clipped by the stage. An animated picture (GIF,
//! animated WebP, APNG) draws the frame its animation shows
//! (`crate::animations`, epic E20), and its first frame from the originals until the
//! animation has one. A video plays in the stage (`video.rs`, epic E21).

use gpui::{
    canvas, div, point, prelude::*, px, size, AnyElement, Bounds, ClickEvent, Context, Corners,
    CursorStyle, MouseButton, MouseDownEvent, Pixels, Role, ScrollEvent, SharedString, Window,
};
use media_tagger_client::{
    controls::{alert_visuals, AlertTone, ChipTone, SpinnerSize, THUMBNAIL_LOADER},
    icons::IconName,
    lightbox::{
        bordered_rect,
        image_controls::WHEEL_LINE,
        layout::{floating, rail, stage, video},
        media_summary, ImageRect, LightboxCommand, NavigationStatus, StageContent, StageCursor,
        StageKind, WheelMode,
    },
    theme::{RADII, TYPOGRAPHY},
};

use super::{
    measure_stage, Frame, LightboxView, DELETE_ID, DETAILS_ERROR_SELECTOR,
    DETAILS_LOADING_SELECTOR, DETAILS_NOTICE_SELECTOR, FAVORITE_FAILED_SELECTOR, FAVORITE_ID,
    FLOATING_CLOSE_ID, FULLSCREEN_ID, GROUP_FAILED_SELECTOR, IMAGE_SELECTOR, MEDIA_COLUMN_SELECTOR,
    MEDIA_ERROR_SELECTOR, MEDIA_LOADING_SELECTOR, NAVIGATION_RETRY_ID, NAVIGATION_SELECTOR,
    RAIL_SELECTOR, RESET_ZOOM_ID, RETRY_DETAILS_ID, STAGE_SELECTOR, SUMMARY_SELECTOR, TRIGGER_ID,
};
use crate::animations::Owner;
use crate::control::hooks::{self, Target};
use crate::ui::{
    alert::Alert,
    button::Button,
    chip::Chip,
    fonts,
    spinner::Spinner,
    theme::{box_shadows, color, weight},
};

/// Where the texture of a picture is laid so that the picture covers `bounds`
/// (`media_tagger_client::lightbox::bordered_rect`).
pub(crate) fn texture_bounds(
    bounds: Bounds<Pixels>,
    pixels: (u32, u32),
    border: u32,
) -> Bounds<Pixels> {
    let laid = bordered_rect(
        ImageRect {
            left: f64::from(f32::from(bounds.origin.x)),
            top: f64::from(f32::from(bounds.origin.y)),
            width: f64::from(f32::from(bounds.size.width)),
            height: f64::from(f32::from(bounds.size.height)),
        },
        pixels,
        border,
    );
    Bounds {
        origin: point(px(laid.left as f32), px(laid.top as f32)),
        size: size(px(laid.width as f32), px(laid.height as f32)),
    }
}

/// The cursor GPUI shows for what the stage asks for; `None` leaves the window's.
///
/// The pinned GPUI has no magnifying glass: `CursorStyle`
/// (`crates/gpui/src/platform.rs` of the pinned commit, lines 3041 to 3126) ends
/// with the context menu, and neither platform is given a name for one (X11:
/// `cursor_style_to_icon_names`, `crates/gpui_linux/src/linux/platform.rs`, line
/// 1364; Wayland: `to_shape`, `crates/gpui_linux/src/linux/wayland.rs`, lines 18 to
/// 41, although the cursor themes and `wp_cursor_shape` both have `zoom-in`). The
/// pointing hand stands in for it: of the cursors there are, it is the one that
/// says a click does something here.
pub(super) fn cursor_style(cursor: StageCursor) -> Option<CursorStyle> {
    match cursor {
        StageCursor::Default => None,
        StageCursor::ZoomIn => Some(CursorStyle::PointingHand),
        StageCursor::Grab => Some(CursorStyle::OpenHand),
        StageCursor::Grabbing => Some(CursorStyle::ClosedHand),
    }
}

/// The cursor the whole window is asked for while the stage holds the pointer
/// (`ImageControls::window_cursor`). A stage that asks for none of its own while it
/// holds the pointer shows the window's arrow, also over a button with a cursor of
/// its own, as the element that captured the pointer does in the webview.
pub(super) fn window_cursor_style(cursor: StageCursor) -> CursorStyle {
    cursor_style(cursor).unwrap_or(CursorStyle::Arrow)
}

impl LightboxView {
    /// The wheel over the stage zooms the picture at the pointer.
    fn stage_wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let Some(session) = &mut self.session else {
            return;
        };
        // GPUI's delta is how far the content moves: the opposite of a DOM wheel
        // event's `deltaY`. Lines become pixels as the Solid viewer counts them.
        let delta = event.delta.pixel_delta(px(WHEEL_LINE as f32));
        let delta_y = -f64::from(f32::from(delta.y));
        session.input(now);
        let taken = session.controls_mut().wheel(
            delta_y,
            WheelMode::Pixels,
            f64::from(f32::from(event.position.x)),
            f64::from(f32::from(event.position.y)),
            now,
        );
        if taken {
            cx.stop_propagation();
        }
        self.arm_timer(window, cx);
        cx.notify();
    }

    /// A press on the stage starts the drag of a zoomed picture.
    fn stage_pressed(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let Some(session) = &mut self.session else {
            return;
        };
        let started = session.controls_mut().pointer_down(
            true,
            f64::from(f32::from(event.position.x)),
            f64::from(f32::from(event.position.y)),
            now,
        );
        if started {
            cx.notify();
        }
    }

    /// A click on the picture zooms one step in at the pointer.
    fn image_clicked(&mut self, event: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        let Some(session) = &mut self.session else {
            return;
        };
        let position = event.position();
        let zoomed = session.controls_mut().click(
            f64::from(f32::from(position.x)),
            f64::from(f32::from(position.y)),
            now,
        );
        if zoomed {
            cx.notify();
        }
    }

    /// A wheel turn over what floats beside the stage (the reopen and close buttons,
    /// the save-failure alerts, the navigation notice): it shows the controls, as
    /// every wheel turn does, and goes no further. In `LightboxModal.tsx` these are
    /// siblings of the stage, so its wheel listener never hears them; GPUI gives a
    /// wheel turn to every hitbox under the pointer, whatever blocks the other mouse
    /// events, until a listener stops it. The dialog's own wheel listener is behind
    /// that stop, so the activity is counted here.
    fn floating_wheel(&mut self, _: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.activity(window, cx);
        cx.stop_propagation();
    }

    fn rail_hover(&mut self, hovered: bool, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        // A touch does not hover (`pointerType !== "touch"` in
        // `LightboxActionRail.tsx`).
        let hovered = hovered && !window.last_input_was_touch();
        if let Some(session) = &mut self.session {
            session.rail_hover(hovered, now);
        }
        self.arm_timer(window, cx);
        cx.notify();
    }

    /// The media column: the stage above the action rail, and what floats over both.
    pub(super) fn media_column(
        &mut self,
        frame: &Frame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = frame.theme.tokens();
        let roles = &tokens.roles;
        let i18n = &frame.i18n;
        let is_video = frame.kind.is_video();
        // The column and the stage draw no fill of their own: the dialog's rounded box
        // (`surface_container_lowest`, or the video's surface) shows through, so no
        // square corner covers its round ones (ADR 0070).
        let stage = self.stage(frame, window, cx);
        let rail = self.rail(frame, cx);

        let mut column = div()
            .debug_selector(|| MEDIA_COLUMN_SELECTOR.to_owned())
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            // The strip that keeps the floating buttons clear of a video's surface.
            .when(is_video && !frame.fullscreen, |column| {
                column.pt(px(video::TOP_RESERVE))
            })
            .child(stage)
            // A video in fullscreen keeps only its own controls.
            .when(!frame.video_fullscreen, |column| column.child(rail));

        if !frame.sidebar_open && !frame.video_fullscreen {
            // A faded button takes no pointer (`pointer-events: none`), so it shows no
            // tooltip; an empty text is none.
            let controls_visible = frame.controls_visible;
            let floating_fill = roles
                .surface_container_high
                .with_alpha_percent(floating::CONTROL_FILL_PERCENT);
            let floating_hover = roles
                .surface_container_highest
                .with_alpha_percent(floating::CONTROL_FILL_PERCENT);
            let floating_tooltip = |key: &str| {
                if controls_visible {
                    i18n.t(key)
                } else {
                    String::new()
                }
            };
            column = column.child(
                div()
                    .absolute()
                    .right(px(floating::CONTROLS_RIGHT))
                    .top(px(floating::CONTROLS_TOP))
                    .flex()
                    .gap(px(floating::CONTROLS_GAP))
                    .opacity(frame.controls_opacity)
                    // What floats over the stage is not the stage's child in the DOM:
                    // a press or a click on it is not the picture's as well. GPUI
                    // gives a click to every hitbox under the pointer down to the
                    // first that blocks it, and a wheel turn to all of them until
                    // a listener stops it. The faded buttons block nothing
                    // (`pointer-events: none`).
                    .when(frame.controls_visible, |controls| {
                        controls
                            .block_mouse_except_scroll()
                            .on_scroll(cx.listener(Self::floating_wheel))
                    })
                    .child(
                        Button::icon(
                            TRIGGER_ID,
                            IconName::ArrowLeft,
                            i18n.t("lightbox.openPanel"),
                        )
                        .size(floating::CONTROL_SIZE)
                        .fill(floating_fill, floating_hover)
                        .tooltip(floating_tooltip("lightbox.openPanel"))
                        .track_focus(&self.trigger_focus)
                        .debug_selector(TRIGGER_ID)
                        .theme(frame.theme)
                        .on_click(cx.listener(
                            |this, event, window, cx| {
                                if this.floating_click_counts(event) {
                                    this.update_session(window, cx, |session, now| {
                                        session.open_sidebar(now)
                                    })
                                }
                            },
                        )),
                    )
                    .child(
                        Button::icon(
                            FLOATING_CLOSE_ID,
                            IconName::Close,
                            i18n.t("lightbox.closePreview"),
                        )
                        .size(floating::CONTROL_SIZE)
                        .fill(floating_fill, floating_hover)
                        .tooltip(floating_tooltip("common.close"))
                        .debug_selector(FLOATING_CLOSE_ID)
                        .theme(frame.theme)
                        .disabled(frame.deleting)
                        .on_click(cx.listener(|this, event, _, cx| {
                            if this.floating_click_counts(event) {
                                this.close(cx)
                            }
                        })),
                    ),
            );
        }

        let shown = &frame.shown;
        if shown.favorite_failed || shown.group_failed {
            let column_width = self
                .stage_bounds
                .get()
                .map(|bounds| f32::from(bounds.size.width))
                .unwrap_or(frame.shell_width);
            let alert = |selector: &'static str, message: &str| {
                div()
                    .rounded(px(RADII.md))
                    .shadow(box_shadows(tokens.shadows.floating))
                    .child(
                        Alert::new(selector, i18n.t(message))
                            .tone(AlertTone::Error)
                            .title(i18n.t("lightbox.saveFailedTitle"))
                            .theme(frame.theme)
                            .debug_selector(selector),
                    )
            };
            column = column.child(
                div()
                    .absolute()
                    .left(px(floating::ALERTS_INSET))
                    .top(px(floating::ALERTS_INSET))
                    .flex()
                    .flex_col()
                    .gap(px(floating::ALERTS_GAP))
                    .max_w(px(floating::alerts_max_width(column_width)))
                    .block_mouse_except_scroll()
                    .on_scroll(cx.listener(Self::floating_wheel))
                    .when(shown.favorite_failed, |alerts| {
                        alerts.child(alert(
                            FAVORITE_FAILED_SELECTOR,
                            "lightbox.favoriteSaveFailed",
                        ))
                    })
                    .when(shown.group_failed, |alerts| {
                        alerts.child(alert(
                            GROUP_FAILED_SELECTOR,
                            "lightbox.mediaGroupSaveFailed",
                        ))
                    }),
            );
        }

        if let Some(key) = shown.navigation.notice_key() {
            column = column.child(
                div()
                    .id(NAVIGATION_SELECTOR)
                    .debug_selector(|| NAVIGATION_SELECTOR.to_owned())
                    .role(Role::Status)
                    .block_mouse_except_scroll()
                    .on_scroll(cx.listener(Self::floating_wheel))
                    .absolute()
                    .left(px(floating::NOTICE_INSET))
                    .bottom(px(floating::NOTICE_INSET))
                    .flex()
                    .items_center()
                    .gap(px(floating::NOTICE_BUTTON_MARGIN))
                    .rounded(px(floating::NOTICE_RADIUS))
                    .border_1()
                    .border_color(color(roles.outline_variant))
                    .bg(color(tokens.island_fill()))
                    .p(px(floating::NOTICE_PADDING))
                    .shadow(box_shadows(tokens.island_shadow()))
                    .text_size(px(TYPOGRAPHY.body_sm.size))
                    .line_height(px(TYPOGRAPHY.body_sm.line_height_px()))
                    .text_color(color(roles.on_surface))
                    .child(i18n.t(key))
                    .when(shown.navigation == NavigationStatus::Failed, |notice| {
                        notice.child(
                            Button::new(NAVIGATION_RETRY_ID, i18n.t("gallery.retry"))
                                .debug_selector(NAVIGATION_RETRY_ID)
                                .theme(frame.theme)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.command(LightboxCommand::RetryNavigation, cx)
                                })),
                        )
                    }),
            );
        }
        column.into_any_element()
    }

    /// The stage: the picture or what stands in for it.
    fn stage(&mut self, frame: &Frame, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tokens = frame.theme.tokens();
        let roles = &tokens.roles;
        let i18n = &frame.i18n;
        let shown = &frame.shown;
        let is_video = frame.kind.is_video();

        let mut stage_element = div()
            .id(STAGE_SELECTOR)
            .debug_selector(|| STAGE_SELECTOR.to_owned())
            // After the floating buttons in the Tab order (`LightboxView::render`).
            .tab_group()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .child(measure_stage(
                self.stage_bounds.clone(),
                cx.entity().downgrade(),
            ));
        if frame.active && !is_video {
            stage_element = stage_element
                .on_scroll(cx.listener(Self::stage_wheel))
                .on_mouse_down(MouseButton::Left, cx.listener(Self::stage_pressed));
            if let Some(cursor) = cursor_style(frame.stage_cursor) {
                stage_element = stage_element.cursor(cursor);
            }
        }

        let centered = || {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
        };
        // A warning or an error alert's colours (`controls::alert_visuals`).
        let notice = |selector: &'static str, tone: AlertTone| {
            let visuals = alert_visuals(tokens, tone);
            div()
                .id(selector)
                .debug_selector(move || selector.to_owned())
                .role(Role::Alert)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(stage::NOTICE_GAP))
                .rounded(px(visuals.radius))
                .border_1()
                .border_color(color(visuals.border))
                .bg(color(visuals.background))
                .px(px(stage::NOTICE_PADDING_X))
                .py(px(stage::NOTICE_PADDING_Y))
                .text_size(px(TYPOGRAPHY.body_sm.size))
                .line_height(px(TYPOGRAPHY.body_sm.line_height_px()))
                .font_weight(weight(TYPOGRAPHY.weight_semibold))
                .text_color(color(visuals.body))
        };

        stage_element = match frame.content {
            StageContent::DetailsLoading => stage_element.child(
                centered().child(
                    div()
                        .debug_selector(|| DETAILS_LOADING_SELECTOR.to_owned())
                        .child(
                            Spinner::new("lightbox-details-spinner", SpinnerSize::Stage)
                                .theme(frame.theme),
                        ),
                ),
            ),
            StageContent::DetailsFailed => stage_element.child(
                centered().p(px(stage::NOTICE_MARGIN)).child(
                    notice(DETAILS_ERROR_SELECTOR, AlertTone::Warning)
                        .child(i18n.t("lightbox.assetDetailsLoadFailed"))
                        .child(
                            Button::new(RETRY_DETAILS_ID, i18n.t("lightbox.retryAssetDetails"))
                                .debug_selector(RETRY_DETAILS_ID)
                                .theme(frame.theme)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.command(LightboxCommand::RetryDetails, cx)
                                })),
                        ),
                ),
            ),
            StageContent::MediaFailed => stage_element.child(
                centered().p(px(stage::NOTICE_MARGIN)).child(
                    notice(MEDIA_ERROR_SELECTOR, AlertTone::Error)
                        .child(i18n.t("lightbox.mediaError.image")),
                ),
            ),
            // A picture that is there at once never shows it: the ring appears after
            // a delay, as a tile's does.
            StageContent::Pending => stage_element.child(
                centered().child(
                    div()
                        .debug_selector(|| MEDIA_LOADING_SELECTOR.to_owned())
                        .child(
                            Spinner::new("lightbox-media-spinner", SpinnerSize::Stage)
                                .reveal(THUMBNAIL_LOADER)
                                .theme(frame.theme),
                        ),
                ),
            ),
            StageContent::Image | StageContent::Gif => {
                // An animation draws its frame once it has one; until then, and when
                // it cannot be decoded, the picture of the originals (its first
                // frame) stands.
                let animated = self
                    .animations
                    .read(cx)
                    .frame(Owner::Lightbox)
                    .map(|frame| (frame.picture, frame.index, frame.pixels, frame.border));
                let (picture, frame_index, pixels, border) = match animated {
                    Some((picture, index, pixels, border)) => {
                        (Some(picture), index, pixels, border)
                    }
                    None => {
                        let originals = self.originals.read(cx);
                        (
                            originals.picture().cloned(),
                            0,
                            originals.pixel_size().unwrap_or_default(),
                            originals.border(),
                        )
                    }
                };
                match (frame.image_rect, picture) {
                    (Some(rect), Some(picture)) => {
                        let originals = self.originals.downgrade();
                        let image = div()
                            .id(IMAGE_SELECTOR)
                            .debug_selector(|| IMAGE_SELECTOR.to_owned())
                            .role(Role::Image)
                            .aria_label(SharedString::from(
                                shown.selected.summary.file_name.clone(),
                            ))
                            .absolute()
                            .left(px(rect.left as f32))
                            .top(px(rect.top as f32))
                            .w(px(rect.width as f32))
                            .h(px(rect.height as f32))
                            .child(
                                canvas(
                                    |_, _, _| {},
                                    move |bounds, _, window, cx| {
                                        // The texture's border of repeated edge
                                        // pixels lies outside the picture's
                                        // rectangle: only the picture is drawn, and
                                        // its edge is sampled against itself, not
                                        // against a neighbour on the texture page.
                                        let texture = texture_bounds(bounds, pixels, border);
                                        let drawn = window.paint_image(
                                            bounds,
                                            texture,
                                            Corners::default(),
                                            picture.clone(),
                                            frame_index,
                                            false,
                                        );
                                        if drawn.is_err() {
                                            // The GPU takes no texture of this size.
                                            let originals = originals.clone();
                                            window.defer(cx, move |_, cx| {
                                                originals
                                                    .update(cx, |originals, cx| {
                                                        originals.draw_failed(cx)
                                                    })
                                                    .ok();
                                            });
                                        }
                                    },
                                )
                                .size_full(),
                            );
                        let image = if frame.active {
                            let image = image.on_click(cx.listener(Self::image_clicked));
                            match cursor_style(frame.picture_cursor) {
                                Some(cursor) => image.cursor(cursor),
                                None => image,
                            }
                        } else {
                            image
                        };
                        stage_element.child(image)
                    }
                    _ => stage_element,
                }
            }
            StageContent::Video => self.video_stage(frame, stage_element, window, cx),
        };

        // The details failed beside a medium that is shown from its summary.
        if shown.selected.path.is_some() && shown.asset_details_failed {
            stage_element = stage_element.child(
                div()
                    .id(DETAILS_NOTICE_SELECTOR)
                    .debug_selector(|| DETAILS_NOTICE_SELECTOR.to_owned())
                    .role(Role::Alert)
                    // Beside the picture in the DOM, not over it: its Retry is not a
                    // click on the picture. It is inside the stage, though, whose
                    // wheel listener hears a wheel turn over it: that one zooms.
                    .block_mouse_except_scroll()
                    .absolute()
                    .left(px(floating::DETAILS_NOTICE_INSET))
                    .bottom(px(if is_video {
                        video::DETAILS_NOTICE_BOTTOM
                    } else {
                        floating::DETAILS_NOTICE_INSET
                    }))
                    .flex()
                    .items_center()
                    .gap(px(floating::DETAILS_NOTICE_GAP))
                    .rounded(px(RADII.md))
                    .border_1()
                    // A warning alert's edge on the island's opaque fill: the notice
                    // lies over the picture.
                    .border_color(color(alert_visuals(tokens, AlertTone::Warning).border))
                    .bg(color(tokens.island_fill()))
                    .px(px(floating::DETAILS_NOTICE_PADDING_X))
                    .py(px(floating::DETAILS_NOTICE_PADDING_Y))
                    .text_size(px(TYPOGRAPHY.label_md.size))
                    .line_height(px(TYPOGRAPHY.label_md.line_height_px()))
                    .text_color(color(roles.on_surface))
                    .shadow(box_shadows(tokens.island_shadow()))
                    .child(i18n.t("lightbox.assetDetailsLoadFailed"))
                    .child(
                        Button::new(RETRY_DETAILS_ID, i18n.t("lightbox.retryAssetDetails"))
                            .debug_selector(RETRY_DETAILS_ID)
                            .theme(frame.theme)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.command(LightboxCommand::RetryDetails, cx)
                            })),
                    ),
            );
        }
        stage_element.into_any_element()
    }

    /// The action rail under the stage: favorite and reset zoom, the summary, and
    /// fullscreen and delete on one pill, the groups between thin dividers.
    fn rail(&mut self, frame: &Frame, cx: &mut Context<Self>) -> AnyElement {
        let tokens = frame.theme.tokens();
        let roles = &tokens.roles;
        let i18n = &frame.i18n;
        let shown = &frame.shown;
        let compact = rail::compact(frame.viewport_width);
        let favorite = shown.selected.summary.is_favorite;

        // The numbers in `mono-sm` (the dimensions in `primary`) and the kind as a
        // pill badge, the gallery tiles' badge.
        let mut parts = media_summary(&shown.selected, i18n);
        let kind = parts.pop().unwrap_or_default();
        let has_dimensions =
            shown.selected.summary.width.is_some() && shown.selected.summary.height.is_some();
        let tone = match frame.kind {
            StageKind::Image => ChipTone::Default,
            StageKind::Gif => ChipTone::Gif,
            StageKind::Video => ChipTone::Video,
        };
        let summary = div()
            .debug_selector(|| SUMMARY_SELECTOR.to_owned())
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap(px(rail::SUMMARY_GAP))
            .px(px(rail::SUMMARY_PADDING_X))
            .font_family(fonts::MONO)
            .text_size(px(rail::SUMMARY_TEXT.size))
            .line_height(px(rail::SUMMARY_TEXT.line_height_px()))
            .font_weight(weight(TYPOGRAPHY.weight_medium))
            .text_color(color(roles.on_surface_variant))
            .when(compact, |summary| summary.w_full())
            .children(parts.into_iter().enumerate().map(|(index, part)| {
                div()
                    .when(index == 0 && has_dimensions, |part| {
                        part.text_color(color(roles.primary))
                    })
                    .child(part)
            }))
            .child(Chip::new(kind).tone(tone).theme(frame.theme));

        let heart_label = if favorite {
            "lightbox.favorite.remove"
        } else {
            "lightbox.favorite.add"
        };
        let heart = Button::icon(FAVORITE_ID, IconName::Heart, i18n.t(heart_label))
            .size(rail::BUTTON_SIZE)
            .borderless(true)
            .tooltip(i18n.t(if favorite {
                "lightbox.favorite.on"
            } else {
                "lightbox.favorite.off"
            }))
            // Filled and tinted with the favourite's ink (D22) while it is one.
            .active(favorite)
            .inert(frame.media_inert)
            .debug_selector(FAVORITE_ID)
            .theme(frame.theme)
            .disabled(shown.favorite_pending)
            .on_click(
                cx.listener(|this, _, _, cx| this.command(LightboxCommand::ToggleFavorite, cx)),
            );
        let reset = Button::icon(RESET_ZOOM_ID, IconName::Reset, i18n.t("lightbox.resetZoom"))
            .size(rail::BUTTON_SIZE)
            .borderless(true)
            .tooltip(i18n.t("lightbox.reset"))
            .inert(frame.media_inert)
            .debug_selector(RESET_ZOOM_ID)
            .theme(frame.theme)
            .disabled(frame.kind.is_video())
            .on_click(cx.listener(|this, _, window, cx| {
                this.update_session(window, cx, |session, _| session.controls_mut().reset())
            }));
        let fullscreen = Button::icon(
            FULLSCREEN_ID,
            IconName::Fullscreen,
            i18n.t("lightbox.toggleFullscreen"),
        )
        .size(rail::BUTTON_SIZE)
        .borderless(true)
        .tooltip(i18n.t(if frame.fullscreen {
            "lightbox.exitFullscreen"
        } else {
            "lightbox.fullscreen"
        }))
        .active(frame.fullscreen)
        .inert(frame.media_inert)
        .debug_selector(FULLSCREEN_ID)
        .theme(frame.theme)
        .on_click(cx.listener(|this, _, window, cx| this.toggle_fullscreen(window, cx)));
        let delete = Button::icon(DELETE_ID, IconName::Trash, i18n.t("lightbox.deleteMedia"))
            .size(rail::BUTTON_SIZE)
            .borderless(true)
            .tooltip(i18n.t("lightbox.deleteMedia"))
            .danger(true)
            .inert(frame.media_inert)
            .track_focus(&self.delete_focus)
            .debug_selector(DELETE_ID)
            .theme(frame.theme)
            .on_click(cx.listener(|this, _, window, cx| {
                this.update_session(window, cx, |session, now| session.open_delete_confirm(now))
            }));
        let divider = || {
            div()
                .flex_none()
                .w(px(1.0))
                .h(px(rail::DIVIDER_HEIGHT))
                .mx(px(rail::DIVIDER_MARGIN_X))
                .bg(color(roles.outline_variant))
        };

        let island = div()
            .id(RAIL_SELECTOR)
            .debug_selector(|| RAIL_SELECTOR.to_owned())
            // After the floating buttons in the Tab order (`LightboxView::render`).
            .tab_group()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .max_w_full()
            .gap(px(if compact {
                rail::COMPACT_ISLAND_GAP
            } else {
                rail::ISLAND_GAP
            }))
            .px(px(if compact {
                rail::COMPACT_ISLAND_PADDING
            } else {
                rail::ISLAND_PADDING_X
            }))
            .py(px(if compact {
                rail::COMPACT_ISLAND_PADDING
            } else {
                rail::ISLAND_PADDING_Y
            }))
            .border_1()
            .border_color(color(roles.outline_variant))
            // Two rows of a compact rail sit in a card, one row in a pill.
            .rounded(px(if compact { RADII.lg } else { RADII.full }))
            .bg(color(tokens.island_fill()))
            .shadow(box_shadows(tokens.island_shadow()))
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                this.rail_hover(*hovered, window, cx)
            }));
        let heart = hooks::target(Target::Button(heart_label), heart);
        let delete = hooks::target(Target::Button("lightbox.deleteMedia"), delete);
        // In a compact rail the summary takes the first row (`order: -1`).
        let island = if compact {
            island
                .child(summary)
                .child(heart)
                .child(reset)
                .child(fullscreen)
                .child(delete)
        } else {
            island
                .child(heart)
                .child(reset)
                .child(divider())
                .child(summary)
                .child(divider())
                .child(fullscreen)
                .child(delete)
        };

        let row = div()
            .flex()
            .flex_none()
            .justify_center()
            .opacity(frame.rail_opacity);
        let row = if compact {
            row.p(px(rail::COMPACT_ROW_PADDING))
        } else {
            row.pt(px(rail::ROW_PADDING_TOP))
                .px(px(rail::ROW_PADDING_X))
                .pb(px(rail::ROW_PADDING_BOTTOM))
        };
        row.child(island).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui::CursorStyle;
    use media_tagger_client::lightbox::StageCursor;

    use super::{cursor_style, window_cursor_style};

    /// `cursor-grab` and `cursor-grabbing` have their GPUI cursors; `cursor-zoom-in`
    /// has none in the pinned GPUI and is the pointing hand.
    #[test]
    fn the_stage_cursors_are_the_nearest_gpui_has() {
        assert_eq!(cursor_style(StageCursor::Default), None);
        assert_eq!(cursor_style(StageCursor::Grab), Some(CursorStyle::OpenHand));
        assert_eq!(
            cursor_style(StageCursor::Grabbing),
            Some(CursorStyle::ClosedHand)
        );
        assert_eq!(
            cursor_style(StageCursor::ZoomIn),
            Some(CursorStyle::PointingHand)
        );
    }

    /// A drag holds the pointer of the whole window: the closed hand, and the arrow
    /// where the stage asks for no cursor of its own.
    #[test]
    fn the_window_cursor_of_a_drag_is_the_stages_or_the_arrow() {
        assert_eq!(
            window_cursor_style(StageCursor::Grabbing),
            CursorStyle::ClosedHand
        );
        assert_eq!(
            window_cursor_style(StageCursor::Default),
            CursorStyle::Arrow
        );
    }
}
