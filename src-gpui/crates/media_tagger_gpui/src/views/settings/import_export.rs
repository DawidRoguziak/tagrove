//! The import/export section of the settings Split-Pane (`docs/design-v3/layouts.md` §3)
//! and the overwrite confirmation of a restore.
//!
//! The four buttons only send their command: the dialogs, the mutation barrier and
//! the refreshes are the settings model's (`media_tagger_client::settings`).

use gpui::{div, prelude::*, px, AnyElement, Context};
use media_tagger_client::{
    controls::{ButtonSize, ButtonVariant, TooltipContent, TooltipPlacement},
    i18n::I18n,
    overlay::ModalSize,
    runtime::RuntimeInput,
    settings::{OperationSection, SettingsCommand},
    theme::Theme,
};

use super::{
    confirm_text, group_card, group_row, page_head, row_label, section_block, status_block,
    SettingsView,
};
use crate::{
    control::hooks::{self, Target},
    ui::{
        button::Button,
        modal::{self, Modal},
    },
};

/// The import/export section root.
pub const IMPORT_EXPORT_SECTION_SELECTOR: &str = "import-export-settings-section";
pub const IMPORT_EXPORT_LOADER_SELECTOR: &str = "import-export-section-loader";
/// Element ids of the four actions.
pub const EXPORT_CSV_ID: &str = "settings-export-csv";
pub const IMPORT_CSV_ID: &str = "settings-import-csv";
pub const EXPORT_DB_BUNDLE_ID: &str = "settings-export-db-bundle";
pub const IMPORT_DB_BUNDLE_ID: &str = "settings-import-db-bundle";
/// Element ids of the overwrite confirmation's buttons.
pub const IMPORT_OVERWRITE_CONFIRM_ID: &str = "settings-import-db-overwrite-confirm";
pub const IMPORT_OVERWRITE_CANCEL_ID: &str = "settings-import-db-overwrite-cancel";

impl SettingsView {
    pub(super) fn import_export_section(
        &self,
        i18n: &I18n<'_>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let settings = self.runtime.read(cx).model().settings();
        let locked = settings.is_locked();
        let action = |id: &'static str,
                      label: &'static str,
                      variant: ButtonVariant,
                      tip_label: &'static str,
                      tip_hint: &'static str,
                      command: SettingsCommand| {
            hooks::target(
                Target::Button(label),
                Button::new(id, i18n.t(label))
                    .debug_selector(id)
                    .variant(variant)
                    .button_size(ButtonSize::Sm)
                    .disabled(locked)
                    .tooltip_content(TooltipContent::tier2(i18n.t(tip_label), i18n.t(tip_hint)))
                    .tooltip_placement(TooltipPlacement::Top)
                    .on_click(self.send_on_click(move || RuntimeInput::settings(command.clone()))),
            )
        };

        let metadata_card = group_card(theme)
            .child(
                group_row(theme, true, false)
                    .child(row_label(
                        theme,
                        i18n.t("settings.importExport.exportCsv"),
                        i18n.t("settings.importExport.csvDescription"),
                    ))
                    .child(div().flex_none().child(action(
                        EXPORT_CSV_ID,
                        "settings.importExport.exportCsv",
                        ButtonVariant::Primary,
                        "tooltips.exportZip",
                        "tooltips.exportZipHint",
                        SettingsCommand::ExportCsv,
                    ))),
            )
            .child(
                group_row(theme, false, true)
                    .child(row_label(
                        theme,
                        i18n.t("settings.importExport.importCsv"),
                        i18n.t("settings.importExport.hint"),
                    ))
                    .child(div().flex_none().child(action(
                        IMPORT_CSV_ID,
                        "settings.importExport.importCsv",
                        ButtonVariant::Secondary,
                        "tooltips.importFile",
                        "tooltips.importFileHint",
                        SettingsCommand::ImportCsv,
                    ))),
            );

        let backup_card = group_card(theme)
            .child(
                group_row(theme, true, false)
                    .child(row_label(
                        theme,
                        i18n.t("settings.importExport.exportDbBundle"),
                        i18n.t("settings.importExport.bundleDescription"),
                    ))
                    .child(div().flex_none().child(action(
                        EXPORT_DB_BUNDLE_ID,
                        "settings.importExport.exportDbBundle",
                        ButtonVariant::Secondary,
                        "tooltips.exportBackup",
                        "tooltips.exportBackupHint",
                        SettingsCommand::ExportDbBundle,
                    ))),
            )
            .child(
                group_row(theme, false, true)
                    .child(row_label(
                        theme,
                        i18n.t("settings.importExport.importDbBundle"),
                        i18n.t("settings.importExport.bundleDescription"),
                    ))
                    .child(div().flex_none().child(action(
                        IMPORT_DB_BUNDLE_ID,
                        "settings.importExport.importDbBundle",
                        ButtonVariant::DangerSubtle,
                        "tooltips.restoreBackup",
                        "tooltips.restoreBackupHint",
                        SettingsCommand::ImportDbBundle,
                    ))),
            );

        div()
            .debug_selector(|| IMPORT_EXPORT_SECTION_SELECTOR.to_owned())
            .flex()
            .flex_col()
            .child(page_head(
                theme,
                i18n.t("settings.importExport.heading"),
                i18n.t("settings.importExport.description"),
                None,
            ))
            .child(section_block(
                theme,
                i18n.t("settings.importExport.metadataHeading"),
                None,
                metadata_card.into_any_element(),
            ))
            .child(section_block(
                theme,
                i18n.t("settings.importExport.backupHeading"),
                None,
                div()
                    .flex()
                    .flex_col()
                    .child(backup_card)
                    .child(status_block(
                        "settings-import-export-status",
                        IMPORT_EXPORT_LOADER_SELECTOR,
                        settings.status(OperationSection::ImportExport),
                        i18n,
                        theme,
                    ))
                    .into_any_element(),
            ))
            .into_any_element()
    }

    /// The overwrite confirmation of a restore: nothing is imported before "Confirm".
    pub(super) fn import_overwrite_dialog(
        &self,
        i18n: &I18n<'_>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locked = self.runtime.read(cx).model().settings().is_locked();
        Modal::new(
            "settings-import-db-overwrite-dialog",
            &self.import_overwrite_modal,
        )
        .label(i18n.t("common.confirm"))
        .size(ModalSize::Small)
        .flush(true)
        .theme(theme)
        .child(
            div()
                .flex()
                .flex_col()
                .child(modal::header_band(
                    theme,
                    None,
                    i18n.t("common.confirm"),
                    None,
                    None,
                ))
                .child(div().p(px(18.0)).child(confirm_text(
                    theme,
                    i18n.t("settings.actions.dialogs.confirmDbImportOverwrite"),
                )))
                .child(
                    modal::footer_band(theme)
                        .child(
                            Button::new(IMPORT_OVERWRITE_CANCEL_ID, i18n.t("common.cancel"))
                                .debug_selector(IMPORT_OVERWRITE_CANCEL_ID)
                                .variant(ButtonVariant::Secondary)
                                .button_size(ButtonSize::Sm)
                                .disabled(locked)
                                .on_click(self.send_on_click(|| {
                                    RuntimeInput::settings(SettingsCommand::CancelImportDbOverwrite)
                                })),
                        )
                        .child(hooks::target(
                            Target::Button("common.confirm"),
                            Button::new(IMPORT_OVERWRITE_CONFIRM_ID, i18n.t("common.confirm"))
                                .debug_selector(IMPORT_OVERWRITE_CONFIRM_ID)
                                .variant(ButtonVariant::DangerSolid)
                                .button_size(ButtonSize::Sm)
                                .disabled(locked)
                                .on_click(self.send_on_click(|| {
                                    RuntimeInput::settings(
                                        SettingsCommand::ConfirmImportDbOverwrite,
                                    )
                                })),
                        )),
                ),
        )
        .into_any_element()
    }
}
