//! The `kit` board (epic E05, updated for Design System v3.1 — `--scenario kit` in the
//! E2E build): every shared control in the dark mode on the left and the light mode on the
//! right, in one palette at a time, for review against `docs/design/`. The palette
//! switcher at the top of the left column shows the board in each of the four palettes, and
//! the board scrolls vertically with an [`OverlayScrollbar`] so nothing is clipped. The
//! controls work: the owner accepts what the slider, the segmented controls, the switches
//! and the disclosures ask for, and the solid danger button opens a real modal of its
//! column's theme. The spinners and the indeterminate bar are drawn at rest, so the window
//! settles for the window driver (`gpui:control start --scenario kit`).

use gpui::{
    div, prelude::*, px, AnyElement, Context, Entity, ScrollHandle, SharedString, Subscription,
    Window,
};
use media_tagger_client::{
    controls::{
        rgba_of, tag_chip_colors, AlertTone, BadgeTone, ButtonSize, ButtonVariant, ChipTone,
        ProgressValue, SliderRange, SpinnerSize, TagChipColors, TagChipSize, TooltipContent,
    },
    i18n::{I18n, Language},
    icons::IconName,
    kit::{
        KitTexts, COLOR_PICKER_VALUE, KINDS, PROGRESS_VALUE, SEGMENT_DOT_VALUE, SLIDER_VALUE,
        TAG_CHIP_CUSTOM_BG,
    },
    library::TagStyle,
    overlay::ModalSize,
    theme::{Palette, Theme, ThemeName, RADII, TYPOGRAPHY},
};

use crate::ui::{
    alert::Alert,
    badge::Badge,
    button::Button,
    chip::Chip,
    color_picker::ColorPicker,
    disclosure::{Disclosure, DisclosureState},
    empty_state::EmptyState,
    fonts,
    icon::Icon,
    layers,
    modal::{self, backdrop_color, modal_surface, Modal, ModalEvent, ModalState},
    progress::ProgressBar,
    scrollbar::OverlayScrollbar,
    segmented::{SegmentedControl, SegmentedEvent, SegmentedOption},
    slider::{Slider, SliderEvent},
    spinner::Spinner,
    switch::Switch,
    tag_chip::{TagChip, TagChipIcon},
    text_input::TextInput,
    theme::{self, app_root, color, weight},
    tooltip,
};

/// One theme's column.
struct Column {
    theme: Theme,
    slider: Entity<Slider>,
    segmented: Entity<SegmentedControl>,
    /// Segments with a colour dot, a filled one and an empty one.
    dotted: Entity<SegmentedControl>,
    color_picker: Entity<ColorPicker>,
    empty_input: Entity<TextInput>,
    disabled_input: Entity<TextInput>,
    invalid_input: Entity<TextInput>,
    disclosure_collapsed: Entity<DisclosureState>,
    disclosure_expanded: Entity<DisclosureState>,
    modal: Entity<ModalState>,
    switch_on: bool,
}

pub struct KitView {
    texts: KitTexts,
    palette: Palette,
    /// Chooses the palette of both columns.
    palette_control: Entity<SegmentedControl>,
    columns: [Column; 2],
    scroll: ScrollHandle,
    scroll_bar: OverlayScrollbar,
    _subscriptions: Vec<Subscription>,
}

impl KitView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let texts = KitTexts::new(&I18n::new(Language::En));
        let mut subscriptions = Vec::new();
        // Both modes of the palette active when the board opens.
        let palette = theme::active(cx).palette;
        // The palettes by the names the settings page gives them, their stored value as
        // the option's value.
        let palette_control = cx.new(|cx| {
            let i18n = I18n::new(Language::En);
            let mut control = SegmentedControl::new(
                i18n.t("settings.palette.label"),
                Palette::ALL
                    .into_iter()
                    .map(|palette| {
                        SegmentedOption::new(palette.css_name(), i18n.t(palette.label_key()))
                    })
                    .collect(),
                Some(palette.css_name().into()),
                cx,
            );
            control.set_theme(Some(Theme::new(palette, ThemeName::Dark)), cx);
            control
        });
        subscriptions.push(cx.subscribe(&palette_control, |kit, _, event, cx| {
            let SegmentedEvent::Change(value) = event;
            if let Some(palette) = Palette::from_css_name(value) {
                kit.set_palette(palette, cx);
            }
        }));
        let columns = [ThemeName::Dark, ThemeName::Light].map(|mode| {
            let theme = Theme::new(palette, mode);
            let slider = cx.new(|cx| {
                let mut slider = Slider::new(
                    SliderRange::new(0.0, 100.0),
                    SLIDER_VALUE,
                    texts.slider.clone(),
                    cx,
                );
                slider.set_theme(Some(theme), cx);
                slider
            });
            subscriptions.push(cx.subscribe(&slider, |_, slider, event, cx| {
                let SliderEvent::Input(value) = *event;
                slider.update(cx, |slider, cx| slider.set_value(value, cx));
            }));
            let options = KINDS
                .iter()
                .zip(&texts.kinds)
                .map(|(value, label)| SegmentedOption::new(*value, label.clone()))
                .collect();
            let segmented = cx.new(|cx| {
                let mut control = SegmentedControl::new(
                    texts.media_kind.clone(),
                    options,
                    Some(KINDS[1].into()),
                    cx,
                );
                control.set_theme(Some(theme), cx);
                control
            });
            subscriptions.push(cx.subscribe(&segmented, |_, control, event, cx| {
                let SegmentedEvent::Change(value) = event.clone();
                control.update(cx, |control, cx| control.set_value(Some(value), cx));
            }));
            let dotted = cx.new(|cx| {
                let mut control = SegmentedControl::new(
                    texts.segment_text.clone(),
                    vec![
                        SegmentedOption::new("text", texts.segment_text.clone())
                            .dot(Some(rgba_of(SEGMENT_DOT_VALUE))),
                        SegmentedOption::new("background", texts.segment_background.clone())
                            .dot(None),
                    ],
                    Some("text".into()),
                    cx,
                );
                control.set_theme(Some(theme), cx);
                control
            });
            subscriptions.push(cx.subscribe(&dotted, |_, control, event, cx| {
                let SegmentedEvent::Change(value) = event.clone();
                control.update(cx, |control, cx| control.set_value(Some(value), cx));
            }));
            // The picker starts on a translucent colour, so every part shows something.
            // The light column's has no "Default (theme)" button of its own, as where
            // the owner draws one.
            let color_picker = cx.new(|cx| {
                let mut picker = ColorPicker::new(
                    texts.color_picker.clone(),
                    Some(COLOR_PICKER_VALUE),
                    window,
                    cx,
                );
                picker.set_theme(Some(theme), cx);
                picker.set_show_default(mode == ThemeName::Dark, cx);
                picker
            });
            let empty_input = cx.new(|cx| {
                let mut input = TextInput::new(theme, window, cx);
                input.set_placeholder(texts.placeholder.clone(), cx);
                input.set_label(texts.placeholder.clone(), cx);
                input
            });
            let disabled_input = cx.new(|cx| {
                let mut input = TextInput::new(theme, window, cx);
                input.set_text(&texts.confirm_word, cx);
                input.set_disabled(true, window, cx);
                input
            });
            let invalid_input = cx.new(|cx| {
                let mut input = TextInput::new(theme, window, cx);
                input.set_text(&texts.invalid_value, cx);
                input.set_invalid(true, cx);
                input
            });
            let disclosure_collapsed = cx.new(|cx| DisclosureState::new(false, cx));
            let disclosure_expanded = cx.new(|cx| DisclosureState::new(true, cx));
            let modal = cx.new(ModalState::new);
            subscriptions.push(
                cx.subscribe_in(&modal, window, |_, modal, event, window, cx| {
                    if *event == ModalEvent::Dismiss {
                        modal.update(cx, |modal, cx| modal.set_open(false, window, cx));
                    }
                }),
            );
            Column {
                theme,
                slider,
                segmented,
                dotted,
                color_picker,
                empty_input,
                disabled_input,
                invalid_input,
                disclosure_collapsed,
                disclosure_expanded,
                modal,
                switch_on: true,
            }
        });
        layers::focus_root(window, cx);
        subscriptions
            .push(cx.on_focus_lost(window, |_, window, cx| layers::focus_root(window, cx)));
        Self {
            texts,
            palette,
            palette_control,
            columns,
            scroll: ScrollHandle::new(),
            scroll_bar: OverlayScrollbar::new(),
            _subscriptions: subscriptions,
        }
    }

    /// The palette both columns are drawn in.
    pub fn palette(&self) -> Palette {
        self.palette
    }

    /// The colour picker of a column (0 dark, 1 light).
    pub fn color_picker(&self, column: usize) -> Option<&Entity<ColorPicker>> {
        self.columns.get(column).map(|column| &column.color_picker)
    }

    /// The vertical scroll handle of the board.
    pub fn scroll_handle(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// The collapsed and expanded disclosures of a column (0 dark, 1 light).
    pub fn disclosures(
        &self,
        column: usize,
    ) -> Option<(&Entity<DisclosureState>, &Entity<DisclosureState>)> {
        self.columns
            .get(column)
            .map(|col| (&col.disclosure_collapsed, &col.disclosure_expanded))
    }

    /// Draws both columns in `palette`, as the palette switcher does.
    pub fn set_palette(&mut self, palette: Palette, cx: &mut Context<Self>) {
        if self.palette == palette {
            return;
        }
        self.palette = palette;
        self.palette_control.update(cx, |control, cx| {
            control.set_value(Some(palette.css_name().into()), cx);
            control.set_theme(Some(Theme::new(palette, ThemeName::Dark)), cx);
        });
        for column in &mut self.columns {
            let theme = Theme::new(palette, column.theme.mode);
            column.theme = theme;
            column
                .slider
                .update(cx, |slider, cx| slider.set_theme(Some(theme), cx));
            column
                .segmented
                .update(cx, |control, cx| control.set_theme(Some(theme), cx));
            column
                .dotted
                .update(cx, |control, cx| control.set_theme(Some(theme), cx));
            column
                .color_picker
                .update(cx, |picker, cx| picker.set_theme(Some(theme), cx));
            for input in [
                &column.empty_input,
                &column.disabled_input,
                &column.invalid_input,
            ] {
                input.update(cx, |input, cx| input.set_theme(theme, cx));
            }
        }
        cx.notify();
    }

    /// Opens the dialog of a column (0 dark, 1 light), as its solid danger button does.
    pub fn open_dialog(&mut self, column: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(column) = self.columns.get(column) {
            column
                .modal
                .update(cx, |modal, cx| modal.set_open(true, window, cx));
        }
    }

    fn column(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let column = &self.columns[index];
        let texts = &self.texts;
        let theme = column.theme;
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let id =
            |name: &'static str| SharedString::from(format!("{name}-{}", theme.mode.css_name()));
        let entity = cx.entity().downgrade();
        let modal = column.modal.clone();

        let heading = row()
            .min_h(px(28.))
            .justify_between()
            .child(
                div()
                    .text_size(px(TYPOGRAPHY.section_title.size))
                    .line_height(px(TYPOGRAPHY.section_title.line_height_px()))
                    .font_family(fonts::SANS)
                    .font_weight(weight(TYPOGRAPHY.heading_weight))
                    .child(if theme.mode == ThemeName::Dark {
                        texts.dark.clone()
                    } else {
                        texts.light.clone()
                    }),
            )
            // The palette switcher heads the first column.
            .when(index == 0, |heading| {
                heading.child(self.palette_control.clone())
            });

        // All Button variants (`Primary`, `Secondary`, `Ghost`, `GhostActive`, `DangerSubtle`,
        // `DangerSolid`, `Disabled`).
        let buttons = row()
            .child(
                Button::new(id("primary"), texts.primary.clone())
                    .variant(ButtonVariant::Primary)
                    .theme(theme),
            )
            .child(Button::new(id("secondary"), texts.secondary.clone()).theme(theme))
            .child(
                Button::new(id("ghost"), texts.ghost.clone())
                    .variant(ButtonVariant::Ghost)
                    .theme(theme),
            )
            .child(
                Button::new(id("ghost-active"), texts.ghost_active.clone())
                    .variant(ButtonVariant::GhostActive)
                    .theme(theme),
            )
            .child(
                Button::new(id("danger-subtle"), texts.danger_subtle.clone())
                    .variant(ButtonVariant::DangerSubtle)
                    .theme(theme),
            )
            .child(
                Button::new(id("danger-solid"), texts.danger_solid.clone())
                    .variant(ButtonVariant::DangerSolid)
                    .theme(theme)
                    .on_click({
                        let modal = modal.clone();
                        move |_, window, cx| {
                            modal.update(cx, |modal, cx| modal.set_open(true, window, cx))
                        }
                    }),
            )
            .child(
                Button::new(id("disabled"), texts.disabled.clone())
                    .variant(ButtonVariant::Primary)
                    .disabled(true)
                    .theme(theme),
            );

        // Button sizes (`Xs`, `Sm`, `Md`, `Lg`) + icon buttons.
        let button_sizes_and_icons = row()
            .child(
                Button::new(id("size-xs"), "xs")
                    .button_size(ButtonSize::Xs)
                    .theme(theme),
            )
            .child(
                Button::new(id("size-sm"), "sm")
                    .button_size(ButtonSize::Sm)
                    .theme(theme),
            )
            .child(
                Button::new(id("size-md"), "md")
                    .button_size(ButtonSize::Md)
                    .theme(theme),
            )
            .child(
                Button::new(id("size-lg"), "lg")
                    .button_size(ButtonSize::Lg)
                    .theme(theme),
            )
            .child(
                Button::icon(id("settings"), IconName::Settings, texts.settings.clone())
                    .theme(theme),
            )
            .child(
                Button::icon(id("favorite"), IconName::Heart, texts.favorite.clone())
                    .active(true)
                    .theme(theme),
            )
            .child(
                Button::icon(id("bulk"), IconName::BulkActions, texts.bulk.clone())
                    .active(true)
                    .theme(theme),
            )
            .child(
                Button::icon(id("delete"), IconName::Trash, texts.delete.clone())
                    .danger_subtle(true)
                    .theme(theme),
            )
            .child(Button::icon(id("close"), IconName::Close, texts.close.clone()).theme(theme));

        // TagChip: all 4 size classes (`Search`, `Editor`, `List`, `Row`), with circular icon,
        // custom RGBA colour, and negation (`-blur`), plus media-kind Chips.
        let default_chip_colors = tag_chip_colors(
            TagStyle::default(),
            roles,
            (roles.bg_elevated, roles.text_primary),
            roles.bg_canvas,
        );
        let custom_chip_colors = tag_chip_colors(
            TagStyle {
                bg_color: Some(TAG_CHIP_CUSTOM_BG),
                text_color: None,
            },
            roles,
            (roles.bg_elevated, roles.text_primary),
            roles.bg_canvas,
        );
        let negated_chip_colors = TagChipColors {
            background: roles.danger_subtle,
            text: roles.danger,
            custom_background: false,
            custom_text: false,
        };
        let tag_chips = row()
            .child(
                TagChip::new(
                    id("tag-search"),
                    "alpine",
                    TagChipSize::Search,
                    default_chip_colors,
                    theme,
                )
                .icon(Some(TagChipIcon::Placeholder))
                .element(),
            )
            .child(
                TagChip::new(
                    id("tag-negated"),
                    "-blur",
                    TagChipSize::Search,
                    negated_chip_colors,
                    theme,
                )
                .border_color(Some(roles.danger_border))
                .element(),
            )
            .child(
                TagChip::new(
                    id("tag-editor"),
                    "portrait",
                    TagChipSize::Editor,
                    custom_chip_colors,
                    theme,
                )
                .icon(Some(TagChipIcon::Placeholder))
                .element(),
            )
            .child(
                TagChip::new(
                    id("tag-list"),
                    "landscape",
                    TagChipSize::List,
                    default_chip_colors,
                    theme,
                )
                .icon(Some(TagChipIcon::Placeholder))
                .element(),
            )
            .child(
                TagChip::new(
                    id("tag-row"),
                    "night-sky",
                    TagChipSize::Row,
                    custom_chip_colors,
                    theme,
                )
                .icon(Some(TagChipIcon::Placeholder))
                .element(),
            )
            .child(Chip::new(texts.chip_default.clone()).theme(theme))
            .child(
                Chip::new(texts.chip_video.clone())
                    .tone(ChipTone::Video)
                    .theme(theme),
            )
            .child(
                Chip::new(texts.chip_gif.clone())
                    .tone(ChipTone::Gif)
                    .theme(theme),
            );

        // Status Badges: with icon and with all 4 semantic dots.
        let badges = row()
            .child(
                Badge::new(texts.header_badge.clone())
                    .icon(IconName::Image)
                    .theme(theme),
            )
            .child(
                Badge::new(texts.badge_ready.clone())
                    .dot(BadgeTone::Accent)
                    .theme(theme),
            )
            .child(
                Badge::new(texts.badge_success.clone())
                    .dot(BadgeTone::Success)
                    .theme(theme),
            )
            .child(
                Badge::new(texts.badge_warning.clone())
                    .dot(BadgeTone::Warning)
                    .theme(theme),
            )
            .child(
                Badge::new(texts.badge_danger.clone())
                    .dot(BadgeTone::Danger)
                    .theme(theme),
            );

        let icons = row().gap(px(10.)).children(
            IconName::ALL
                .into_iter()
                .map(|icon| Icon::new(icon).color(color(roles.text_primary))),
        );

        let switch_on = column.switch_on;
        let toggles = row()
            .gap(px(14.))
            .child(div().w(px(180.)).child(column.slider.clone()))
            .child(column.segmented.clone())
            .child(column.dotted.clone());
        let switches = row()
            .gap(px(14.))
            .child(
                Switch::new(id("switch-on"), switch_on, texts.switch_label.clone())
                    .text(texts.switch.clone())
                    .theme(theme)
                    .on_change(move |checked, _, cx| {
                        entity
                            .update(cx, |kit, cx| {
                                kit.columns[index].switch_on = checked;
                                cx.notify();
                            })
                            .ok();
                    }),
            )
            .child(
                Switch::new(id("switch-off"), false, texts.switch_label.clone())
                    .disabled(true)
                    .theme(theme),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(TYPOGRAPHY.label_sm.size))
                    .text_color(color(roles.text_secondary))
                    .child(
                        Spinner::new(id("spinner-small"), SpinnerSize::ExtraSmall)
                            .still(true)
                            .theme(theme),
                    )
                    .child(texts.pending.clone()),
            )
            .child(
                Spinner::new(id("spinner-tile"), SpinnerSize::Tile)
                    .still(true)
                    .theme(theme),
            );

        let inputs = row()
            .child(div().w(px(210.)).child(column.empty_input.clone()))
            .child(div().w(px(105.)).child(column.disabled_input.clone()))
            .child(div().w(px(110.)).child(column.invalid_input.clone()));

        // Disclosure: collapsed (muted summary) and expanded (active summary + body).
        let disclosures = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                Disclosure::new(
                    id("disclosure-collapsed"),
                    &column.disclosure_collapsed,
                    texts.disclosure_collapsed_title.clone(),
                )
                .summary(texts.disclosure_collapsed_summary.clone(), false)
                .theme(theme)
                .fade_surface(roles.bg_canvas)
                .child(
                    div()
                        .px(px(10.))
                        .py(px(8.))
                        .text_size(px(TYPOGRAPHY.body_sm.size))
                        .line_height(px(TYPOGRAPHY.body_sm.line_height_px()))
                        .text_color(color(roles.text_secondary))
                        .child(texts.disclosure_body.clone()),
                ),
            )
            .child(
                Disclosure::new(
                    id("disclosure-expanded"),
                    &column.disclosure_expanded,
                    texts.disclosure_expanded_title.clone(),
                )
                .summary(texts.disclosure_expanded_summary.clone(), true)
                .theme(theme)
                .fade_surface(roles.bg_canvas)
                .child(
                    div()
                        .px(px(10.))
                        .py(px(8.))
                        .text_size(px(TYPOGRAPHY.body_sm.size))
                        .line_height(px(TYPOGRAPHY.body_sm.line_height_px()))
                        .text_color(color(roles.text_secondary))
                        .child(texts.disclosure_body.clone()),
                ),
            );

        // Tooltips: static preview of all 3 tiers (including Tier 3 `mono_overflow`)
        // rendered with the real tooltip builder.
        let tip_tier1 = TooltipContent::with_shortcut(texts.tooltip_tier1_label.clone(), "Ctrl+,");
        let tip_tier2 = TooltipContent::tier2_with_shortcut(
            texts.tooltip_tier2_label.clone(),
            texts.tooltip_tier2_hint.clone(),
            "0",
        );
        let tip_tier3 = TooltipContent::live(
            texts.tooltip_tier3_label.clone(),
            Some(texts.tooltip_tier3_hint.clone()),
        );
        let tip_tier3_mono = TooltipContent::mono("IMG_2026_12_13_studio_reference.png");
        let tooltips_preview = row()
            .items_start()
            .gap(px(10.))
            .child(tooltip::preview_panel(&tip_tier1, theme, window))
            .child(tooltip::preview_panel(&tip_tier2, theme, window))
            .child(tooltip::preview_panel(&tip_tier3, theme, window))
            .child(tooltip::preview_panel(&tip_tier3_mono, theme, window));

        // Alerts: Info, Success, Warning, Error (all with 3px semantic left bar).
        let alerts = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                Alert::new(id("info"), texts.info_message.clone())
                    .title(texts.info_title.clone())
                    .theme(theme),
            )
            .child(
                Alert::new(id("success"), texts.success_message.clone())
                    .tone(AlertTone::Success)
                    .title(texts.success_title.clone())
                    .theme(theme),
            )
            .child(
                Alert::new(id("warning"), texts.warning_message.clone())
                    .tone(AlertTone::Warning)
                    .title(texts.warning_title.clone())
                    .theme(theme),
            )
            .child(
                Alert::new(id("error"), texts.error_message.clone())
                    .tone(AlertTone::Error)
                    .title(texts.error_title.clone())
                    .theme(theme),
            );

        let progress = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                ProgressBar::new(
                    id("progress"),
                    ProgressValue::Determinate {
                        value: PROGRESS_VALUE as f64,
                        max: 100.0,
                    },
                )
                .label(texts.progress.clone())
                .theme(theme),
            )
            .child(
                ProgressBar::new(id("indeterminate"), ProgressValue::Indeterminate)
                    .label(texts.loading.clone())
                    .still(true)
                    .theme(theme),
            );

        // EmptyState framed on a surface card.
        let empty_state_preview = div()
            .rounded(px(RADII.md))
            .border_1()
            .border_color(color(roles.border_subtle))
            .bg(color(roles.bg_surface))
            .child(
                EmptyState::new(
                    IconName::Folder,
                    texts.empty_title.clone(),
                    texts.empty_description.clone(),
                )
                .theme(theme)
                .action(
                    Button::new(id("empty-cta"), texts.empty_action.clone())
                        .variant(ButtonVariant::Primary)
                        .button_size(ButtonSize::Sm)
                        .theme(theme),
                ),
            );

        // The surface of a dialog on its backdrop, without covering the window.
        let dialog_preview = div()
            .flex()
            .justify_center()
            .p(px(16.))
            .rounded(px(RADII.lg))
            .bg(backdrop_color(theme))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(header_preview(texts, theme, id("header-close")))
                    .child(dialog_content(texts, theme, 400.0, true)),
            );

        // `.h_auto()` removes `app_root`'s `size_full()` height clamp so `items_stretch()`
        // on the parent flex row stretches both columns equally across the full scrolled height.
        app_root(div(), theme)
            .h_auto()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(14.))
            .p(px(20.))
            .child(heading)
            .child(buttons)
            .child(button_sizes_and_icons)
            .child(tag_chips)
            .child(badges)
            .child(icons)
            .child(toggles)
            .child(switches)
            .child(inputs)
            .child(disclosures)
            .child(tooltips_preview)
            .child(
                row()
                    .flex_nowrap()
                    .items_start()
                    .gap(px(16.))
                    .child(
                        div()
                            .w(px(300.))
                            .flex_none()
                            .child(column.color_picker.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(14.))
                            .child(progress)
                            .child(alerts),
                    ),
            )
            .child(empty_state_preview)
            .child(dialog_preview)
            .into_any_element()
    }

    fn column_modal(&self, index: usize) -> AnyElement {
        let column = &self.columns[index];
        let texts = &self.texts;
        let theme = column.theme;
        let id = SharedString::from(format!("modal-{}", theme.mode.css_name()));
        Modal::new(id, &column.modal)
            .label(texts.dialog_heading.clone())
            .size(ModalSize::Small)
            .theme(theme)
            .child(dialog_content(texts, theme, 0.0, false))
            .into_any_element()
    }
}

fn row() -> gpui::Div {
    div().flex().flex_wrap().items_center().gap(px(8.))
}

/// The content of the removal dialog: heading, description and its two buttons. With
/// `surface`, drawn on the dialog surface `width` wide.
fn dialog_content(texts: &KitTexts, theme: Theme, width: f32, surface: bool) -> AnyElement {
    let tokens = theme.tokens();
    let suffix = if surface { "preview" } else { "modal" };
    let id = |name: &str| SharedString::from(format!("{name}-{suffix}-{}", theme.mode.css_name()));
    let body = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .text_color(color(tokens.roles.text_primary))
        .child(modal::title(theme, texts.dialog_heading.clone()))
        .child(
            div()
                .text_size(px(TYPOGRAPHY.body_md.size))
                .line_height(px(TYPOGRAPHY.body_md.line_height_px()))
                .text_color(color(tokens.roles.text_secondary))
                .child(texts.dialog_description.clone()),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(Button::new(id("cancel"), texts.dialog_cancel.clone()).theme(theme))
                .child(
                    Button::new(id("confirm"), texts.dialog_confirm.clone())
                        .variant(ButtonVariant::DangerSolid)
                        .theme(theme),
                ),
        );
    if surface {
        modal_surface(theme, 1440.0)
            .w(px(width))
            .child(body)
            .into_any_element()
    } else {
        body.into_any_element()
    }
}

/// The header of a wide dialog on its surface: icon, title, the badge of the media count
/// and the close button.
fn header_preview(texts: &KitTexts, theme: Theme, close_id: SharedString) -> AnyElement {
    modal_surface(theme, 1440.0)
        .w(px(480.))
        .child(modal::header(
            theme,
            Some(IconName::Pencil),
            texts.header_title.clone(),
            Some(
                Badge::new(texts.header_badge.clone())
                    .icon(IconName::Image)
                    .theme(theme)
                    .into_any_element(),
            ),
            Some(modal::close_button(close_id, theme, texts.close.clone())),
        ))
        .into_any_element()
}

impl Render for KitView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The root is rendered once for every frame the window draws.
        crate::control::hooks::frame_drawn(cx);
        let dark = self.column(0, window, cx);
        let light = self.column(1, window, cx);
        let dark_modal = self.column_modal(0);
        let light_modal = self.column_modal(1);
        app_root(layers::root(cx), Theme::new(self.palette, ThemeName::Dark))
            .relative()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("kit-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(
                        div()
                            .w_full()
                            .min_h_full()
                            .flex()
                            .items_stretch()
                            .child(dark)
                            .child(light),
                    )
                    .child(self.scroll_bar.element(&self.scroll)),
            )
            // In a box of no size: the modals draw themselves over the window.
            .child(
                div()
                    .absolute()
                    .size_0()
                    .child(dark_modal)
                    .child(light_modal),
            )
    }
}
