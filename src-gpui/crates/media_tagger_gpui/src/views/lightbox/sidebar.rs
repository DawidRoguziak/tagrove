//! The Inspector sidebar of the lightbox (`docs/design/layouts.md` §3):
//! - Fixed `328px` docked column (`>= 768px`, slides in `150ms` / out `110ms` +
//!   `Busy::UiTransition` with fixed inner width so text never reflows) or overlay drawer
//!   (`< 768px`, slide + opacity `150ms`/`110ms` + `Busy::UiTransition`).
//! - `46px` header with truncated filename (full filename in Tier 3 mono tooltip),
//!   collapse `[→]` and close `[×]` icon buttons.
//! - Scrollable middle workspace with:
//!   - Media Group section on shared [`Disclosure`] (collapsed by default when unassigned,
//!     expanded when assigned; key + `Copy` + `Generate UUID` + `Order` + Primary `Apply`).
//!   - Tagging section with `N tags` count, `Collapse all`/`Expand all` toggle, quick
//!     category filter (`>= 2` categories), collapsible category buckets with
//!     `TagChipSize::Editor` (`24px`), `TagNotice::Elsewhere`, and save error alerts.
//! - Information section pinned at the foot on shared [`Disclosure`]
//!   (`DisclosureStyle::Flush`, collapsed by default) with 2-column mono metadata table
//!   and `Copy full path` (`1600ms` confirmation).
//!
//! Delete confirmation lives in the anchored popover over the Action Rail's `🗑` button
//! (`stage.rs`, ADR 0086), never inside the sidebar.

use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, ElementId, MouseButton, Role,
    SharedString, Window,
};
use media_tagger_client::{
    bulk::dock::{random_bits, uuid_v4},
    controls::{
        AlertTone, ButtonSize, ButtonVariant, DisclosureStyle, FocusRing, TooltipContent,
        TooltipPlacement,
    },
    i18n::Params,
    icons::IconName,
    lightbox::{
        info_rows,
        layout::{info, sidebar},
        media_summary, LightboxCommand, TagField, TagNotice,
    },
    theme::{ColorRoles, RADII, TYPOGRAPHY},
};

use super::{
    Frame, LightboxView, APPLY_GROUP_ID, CATEGORY_FILTER_SELECTOR, CLOSE_ID, COPY_GROUP_ID,
    COPY_PATH_ID, FILE_NAME_SELECTOR, GENERATE_GROUP_ID, GROUP_KEY_SELECTOR, GROUP_ORDER_SELECTOR,
    GROUP_PANEL_BODY_SELECTOR, GROUP_PANEL_SELECTOR, GROUP_TOGGLE_ID, INFO_PANEL_SELECTOR,
    INFO_SECTION_SELECTOR, INFO_TOGGLE_ID, RETRY_TAGS_ID, RETRY_TAG_DETAILS_ID, SIDEBAR_CLOSE_ID,
    SIDEBAR_SCRIM_SELECTOR, SIDEBAR_SELECTOR, SIDEBAR_UPPER_SELECTOR, TAG_COUNT_SELECTOR,
    TAG_DETAILS_FAILED_SELECTOR, TAG_DETAILS_LOADING_SELECTOR, TAG_ELSEWHERE_SELECTOR,
    TAG_FAILED_SELECTOR, TAG_FIELD_HEADING_SELECTOR, TAG_FIELD_SELECTOR, TAG_INVALID_SELECTOR,
    TAG_PANEL_SELECTOR, TAG_SAVING_SELECTOR, TOGGLE_ALL_CATEGORIES_ID,
};
use crate::control::hooks::{self, Target};
use crate::ui::{
    alert::Alert,
    button::{keyed_focus_handle, Button},
    disclosure::Disclosure,
    focus_visible, fonts,
    icon::Icon,
    theme::{color, focus_ring, weight, RingBorder},
    tooltip::TooltipExt,
};
use crate::views::tag_editor::suffixed;

/// A section label: `label-sm` uppercase micro label in `text_muted`.
fn section_label(text: String, roles: &ColorRoles) -> gpui::Div {
    div()
        .flex_none()
        .text_size(px(TYPOGRAPHY.label_sm.size))
        .line_height(px(TYPOGRAPHY.label_sm.line_height_px()))
        .font_family(fonts::SANS)
        .font_weight(weight(TYPOGRAPHY.weight_semibold))
        .text_color(color(roles.text_muted))
        .child(text.to_uppercase())
}

impl LightboxView {
    /// The side panel in its place: nothing once closed (`!frame.sidebar_occupied`).
    /// - Docked (`>= 768px`): outer slot slides `328px <-> 0px` (`150ms ease-out` in /
    ///   `110ms ease-in` out) at full opacity over a fixed-width `328px` inner panel.
    /// - Drawer (`< 768px`): slide + opacity (`150ms`/`110ms`) over a translucent scrim.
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
        if !frame.narrow {
            // Docked inspector: outer slot slides cleanly (`328px <-> 0px`) while the
            // inner panel keeps a fixed `328px` width so content never wraps mid-slide.
            let visible_width = (width * (1.0 - frame.sidebar_shift)).round().max(0.0);
            return vec![div()
                .relative()
                .flex_none()
                .w(px(visible_width))
                .h_full()
                .overflow_hidden()
                .child(div().flex_none().w(px(width)).h_full().child(panel))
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
                        tokens
                            .roles
                            .scrim
                            .with_alpha_percent(sidebar::SCRIM_PERCENT),
                    ))
                    .opacity(frame.sidebar_opacity)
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
        let shifted = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(-frame.sidebar_shift * width))
            .w(px(width))
            .opacity(frame.sidebar_opacity)
            .child(panel);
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

        // ----- Header (46px): truncated filename + [→] + [×] -----
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(sidebar::HEADER_HEIGHT))
            .pl(px(16.))
            .pr(px(12.))
            .gap(px(sidebar::HEADER_GAP))
            .border_b_1()
            .border_color(color(roles.border_subtle))
            .child(
                div()
                    .id(FILE_NAME_SELECTOR)
                    .debug_selector(|| FILE_NAME_SELECTOR.to_owned())
                    .min_w_0()
                    .truncate()
                    .text_size(px(sidebar::TITLE.size))
                    .line_height(px(sidebar::TITLE.line_height_px()))
                    .font_weight(weight(TYPOGRAPHY.weight_semibold))
                    .text_color(color(roles.text_primary))
                    .tooltip_content(
                        TooltipContent::mono(file_name.clone()),
                        TooltipPlacement::Bottom,
                        cx,
                    )
                    .child(file_name),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(sidebar::HEADER_BUTTON_GAP))
                    .child(hooks::target(
                        Target::Button("lightbox.closePanel"),
                        Button::icon(
                            SIDEBAR_CLOSE_ID,
                            IconName::ArrowLeft,
                            i18n.t("lightbox.closePanel"),
                        )
                        .icon_half_turn(true)
                        .size(sidebar::BUTTON_SIZE)
                        .radius(RADII.sm)
                        .icon_size(14.0)
                        .borderless(true)
                        .tooltip_content(TooltipContent::tier1(i18n.t("tooltips.hideInspector")))
                        .tooltip_placement(TooltipPlacement::Bottom)
                        .track_focus(&self.sidebar_close_focus)
                        .debug_selector(SIDEBAR_CLOSE_ID)
                        .theme(frame.theme)
                        .disabled(frame.deleting)
                        .on_click(cx.listener(
                            |this, event: &ClickEvent, window, cx| {
                                // A keyboard collapse gives the reopen button the focus.
                                let keyboard = matches!(event, ClickEvent::Keyboard(_));
                                this.update_session(window, cx, |session, now| {
                                    session.close_sidebar(keyboard, now)
                                })
                            },
                        )),
                    ))
                    .child(
                        Button::icon(CLOSE_ID, IconName::Close, i18n.t("lightbox.closePreview"))
                            .size(sidebar::BUTTON_SIZE)
                            .radius(RADII.sm)
                            .icon_size(14.0)
                            .borderless(true)
                            .tooltip_content(
                                TooltipContent::tier1(i18n.t("tooltips.closePreview"))
                                    .shortcut("Esc"),
                            )
                            .tooltip_placement(TooltipPlacement::Bottom)
                            .debug_selector(CLOSE_ID)
                            .theme(frame.theme)
                            .disabled(frame.deleting)
                            .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                    ),
            );

        // ----- Media Group (shared Disclosure) -----
        let assigned_group = shown
            .selected
            .summary
            .media_group_key
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty());
        let has_group = assigned_group.is_some();
        let group_summary = assigned_group
            .map(str::to_owned)
            .unwrap_or_else(|| i18n.t("lightbox.mediaGroupUnassigned"));

        let copy_tooltip = if frame.copy_confirmed {
            TooltipContent::tier2(
                i18n.t("tooltips.copied"),
                i18n.t("tooltips.copyGroupKeyHint"),
            )
        } else if frame.can_copy {
            TooltipContent::tier2(
                i18n.t("tooltips.copyGroupKey"),
                i18n.t("tooltips.copyGroupKeyHint"),
            )
        } else {
            TooltipContent::tier1(frame.copy_title.clone())
        };

        let group = div()
            .debug_selector(|| GROUP_PANEL_SELECTOR.to_owned())
            .flex()
            .flex_col()
            .flex_none()
            .child(
                Disclosure::new(
                    "lightbox-media-group",
                    &self.group_disclosure,
                    i18n.t("lightbox.mediaGroup"),
                )
                .theme(frame.theme)
                .fade_surface(sidebar::fill(tokens))
                .trigger_selector(GROUP_TOGGLE_ID)
                .trigger_target(GROUP_TOGGLE_ID)
                .panel_selector(GROUP_PANEL_BODY_SELECTOR)
                .summary(group_summary, has_group)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .pt(px(8.))
                        .gap(px(sidebar::SECTION_INNER_GAP))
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
                                            IconName::Check
                                        } else {
                                            IconName::Copy
                                        },
                                        frame.copy_title.clone(),
                                    )
                                    .size(sidebar::FIELD_BUTTON_SIZE)
                                    .radius(sidebar::FIELD_BUTTON_RADIUS)
                                    .icon_size(sidebar::FIELD_BUTTON_ICON)
                                    .tooltip_content(copy_tooltip)
                                    .tooltip_placement(TooltipPlacement::Top)
                                    .active(frame.copy_confirmed)
                                    .debug_selector(COPY_GROUP_ID)
                                    .theme(frame.theme)
                                    .disabled(!frame.can_copy)
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.copy_group(window, cx),
                                    )),
                                )
                                .child(
                                    Button::icon(
                                        GENERATE_GROUP_ID,
                                        IconName::Sparkles,
                                        i18n.t("lightbox.generateGroupAria"),
                                    )
                                    .size(sidebar::FIELD_BUTTON_SIZE)
                                    .radius(sidebar::FIELD_BUTTON_RADIUS)
                                    .icon_size(sidebar::FIELD_BUTTON_ICON)
                                    .tooltip_content(TooltipContent::tier2(
                                        i18n.t("tooltips.generateGroupKey"),
                                        i18n.t("tooltips.generateGroupKeyHint"),
                                    ))
                                    .tooltip_placement(TooltipPlacement::Top)
                                    .debug_selector(GENERATE_GROUP_ID)
                                    .theme(frame.theme)
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.command(
                                                LightboxCommand::SetMediaGroupKeyDraft(uuid_v4(
                                                    random_bits(),
                                                )),
                                                cx,
                                            )
                                        },
                                    )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(sidebar::GROUP_GAP))
                                .child(
                                    div()
                                        .id("lightbox-group-order-wrap")
                                        .debug_selector(|| GROUP_ORDER_SELECTOR.to_owned())
                                        .flex_1()
                                        .min_w_0()
                                        .tooltip_content(
                                            TooltipContent::tier2(
                                                i18n.t("tooltips.groupPosition"),
                                                i18n.t("tooltips.groupPositionHint"),
                                            ),
                                            TooltipPlacement::Top,
                                            cx,
                                        )
                                        .child(hooks::target(
                                            Target::Field("lightbox-group-order"),
                                            self.group_order.clone(),
                                        )),
                                )
                                .child(hooks::target(
                                    Target::Button("common.apply"),
                                    Button::new(APPLY_GROUP_ID, i18n.t("common.apply"))
                                        .variant(ButtonVariant::Primary)
                                        .button_size(ButtonSize::Sm)
                                        .height(sidebar::FIELD_HEIGHT)
                                        .debug_selector(APPLY_GROUP_ID)
                                        .theme(frame.theme)
                                        .disabled(shown.group_pending || !shown.group_valid)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.command(LightboxCommand::SaveMediaGroup, cx)
                                        })),
                                )),
                        ),
                ),
            );

        // ----- Tagging section -----
        let status = |selector: &'static str, text: String| {
            div()
                .id(selector)
                .debug_selector(move || selector.to_owned())
                .role(Role::Status)
                .text_size(px(TYPOGRAPHY.label_sm.size))
                .line_height(px(TYPOGRAPHY.label_sm.line_height_px()))
                .text_color(color(roles.text_secondary))
                .child(text)
        };

        let total_tags: usize = shown.buckets.iter().map(|bucket| bucket.tags.len()).sum();
        let has_categories = shown.buckets.len() >= 2;
        let show_category_filter = shown.buckets.len() >= 3;
        let all_collapsed = has_categories
            && shown
                .buckets
                .iter()
                .all(|bucket| self.collapsed_buckets.contains(&bucket.field));
        let filter_query = if show_category_filter {
            self.category_filter.read(cx).text().trim().to_lowercase()
        } else {
            String::new()
        };

        let tagging_header = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(section_label(i18n.t("lightbox.taggingHeading"), roles))
                    .child(
                        div()
                            .debug_selector(|| TAG_COUNT_SELECTOR.to_owned())
                            .font_family(fonts::MONO)
                            .text_size(px(TYPOGRAPHY.mono_sm.size))
                            .line_height(px(TYPOGRAPHY.mono_sm.line_height_px()))
                            .text_color(color(roles.text_muted))
                            .child(format_tag_count(i18n, total_tags)),
                    ),
            )
            .when(has_categories, |row| {
                let label = if all_collapsed {
                    i18n.t("lightbox.expandAll")
                } else {
                    i18n.t("lightbox.collapseAll")
                };
                let tip = if all_collapsed {
                    i18n.t("tooltips.expandAllCategories")
                } else {
                    i18n.t("tooltips.collapseAllCategories")
                };
                let bucket_fields: Vec<TagField> =
                    shown.buckets.iter().map(|bucket| bucket.field).collect();
                row.child(
                    Button::new(TOGGLE_ALL_CATEGORIES_ID, label)
                        .variant(ButtonVariant::Ghost)
                        .button_size(ButtonSize::Xs)
                        .tooltip_content(TooltipContent::tier1(tip))
                        .tooltip_placement(TooltipPlacement::Left)
                        .debug_selector(TOGGLE_ALL_CATEGORIES_ID)
                        .theme(frame.theme)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if all_collapsed {
                                this.collapsed_buckets.clear();
                            } else {
                                this.collapsed_buckets.extend(bucket_fields.iter().copied());
                            }
                            cx.notify();
                        })),
                )
            });

        let mut tags = div()
            .debug_selector(|| TAG_PANEL_SELECTOR.to_owned())
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(sidebar::TAG_GAP))
            .child(tagging_header);

        if show_category_filter {
            tags = tags.child(
                div()
                    .debug_selector(|| CATEGORY_FILTER_SELECTOR.to_owned())
                    .child(self.category_filter.clone()),
            );
        }

        if !has_categories {
            // Single uncategorized editor: render cleanly with no collapsible wrapper.
            tags = tags.child(self.editor.clone());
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
        } else {
            // Collapsible buckets (General + each category in `position` order).
            for bucket in &shown.buckets {
                let (bucket_id, title, heading_selector, field_selector, editor) =
                    match bucket.field {
                        TagField::General => (
                            SharedString::from("lightbox-bucket-general"),
                            i18n.t("lightbox.generalCategory"),
                            None,
                            None,
                            self.editor.clone(),
                        ),
                        TagField::Category(id) => {
                            let Some(editor) = self.editor_of(bucket.field).cloned() else {
                                continue;
                            };
                            (
                                SharedString::from(format!("lightbox-bucket-category-{id}")),
                                bucket.name.clone().unwrap_or_default(),
                                Some(suffixed(TAG_FIELD_HEADING_SELECTOR, Some(id))),
                                Some(suffixed(TAG_FIELD_SELECTOR, Some(id))),
                                editor,
                            )
                        }
                    };
                if !filter_query.is_empty() {
                    let title_match = title.to_lowercase().contains(&filter_query);
                    let tag_match = bucket
                        .tags
                        .iter()
                        .any(|tag| tag.to_lowercase().contains(&filter_query));
                    if !title_match && !tag_match {
                        continue;
                    }
                }
                let field = bucket.field;
                let collapsed = self.collapsed_buckets.contains(&field);
                let bucket_count = bucket.tags.len();
                let notice = match field {
                    TagField::General => frame.tag_invalid.then(|| {
                        (
                            TAG_INVALID_SELECTOR.to_owned(),
                            i18n.t("search.errors.tagInvalidCharacters"),
                        )
                    }),
                    TagField::Category(id) => self
                        .session
                        .as_ref()
                        .and_then(|session| session.tag_notice_in(field))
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
                        }),
                };

                let toggle_id = ElementId::from(bucket_id);
                let toggle_focus = keyed_focus_handle(&toggle_id, window, cx);
                let toggle_ring = focus_visible::ring_shows(&toggle_focus, window, cx);
                let bucket_toggle = div()
                    .id(toggle_id)
                    .role(Role::Button)
                    .aria_expanded(!collapsed)
                    .track_focus(&toggle_focus)
                    .relative()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .px(px(6.))
                    .h(px(26.))
                    .rounded(px(RADII.sm))
                    .cursor_pointer()
                    .hover(|el| el.bg(color(roles.bg_hover)))
                    .when(toggle_ring, |el| {
                        el.child(focus_ring(
                            FocusRing::base(tokens),
                            RADII.sm,
                            RingBorder::NONE,
                        ))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.collapsed_buckets.remove(&field) {
                            this.collapsed_buckets.insert(field);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_w_0()
                            .child(
                                Icon::new(IconName::ChevronRight)
                                    .size(12.0)
                                    .rotate_turns(if collapsed { 0.0 } else { 0.25 })
                                    .color(color(roles.text_muted)),
                            )
                            .child(
                                div()
                                    .when_some(heading_selector, |el, sel| {
                                        el.debug_selector(move || sel.clone())
                                    })
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(TYPOGRAPHY.label_sm.size))
                                    .line_height(px(TYPOGRAPHY.label_sm.line_height_px()))
                                    .font_weight(weight(TYPOGRAPHY.weight_semibold))
                                    .text_color(color(roles.text_secondary))
                                    .child(title),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_family(fonts::MONO)
                            .text_size(px(TYPOGRAPHY.mono_sm.size))
                            .line_height(px(TYPOGRAPHY.mono_sm.line_height_px()))
                            .text_color(color(roles.text_muted))
                            .child(bucket_count.to_string()),
                    );

                let bucket_container = div()
                    .when_some(field_selector, |el, sel| {
                        el.debug_selector(move || sel.clone())
                    })
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(sidebar::TAG_GAP))
                    .child(bucket_toggle)
                    .when(!collapsed, |el| {
                        el.child(editor).children(notice.map(|(selector, text)| {
                            let id = SharedString::from(selector.clone());
                            div().debug_selector(move || selector.clone()).child(
                                Alert::new(id, text)
                                    .tone(AlertTone::Error)
                                    .theme(frame.theme),
                            )
                        }))
                    });
                tags = tags.child(bucket_container);
            }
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

        // ----- Scrollable workspace (Media Group + Tagging) -----
        let pad = sidebar::PADDING;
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
            .pl(px(pad))
            .pr(px(pad + sidebar::SCROLL_PADDING_RIGHT))
            .py(px(pad))
            .child(group)
            .child(tags)
            .child(self.sidebar_scroll.bar_element());

        // ----- Information (pinned at foot on shared Disclosure, Flush style) -----
        let info_summary = media_summary(&shown.selected, i18n).join(" · ");
        let path_copy_label = if frame.path_copy_confirmed {
            i18n.t("tooltips.copied")
        } else {
            i18n.t("lightbox.copyFullPath")
        };
        let path_copy_tip = TooltipContent::tier2(
            if frame.path_copy_confirmed {
                i18n.t("tooltips.copied")
            } else {
                i18n.t("tooltips.copyFilePath")
            },
            i18n.t("tooltips.copyFilePathHint"),
        );

        let info_rows_body = div()
            .flex()
            .flex_col()
            .flex_none()
            .pt(px(6.))
            .pb(px(4.))
            .px(px(6.))
            .gap(px(info::ROW_GAP))
            .children(info_rows(&shown.selected, i18n).into_iter().map(|row| {
                let value_el: AnyElement = if row.path {
                    let full_path = row.value.clone();
                    div()
                        .id("lightbox-info-path-value")
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(fonts::MONO)
                        .text_size(px(info::VALUE.size))
                        .line_height(px(info::LABEL.line_height_px()))
                        .font_weight(weight(TYPOGRAPHY.weight_medium))
                        .text_color(color(roles.text_primary))
                        .tooltip_content(
                            TooltipContent::mono(full_path),
                            TooltipPlacement::Left,
                            cx,
                        )
                        .child(row.value)
                        .into_any_element()
                } else {
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(fonts::MONO)
                        .text_size(px(info::VALUE.size))
                        .line_height(px(info::LABEL.line_height_px()))
                        .font_weight(weight(TYPOGRAPHY.weight_medium))
                        .text_color(color(roles.text_primary))
                        .child(row.value)
                        .into_any_element()
                };
                div()
                    .flex()
                    .items_start()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_none()
                            .w(px(info::LABEL_WIDTH))
                            .text_size(px(info::LABEL.size))
                            .line_height(px(info::LABEL.line_height_px()))
                            .text_color(color(roles.text_secondary))
                            .child(row.label),
                    )
                    .child(value_el)
            }))
            .child(
                div().flex().justify_end().pt(px(4.)).child(
                    Button::new(COPY_PATH_ID, path_copy_label)
                        .variant(ButtonVariant::Secondary)
                        .button_size(ButtonSize::Xs)
                        .leading_icon(
                            if frame.path_copy_confirmed {
                                IconName::Check
                            } else {
                                IconName::Copy
                            },
                            13.0,
                        )
                        .tooltip_content(path_copy_tip)
                        .tooltip_placement(TooltipPlacement::Left)
                        .debug_selector(COPY_PATH_ID)
                        .theme(frame.theme)
                        .disabled(!frame.can_copy_path)
                        .on_click(cx.listener(|this, _, window, cx| this.copy_path(window, cx))),
                ),
            );

        let information = div()
            .debug_selector(|| INFO_SECTION_SELECTOR.to_owned())
            .flex()
            .flex_col()
            .flex_none()
            .border_t_1()
            .border_color(color(roles.border_subtle))
            .bg(color(roles.bg_sidebar))
            .px(px(10.))
            .py(px(6.))
            .child(
                Disclosure::new(
                    "lightbox-info",
                    &self.info_disclosure,
                    i18n.t("lightbox.infoHeading"),
                )
                .style(DisclosureStyle::Flush)
                .theme(frame.theme)
                .fade_surface(roles.bg_sidebar)
                .trigger_selector(INFO_TOGGLE_ID)
                .panel_selector(INFO_PANEL_SELECTOR)
                .summary(info_summary, false)
                .on_toggle({
                    let view = cx.entity().downgrade();
                    move |_, window, cx| {
                        view.update(cx, |this, cx| {
                            this.update_session(window, cx, |session, _| session.toggle_info());
                        })
                        .ok();
                    }
                })
                .child(info_rows_body),
            );

        // Docked panel slides at full opacity; drawer fades the whole sheet in `sidebar()`.
        let content_column = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(upper)
            .child(information);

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
            .border_l_1()
            .border_color(color(roles.border_subtle))
            .bg(color(sidebar::fill(tokens)))
            // The panel lies against the dialog's right edge: its corners follow the
            // dialog's (ADR 0070: nothing square in a rounded corner).
            .rounded_tr(px(frame.corner_radius))
            .rounded_br(px(frame.corner_radius))
            .text_color(color(roles.text_primary))
            // A press on the drawer is none on the scrim or the media beneath it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(content_column);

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

fn format_tag_count(i18n: &media_tagger_client::i18n::I18n<'_>, count: usize) -> String {
    let count = i64::try_from(count).unwrap_or(i64::MAX);
    let formatted = i18n.format_count(count);
    i18n.t_with(
        "lightbox.tagCount",
        &Params::new()
            .with_count(count)
            .with("formattedCount", &formatted),
    )
}

#[cfg(test)]
mod tests {
    use media_tagger_client::i18n::{I18n, Language};

    use super::format_tag_count;

    #[test]
    fn lightbox_tag_count_interpolates_formatted_count_in_every_language() {
        for language in Language::ALL {
            let i18n = I18n::new(language);
            for count in [0, 1, 2, 5, 26] {
                let text = format_tag_count(&i18n, count);
                assert!(
                    !text.contains("{{"),
                    "{language:?} ({count}) left placeholder: {text}"
                );
                assert!(
                    text.contains(&i18n.format_count(count as i64)),
                    "{language:?} ({count}) missing formatted number: {text}"
                );
            }
        }
        let en = I18n::new(Language::En);
        assert_eq!(format_tag_count(&en, 0), "0 tags");
        assert_eq!(format_tag_count(&en, 1), "1 tag");
        assert_eq!(format_tag_count(&en, 26), "26 tags");
    }
}
