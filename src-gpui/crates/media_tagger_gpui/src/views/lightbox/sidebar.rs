//! The side panel of the lightbox (`LightboxToolbar.tsx` with `MediaGroupSetter.tsx`,
//! `LightboxTagPanel.tsx`, `LightboxInfoPanel.tsx` and
//! `LightboxDeleteConfirmDialog.tsx`): the header with the file name and the collapse
//! and close buttons, the media group fields, the tag editor with its feedback, the
//! Information panel at the panel's foot (`mt-auto` of the mockup's last section), and
//! the inline delete confirmation at the bottom.
//!
//! In a wide window the panel is a column beside the media; in a narrow one it is a
//! drawer over the media with a scrim behind it. Either way it slides out to the
//! right when it closes and keeps its place until the slide has ended.

use gpui::{
    div, prelude::*, px, relative, AnyElement, ClickEvent, Context, ElementId, MouseButton, Role,
    SharedString, Window,
};
use media_tagger_client::{
    bulk::dock::{random_bits, uuid_v4},
    controls::{AlertTone, ButtonVariant, FocusRing},
    i18n::Params,
    icons::IconName,
    lightbox::{
        info_rows,
        layout::{confirm, info, sidebar},
        LightboxCommand, TagField, TagNotice,
    },
    theme::{ColorRoles, TYPOGRAPHY},
};

use super::{
    Frame, LightboxView, APPLY_GROUP_ID, CLOSE_ID, CONFIRM_CANCEL_ID, CONFIRM_ERROR_SELECTOR,
    CONFIRM_INPUT_SELECTOR, CONFIRM_SELECTOR, CONFIRM_SUBMIT_ID, COPY_GROUP_ID, FILE_NAME_SELECTOR,
    GENERATE_GROUP_ID, GROUP_KEY_SELECTOR, GROUP_ORDER_SELECTOR, GROUP_PANEL_SELECTOR,
    INFO_PANEL_SELECTOR, INFO_SECTION_SELECTOR, INFO_TOGGLE_ID, RETRY_TAGS_ID,
    RETRY_TAG_DETAILS_ID, SIDEBAR_CLOSE_ID, SIDEBAR_SCRIM_SELECTOR, SIDEBAR_SELECTOR,
    SIDEBAR_UPPER_SELECTOR, TAG_DETAILS_FAILED_SELECTOR, TAG_DETAILS_LOADING_SELECTOR,
    TAG_ELSEWHERE_SELECTOR, TAG_FAILED_SELECTOR, TAG_FIELD_HEADING_SELECTOR, TAG_FIELD_SELECTOR,
    TAG_INVALID_SELECTOR, TAG_PANEL_SELECTOR, TAG_SAVING_SELECTOR,
};
use crate::control::hooks::{self, Target};
use crate::ui::focus_visible;
use crate::ui::{
    alert::Alert,
    button::{keyed_focus_handle, Button},
    fonts,
    icon::Icon,
    theme::{color, square_focus_ring, weight, RingBorder},
    tooltip::TooltipExt,
};
use crate::views::tag_editor::suffixed;

/// A section heading: `label-lg` (14/20, 600) in `on_surface`.
fn heading(text: String, roles: &ColorRoles) -> gpui::Div {
    div()
        .flex_none()
        .text_size(px(sidebar::HEADING.size))
        .line_height(px(sidebar::HEADING.line_height_px()))
        .font_family(fonts::SANS)
        .font_weight(weight(TYPOGRAPHY.weight_semibold))
        .text_color(color(roles.on_surface))
        .child(text)
}

impl LightboxView {
    /// The side panel in its place: nothing once it has slid out; in a narrow window
    /// the scrim and the drawer over the media, otherwise a column beside it.
    pub(super) fn sidebar(
        &mut self,
        frame: &Frame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if !frame.sidebar_occupied {
            return Vec::new();
        }
        let tokens = frame.theme.tokens();
        let width = if frame.narrow {
            sidebar::width(frame.shell_width)
        } else {
            sidebar::WIDTH
        };
        let panel = self.sidebar_panel(frame, window, cx);
        // The panel keeps its width while its slot clips what has slid out.
        let shifted = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(-frame.sidebar_shift * width))
            .w(px(width))
            .child(panel);
        if !frame.narrow {
            return vec![div()
                .relative()
                .flex_none()
                .w(px(width))
                .h_full()
                .overflow_hidden()
                .child(shifted)
                .into_any_element()];
        }
        let mut layers = Vec::new();
        if frame.sidebar_open {
            layers.push(
                div()
                    .id(SIDEBAR_SCRIM_SELECTOR)
                    .debug_selector(|| SIDEBAR_SCRIM_SELECTOR.to_owned())
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(color(
                        tokens.scrim().with_alpha_percent(sidebar::SCRIM_PERCENT),
                    ))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.update_session(window, cx, |session, now| {
                                session.close_sidebar(true, now)
                            });
                        }),
                    )
                    .into_any_element(),
            );
        }
        layers.push(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(width))
                .overflow_hidden()
                .child(shifted)
                .into_any_element(),
        );
        layers
    }

    fn sidebar_panel(
        &mut self,
        frame: &Frame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = frame.theme.tokens();
        let roles = &tokens.roles;
        let i18n = &frame.i18n;
        let shown = &frame.shown;
        let file_name = shown.selected.summary.file_name.clone();

        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(sidebar::HEADER_GAP))
            .pb(px(sidebar::HEADER_PADDING_BOTTOM))
            .border_b_1()
            .border_color(color(roles.outline_variant))
            .child(
                div()
                    .id(FILE_NAME_SELECTOR)
                    .debug_selector(|| FILE_NAME_SELECTOR.to_owned())
                    .min_w_0()
                    .truncate()
                    .text_size(px(sidebar::TITLE.size))
                    .line_height(px(sidebar::TITLE.line_height_px()))
                    .font_weight(weight(TYPOGRAPHY.weight_semibold))
                    .text_color(color(roles.on_surface))
                    // The whole name, which the line may cut short.
                    .text_tooltip(file_name.clone(), cx)
                    .child(file_name),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(sidebar::HEADER_BUTTON_GAP))
                    .child(
                        Button::icon(
                            SIDEBAR_CLOSE_ID,
                            IconName::ArrowLeft,
                            i18n.t("lightbox.closePanel"),
                        )
                        .icon_half_turn(true)
                        .size(sidebar::BUTTON_SIZE)
                        .tooltip(i18n.t("lightbox.closePanel"))
                        .track_focus(&self.sidebar_close_focus)
                        .debug_selector(SIDEBAR_CLOSE_ID)
                        .theme(frame.theme)
                        .disabled(frame.confirm_open || frame.deleting)
                        .on_click(cx.listener(
                            |this, event: &ClickEvent, window, cx| {
                                // A keyboard collapse gives the reopen button the focus.
                                let keyboard = matches!(event, ClickEvent::Keyboard(_));
                                this.update_session(window, cx, |session, now| {
                                    session.close_sidebar(keyboard, now)
                                })
                            },
                        )),
                    )
                    .child(
                        Button::icon(CLOSE_ID, IconName::Close, i18n.t("lightbox.closePreview"))
                            .size(sidebar::BUTTON_SIZE)
                            .tooltip(i18n.t("common.close"))
                            .debug_selector(CLOSE_ID)
                            .theme(frame.theme)
                            .disabled(frame.deleting)
                            .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                    ),
            );

        let group = div()
            .debug_selector(|| GROUP_PANEL_SELECTOR.to_owned())
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(sidebar::SECTION_INNER_GAP))
            .child(heading(i18n.t("lightbox.mediaGroup"), roles))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(sidebar::GROUP_GAP))
                    .child(
                        div()
                            .debug_selector(|| GROUP_KEY_SELECTOR.to_owned())
                            .flex_1()
                            .min_w_0()
                            .child(hooks::target(
                                Target::Field("lightbox-group-key"),
                                self.group_key.clone(),
                            )),
                    )
                    .child(
                        Button::icon(
                            COPY_GROUP_ID,
                            if frame.copy_confirmed {
                                IconName::CheckSquare
                            } else {
                                IconName::Copy
                            },
                            frame.copy_title.clone(),
                        )
                        .size(sidebar::FIELD_BUTTON_SIZE)
                        .radius(sidebar::FIELD_BUTTON_RADIUS)
                        .icon_size(sidebar::FIELD_BUTTON_ICON)
                        .tooltip(frame.copy_title.clone())
                        .active(frame.copy_confirmed)
                        .debug_selector(COPY_GROUP_ID)
                        .theme(frame.theme)
                        .disabled(!frame.can_copy)
                        .on_click(cx.listener(|this, _, window, cx| this.copy_group(window, cx))),
                    )
                    .child(
                        Button::icon(
                            GENERATE_GROUP_ID,
                            IconName::Reset,
                            i18n.t("lightbox.generateGroupAria"),
                        )
                        .size(sidebar::FIELD_BUTTON_SIZE)
                        .radius(sidebar::FIELD_BUTTON_RADIUS)
                        .icon_size(sidebar::FIELD_BUTTON_ICON)
                        .tooltip(i18n.t("bulk.groupModal.generateUuid"))
                        .debug_selector(GENERATE_GROUP_ID)
                        .theme(frame.theme)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.command(
                                LightboxCommand::SetMediaGroupKeyDraft(uuid_v4(random_bits())),
                                cx,
                            )
                        })),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| GROUP_ORDER_SELECTOR.to_owned())
                    .child(hooks::target(
                        Target::Field("lightbox-group-order"),
                        self.group_order.clone(),
                    )),
            )
            .child(hooks::target(
                Target::Button("common.apply"),
                Button::new(APPLY_GROUP_ID, i18n.t("common.apply"))
                    .variant(ButtonVariant::Primary)
                    .height(sidebar::FIELD_HEIGHT)
                    .text_size(TYPOGRAPHY.label_lg.size)
                    .full_width(true)
                    .debug_selector(APPLY_GROUP_ID)
                    .theme(frame.theme)
                    .disabled(shown.group_pending || !shown.group_valid)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.command(LightboxCommand::SaveMediaGroup, cx)
                    })),
            ));

        let status = |selector: &'static str, text: String| {
            div()
                .id(selector)
                .debug_selector(move || selector.to_owned())
                .role(Role::Status)
                .text_size(px(TYPOGRAPHY.label_md.size))
                .line_height(px(TYPOGRAPHY.label_md.line_height_px()))
                .text_color(color(roles.on_surface_variant))
                .child(text)
        };
        let mut tags = div()
            .debug_selector(|| TAG_PANEL_SELECTOR.to_owned())
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(sidebar::TAG_GAP))
            .child(heading(i18n.t("lightbox.taggingHeading"), roles))
            .child(self.editor.clone());
        if frame.tag_invalid {
            tags = tags.child(
                Alert::new(
                    TAG_INVALID_SELECTOR,
                    i18n.t("search.errors.tagInvalidCharacters"),
                )
                .tone(AlertTone::Error)
                .theme(frame.theme)
                .debug_selector(TAG_INVALID_SELECTOR),
            );
        }
        // One field per category, in `position` order, with the category's name over
        // it and its own notice under it (plan "tags v2").
        for bucket in shown.buckets.iter().skip(1) {
            let TagField::Category(id) = bucket.field else {
                continue;
            };
            let Some(editor) = self.editor_of(bucket.field).cloned() else {
                continue;
            };
            let name = bucket.name.clone().unwrap_or_default();
            let notice = self
                .session
                .as_ref()
                .and_then(|session| session.tag_notice_in(bucket.field))
                .map(|notice| match notice {
                    TagNotice::Invalid => (
                        suffixed(TAG_INVALID_SELECTOR, Some(id)),
                        i18n.t("search.errors.tagInvalidCharacters"),
                    ),
                    TagNotice::Elsewhere { tag, category } => {
                        let other = category.and_then(|other| {
                            self.runtime
                                .read(cx)
                                .model()
                                .library()
                                .vocabulary()
                                .category(other)
                                .map(|category| category.name.clone())
                        });
                        let text = match other {
                            Some(other) => i18n.t_with(
                                "lightbox.tagInOtherCategory",
                                &Params::new().with("tag", tag).with("category", &other),
                            ),
                            None => i18n.t_with(
                                "lightbox.tagWithoutCategory",
                                &Params::new().with("tag", tag),
                            ),
                        };
                        (suffixed(TAG_ELSEWHERE_SELECTOR, Some(id)), text)
                    }
                });
            let heading_selector = suffixed(TAG_FIELD_HEADING_SELECTOR, Some(id));
            let field_selector = suffixed(TAG_FIELD_SELECTOR, Some(id));
            tags = tags.child(
                div()
                    .debug_selector(move || field_selector.clone())
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(sidebar::TAG_GAP))
                    .child(
                        div()
                            .debug_selector(move || heading_selector.clone())
                            .text_size(px(TYPOGRAPHY.label_md.size))
                            .line_height(px(TYPOGRAPHY.label_md.line_height_px()))
                            .font_weight(weight(TYPOGRAPHY.weight_semibold))
                            .text_color(color(roles.on_surface_variant))
                            .child(name),
                    )
                    .child(editor)
                    .children(notice.map(|(selector, text)| {
                        let id = SharedString::from(selector.clone());
                        div().debug_selector(move || selector.clone()).child(
                            Alert::new(id, text)
                                .tone(AlertTone::Error)
                                .theme(frame.theme),
                        )
                    })),
            );
        }
        if shown.tag_details_loading {
            tags = tags.child(status(
                TAG_DETAILS_LOADING_SELECTOR,
                i18n.t("lightbox.tagDetailsLoading"),
            ));
        }
        if shown.tag_details_failed {
            tags = tags.child(
                Alert::new(
                    TAG_DETAILS_FAILED_SELECTOR,
                    i18n.t("lightbox.tagDetailsLoadFailed"),
                )
                .tone(AlertTone::Error)
                .title(i18n.t("lightbox.tagDetailsLoadFailedTitle"))
                .theme(frame.theme)
                .debug_selector(TAG_DETAILS_FAILED_SELECTOR)
                .child(
                    Button::new(RETRY_TAG_DETAILS_ID, i18n.t("lightbox.retryTagDetails"))
                        .debug_selector(RETRY_TAG_DETAILS_ID)
                        .theme(frame.theme)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.command(LightboxCommand::RetryDetails, cx)
                        })),
                ),
            );
        }
        if shown.tag_saving {
            tags = tags.child(status(TAG_SAVING_SELECTOR, i18n.t("lightbox.tagSaving")));
        }
        if shown.tag_failed {
            tags = tags.child(
                Alert::new(TAG_FAILED_SELECTOR, i18n.t("bulk.panel.tagSaveFailed"))
                    .tone(AlertTone::Error)
                    .title(i18n.t("bulk.panel.saveFailedTitle"))
                    .theme(frame.theme)
                    .debug_selector(TAG_FAILED_SELECTOR)
                    .child(
                        Button::new(RETRY_TAGS_ID, i18n.t("lightbox.retryTagSave"))
                            .debug_selector(RETRY_TAGS_ID)
                            .theme(frame.theme)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.command(LightboxCommand::RetryTags, cx)
                            })),
                    ),
            );
        }

        let info_toggle = {
            let id = ElementId::from(INFO_TOGGLE_ID);
            let focus = keyed_focus_handle(&id, window, cx);
            let focus_visible = focus_visible::ring_shows(&focus, window, cx);
            div()
                .id(id)
                .debug_selector(|| INFO_TOGGLE_ID.to_owned())
                .role(Role::Button)
                .aria_expanded(frame.info_open)
                .track_focus(&focus)
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .pt(px(sidebar::INFO_TOGGLE_PADDING_TOP))
                .border_t_1()
                .border_color(color(roles.outline_variant))
                .text_size(px(sidebar::HEADING.size))
                .line_height(px(sidebar::HEADING.line_height_px()))
                .font_weight(weight(TYPOGRAPHY.weight_semibold))
                .text_color(color(roles.on_surface))
                .cursor_pointer()
                .when(focus_visible, |toggle| {
                    // The toggle has no radius and a border above it only (`border-t`).
                    toggle.child(square_focus_ring(
                        FocusRing::base(tokens),
                        RingBorder::top(1.0),
                    ))
                })
                .on_click(cx.listener(|this, _, window, cx| {
                    this.update_session(window, cx, |session, _| session.toggle_info())
                }))
                .child(i18n.t("lightbox.infoHeading"))
                .child(
                    Icon::new(if frame.info_open {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    })
                    .size(sidebar::INFO_CHEVRON_SIZE)
                    .color(color(roles.on_surface_variant)),
                )
        };

        // Information sits at the foot of the panel: its auto top margin takes the room
        // the sections above leave, and is nothing once they fill the panel and it
        // scrolls.
        let mut information = div()
            .debug_selector(|| INFO_SECTION_SELECTOR.to_owned())
            .flex()
            .flex_col()
            .flex_none()
            .mt_auto()
            .gap(px(info::GAP))
            .child(info_toggle);
        if frame.info_open {
            // A grid of a 100 px label column and the values in `mono-sm`.
            information = information.child(
                div()
                    .debug_selector(|| INFO_PANEL_SELECTOR.to_owned())
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(info::ROW_GAP))
                    .children(info_rows(&shown.selected, i18n).into_iter().map(|row| {
                        div()
                            .flex()
                            .items_start()
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(info::LABEL_WIDTH))
                                    .text_size(px(info::LABEL.size))
                                    .line_height(px(info::LABEL.line_height_px()))
                                    .text_color(color(roles.on_surface_variant))
                                    .child(row.label),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(fonts::MONO)
                                    .text_size(px(info::VALUE.size))
                                    // On the label's line: the value's step is shorter.
                                    .line_height(px(info::LABEL.line_height_px()))
                                    .font_weight(weight(TYPOGRAPHY.weight_medium))
                                    .text_color(color(roles.on_surface))
                                    .child(row.value),
                            )
                    })),
            );
        }

        let upper = div()
            .id(SIDEBAR_UPPER_SELECTOR)
            .debug_selector(|| SIDEBAR_UPPER_SELECTOR.to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .track_scroll(&self.sidebar_scroll.handle)
            .overflow_y_scroll()
            .gap(px(sidebar::SECTION_GAP))
            .pr(px(sidebar::SCROLL_PADDING_RIGHT))
            .child(group)
            .child(tags)
            .child(information)
            .child(self.sidebar_scroll.bar_element());

        let mut panel = div()
            .id(SIDEBAR_SELECTOR)
            .debug_selector(|| SIDEBAR_SELECTOR.to_owned())
            .aria_label(SharedString::from(i18n.t("lightbox.sidebarAria")))
            // What the panel contains has the focus or not (`sidebar_focused`).
            .track_focus(&self.sidebar_focus)
            // After the media column in the Tab order (`LightboxView::render`).
            .tab_group()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(sidebar::gap(frame.viewport_width)))
            .p(px(sidebar::padding(frame.viewport_width)))
            .border_l_1()
            .border_color(color(roles.outline_variant))
            .bg(color(sidebar::fill(tokens)))
            // The panel lies against the dialog's right edge: its corners follow the
            // dialog's (ADR 0070: nothing square in a rounded corner).
            .rounded_tr(px(frame.corner_radius))
            .rounded_br(px(frame.corner_radius))
            .text_color(color(roles.on_surface))
            // A press on the drawer is none on the scrim or the media beneath it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(header)
            .child(upper);

        if frame.confirm_open {
            let compact = sidebar::compact(frame.viewport_width);
            let word = i18n.t("lightbox.deleteConfirm.confirmWord");
            let label = i18n.t_with(
                "lightbox.deleteConfirm.typeYesLabel",
                &Params::new().with("value", &word),
            );
            let mut section = div()
                .id(CONFIRM_SELECTOR)
                .debug_selector(|| CONFIRM_SELECTOR.to_owned())
                .aria_label(SharedString::from(i18n.t("lightbox.deleteConfirm.heading")))
                .flex()
                .flex_col()
                // It gives way in a short drawer and scrolls (the header and the
                // panel's padding keep their room).
                .flex_shrink_1()
                .min_h_0()
                .track_scroll(&self.confirm_scroll.handle)
                .overflow_y_scroll()
                .max_h(px((frame.viewport_height
                    - sidebar::CONFIRM_VIEWPORT_INSET)
                    .max(0.0)))
                .gap(px(if compact {
                    confirm::COMPACT_GAP
                } else {
                    confirm::GAP
                }))
                .rounded(px(confirm::RADIUS))
                .border_1()
                .border_color(color(
                    roles.error.with_alpha_percent(confirm::BORDER_PERCENT),
                ))
                .bg(color(
                    roles
                        .error_container
                        .with_alpha_percent(confirm::BACKGROUND_PERCENT),
                ))
                .p(px(if compact {
                    confirm::COMPACT_PADDING
                } else {
                    confirm::PADDING
                }))
                .child(heading(i18n.t("lightbox.deleteConfirm.heading"), roles))
                .child(
                    div()
                        .text_size(px(confirm::DESCRIPTION_SIZE))
                        .line_height(relative(confirm::DESCRIPTION_LINE_HEIGHT))
                        .text_color(color(roles.on_surface_variant))
                        .child(i18n.t("lightbox.deleteConfirm.description")),
                );
            if let Some(error) = frame.confirm_error.clone() {
                section = section.child(
                    Alert::new(CONFIRM_ERROR_SELECTOR, error)
                        .tone(AlertTone::Error)
                        .theme(frame.theme)
                        .debug_selector(CONFIRM_ERROR_SELECTOR),
                );
            }
            section = section
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(confirm::FIELD_GAP))
                        .child(
                            div()
                                .text_size(px(TYPOGRAPHY.label_md.size))
                                .line_height(px(TYPOGRAPHY.label_md.line_height_px()))
                                .font_weight(weight(TYPOGRAPHY.weight_semibold))
                                .text_color(color(roles.on_surface_variant))
                                .child(label),
                        )
                        .child(
                            div()
                                .debug_selector(|| CONFIRM_INPUT_SELECTOR.to_owned())
                                .child(self.confirm_input.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(confirm::BUTTON_GAP))
                        .child(
                            Button::new(CONFIRM_CANCEL_ID, i18n.t("common.cancel"))
                                .debug_selector(CONFIRM_CANCEL_ID)
                                .theme(frame.theme)
                                .disabled(frame.deleting)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.update_session(window, cx, |session, now| {
                                        session.close_delete_confirm(now);
                                    })
                                })),
                        )
                        .child(hooks::target(
                            Target::Button("lightbox.deleteConfirm.confirm"),
                            Button::new(
                                CONFIRM_SUBMIT_ID,
                                i18n.t("lightbox.deleteConfirm.confirm"),
                            )
                            .variant(ButtonVariant::Danger)
                            .debug_selector(CONFIRM_SUBMIT_ID)
                            .theme(frame.theme)
                            .disabled(frame.deleting || !frame.can_confirm)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.submit_delete(window, cx)),
                            ),
                        )),
                );
            panel = panel.child(section.child(self.confirm_scroll.bar_element()));
        }
        // Sliding out: still drawn, no longer interactive (`inert`).
        if !frame.sidebar_open {
            panel = panel.child(
                div()
                    .id("lightbox-sidebar-inert")
                    .absolute()
                    .inset_0()
                    .occlude(),
            );
        }
        panel.into_any_element()
    }
}
