//! The texts of the `kit` board (epic E05, updated for Design System v3.1): every shared
//! control in both modes of a palette, for review against `docs/design-v3/`. The board shows
//! labels of the real screens, taken from the shared locale files like every text of the
//! interface; its palette switcher names the palettes as the settings page's palette cards do
//! ([`crate::theme::Palette::label_key`]).

use crate::{
    controls::color_picker::ColorPickerTexts,
    i18n::{I18n, Params},
};

/// Every text of the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KitTexts {
    pub dark: String,
    pub light: String,
    pub primary: String,
    pub secondary: String,
    pub ghost: String,
    pub ghost_active: String,
    pub danger_subtle: String,
    pub danger_solid: String,
    pub disabled: String,
    pub settings: String,
    pub favorite: String,
    pub bulk: String,
    pub delete: String,
    pub close: String,
    pub chip_default: String,
    pub chip_video: String,
    pub chip_gif: String,
    pub badge_ready: String,
    pub badge_success: String,
    pub badge_warning: String,
    pub badge_danger: String,
    pub info_title: String,
    pub info_message: String,
    pub success_title: String,
    pub success_message: String,
    pub warning_title: String,
    pub warning_message: String,
    pub error_title: String,
    pub error_message: String,
    pub progress: String,
    pub loading: String,
    pub slider: String,
    pub media_kind: String,
    pub kinds: [String; 4],
    pub switch: String,
    pub switch_label: String,
    pub pending: String,
    pub placeholder: String,
    pub confirm_word: String,
    pub invalid_value: String,
    pub disclosure_collapsed_title: String,
    pub disclosure_collapsed_summary: String,
    pub disclosure_expanded_title: String,
    pub disclosure_expanded_summary: String,
    pub disclosure_body: String,
    pub tooltip_tier1_label: String,
    pub tooltip_tier2_label: String,
    pub tooltip_tier2_hint: String,
    pub tooltip_tier3_label: String,
    pub tooltip_tier3_hint: String,
    pub empty_title: String,
    pub empty_description: String,
    pub empty_action: String,
    pub dialog_heading: String,
    pub dialog_description: String,
    pub dialog_cancel: String,
    pub dialog_confirm: String,
    /// The two segments with a colour dot, and the dialog header with its badge.
    pub segment_text: String,
    pub segment_background: String,
    pub header_title: String,
    pub header_badge: String,
    /// The colour picker of the board.
    pub color_picker: ColorPickerTexts,
}

/// The value of the determinate progress bar on the board, of 100.
pub const PROGRESS_VALUE: i64 = 25;
/// The slider's value, of 0..=100.
pub const SLIDER_VALUE: f64 = 40.0;
/// The colour the board's picker starts on, `0xRRGGBBAA`: a translucent blue.
pub const COLOR_PICKER_VALUE: u32 = 0x3b82_f6b3;
/// The colour of the first dotted segment, `0xRRGGBBAA`; the second one has an empty dot.
pub const SEGMENT_DOT_VALUE: u32 = 0xe11d_48ff;
/// The count of the header's badge.
pub const HEADER_BADGE_COUNT: i64 = 1;
/// Custom tag colour showcased on the TagChip row, `0xRRGGBBAA`.
pub const TAG_CHIP_CUSTOM_BG: u32 = 0x3b82_f6ff;
/// The values of the media-kind segments, as the search toolbar has them.
pub const KINDS: [&str; 4] = ["all", "image", "gif", "video"];

/// Every locale key of the board.
pub const KEYS: [&str; 57] = [
    "settings.appearance.theme.dark",
    "settings.appearance.theme.light",
    "common.apply",
    "common.cancel",
    "common.back",
    "controls.bulkActions",
    "common.remove",
    "settings.tags.operations.delete",
    "common.confirm",
    "topBar.openSettings",
    "lightbox.favorite.remove",
    "controls.disableBulkActions",
    "lightbox.deleteMedia",
    "common.close",
    "search.mediaKinds.image",
    "gallery.videoChip",
    "gallery.gifChip",
    "settings.duplicates.readyBadge",
    "settings.scan.videoToolAvailable",
    "settings.scan.videoToolUnavailable",
    "settings.scan.heading",
    "settings.scan.description",
    "settings.importExport.heading",
    "settings.actions.summary.csvExported",
    "bulk.groupModal.overwriteWarningTitle",
    "bulk.groupModal.overwriteWarningDescription",
    "bulk.panel.saveFailedTitle",
    "bulk.panel.tagSaveFailed",
    "settings.progress.scanning",
    "common.loading",
    "controls.tileSize",
    "search.mediaKind",
    "search.mediaKinds.all",
    "search.mediaKinds.gif",
    "search.mediaKinds.video",
    "settings.scan.autoScan",
    "settings.scan.startupPending",
    "search.placeholder",
    "lightbox.deleteConfirm.confirmWord",
    "settings.tags.editor.advanced",
    "settings.tags.editor.advancedSummaryDefault",
    "lightbox.info",
    "settings.tags.editor.advancedSummaryCustomText",
    "tooltips.settings",
    "lightbox.resetZoom",
    "tooltips.resetZoomHint",
    "tooltips.tileSizeValue",
    "tooltips.tileSizeHint",
    "gallery.noFoldersTitle",
    "gallery.noFoldersDescription",
    "gallery.addFirstFolder",
    "settings.dialogs.removeScanRoot.heading",
    "settings.dialogs.removeScanRoot.description",
    "settings.tags.editor.textColor",
    "settings.tags.editor.backgroundColor",
    "settings.tags.editor.title",
    "settings.tags.editor.mediaCount",
];

impl KitTexts {
    pub fn new(i18n: &I18n) -> Self {
        let t = |key: &str| i18n.t(key);
        Self {
            dark: t("settings.appearance.theme.dark"),
            light: t("settings.appearance.theme.light"),
            primary: t("common.apply"),
            secondary: t("common.cancel"),
            ghost: t("common.back"),
            ghost_active: t("controls.bulkActions"),
            danger_subtle: t("common.remove"),
            danger_solid: t("settings.tags.operations.delete"),
            disabled: t("common.confirm"),
            settings: t("topBar.openSettings"),
            favorite: t("lightbox.favorite.remove"),
            bulk: t("controls.disableBulkActions"),
            delete: t("lightbox.deleteMedia"),
            close: t("common.close"),
            chip_default: t("search.mediaKinds.image"),
            chip_video: t("gallery.videoChip"),
            chip_gif: t("gallery.gifChip"),
            badge_ready: t("settings.duplicates.readyBadge"),
            badge_success: i18n.t_with(
                "settings.scan.videoToolAvailable",
                &Params::new().with("tool", "ffmpeg"),
            ),
            badge_warning: i18n.t_with(
                "settings.scan.videoToolUnavailable",
                &Params::new().with("tool", "ffprobe"),
            ),
            badge_danger: t("settings.tags.operations.delete"),
            info_title: t("settings.scan.heading"),
            info_message: t("settings.scan.description"),
            success_title: t("settings.importExport.heading"),
            success_message: i18n.t_with(
                "settings.actions.summary.csvExported",
                &Params::new().with("rows", 42),
            ),
            warning_title: t("bulk.groupModal.overwriteWarningTitle"),
            warning_message: t("bulk.groupModal.overwriteWarningDescription"),
            error_title: t("bulk.panel.saveFailedTitle"),
            error_message: t("bulk.panel.tagSaveFailed"),
            progress: i18n.t_with(
                "settings.progress.scanning",
                &Params::new()
                    .with("processed", PROGRESS_VALUE)
                    .with("total", 100),
            ),
            loading: t("common.loading"),
            slider: t("controls.tileSize"),
            media_kind: t("search.mediaKind"),
            kinds: KINDS.map(|kind| t(&format!("search.mediaKinds.{kind}"))),
            switch: t("settings.scan.autoScan"),
            switch_label: t("settings.scan.autoScan"),
            pending: t("settings.scan.startupPending"),
            placeholder: t("search.placeholder"),
            confirm_word: t("lightbox.deleteConfirm.confirmWord"),
            invalid_value: "#zzzz".to_owned(),
            disclosure_collapsed_title: t("settings.tags.editor.advanced"),
            disclosure_collapsed_summary: t("settings.tags.editor.advancedSummaryDefault"),
            disclosure_expanded_title: t("lightbox.info"),
            disclosure_expanded_summary: t("settings.tags.editor.advancedSummaryCustomText"),
            disclosure_body: t("settings.scan.description"),
            tooltip_tier1_label: t("tooltips.settings"),
            tooltip_tier2_label: t("lightbox.resetZoom"),
            tooltip_tier2_hint: t("tooltips.resetZoomHint"),
            tooltip_tier3_label: i18n
                .t_with("tooltips.tileSizeValue", &Params::new().with("size", 180)),
            tooltip_tier3_hint: t("tooltips.tileSizeHint"),
            empty_title: t("gallery.noFoldersTitle"),
            empty_description: t("gallery.noFoldersDescription"),
            empty_action: t("gallery.addFirstFolder"),
            dialog_heading: t("settings.dialogs.removeScanRoot.heading"),
            dialog_description: t("settings.dialogs.removeScanRoot.description"),
            dialog_cancel: t("common.cancel"),
            dialog_confirm: t("common.remove"),
            segment_text: t("settings.tags.editor.textColor"),
            segment_background: t("settings.tags.editor.backgroundColor"),
            header_title: t("settings.tags.editor.title"),
            header_badge: i18n.t_with(
                "settings.tags.editor.mediaCount",
                &Params::new().with("count", HEADER_BADGE_COUNT),
            ),
            color_picker: ColorPickerTexts::new(i18n),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{KitTexts, KEYS};
    use crate::i18n::{I18n, Language, Params};

    #[test]
    fn every_text_comes_from_the_locale_files_of_every_language() {
        for language in Language::ALL {
            let i18n = I18n::new(language);
            for key in KEYS {
                let text = i18n.resolve(key, &Params::new());
                assert!(
                    text.is_some_and(|text| !text.is_empty()),
                    "{language:?}: {key}"
                );
            }
            let texts = KitTexts::new(&i18n);
            for field in [
                &texts.progress,
                &texts.badge_success,
                &texts.badge_warning,
                &texts.success_message,
                &texts.tooltip_tier3_label,
                &texts.header_badge,
            ] {
                assert!(!field.contains("{{"), "{language:?}: {field}");
            }
        }
        let english = KitTexts::new(&I18n::new(Language::En));
        assert_eq!(english.progress, "Scanning 25/100");
        assert_eq!(english.header_badge, "Media with this tag: 1");
        assert_eq!(
            english.kinds,
            ["All", "Images", "GIF", "Video"].map(String::from)
        );
    }
}
