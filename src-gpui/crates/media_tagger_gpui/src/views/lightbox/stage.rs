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
    anchored, canvas, deferred, div, point, prelude::*, px, size, Anchor, AnyElement, Bounds,
    ClickEvent, Context, Corners, CursorStyle, MouseButton, MouseDownEvent, Pixels, Role,
    ScrollEvent, SharedString, Window,
};
use media_tagger_client::{
    controls::{
        alert_visuals, AlertTone, ButtonSize, ButtonVariant, SpinnerSize, TooltipContent,
        TooltipPlacement, THUMBNAIL_LOADER,
    },
    i18n::Params,
    icons::IconName,
    lightbox::{
        bordered_rect,
        image_controls::WHEEL_LINE,
        layout::{confirm, floating, rail, stage, video},
        media_summary, pending_preview_size, ImageRect, LightboxCommand, StageContent, StageCursor,
        WheelMode,
    },
    theme::{RADII, TYPOGRAPHY},
};

use super::{
    measure_stage, Frame, LightboxView, CONFIRM_CANCEL_ID, CONFIRM_ERROR_SELECTOR,
    CONFIRM_INPUT_SELECTOR, CONFIRM_SCRIM_SELECTOR, CONFIRM_SELECTOR, CONFIRM_SUBMIT_ID, DELETE_ID,
    DETAILS_ERROR_SELECTOR, DETAILS_LOADING_SELECTOR, DETAILS_NOTICE_SELECTOR,
    FAVORITE_FAILED_SELECTOR, FAVORITE_ID, FLOATING_CLOSE_ID, FULLSCREEN_ID, GROUP_FAILED_SELECTOR,
    IMAGE_SELECTOR, MEDIA_COLUMN_SELECTOR, MEDIA_ERROR_SELECTOR, MEDIA_LOADING_SELECTOR,
    NAVIGATION_RETRY_ID, NAVIGATION_SELECTOR, NEXT_ID, PENDING_PREVIEW_SELECTOR, PREV_ID,
    RAIL_SELECTOR, RESET_ZOOM_ID, RETRY_DETAILS_ID, STAGE_SELECTOR, SUMMARY_SELECTOR, TRIGGER_ID,
    ZOOM_BADGE_SELECTOR,
};
use crate::animations::Owner;
use crate::control::hooks::{self, Target};
use crate::ui::{
    alert::Alert,
    button::Button,
    fonts, layers,
    spinner::Spinner,
    text_input::actions as field_actions,
    theme::{color, fading_shadows, weight},
    tooltip::TooltipExt,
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
        let stage_wrap = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .when(!frame.video_fullscreen, |wrap| {
                let top = if is_video && !frame.fullscreen {
                    video::TOP_RESERVE
                } else {
                    stage::MARGIN_TOP
                };
                wrap.px(px(stage::margin_x(frame.viewport_width)))
                    .pt(px(top))
            })
            .child(stage);

        let mut column = div()
            .debug_selector(|| MEDIA_COLUMN_SELECTOR.to_owned())
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(stage_wrap)
            // A video in fullscreen keeps only its own controls.
            .when(!frame.video_fullscreen, |column| column.child(rail));

        if !frame.sidebar_open && !frame.video_fullscreen {
            // A faded button takes no pointer (`pointer-events: none`), so it shows no
            // tooltip; outer drop shadows are stripped whenever `controls_opacity < 1.0`.
            let controls_visible = frame.controls_visible;
            let pill_shadow = fading_shadows(
                tokens.shadows.md,
                roles.stage_control_bg,
                frame.controls_opacity,
            );
            let mut reopen = Button::icon(
                TRIGGER_ID,
                IconName::ArrowLeft,
                i18n.t("lightbox.openPanel"),
            )
            .size(floating::CONTROL_SIZE)
            .radius(floating::CONTROL_RADIUS)
            .stage_control(true)
            .track_focus(&self.trigger_focus)
            .debug_selector(TRIGGER_ID)
            .theme(frame.theme)
            .on_click(cx.listener(|this, event, window, cx| {
                if this.floating_click_counts(event) {
                    this.update_session(window, cx, |session, now| session.open_sidebar(now))
                }
            }));
            if controls_visible {
                reopen = reopen
                    .tooltip_content(TooltipContent::tier1(i18n.t("tooltips.showInspector")))
                    .tooltip_placement(TooltipPlacement::Left);
            }
            let mut close = Button::icon(
                FLOATING_CLOSE_ID,
                IconName::Close,
                i18n.t("lightbox.closePreview"),
            )
            .size(floating::CONTROL_SIZE)
            .radius(floating::CONTROL_RADIUS)
            .stage_control(true)
            .debug_selector(FLOATING_CLOSE_ID)
            .theme(frame.theme)
            .disabled(frame.deleting)
            .on_click(cx.listener(|this, event, _, cx| {
                if this.floating_click_counts(event) {
                    this.close(cx)
                }
            }));
            if controls_visible {
                close = close
                    .tooltip_content(TooltipContent::with_shortcut(
                        i18n.t("tooltips.closePreview"),
                        "Esc",
                    ))
                    .tooltip_placement(TooltipPlacement::Left);
            }
            column = column.child(
                div()
                    .absolute()
                    .right(px(floating::CONTROLS_RIGHT))
                    .top(px(floating::CONTROLS_TOP))
                    .flex()
                    .gap(px(floating::CONTROLS_GAP))
                    .opacity(frame.controls_opacity)
                    .when(controls_visible, |controls| {
                        controls
                            .block_mouse_except_scroll()
                            .on_scroll(cx.listener(Self::floating_wheel))
                    })
                    .child(
                        div()
                            .rounded(px(floating::CONTROL_RADIUS))
                            .shadow(pill_shadow.clone())
                            .child(hooks::target(Target::Button("lightbox.openPanel"), reopen)),
                    )
                    .child(
                        div()
                            .rounded(px(floating::CONTROL_RADIUS))
                            .shadow(pill_shadow)
                            .child(close),
                    ),
            );
        }

        let now = self.now(cx);
        if self.save_alerts_presence.is_present() {
            let (fav_failed, group_failed) = self.save_alerts_snapshot;
            if fav_failed || group_failed {
                let open = self.save_alerts_presence.is_open();
                let opacity = self.save_alerts_presence.opacity(now);
                let offset_y = self.save_alerts_presence.translate_y(now);
                let column_width = self
                    .stage_bounds
                    .get()
                    .map(|bounds| f32::from(bounds.size.width))
                    .unwrap_or(frame.shell_width);
                let alert = |selector: &'static str, message: &str| {
                    let mut inner = Alert::new(selector, i18n.t(message))
                        .tone(AlertTone::Error)
                        .title(i18n.t("lightbox.saveFailedTitle"))
                        .theme(frame.theme)
                        .animate_enter(false);
                    if open {
                        inner = inner.debug_selector(selector);
                    }
                    div()
                        .rounded(px(RADII.md))
                        .bg(color(roles.bg_surface))
                        .shadow(fading_shadows(tokens.shadows.lg, roles.bg_surface, opacity))
                        .child(inner)
                };
                column = column.child(
                    div()
                        .absolute()
                        .left(px(floating::ALERTS_INSET))
                        .top(px(floating::ALERTS_INSET + offset_y))
                        .opacity(opacity)
                        .flex()
                        .flex_col()
                        .gap(px(floating::ALERTS_GAP))
                        .max_w(px(floating::alerts_max_width(column_width)))
                        .when(open, |el| {
                            el.block_mouse_except_scroll()
                                .on_scroll(cx.listener(Self::floating_wheel))
                        })
                        .when(fav_failed, |alerts| {
                            alerts.child(alert(
                                FAVORITE_FAILED_SELECTOR,
                                "lightbox.favoriteSaveFailed",
                            ))
                        })
                        .when(group_failed, |alerts| {
                            alerts.child(alert(
                                GROUP_FAILED_SELECTOR,
                                "lightbox.mediaGroupSaveFailed",
                            ))
                        }),
                );
            }
        }

        if self.nav_notice_presence.is_present() {
            if let Some((key, failed)) = self.nav_notice_snapshot {
                let open = self.nav_notice_presence.is_open();
                let opacity = self.nav_notice_presence.opacity(now);
                let offset_y = self.nav_notice_presence.translate_y(now);
                column = column.child(
                    div()
                        .id(NAVIGATION_SELECTOR)
                        .when(open, |el| {
                            el.debug_selector(|| NAVIGATION_SELECTOR.to_owned())
                                .block_mouse_except_scroll()
                                .on_scroll(cx.listener(Self::floating_wheel))
                        })
                        .role(Role::Status)
                        .absolute()
                        .left(px(floating::NOTICE_INSET))
                        .bottom(px(floating::NOTICE_BOTTOM - offset_y))
                        .opacity(opacity)
                        .flex()
                        .items_center()
                        .gap(px(floating::NOTICE_BUTTON_MARGIN))
                        .rounded(px(floating::NOTICE_RADIUS))
                        .border_1()
                        .border_color(color(roles.border_subtle))
                        .bg(color(roles.bg_elevated))
                        .p(px(floating::NOTICE_PADDING))
                        .shadow(fading_shadows(
                            tokens.shadows.md,
                            roles.bg_elevated,
                            opacity,
                        ))
                        .text_size(px(TYPOGRAPHY.body_md.size))
                        .line_height(px(TYPOGRAPHY.body_md.line_height_px()))
                        .text_color(color(roles.text_primary))
                        .child(i18n.t(key))
                        .when(failed && open, |notice| {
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
                .text_size(px(TYPOGRAPHY.body_md.size))
                .line_height(px(TYPOGRAPHY.body_md.line_height_px()))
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
            // While the full original decodes, immediately show the already-cached
            // gallery thumbnail underneath (without `IMAGE_SELECTOR`, which belongs
            // only to the decoded original) and keep the delayed spinner above it.
            // Tall images (`height / width >= 1.6`) are skipped because their tile
            // thumbnail is a top-biased square crop that would jump when the full
            // image arrives; eligible previews are capped to the thumbnail's natural
            // device size so the borderless shared-atlas texture is never upscaled
            // (ADR 0050).
            StageContent::Pending => {
                let preview = if !frame.kind.is_video() {
                    match self.thumbnails.read(cx).picture(
                        &media_tagger_client::gallery::layout::thumbnail_key(
                            &frame.shown.selected.summary,
                        ),
                    ) {
                        crate::thumbs::TilePicture::Ready(thumb) => {
                            let thumb_size = thumb.size(0);
                            let thumb_pixels = (
                                u32::try_from(thumb_size.width.0).unwrap_or(0),
                                u32::try_from(thumb_size.height.0).unwrap_or(0),
                            );
                            pending_preview_size(
                                frame.shown.selected.summary.width,
                                frame.shown.selected.summary.height,
                                thumb_pixels,
                                window.scale_factor(),
                            )
                            .map(|(w, h)| {
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        gpui::img(thumb)
                                            .debug_selector(|| PENDING_PREVIEW_SELECTOR.to_owned())
                                            .w(px(w))
                                            .h(px(h))
                                            .max_w_full()
                                            .max_h_full()
                                            .object_fit(gpui::ObjectFit::Contain),
                                    )
                            })
                        }
                        crate::thumbs::TilePicture::Loading | crate::thumbs::TilePicture::Empty => {
                            None
                        }
                    }
                } else {
                    None
                };
                stage_element.children(preview).child(
                    centered().child(
                        div()
                            .debug_selector(|| MEDIA_LOADING_SELECTOR.to_owned())
                            .child(
                                Spinner::new("lightbox-media-spinner", SpinnerSize::Stage)
                                    .reveal(THUMBNAIL_LOADER)
                                    .theme(frame.theme),
                            ),
                    ),
                )
            }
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
                    .bg(color(roles.bg_elevated))
                    .px(px(floating::DETAILS_NOTICE_PADDING_X))
                    .py(px(floating::DETAILS_NOTICE_PADDING_Y))
                    .text_size(px(TYPOGRAPHY.label_sm.size))
                    .line_height(px(TYPOGRAPHY.label_sm.line_height_px()))
                    .text_color(color(roles.text_primary))
                    .shadow(fading_shadows(
                        tokens.shadows.md,
                        roles.bg_elevated,
                        self.modal.read(cx).opacity(cx),
                    ))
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

    /// Consolidated bottom Action Rail (`38px`, `RADII.md = 8px`, `bg_elevated`,
    /// `border_default`, `shadows.lg` via `shadows_beneath`):
    /// `[ ♡ ⊞ (155%) ] | [ ‹  3 / 30  › ] | [ (⛶ if !video) 🗑 ]`.
    /// Compact layout below `640px`: 2-row card (`RADII.lg = 12px`) with `[ ‹ 3 / 30 › ]`
    /// on row 1 and actions on row 2.
    fn rail(&mut self, frame: &Frame, cx: &mut Context<Self>) -> AnyElement {
        let tokens = frame.theme.tokens();
        let roles = &tokens.roles;
        let i18n = &frame.i18n;
        let shown = &frame.shown;
        let compact = rail::compact(frame.viewport_width);
        let favorite = shown.selected.summary.is_favorite;
        let is_video = frame.kind.is_video();
        let rail_interactive = frame.rail_visible && !frame.media_inert;

        let heart_label = if favorite {
            "lightbox.favorite.remove"
        } else {
            "lightbox.favorite.add"
        };
        let mut heart = Button::icon(FAVORITE_ID, IconName::Heart, i18n.t(heart_label))
            .size(rail::BUTTON_SIZE)
            .borderless(true)
            .active(favorite)
            .inert(frame.media_inert)
            .debug_selector(FAVORITE_ID)
            .theme(frame.theme)
            .disabled(shown.favorite_pending)
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                if this.rail_click_counts(event) {
                    this.command(LightboxCommand::ToggleFavorite, cx);
                }
            }));
        if rail_interactive {
            heart = heart
                .tooltip_content(TooltipContent::tier1(i18n.t(heart_label)))
                .tooltip_placement(TooltipPlacement::Top);
        }

        let mut reset = Button::icon(
            RESET_ZOOM_ID,
            IconName::ResetZoom,
            i18n.t("lightbox.resetZoom"),
        )
        .size(rail::BUTTON_SIZE)
        .borderless(true)
        .inert(frame.media_inert)
        .debug_selector(RESET_ZOOM_ID)
        .theme(frame.theme)
        .disabled(is_video || !frame.is_zoomed)
        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
            if this.rail_click_counts(event) {
                this.update_session(window, cx, |session, _| session.controls_mut().reset());
            }
        }));
        if rail_interactive {
            reset = reset
                .tooltip_content(TooltipContent::tier2_with_shortcut(
                    i18n.t("lightbox.resetZoom"),
                    i18n.t("tooltips.resetZoomHint"),
                    "0",
                ))
                .tooltip_placement(TooltipPlacement::Top);
        }

        let zoom_badge = (frame.is_zoomed && !is_video).then(|| {
            let pct = (frame.zoom * 100.0).round() as u32;
            div()
                .debug_selector(|| ZOOM_BADGE_SELECTOR.to_owned())
                .flex()
                .flex_none()
                .items_center()
                .h(px(rail::ZOOM_BADGE_HEIGHT))
                .px(px(rail::ZOOM_BADGE_PADDING_X))
                .rounded(px(RADII.xs))
                .border_1()
                .border_color(color(roles.accent_border))
                .bg(color(roles.accent_subtle))
                .font_family(fonts::MONO)
                .text_size(px(rail::SUMMARY_TEXT.size))
                .line_height(px(rail::SUMMARY_TEXT.line_height_px()))
                .font_weight(weight(TYPOGRAPHY.weight_semibold))
                .text_color(color(roles.accent_text))
                .child(format!("{pct}%"))
        });

        let nav_disabled = shown.total <= 1 || frame.deleting || frame.confirm_open;
        let mut prev = Button::icon(
            PREV_ID,
            IconName::ChevronLeft,
            i18n.t("tooltips.previousItem"),
        )
        .size(rail::BUTTON_SIZE)
        .borderless(true)
        .inert(frame.media_inert)
        .debug_selector(PREV_ID)
        .theme(frame.theme)
        .disabled(nav_disabled)
        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
            if this.rail_click_counts(event) {
                // ADR 0069: pointer clicks on `<`/`>` must keep `dialog_focus` so
                // `←`/`→` keep navigating immediately.
                if !matches!(event, ClickEvent::Keyboard(_)) {
                    this.focus_dialog(window, cx);
                }
                this.command(LightboxCommand::Previous, cx);
            }
        }));
        if rail_interactive {
            prev = prev
                .tooltip_content(TooltipContent::with_shortcut(
                    i18n.t("tooltips.previousItem"),
                    "←",
                ))
                .tooltip_placement(TooltipPlacement::Top);
        }

        let mut next = Button::icon(NEXT_ID, IconName::ChevronRight, i18n.t("tooltips.nextItem"))
            .size(rail::BUTTON_SIZE)
            .borderless(true)
            .inert(frame.media_inert)
            .debug_selector(NEXT_ID)
            .theme(frame.theme)
            .disabled(nav_disabled)
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if this.rail_click_counts(event) {
                    if !matches!(event, ClickEvent::Keyboard(_)) {
                        this.focus_dialog(window, cx);
                    }
                    this.command(LightboxCommand::Next, cx);
                }
            }));
        if rail_interactive {
            next = next
                .tooltip_content(TooltipContent::with_shortcut(
                    i18n.t("tooltips.nextItem"),
                    "→",
                ))
                .tooltip_placement(TooltipPlacement::Top);
        }

        let summary_label = media_summary(&shown.selected, i18n).join(" · ");
        let position_text = shown.position_text(i18n).unwrap_or_else(|| "—".to_owned());
        let hover_bg = color(roles.bg_hover);
        let hover_fg = color(roles.text_primary);
        let mut counter = div()
            .id(SUMMARY_SELECTOR)
            .debug_selector(|| SUMMARY_SELECTOR.to_owned())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .min_w(px(rail::COUNTER_MIN_WIDTH))
            .h(px(rail::COUNTER_HEIGHT))
            .px(px(rail::COUNTER_PADDING_X))
            .rounded(px(RADII.xs))
            .font_family(fonts::MONO)
            .text_size(px(rail::SUMMARY_TEXT.size))
            .line_height(px(rail::SUMMARY_TEXT.line_height_px()))
            .font_weight(weight(TYPOGRAPHY.weight_medium))
            .text_color(color(roles.text_secondary))
            .whitespace_nowrap()
            .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
            .child(position_text);
        if rail_interactive {
            counter = counter.tooltip_content(
                TooltipContent::live(summary_label, Some(i18n.t("tooltips.positionHint"))),
                TooltipPlacement::Top,
                cx,
            );
        }

        let nav_cluster = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(rail::NAV_CLUSTER_GAP))
            .child(hooks::target(Target::Button("tooltips.previousItem"), prev))
            .child(counter)
            .child(hooks::target(Target::Button("tooltips.nextItem"), next));

        // Fullscreen on the Action Rail is HIDDEN in video mode so two Fullscreen buttons
        // never stack (the integrated video bar owns Video Fullscreen, D12).
        let fullscreen = (!is_video).then(|| {
            let fs_key = if frame.fullscreen {
                "tooltips.exitFullscreen"
            } else {
                "tooltips.fullscreen"
            };
            let mut button = Button::icon(
                FULLSCREEN_ID,
                IconName::Fullscreen,
                i18n.t("lightbox.toggleFullscreen"),
            )
            .size(rail::BUTTON_SIZE)
            .borderless(true)
            .active(frame.fullscreen)
            .inert(frame.media_inert)
            .debug_selector(FULLSCREEN_ID)
            .theme(frame.theme)
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if this.rail_click_counts(event) {
                    this.toggle_fullscreen(window, cx);
                }
            }));
            if rail_interactive {
                button = button
                    .tooltip_content(TooltipContent::with_shortcut(i18n.t(fs_key), "F"))
                    .tooltip_placement(TooltipPlacement::Top);
            }
            button
        });

        let mut delete_btn =
            Button::icon(DELETE_ID, IconName::Trash, i18n.t("lightbox.deleteMedia"))
                .size(rail::BUTTON_SIZE)
                .borderless(true)
                .danger_subtle(true)
                .inert(frame.media_inert)
                .track_focus(&self.delete_focus)
                .debug_selector(DELETE_ID)
                .theme(frame.theme)
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    if this.rail_click_counts(event) {
                        this.toggle_delete_confirm(window, cx);
                    }
                }));
        if rail_interactive {
            delete_btn = delete_btn
                .tooltip_content(TooltipContent::tier2(
                    i18n.t("tooltips.deleteFromDisk"),
                    i18n.t("tooltips.deleteFromDiskHint"),
                ))
                .tooltip_placement(TooltipPlacement::Top);
        }
        let delete_bounds = self.delete_button_bounds.clone();
        let delete = div()
            .relative()
            .flex_none()
            .child(hooks::target(
                Target::Button("lightbox.deleteMedia"),
                delete_btn,
            ))
            .child(
                canvas(
                    move |laid, _, _| delete_bounds.set(Some(laid)),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );

        let divider = || {
            div()
                .flex_none()
                .w(px(1.0))
                .h(px(rail::DIVIDER_HEIGHT))
                .mx(px(rail::DIVIDER_MARGIN_X))
                .bg(color(roles.border_default))
        };

        let heart = hooks::target(Target::Button(heart_label), heart);
        let rail_bounds = self.rail_bounds.clone();
        let island = div()
            .id(RAIL_SELECTOR)
            .debug_selector(|| RAIL_SELECTOR.to_owned())
            // After the floating buttons in the Tab order (`LightboxView::render`).
            .tab_group()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .max_w_full()
            .border_1()
            .border_color(color(roles.border_default))
            .bg(color(roles.bg_elevated))
            .shadow(fading_shadows(
                tokens.shadows.lg,
                roles.bg_elevated,
                frame.rail_opacity,
            ))
            .child(
                canvas(
                    move |laid, _, _| rail_bounds.set(Some(laid)),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .when(frame.rail_visible, |island| {
                island
                    .block_mouse_except_scroll()
                    .on_scroll(cx.listener(Self::floating_wheel))
            })
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                this.rail_hover(*hovered, window, cx)
            }));

        // Compact (< 640px): 2-row card (`RADII.lg = 12px`) with `[ ‹ 3 / 30 › ]` on row 1
        // and actions on row 2.
        let island = if compact {
            island
                .flex_col()
                .gap(px(rail::COMPACT_ISLAND_GAP))
                .px(px(rail::COMPACT_ISLAND_PADDING_X))
                .py(px(rail::COMPACT_ISLAND_PADDING_Y))
                .rounded(px(rail::COMPACT_RADIUS))
                .child(nav_cluster)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(rail::COMPACT_ISLAND_GAP))
                        .child(heart)
                        .child(reset)
                        .children(zoom_badge)
                        .children(fullscreen)
                        .child(delete),
                )
        } else {
            island
                .h(px(rail::HEIGHT))
                .gap(px(rail::ISLAND_GAP))
                .px(px(rail::ISLAND_PADDING_X))
                .rounded(px(rail::RADIUS))
                .child(heart)
                .child(reset)
                .children(zoom_badge)
                .child(divider())
                .child(nav_cluster)
                .child(divider())
                .children(fullscreen)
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

    /// Anchored `280px` Delete Confirmation popover (`RADII.md = 8px`, `bg_elevated`,
    /// `border_strong`, `shadows.lg` via `shadows_beneath`, `130ms`/`90ms` + `Busy::UiTransition`),
    /// positioned `8px` above `🗑` on `layers::priority::LIGHTBOX_POPOVER`.
    pub(super) fn delete_popover(
        &mut self,
        frame: &Frame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !frame.confirm_present {
            return None;
        }
        let tokens = frame.theme.tokens();
        let roles = &tokens.roles;
        let i18n = &frame.i18n;
        let file_name = frame.shown.selected.summary.file_name.clone();
        let word = i18n.t("lightbox.deleteConfirm.confirmWord");
        let label = i18n.t_with(
            "lightbox.deleteConfirm.typeYesLabel",
            &Params::new().with("value", &word),
        );
        let rail_top = self.rail_bounds.get().map(|rail| rail.origin.y);
        let anchor = self
            .delete_button_bounds
            .get()
            .map(|bounds| {
                let top = rail_top.map_or(bounds.origin.y, |rail_y| bounds.origin.y.min(rail_y));
                point(
                    bounds.origin.x + bounds.size.width + px(4.0),
                    top - px(confirm::ANCHOR_GAP),
                )
            })
            .unwrap_or_else(|| {
                point(
                    frame.window_origin.x + px((frame.viewport_width + confirm::WIDTH) * 0.5),
                    frame.window_origin.y
                        + px((frame.viewport_height - stage::BOTTOM_CLEARANCE).max(0.0)),
                )
            });

        let mut popover = div()
            .id(CONFIRM_SELECTOR)
            .when(frame.confirm_open, |el| {
                el.debug_selector(|| CONFIRM_SELECTOR.to_owned())
            })
            .role(Role::Dialog)
            .aria_label(SharedString::from(i18n.t("lightbox.deleteConfirm.heading")))
            .track_focus(&self.confirm_popover_focus)
            .occlude()
            .relative()
            .when(frame.confirm_offset_y != 0.0, |el| {
                el.top(px(frame.confirm_offset_y))
            })
            .opacity(frame.confirm_opacity)
            .w(px(confirm::WIDTH))
            .max_w(px((frame.viewport_width - 16.0).max(0.0)))
            .flex()
            .flex_col()
            .gap(px(confirm::GAP))
            .px(px(confirm::PADDING_X))
            .py(px(confirm::PADDING_Y))
            .rounded(px(confirm::RADIUS))
            .border_1()
            .border_color(color(roles.border_strong))
            .bg(color(roles.bg_elevated))
            .shadow(fading_shadows(
                tokens.shadows.lg,
                roles.bg_elevated,
                frame.confirm_opacity,
            ))
            // Deferred popover paints outside ancestors' text styles: set font explicitly.
            .font_family(fonts::SANS)
            .text_color(color(roles.text_primary))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .text_size(px(TYPOGRAPHY.label_md.size))
                    .line_height(px(TYPOGRAPHY.label_md.line_height_px()))
                    .font_weight(weight(TYPOGRAPHY.weight_semibold))
                    .text_color(color(roles.text_primary))
                    .child(i18n.t("lightbox.deleteConfirm.heading")),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(fonts::MONO)
                            .text_size(px(TYPOGRAPHY.mono_sm.size))
                            .line_height(px(TYPOGRAPHY.mono_sm.line_height_px()))
                            .font_weight(weight(TYPOGRAPHY.weight_medium))
                            .text_color(color(roles.text_primary))
                            .child(file_name),
                    )
                    .child(
                        div()
                            .text_size(px(confirm::POPOVER_DESC_SIZE))
                            .line_height(px(confirm::POPOVER_DESC_LINE_HEIGHT))
                            .text_color(color(roles.text_secondary))
                            .child(i18n.t("lightbox.deleteConfirm.description")),
                    ),
            );

        if let Some(error_alert) = Alert::animated_slot(
            "lightbox-confirm-error-slot",
            frame.confirm_error.clone().map(|error| {
                Alert::new(CONFIRM_ERROR_SELECTOR, error)
                    .tone(AlertTone::Error)
                    .theme(frame.theme)
                    .debug_selector(CONFIRM_ERROR_SELECTOR)
            }),
            window,
            cx,
        ) {
            popover = popover.child(error_alert);
        }

        popover = popover
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(confirm::FIELD_GAP))
                    .child(
                        div()
                            .text_size(px(TYPOGRAPHY.label_xs.size))
                            .line_height(px(TYPOGRAPHY.label_xs.line_height_px()))
                            .font_weight(weight(TYPOGRAPHY.weight_semibold))
                            .text_color(color(roles.text_secondary))
                            .child(label),
                    )
                    .child(
                        div()
                            .debug_selector(|| CONFIRM_INPUT_SELECTOR.to_owned())
                            .on_action(cx.listener(
                                |this, _: &field_actions::Confirm, window, cx| {
                                    this.submit_delete(window, cx);
                                },
                            ))
                            .child(self.confirm_input.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(confirm::BUTTON_GAP))
                    .child(
                        Button::new(CONFIRM_CANCEL_ID, i18n.t("common.cancel"))
                            .variant(ButtonVariant::Secondary)
                            .button_size(ButtonSize::Xs)
                            .debug_selector(CONFIRM_CANCEL_ID)
                            .theme(frame.theme)
                            .disabled(frame.deleting)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_delete_confirm(window, cx);
                            })),
                    )
                    .child(hooks::target(
                        Target::Button("lightbox.deleteConfirm.confirm"),
                        Button::new(CONFIRM_SUBMIT_ID, i18n.t("lightbox.deleteConfirm.confirm"))
                            .variant(ButtonVariant::DangerSolid)
                            .button_size(ButtonSize::Xs)
                            .debug_selector(CONFIRM_SUBMIT_ID)
                            .theme(frame.theme)
                            .disabled(frame.deleting || !frame.can_confirm)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.submit_delete(window, cx)),
                            ),
                    )),
            )
            .when(!frame.confirm_open, |el| {
                el.child(
                    div()
                        .id("lightbox-confirm-inert")
                        .absolute()
                        .inset_0()
                        .occlude(),
                )
            });

        let mut layer = div();
        if frame.confirm_open {
            let deleting = frame.deleting;
            let scrim = div()
                .id(CONFIRM_SCRIM_SELECTOR)
                .debug_selector(|| CONFIRM_SCRIM_SELECTOR.to_owned())
                .occlude()
                .w(px(frame.viewport_width))
                .h(px(frame.viewport_height))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        if !deleting {
                            this.close_delete_confirm(window, cx);
                        }
                    }),
                )
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            layer = layer.child(anchored().position(frame.window_origin).child(scrim));
        }

        Some(
            deferred(
                layer.child(
                    anchored()
                        .position(anchor)
                        .anchor(Anchor::BottomRight)
                        .snap_to_window()
                        .child(popover),
                ),
            )
            .with_priority(layers::priority::LIGHTBOX_POPOVER)
            .into_any_element(),
        )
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
