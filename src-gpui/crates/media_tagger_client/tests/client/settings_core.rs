//! The settings model inside the application runtime (epic E17), against the scripted
//! backend on the deterministic executor: the exclusive runner, the progress filter,
//! the refreshes an operation ends with, and clear-library behind the mutation barrier.

use crate::support::summary;
use std::{sync::Arc, time::Duration};

use media_tagger_client::{
    backend::{BackendError, FakeBackend},
    exec::{Executor, ManualExecutor},
    i18n::{I18n, Language},
    library::{LibraryEvent, LibraryInput, TagStateError, Ticket},
    model::{Driver, Model},
    prefs::MemoryPrefsStore,
    runtime::{AppRuntime, RuntimeConfig, RuntimeInput, RuntimeRunner},
    settings::{
        model::FolderAddition, progress::ThumbnailCounts, OperationSection, Settings, SettingsCall,
        SettingsCommand, SettingsEffect, SettingsInput, SettingsReply, SettingsSection,
        StatusMessage, SETTINGS_TICKET_BASE,
    },
    theme::ThemeName,
};
use media_tagger_core::models::{
    ClearLibrarySummary, ScanProgress, ScanRoot, StartAssetQueryResult, TagListPage,
    VideoToolStatus,
};

struct Fixture {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
    driver: Driver<AppRuntime, RuntimeRunner>,
}

fn root(path: &str) -> ScanRoot {
    ScanRoot {
        path: path.to_owned(),
        auto_scan_on_startup: true,
    }
}

impl Fixture {
    /// A started runtime over one root, the startup scan without work.
    fn started() -> Self {
        let backend = Arc::new(FakeBackend::new());
        backend
            .on_start_asset_query(|_| {
                Ok(StartAssetQueryResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: 0,
                    offset: 0,
                    items: Vec::new(),
                })
            })
            .on_list_tags(|_, _, _| {
                Ok(TagListPage {
                    items: Vec::new(),
                    total: 0,
                })
            })
            .on_scan_startup_roots(|| Ok(None))
            .on_list_scan_roots(|| Ok(vec![root("/media")]))
            .on_get_video_tool_status(|| {
                Ok(VideoToolStatus {
                    ffmpeg_available: true,
                    ffprobe_available: false,
                })
            });
        let executor = Arc::new(ManualExecutor::new());
        let driver = Driver::new(
            AppRuntime::new(RuntimeConfig {
                theme: ThemeName::Dark,
                palette: Default::default(),
                language: Language::En,
                motion: Default::default(),
                tutorial_completed: true,
            }),
            RuntimeRunner::new(backend.clone(), Arc::new(MemoryPrefsStore::default())),
            executor.clone() as Arc<dyn Executor>,
        );
        let mut fixture = Self {
            backend,
            executor,
            driver,
        };
        fixture.send(RuntimeInput::Start);
        fixture.settle();
        fixture
    }

    fn runtime(&self) -> &AppRuntime {
        self.driver.model()
    }

    fn send(&mut self, input: RuntimeInput) {
        self.driver.handle(input);
    }

    fn command(&mut self, command: SettingsCommand) {
        self.send(RuntimeInput::settings(command));
    }

    fn settle(&mut self) {
        while self.executor.run_all() > 0 || self.driver.pump() > 0 {}
    }

    fn line(&self, section: OperationSection) -> String {
        self.runtime()
            .settings()
            .status(section)
            .message
            .resolve(&I18n::new(Language::En))
    }

    fn calls(&self, method: &str) -> usize {
        self.backend
            .called_methods()
            .into_iter()
            .filter(|called| *called == method)
            .count()
    }
}

#[test]
fn the_startup_scan_holds_the_lock_and_a_launch_without_work_leaves_the_line_empty() {
    let fx = Fixture::started();
    let settings = fx.runtime().settings();
    assert!(!settings.is_locked());
    assert!(!settings.status(OperationSection::Scan).loading);
    assert_eq!(
        settings.status(OperationSection::Scan).message,
        StatusMessage::Text(String::new())
    );
    let tools = settings.video_tools().expect("read at start");
    assert!(tools.ffmpeg && !tools.ffprobe);
    assert_eq!(fx.calls("get_video_tool_status"), 1);
}

#[test]
fn the_page_of_a_running_operation_is_busy_until_it_ends() {
    let mut fx = Fixture::started();
    fx.backend.on_rescan_all_roots(|| Ok(summary(2)));
    let busy = |fx: &Fixture| {
        SettingsSection::ALL
            .into_iter()
            .filter(|page| fx.runtime().settings().page_busy(*page))
            .collect::<Vec<_>>()
    };
    assert!(busy(&fx).is_empty());

    fx.command(SettingsCommand::RescanAll);
    assert_eq!(busy(&fx), [SettingsSection::Scan]);

    fx.settle();
    assert!(busy(&fx).is_empty());
}

#[test]
fn a_second_operation_is_refused_in_the_same_turn() {
    let mut fx = Fixture::started();
    fx.backend.on_rescan_all_roots(|| Ok(summary(2)));

    fx.command(SettingsCommand::RescanAll);
    assert!(fx.runtime().settings().is_locked());
    assert!(fx.runtime().maintenance_loading());
    let pending = fx.executor.pending();
    for command in [
        SettingsCommand::RenderAllThumbnails,
        SettingsCommand::RescanRoot("/media".into()),
        SettingsCommand::SetAutoScan {
            path: "/media".into(),
            enabled: false,
        },
        SettingsCommand::PickFolder,
        SettingsCommand::ConfirmClear,
    ] {
        fx.command(command);
        assert_eq!(fx.executor.pending(), pending, "nothing else was started");
    }
    assert_eq!(fx.line(OperationSection::Scan), "Rescanning all folders...");
    assert_eq!(
        fx.line(OperationSection::Danger),
        "No destructive operation running"
    );
    assert!(fx.runtime().settings().folder_picker_request().is_none());

    fx.settle();
    assert!(!fx.runtime().settings().is_locked());
    assert_eq!(
        fx.line(OperationSection::Scan),
        "Done. Indexed: 2, removed: 0, failed: 0"
    );
    assert_eq!(fx.calls("rescan_all_roots"), 1);
    assert_eq!(fx.calls("render_all_thumbnails"), 0);
}

#[test]
fn progress_is_subscribed_before_the_call_and_only_own_phases_count() {
    let mut fx = Fixture::started();
    let backend = Arc::downgrade(&fx.backend);
    fx.backend.on_rescan_all_roots(move || {
        let backend = backend.upgrade().expect("the fake");
        assert_eq!(
            backend.progress_listeners(),
            1,
            "subscribed before the call"
        );
        for (phase, processed) in [("thumbs", 1), ("scanning", 2)] {
            backend.emit_progress(ScanProgress {
                phase: phase.into(),
                processed,
                total: 5,
                message: String::new(),
            });
        }
        Ok(summary(5))
    });

    fx.command(SettingsCommand::RescanAll);
    assert!(fx.executor.run_next());
    // The two progress events, then the reply.
    assert!(fx.driver.pump_one(Duration::ZERO));
    assert_eq!(fx.line(OperationSection::Scan), "Rescanning all folders...");
    assert!(fx.driver.pump_one(Duration::ZERO));
    assert_eq!(fx.line(OperationSection::Scan), "Scanning 2/5");
    assert_eq!(
        fx.runtime()
            .settings()
            .status(OperationSection::Scan)
            .progress
            .as_ref()
            .map(|progress| progress.processed),
        Some(2)
    );
    assert_eq!(
        fx.backend.progress_listeners(),
        0,
        "unsubscribed with the reply"
    );
    fx.settle();
    assert_eq!(
        fx.line(OperationSection::Scan),
        "Done. Indexed: 5, removed: 0, failed: 0"
    );
    assert!(fx
        .runtime()
        .settings()
        .status(OperationSection::Scan)
        .progress
        .is_none());
}

#[test]
fn a_failed_rescan_still_refreshes_and_keeps_its_error() {
    let mut fx = Fixture::started();
    fx.backend
        .on_rescan_all_roots(|| Err(BackendError::rejected("i18n:common.libraryBusy")));
    let queries = fx.calls("start_asset_query");
    let listings = fx.calls("list_scan_roots");

    fx.command(SettingsCommand::RescanAll);
    fx.settle();

    assert_eq!(fx.calls("start_asset_query"), queries + 1);
    assert_eq!(fx.calls("list_scan_roots"), listings + 1);
    assert_eq!(
        fx.line(OperationSection::Scan),
        "Rescan error: A scan or another library operation is running. Try again when it finishes."
    );
    assert!(!fx.runtime().settings().is_locked());
}

#[test]
fn clear_library_runs_behind_the_barrier_and_lists_the_roots_again() {
    let mut fx = Fixture::started();
    fx.backend.on_clear_library_data(|| {
        Ok(ClearLibrarySummary {
            removed_assets: 3,
            removed_roots: 1,
            removed_thumbnails: 2,
        })
    });
    fx.backend.on_list_scan_roots(|| Ok(Vec::new()));

    fx.command(SettingsCommand::OpenClearConfirm);
    assert!(fx.runtime().settings().clear_confirm_open());
    fx.command(SettingsCommand::ConfirmClear);
    assert!(!fx.runtime().settings().clear_confirm_open());
    assert!(fx.runtime().library().maintenance_active());
    fx.settle();

    assert_eq!(fx.calls("clear_library_data"), 1);
    assert!(!fx.runtime().library().maintenance_active());
    assert!(!fx.runtime().has_scan_roots());
    assert_eq!(
        fx.line(OperationSection::Danger),
        "Library cleared. Assets: 3, roots: 1, thumbnails: 2"
    );
}

#[test]
fn remove_waits_for_its_confirmation() {
    let mut fx = Fixture::started();
    fx.backend.on_remove_scan_root(|_| {
        Ok(media_tagger_core::models::RemoveRootSummary {
            removed_assets: 4,
            removed_thumbnails: 1,
        })
    });

    fx.command(SettingsCommand::RequestRemoveRoot("/media".into()));
    assert_eq!(
        fx.runtime().settings().remove_root_confirm(),
        Some("/media")
    );
    assert_eq!(fx.calls("remove_scan_root"), 0);
    fx.command(SettingsCommand::CancelRemoveRoot);
    assert_eq!(fx.runtime().settings().remove_root_confirm(), None);

    fx.command(SettingsCommand::RequestRemoveRoot("/media".into()));
    fx.command(SettingsCommand::ConfirmRemoveRoot);
    fx.settle();
    assert_eq!(fx.calls("remove_scan_root"), 1);
    assert_eq!(
        fx.line(OperationSection::Scan),
        "Removed root. Assets: 4, thumbnails: 1"
    );
}

// The folder dialog an operation waits for is visible until the adapter takes it, and
// the answer of its own operation closes the question whether it was taken or not.
#[test]
fn the_folder_dialog_request_is_visible_until_taken_and_cleared_by_its_answer() {
    let mut fx = Fixture::started();
    assert!(fx.runtime().settings().folder_picker_request().is_none());

    fx.command(SettingsCommand::PickFolder);
    let op = fx.runtime().settings().active_operation().expect("running");
    let request = fx
        .runtime()
        .settings()
        .folder_picker_request()
        .expect("the dialog is asked for");
    assert_eq!(request.op, op);
    assert_eq!(
        request.title_key,
        "settings.actions.dialogs.selectMediaFolder"
    );
    assert_eq!(
        fx.runtime().settings().folder_picker_request(),
        Some(request)
    );
    // Taken once, and then nobody waits for the adapter any more.
    assert_eq!(
        fx.driver.model_mut().take_folder_picker_request(),
        Some(request)
    );
    assert!(fx.runtime().settings().folder_picker_request().is_none());
    assert!(fx.driver.model_mut().take_folder_picker_request().is_none());

    // A dialog the adapter has not taken yet is closed by the answer of its operation.
    fx.driver
        .handle(RuntimeInput::Settings(SettingsInput::FoldersPicked {
            op,
            result: Ok(None),
        }));
    fx.command(SettingsCommand::PickFolder);
    let op = fx.runtime().settings().active_operation().expect("running");
    assert!(fx.runtime().settings().folder_picker_request().is_some());
    fx.driver
        .handle(RuntimeInput::Settings(SettingsInput::FoldersPicked {
            op,
            result: Ok(None),
        }));
    assert!(fx.runtime().settings().folder_picker_request().is_none());
    assert!(!fx.runtime().settings().is_locked());
}

#[test]
fn the_file_dialog_request_is_visible_until_taken_and_cleared_by_its_answer() {
    let mut fx = Fixture::started();
    assert!(!fx.runtime().settings().path_dialog_pending());
    assert!(fx.runtime().settings().path_dialog_request().is_none());

    fx.command(SettingsCommand::ExportCsv);
    let op = fx.runtime().settings().active_operation().expect("running");
    let settings = fx.runtime().settings();
    assert!(settings.path_dialog_pending());
    let request = settings.path_dialog_request().expect("asked for").clone();
    assert_eq!(request.op, op);
    // Taken once; the operation still waits for the answer.
    assert_eq!(
        fx.driver.model_mut().take_path_dialog_request(),
        Some(request)
    );
    assert!(fx.runtime().settings().path_dialog_request().is_none());
    assert!(fx.runtime().settings().path_dialog_pending());

    // The answer ends the waiting, taken or not.
    fx.driver
        .handle(RuntimeInput::Settings(SettingsInput::PathPicked {
            op,
            result: Ok(None),
        }));
    assert!(!fx.runtime().settings().path_dialog_pending());

    fx.command(SettingsCommand::ExportCsv);
    let op = fx.runtime().settings().active_operation().expect("running");
    assert!(fx.runtime().settings().path_dialog_request().is_some());
    fx.driver
        .handle(RuntimeInput::Settings(SettingsInput::PathPicked {
            op,
            result: Ok(None),
        }));
    assert!(fx.runtime().settings().path_dialog_request().is_none());
    assert!(!fx.runtime().settings().path_dialog_pending());
}

fn command(settings: &mut Settings, command: SettingsCommand) -> Vec<SettingsEffect> {
    settings.handle(SettingsInput::Command(command))
}

// "Choose folder": the line names what the dialog returned, and how many of the
// folders were already there.
#[test]
fn the_folders_added_line_carries_the_folders_the_dialog_returned() {
    let mut settings = Settings::new();
    command(&mut settings, SettingsCommand::PickFolder);
    let op = settings.active_operation().expect("running");
    let effects = settings.handle(SettingsInput::FoldersPicked {
        op,
        result: Ok(Some(vec!["/a".into(), "/b".into(), "/a".into()])),
    });
    assert!(matches!(
        effects.as_slice(),
        [SettingsEffect::Call(SettingsCall::AddFolders { .. })]
    ));
    settings.handle(SettingsInput::Reply {
        op,
        reply: SettingsReply::FoldersAdded(Ok(FolderAddition {
            previous: vec!["/a".into()],
            roots: vec![root("/a"), root("/b")],
        })),
    });
    assert_eq!(
        settings.status(OperationSection::Scan).message,
        StatusMessage::FoldersAdded {
            selected: vec!["/a".into(), "/b".into()],
            added: vec!["/b".into()],
            skipped: 1,
        }
    );
}

// A bulk thumbnail render names itself in its summary: the render of everything and the
// retry of the failed ones each carry their own label.
#[test]
fn a_thumbnail_summary_carries_the_label_of_its_own_operation() {
    let counts = ThumbnailCounts {
        generated: 1,
        failed: 0,
        skipped_failed: 0,
        processed: 1,
        total: 1,
        cancelled: false,
        later_frame: 0,
        flat_fallback: 0,
    };
    for (command_to_run, label_key) in [
        (
            SettingsCommand::RenderAllThumbnails,
            "settings.actions.summary.allThumbnailsLabel",
        ),
        (
            SettingsCommand::RenderFailedThumbnails,
            "settings.actions.summary.failedRetryLabel",
        ),
    ] {
        let mut settings = Settings::new();
        command(&mut settings, command_to_run);
        let op = settings.active_operation().expect("running");
        let effects = settings.handle(SettingsInput::Reply {
            op,
            reply: SettingsReply::Thumbnails(Ok(counts)),
        });
        let ticket = refresh_ticket(&effects);
        settings.handle(SettingsInput::Library(LibraryEvent::Refreshed {
            ticket,
            result: Ok(()),
        }));
        assert_eq!(
            settings.status(OperationSection::Scan).message,
            StatusMessage::ThumbnailSummary { label_key, counts }
        );
    }
}

fn refresh_ticket(effects: &[SettingsEffect]) -> Ticket {
    effects
        .iter()
        .find_map(|effect| match effect {
            SettingsEffect::Library(input) => match &**input {
                LibraryInput::Refresh { ticket } => *ticket,
                _ => None,
            },
            _ => None,
        })
        .expect("a library refresh")
}

fn barrier_ticket(effects: &[SettingsEffect]) -> Ticket {
    effects
        .iter()
        .find_map(|effect| match effect {
            SettingsEffect::Library(input) => match &**input {
                LibraryInput::BeginMaintenance { ticket } => Some(*ticket),
                _ => None,
            },
            _ => None,
        })
        .expect("a mutation barrier")
}

/// Answers the refreshes an operation's result asked for, so the operation ends.
fn answer_refreshes(settings: &mut Settings, effects: &[SettingsEffect]) {
    let op = settings.active_operation().expect("running");
    for effect in effects {
        match effect {
            SettingsEffect::Library(input) => {
                if let LibraryInput::Refresh {
                    ticket: Some(ticket),
                } = &**input
                {
                    settings.handle(SettingsInput::Library(LibraryEvent::Refreshed {
                        ticket: *ticket,
                        result: Ok(()),
                    }));
                }
            }
            SettingsEffect::Call(SettingsCall::ListRoots { .. }) => {
                settings.handle(SettingsInput::Reply {
                    op,
                    reply: SettingsReply::RootsListed(Ok(Vec::new())),
                });
            }
            _ => {}
        }
    }
}

// Every ticket the model hands the library is a new one, above those before it and in
// the range of the settings, so an answer to an earlier request is never taken for the
// answer to a later one.
#[test]
fn every_ticket_of_the_settings_is_new_and_above_the_one_before() {
    let mut settings = Settings::new();
    let mut tickets = Vec::new();

    for round in 0..2 {
        // A rescan asks the library for a refresh.
        command(&mut settings, SettingsCommand::RescanAll);
        let op = settings.active_operation().expect("running");
        let effects = settings.handle(SettingsInput::Reply {
            op,
            reply: SettingsReply::Scanned(Ok(crate::support::summary(2))),
        });
        tickets.push(refresh_ticket(&effects));
        answer_refreshes(&mut settings, &effects);
        assert!(!settings.is_locked(), "round {round}");

        // Clear-library puts up the barrier.
        let effects = command(&mut settings, SettingsCommand::ConfirmClear);
        let barrier = barrier_ticket(&effects);
        tickets.push(barrier);
        settings.handle(SettingsInput::Library(LibraryEvent::MaintenanceReady {
            ticket: barrier,
        }));
        let op = settings.active_operation().expect("running");
        let effects = settings.handle(SettingsInput::Reply {
            op,
            // A failed clear refreshes the library once the barrier is down.
            reply: SettingsReply::Cleared(Err(BackendError::rejected("i18n:common.libraryBusy"))),
        });
        tickets.push(refresh_ticket(&effects));
        answer_refreshes(&mut settings, &effects);
        assert!(!settings.is_locked(), "round {round}");
    }

    assert!(tickets[0] > Ticket(SETTINGS_TICKET_BASE), "{tickets:?}");
    assert!(
        tickets.windows(2).all(|pair| pair[0] < pair[1]),
        "{tickets:?}"
    );
    assert!(tickets.iter().all(|ticket| Settings::owns(*ticket)));
}

// The barrier of the operation that waits is the only one whose answer counts.
#[test]
fn a_maintenance_grant_for_another_barrier_is_ignored() {
    let mut settings = Settings::new();
    let barrier = barrier_ticket(&command(&mut settings, SettingsCommand::ConfirmClear));
    let other = Ticket(barrier.0 + 1);

    let effects = settings.handle(SettingsInput::Library(LibraryEvent::MaintenanceReady {
        ticket: other,
    }));
    assert!(effects.is_empty(), "{effects:?}");

    let effects = settings.handle(SettingsInput::Library(LibraryEvent::MaintenanceReady {
        ticket: barrier,
    }));
    assert!(matches!(
        effects.as_slice(),
        [SettingsEffect::Call(SettingsCall::ClearLibrary { .. })]
    ));
}

#[test]
fn a_maintenance_refusal_for_another_barrier_is_ignored() {
    let mut settings = Settings::new();
    let barrier = barrier_ticket(&command(&mut settings, SettingsCommand::ConfirmClear));
    let other = Ticket(barrier.0 + 1);

    let effects = settings.handle(SettingsInput::Library(LibraryEvent::MaintenanceRejected {
        ticket: other,
        error: TagStateError::Maintenance,
    }));
    assert!(effects.is_empty(), "{effects:?}");
    assert!(settings.is_locked());
    assert_eq!(
        settings.status(OperationSection::Danger).message,
        StatusMessage::key("settings.actions.pending.clearLibrary")
    );

    let effects = settings.handle(SettingsInput::Library(LibraryEvent::MaintenanceRejected {
        ticket: barrier,
        error: TagStateError::Maintenance,
    }));
    assert!(!effects.is_empty());
}

#[test]
fn dialog_commands_respect_runner_lock_without_breaking_close_flows() {
    use media_tagger_core::models::DuplicateScanSummary;

    let mut fx = Fixture::started();
    fx.backend
        .on_rescan_all_roots(|| Ok(summary(1)))
        .on_find_duplicate_assets(|| {
            Ok(DuplicateScanSummary {
                groups: Vec::new(),
                duplicate_groups: 0,
                duplicate_assets: 0,
                revision: 1,
            })
        });

    // While locked by another operation, StartDuplicates and OpenClearConfirm do nothing.
    fx.command(SettingsCommand::RescanAll);
    assert!(fx.runtime().settings().is_locked());
    fx.command(SettingsCommand::StartDuplicates);
    fx.command(SettingsCommand::OpenClearConfirm);
    assert!(!fx.runtime().settings().duplicate_dialog_open());
    assert!(!fx.runtime().settings().clear_confirm_open());
    assert_eq!(fx.calls("find_duplicate_assets"), 0);
    fx.settle();

    // OpenClearConfirm works when unlocked; if another operation then locks the runner,
    // ConfirmClear and CloseClearConfirm leave the confirmation untouched until unlocked.
    fx.command(SettingsCommand::OpenClearConfirm);
    assert!(fx.runtime().settings().clear_confirm_open());
    fx.command(SettingsCommand::RescanAll);
    assert!(fx.runtime().settings().is_locked());
    fx.command(SettingsCommand::ConfirmClear);
    fx.command(SettingsCommand::CloseClearConfirm);
    assert!(fx.runtime().settings().clear_confirm_open());
    assert_eq!(fx.calls("clear_library_data"), 0);
    fx.settle();
    assert!(!fx.runtime().settings().is_locked());
    fx.command(SettingsCommand::CloseClearConfirm);
    assert!(!fx.runtime().settings().clear_confirm_open());

    // StartDuplicates opens the resolver when unlocked; CloseDuplicateDialog is refused
    // while its scan holds the lock and works once the scan finishes.
    fx.command(SettingsCommand::StartDuplicates);
    assert!(fx.runtime().settings().duplicate_dialog_open());
    assert!(fx.runtime().settings().is_locked());
    fx.command(SettingsCommand::CloseDuplicateDialog);
    assert!(fx.runtime().settings().duplicate_dialog_open());
    fx.settle();
    assert!(!fx.runtime().settings().is_locked());
    fx.command(SettingsCommand::CloseDuplicateDialog);
    assert!(!fx.runtime().settings().duplicate_dialog_open());
}
