//! Renaming, merging and deleting a tag (plan tags v2, stage 8): operations of the
//! runner's tags section ([`OperationSection::Tags`]) behind the library's mutation
//! barrier, as CSV import is.
//!
//! The tags page asks for one once its own confirmation was given (a merge, a delete;
//! a plain rename has none) and its own writes have gone out. The operation puts up the
//! barrier (`LibraryInput::BeginMaintenance`), so a tag write already admitted ends
//! first and new ones are refused, and calls `rename_tag` or `delete_tag` only once it
//! is granted. Whatever the call answers, `LibraryInput::EndMaintenance` with
//! [`LibraryReset::Identity`] follows: the editors, the details cache and the tags page
//! forget what they read, and the library (the query and the known tags) is read again.
//! Between the reset and that refresh the runtime is told the outcome
//! ([`SettingsEffect::TagOperation`]): the tags page shows the merge target or closes
//! its modal, and a search that names the old tag is cleared. A refused barrier never
//! ran the call; the library is read again all the same and the refusal is the
//! operation's error.

use media_tagger_core::models::{DeleteTagSummary, RenameTagSummary};

use super::{Kind, Settings, SettingsEffect, Stage, Start, SETTINGS_TICKET_BASE};
use crate::{
    backend::BackendResult,
    i18n::Params,
    library::{LibraryInput, LibraryReset, Ticket},
    settings::{
        status::{OperationSection, StatusMessage},
        tags::{TagOperationOutcome, DELETE_TAG_ERROR, RENAME_TAG_ERROR},
    },
};

impl Settings {
    /// Begins a tag operation of `kind` (whose ticket is the next one) and puts up the
    /// barrier.
    fn begin_tag_operation(
        &mut self,
        kind: impl FnOnce(Ticket) -> Kind,
        pending: StatusMessage,
        error_prefix: &'static str,
    ) -> Vec<SettingsEffect> {
        let ticket = Ticket(SETTINGS_TICKET_BASE + self.last_ticket + 1);
        if self
            .begin(Start {
                kind: kind(ticket),
                section: OperationSection::Tags,
                pending,
                error_prefix,
                filter: None,
                global: true,
            })
            .is_none()
        {
            return Vec::new();
        }
        self.last_ticket += 1;
        self.stage(Stage::Barrier);
        vec![SettingsEffect::Library(Box::new(
            LibraryInput::BeginMaintenance { ticket },
        ))]
    }

    pub(super) fn rename_tag(
        &mut self,
        tag_id: i64,
        from: String,
        to: String,
    ) -> Vec<SettingsEffect> {
        let pending = StatusMessage::key_with(
            "settings.tags.operations.renaming",
            Params::new().with("from", &from).with("to", &to),
        );
        self.begin_tag_operation(
            |ticket| Kind::RenameTag {
                ticket,
                tag_id,
                from,
                to,
            },
            pending,
            RENAME_TAG_ERROR,
        )
    }

    pub(super) fn delete_tag(&mut self, tag_id: i64, name: String) -> Vec<SettingsEffect> {
        let pending = StatusMessage::key_with(
            "settings.tags.operations.deleting",
            Params::new().with("name", &name),
        );
        self.begin_tag_operation(
            |ticket| Kind::DeleteTag {
                ticket,
                tag_id,
                name,
            },
            pending,
            DELETE_TAG_ERROR,
        )
    }

    /// The barrier's ticket and the tag of the tag operation that runs.
    fn tag_operation(&self) -> Option<(Ticket, i64)> {
        match self.active.as_ref().map(|active| &active.kind)? {
            Kind::RenameTag { ticket, tag_id, .. } | Kind::DeleteTag { ticket, tag_id, .. } => {
                Some((*ticket, *tag_id))
            }
            _ => None,
        }
    }

    /// The end of the barrier with the identity reset, whatever the call answered: a
    /// failure alone does not say whether the transaction committed.
    fn end_tag_barrier(&self, ticket: Ticket) -> SettingsEffect {
        SettingsEffect::Library(Box::new(LibraryInput::EndMaintenance {
            ticket,
            reset: Some(LibraryReset::Identity),
        }))
    }

    /// The outcome of a tag operation that failed with `message`; nothing for another
    /// operation.
    pub(super) fn tag_operation_failed(&self, message: &StatusMessage) -> Vec<SettingsEffect> {
        self.tag_operation()
            .map(|(_, tag_id)| {
                SettingsEffect::TagOperation(TagOperationOutcome::Failed {
                    tag_id,
                    message: message.clone(),
                })
            })
            .into_iter()
            .collect()
    }

    pub(super) fn tag_renamed(
        &mut self,
        result: BackendResult<RenameTagSummary>,
    ) -> Vec<SettingsEffect> {
        let Some(Kind::RenameTag {
            ticket,
            tag_id,
            from,
            ..
        }) = self.active.as_ref().map(|active| &active.kind)
        else {
            return Vec::new();
        };
        let (ticket, tag_id, from) = (*ticket, *tag_id, from.clone());
        let mut effects = vec![self.end_tag_barrier(ticket)];
        match result {
            Ok(summary) => {
                let key = if summary.merged {
                    "settings.tags.operations.merged"
                } else {
                    "settings.tags.operations.renamed"
                };
                let message = StatusMessage::key_with(
                    key,
                    Params::new()
                        .with("from", &from)
                        .with("to", &summary.tag.name)
                        .with("count", summary.assets_updated),
                );
                effects.push(SettingsEffect::TagOperation(TagOperationOutcome::Renamed {
                    tag_id,
                    from,
                    summary,
                }));
                effects.extend(self.settle(true, false, true, message));
            }
            Err(error) => {
                let message = self.failure(error.text());
                effects.extend(self.tag_operation_failed(&message));
                effects.extend(self.settle(true, false, false, message));
            }
        }
        effects
    }

    pub(super) fn tag_deleted(
        &mut self,
        result: BackendResult<DeleteTagSummary>,
    ) -> Vec<SettingsEffect> {
        let Some(Kind::DeleteTag {
            ticket,
            tag_id,
            name,
        }) = self.active.as_ref().map(|active| &active.kind)
        else {
            return Vec::new();
        };
        let (ticket, tag_id, name) = (*ticket, *tag_id, name.clone());
        let mut effects = vec![self.end_tag_barrier(ticket)];
        match result {
            Ok(summary) => {
                let message = StatusMessage::key_with(
                    "settings.tags.operations.deleted",
                    Params::new()
                        .with("name", &name)
                        .with("count", summary.assets_updated),
                );
                effects.push(SettingsEffect::TagOperation(TagOperationOutcome::Deleted {
                    tag_id,
                    name,
                    summary,
                }));
                effects.extend(self.settle(true, false, true, message));
            }
            Err(error) => {
                let message = self.failure(error.text());
                effects.extend(self.tag_operation_failed(&message));
                effects.extend(self.settle(true, false, false, message));
            }
        }
        effects
    }
}

#[cfg(test)]
mod tests {
    use media_tagger_core::models::{DeleteTagSummary, RenameTagSummary, TagInfo};

    use crate::{
        backend::BackendError,
        library::{LibraryEvent, LibraryInput, LibraryReset, TagStateError, Ticket},
        model::Model,
        settings::{
            status::{OperationSection, StatusMessage},
            tags::{TagOperationOutcome, DELETE_TAG_ERROR, RENAME_TAG_ERROR},
            OperationId, Settings, SettingsCall, SettingsCommand, SettingsEffect, SettingsInput,
            SettingsReply, SETTINGS_TICKET_BASE,
        },
    };

    fn rename(settings: &mut Settings) -> Vec<SettingsEffect> {
        settings.handle(SettingsInput::Command(SettingsCommand::RenameTag {
            tag_id: 7,
            from: "kitty".into(),
            to: "cat".into(),
        }))
    }

    /// The barrier's ticket of the effects.
    fn begun(effects: &[SettingsEffect]) -> Ticket {
        match effects {
            [SettingsEffect::Library(input)] => match **input {
                LibraryInput::BeginMaintenance { ticket } => ticket,
                ref other => panic!("not a barrier: {other:?}"),
            },
            other => panic!("one barrier, not {other:?}"),
        }
    }

    fn granted(settings: &mut Settings, ticket: Ticket) -> (OperationId, SettingsCall) {
        let effects = settings.handle(SettingsInput::Library(LibraryEvent::MaintenanceReady {
            ticket,
        }));
        match effects.as_slice() {
            [SettingsEffect::Call(call)] => (settings.active_operation().unwrap(), call.clone()),
            other => panic!("one call, not {other:?}"),
        }
    }

    /// The end of the barrier, the outcome and the library refresh, in this order.
    fn ended(effects: Vec<SettingsEffect>, ticket: Ticket) -> (TagOperationOutcome, Ticket) {
        let [first, second, third]: [SettingsEffect; 3] =
            effects.try_into().expect("three effects");
        match first {
            SettingsEffect::Library(input) => assert!(matches!(
                *input,
                LibraryInput::EndMaintenance {
                    ticket: ended,
                    reset: Some(LibraryReset::Identity),
                } if ended == ticket
            )),
            other => panic!("not the barrier's end: {other:?}"),
        }
        let SettingsEffect::TagOperation(outcome) = second else {
            panic!("not the outcome: {second:?}");
        };
        let SettingsEffect::Library(refresh) = third else {
            panic!("not the refresh: {third:?}");
        };
        let LibraryInput::Refresh {
            ticket: Some(refresh),
        } = *refresh
        else {
            panic!("not a refresh");
        };
        (outcome, refresh)
    }

    fn refreshed(settings: &mut Settings, ticket: Ticket) {
        settings.handle(SettingsInput::Library(LibraryEvent::Refreshed {
            ticket,
            result: Ok(()),
        }));
    }

    #[test]
    fn a_rename_runs_inside_the_barrier_and_ends_with_an_identity_reset_and_a_refresh() {
        let mut settings = Settings::new();
        let ticket = begun(&rename(&mut settings));
        assert!(settings.is_locked() && settings.global_loading());
        assert!(settings.status(OperationSection::Tags).loading);
        assert_eq!(
            settings.last_operation(),
            Some(("rename-tag", OperationSection::Tags))
        );
        // Another operation is refused while it waits.
        assert!(rename(&mut settings).is_empty());

        let (op, call) = granted(&mut settings, ticket);
        assert_eq!(
            call,
            SettingsCall::RenameTag {
                op,
                tag_id: 7,
                name: "cat".into()
            }
        );
        let summary = RenameTagSummary {
            tag: TagInfo::plain(9, "cat"),
            merged: true,
            assets_updated: 3,
            revision: 4,
        };
        let effects = settings.handle(SettingsInput::Reply {
            op,
            reply: SettingsReply::TagRenamed(Ok(summary.clone())),
        });
        let (outcome, refresh) = ended(effects, ticket);
        assert_eq!(
            outcome,
            TagOperationOutcome::Renamed {
                tag_id: 7,
                from: "kitty".into(),
                summary
            }
        );
        assert_eq!(outcome.removed_name(), Some("kitty"));
        assert!(settings.is_locked(), "until the library was read again");
        refreshed(&mut settings, refresh);
        assert!(!settings.is_locked());
        let status = settings.status(OperationSection::Tags);
        assert!(!status.loading);
        assert_eq!(
            status.message.summary_key(),
            Some("settings.tags.operations.merged")
        );
    }

    #[test]
    fn a_delete_runs_inside_the_barrier_and_a_failed_one_still_resets() {
        let mut settings = Settings::new();
        let start = || SettingsCommand::DeleteTag {
            tag_id: 7,
            name: "kitty".into(),
        };
        let ticket = begun(&settings.handle(SettingsInput::Command(start())));
        let (op, call) = granted(&mut settings, ticket);
        assert_eq!(call, SettingsCall::DeleteTag { op, tag_id: 7 });
        let summary = DeleteTagSummary {
            assets_updated: 2,
            revision: 3,
        };
        let (outcome, refresh) = ended(
            settings.handle(SettingsInput::Reply {
                op,
                reply: SettingsReply::TagDeleted(Ok(summary.clone())),
            }),
            ticket,
        );
        assert_eq!(outcome.removed_name(), Some("kitty"));
        refreshed(&mut settings, refresh);
        assert_eq!(
            settings
                .status(OperationSection::Tags)
                .message
                .summary_key(),
            Some("settings.tags.operations.deleted")
        );

        // A failure: the reset all the same, the outcome carries the error line.
        let ticket = begun(&settings.handle(SettingsInput::Command(start())));
        let (op, _) = granted(&mut settings, ticket);
        let (outcome, refresh) = ended(
            settings.handle(SettingsInput::Reply {
                op,
                reply: SettingsReply::TagDeleted(Err(BackendError::rejected(
                    "i18n:tags.errors.notFound",
                ))),
            }),
            ticket,
        );
        let expected = StatusMessage::failed(DELETE_TAG_ERROR, "i18n:tags.errors.notFound");
        assert_eq!(
            outcome,
            TagOperationOutcome::Failed {
                tag_id: 7,
                message: expected.clone()
            }
        );
        assert_eq!(outcome.removed_name(), None);
        refreshed(&mut settings, refresh);
        assert_eq!(settings.status(OperationSection::Tags).message, expected);
    }

    // The tickets of two tag operations in a row, and of the refresh between them, are
    // new and rise; an answer for the first barrier is no answer for the second.
    #[test]
    fn consecutive_tag_operations_take_rising_tickets_and_ignore_the_grant_of_the_first() {
        let mut settings = Settings::new();
        let first = begun(&rename(&mut settings));
        assert!(first > Ticket(SETTINGS_TICKET_BASE));
        let (op, _) = granted(&mut settings, first);
        let (_, refresh) = ended(
            settings.handle(SettingsInput::Reply {
                op,
                reply: SettingsReply::TagRenamed(Err(BackendError::rejected(
                    "i18n:tags.errors.notFound",
                ))),
            }),
            first,
        );
        assert!(refresh > first);
        refreshed(&mut settings, refresh);
        assert!(!settings.is_locked());

        let second = begun(
            &settings.handle(SettingsInput::Command(SettingsCommand::DeleteTag {
                tag_id: 7,
                name: "kitty".into(),
            })),
        );
        assert!(second > refresh, "{second:?} after {refresh:?}");
        assert!(second > first);

        // The grant of the first barrier does not release the second.
        for stale in [first, refresh] {
            let effects = settings.handle(SettingsInput::Library(LibraryEvent::MaintenanceReady {
                ticket: stale,
            }));
            assert!(effects.is_empty(), "{effects:?}");
        }
        granted(&mut settings, second);
    }

    #[test]
    fn a_refused_barrier_never_calls_and_reads_the_library_again() {
        let mut settings = Settings::new();
        let ticket = begun(&rename(&mut settings));
        let effects = settings.handle(SettingsInput::Library(LibraryEvent::MaintenanceRejected {
            ticket,
            error: TagStateError::Unavailable,
        }));
        let [SettingsEffect::TagOperation(outcome), SettingsEffect::Library(refresh)] =
            effects.as_slice()
        else {
            panic!("the outcome and a refresh, not {effects:?}");
        };
        assert!(matches!(
            outcome,
            TagOperationOutcome::Failed { tag_id: 7, message }
                if message.error_key() == Some(RENAME_TAG_ERROR)
        ));
        let LibraryInput::Refresh {
            ticket: Some(refresh),
        } = **refresh
        else {
            panic!("not a refresh");
        };
        refreshed(&mut settings, refresh);
        assert!(!settings.is_locked());
    }

    #[test]
    fn a_unicode_case_only_rename_has_no_removed_name_while_a_real_rename_does() {
        let case_only = TagOperationOutcome::Renamed {
            tag_id: 7,
            from: "Żółw".into(),
            summary: RenameTagSummary {
                tag: TagInfo::plain(7, "żółw"),
                merged: false,
                assets_updated: 1,
                revision: 2,
            },
        };
        assert_eq!(case_only.removed_name(), None);

        let renamed = TagOperationOutcome::Renamed {
            tag_id: 7,
            from: "Żółw".into(),
            summary: RenameTagSummary {
                tag: TagInfo::plain(7, "lis"),
                merged: false,
                assets_updated: 1,
                revision: 3,
            },
        };
        assert_eq!(renamed.removed_name(), Some("Żółw"));
    }
}
