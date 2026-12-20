//! The application runtime as a GPUI entity: the [`AppRuntime`] model of the client crate
//! with its driver, woken into the UI thread whenever the background answers.
//!
//! Backend calls run on the executor the runtime is given (the application's
//! `ThreadExecutor`, a `ManualExecutor` in tests), never on the UI thread. A reply lands in
//! the model's inbox on whatever thread produced it; the inbox's wake raises a
//! [`WakeSignal`], and a task on GPUI's foreground executor waiting on that signal
//! pumps the inbox on the UI thread and redraws. Wakes are coalesced, so a burst of
//! replies costs one pump.
//!
//! Views hold an `Entity<Runtime>` and observe it; the runtime outlives every view.

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard},
    task::{Context as TaskContext, Poll, Waker},
};

use gpui::{App, AppContext as _, Context, Entity, Task};
use media_tagger_client::{
    backend::Backend,
    exec::Executor,
    i18n::I18n,
    model::Driver,
    prefs::PrefsStore,
    probe::DialogAnswer,
    runtime::{AppRuntime, RuntimeConfig, RuntimeInput, RuntimeRunner},
    scenario::{
        self, ScenarioClick, ScenarioDock, ScenarioDuplicates, ScenarioLightbox, ScenarioSearch,
        ScenarioSettings, ScenarioTagList,
    },
    settings::{
        transfer::{export_file_name_at, ExportClock},
        FolderPickerRequest, OperationId, PathDialogKind, PathDialogRequest, SettingsCommand,
        SettingsInput,
    },
    theme::Theme,
};

use crate::{animations::Animations, tag_icons::TagIcons, thumbs::Thumbnails, ui};

/// A wake-up for one waiting task, raised from any thread. Raising it while nobody
/// waits is remembered until the next wait.
#[derive(Clone, Default)]
pub struct WakeSignal {
    state: Arc<Mutex<SignalState>>,
}

#[derive(Default)]
struct SignalState {
    raised: bool,
    waker: Option<Waker>,
}

impl WakeSignal {
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, SignalState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Raises the signal and wakes the waiting task.
    pub fn raise(&self) {
        let waker = {
            let mut state = self.state();
            state.raised = true;
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Resolves once the signal has been raised, and lowers it.
    pub fn wait(&self) -> Wait<'_> {
        Wait { signal: self }
    }
}

pub struct Wait<'a> {
    signal: &'a WakeSignal,
}

impl Future for Wait<'_> {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<()> {
        let mut state = self.signal.state();
        if std::mem::take(&mut state.raised) {
            Poll::Ready(())
        } else {
            state.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

/// What the runtime needs from the composition of the application.
#[derive(Clone)]
pub struct RuntimeParts {
    pub config: RuntimeConfig,
    pub backend: Arc<dyn Backend>,
    pub prefs: Arc<dyn PrefsStore>,
    pub executor: Arc<dyn Executor>,
}

/// The runtime entity.
pub struct Runtime {
    driver: Driver<AppRuntime, RuntimeRunner>,
    /// The backend and the executor of the models, for the lightbox's video model,
    /// which belongs to its view (epic E21).
    backend: Arc<dyn Backend>,
    executor: Arc<dyn Executor>,
    /// The gallery's thumbnails; they outlive the gallery view.
    thumbnails: Entity<Thumbnails>,
    /// The animations of the lightbox and the tiles (epic E20).
    animations: Entity<Animations>,
    /// The decoded pictures of tag icons; they outlive the views that draw chips.
    tag_icon_images: Entity<TagIcons>,
    /// The clicks of a comparison scenario that wait for their tiles' rows.
    scripted_selection: &'static [ScenarioClick],
    /// A comparison scenario asks for the focus in the search field.
    scripted_search_focus: bool,
    /// The tag whose button a comparison scenario's tag list starts focused.
    scripted_tag_list_focus: Option<&'static str>,
    /// What a comparison scenario does in the bulk dock once its clicks are made.
    scripted_dock: Option<ScenarioDock>,
    /// The lightbox a comparison scenario opens once the row of its tile is loaded.
    scripted_lightbox: Option<ScenarioLightbox>,
    /// The startup-scan switch a comparison scenario sets on the first root.
    scripted_auto_scan: Option<bool>,
    /// What a comparison scenario does with the duplicate resolver, and whether its
    /// "Start" was made.
    scripted_duplicates: Option<ScenarioDuplicates>,
    scripted_duplicates_started: bool,
    /// The folder dialog that is open; its answer goes to the operation that asked.
    _folder_picker: Option<Task<()>>,
    /// The file dialog of an import or export that is open.
    _path_dialog: Option<Task<()>>,
    /// The owner of `_path_dialog` until its answer was handed over: a dialog that
    /// replaces it is told that this one was cancelled.
    path_dialog_owner: Option<OperationId>,
    _pump: Task<()>,
}

impl Runtime {
    /// The runtime of the application in `parts.config`; it also makes that theme the
    /// active one.
    pub fn new(parts: RuntimeParts, cx: &mut Context<Self>) -> Self {
        let animations = cx.new(Animations::new);
        Self::with_animations(parts, animations, cx)
    }

    /// Like [`Self::new`], with a caller-supplied [`Animations`] entity (used by tests
    /// that exercise tight animation frame budgets inside a full [`ShellView`]).
    pub fn with_animations(
        parts: RuntimeParts,
        animations: Entity<Animations>,
        cx: &mut Context<Self>,
    ) -> Self {
        let signal = WakeSignal::new();
        let wake = signal.clone();
        let thumbnails = {
            let backend = parts.backend.clone();
            let executor = parts.executor.clone();
            cx.new(|cx| Thumbnails::new(backend, executor, cx))
        };
        let tag_icon_images = cx.new(|_| TagIcons::new());
        let backend = parts.backend.clone();
        let executor = parts.executor.clone();
        let driver = Driver::with_wake(
            AppRuntime::new(parts.config),
            RuntimeRunner::new(parts.backend, parts.prefs),
            parts.executor,
            move || wake.raise(),
        );
        let pump = cx.spawn(async move |this, cx| loop {
            signal.wait().await;
            if this.update(cx, |runtime, cx| runtime.pump(cx)).is_err() {
                break;
            }
        });
        ui::theme::set_active(Theme::new(parts.config.palette, parts.config.theme), cx);
        ui::motion::set_active(parts.config.motion, cx);
        Self {
            driver,
            backend,
            executor,
            thumbnails,
            animations,
            tag_icon_images,
            scripted_selection: &[],
            scripted_search_focus: false,
            scripted_tag_list_focus: None,
            scripted_dock: None,
            scripted_lightbox: None,
            scripted_auto_scan: None,
            scripted_duplicates: None,
            scripted_duplicates_started: false,
            _folder_picker: None,
            _path_dialog: None,
            path_dialog_owner: None,
            _pump: pump,
        }
    }

    /// Makes `clicks` in selection mode as soon as the rows of their tiles are loaded:
    /// the selection a comparison scenario starts with (`Scenario::selection`).
    pub fn script_selection(&mut self, clicks: &'static [ScenarioClick], cx: &mut Context<Self>) {
        self.scripted_selection = clicks;
        self.publish(cx);
    }

    /// Gives the search header the state of a comparison scenario: its text typed, its
    /// media kind chosen (which submits), and the focus in the field once the gallery
    /// asks for it ([`Self::take_search_focus`]).
    pub fn script_search(&mut self, search: ScenarioSearch, cx: &mut Context<Self>) {
        for command in search.commands() {
            self.driver
                .handle(media_tagger_client::runtime::RuntimeInput::Search(command));
        }
        self.scripted_search_focus = search.focus;
        self.publish(cx);
    }

    /// Opens the tag list with the choices of a comparison scenario. The gallery's
    /// dialog follows the open list as soon as it is made, and gives the focus to the
    /// button of the last tag clicked ([`Self::take_tag_list_focus`]).
    pub fn script_tag_list(&mut self, tag_list: ScenarioTagList, cx: &mut Context<Self>) {
        for input in tag_list.inputs() {
            self.driver.handle(RuntimeInput::TagList(input));
        }
        self.scripted_tag_list_focus = tag_list.focused();
        self.publish(cx);
    }

    /// What a comparison scenario does in the bulk dock after its clicks
    /// (`Scenario::dock`); the dock takes it with [`Self::take_scripted_dock`].
    pub fn script_dock(&mut self, dock: ScenarioDock, cx: &mut Context<Self>) {
        self.scripted_dock = Some(dock);
        self.publish(cx);
    }

    /// The dock steps of a scenario, once its clicks are made and their range is read:
    /// the selection the steps act on is there. Answers once.
    pub fn take_scripted_dock(&mut self) -> Option<ScenarioDock> {
        let selection = self.driver.model().selection();
        if !self.scripted_selection.is_empty() || selection.busy() || selection.count() == 0 {
            return None;
        }
        self.scripted_dock.take()
    }

    /// The lightbox a comparison scenario opens (`Scenario::lightbox`); the lightbox
    /// view takes it with [`Self::take_scripted_lightbox`].
    pub fn script_lightbox(&mut self, lightbox: ScenarioLightbox, cx: &mut Context<Self>) {
        self.scripted_lightbox = Some(lightbox);
        self.publish(cx);
    }

    /// The lightbox of a scenario, once the startup scan and its refreshes have ended
    /// and the row of its tile is loaded: the click on that tile can be made. Answers
    /// once.
    pub fn take_scripted_lightbox(&mut self) -> Option<ScenarioLightbox> {
        let model = self.driver.model();
        let script = self.scripted_lightbox?;
        if !model.is_started()
            || model.maintenance_loading()
            || model.query().session_id().is_none()
            || model.query().query_pending()
            || model.query().asset_at(script.index).is_none()
        {
            return None;
        }
        self.scripted_lightbox.take()
    }

    /// Opens the settings of a comparison scenario on the scenario's page (the scan
    /// page when it names none), and the startup-scan switch of the first root once the
    /// startup scan has ended and the roots are listed.
    pub fn script_settings(&mut self, settings: ScenarioSettings, cx: &mut Context<Self>) {
        self.driver.handle(RuntimeInput::OpenSettings);
        self.driver.handle(RuntimeInput::ShowSettingsPage(
            settings.section.unwrap_or_default(),
        ));
        self.scripted_auto_scan = settings.first_root_auto_scan;
        self.scripted_duplicates = settings.duplicates;
        self.scripted_duplicates_started = false;
        self.publish(cx);
    }

    /// The duplicate steps of a scenario, on its page: "Start" once the
    /// launch's work has ended and no operation runs, and, for the scenario that shows
    /// the section, "Close" of the resolver once that scan has answered.
    fn run_scripted_duplicates(&mut self) {
        let Some(script) = self.scripted_duplicates else {
            return;
        };
        let model = self.driver.model();
        if self.scripted_auto_scan.is_some()
            || !model.is_started()
            || model.maintenance_loading()
            || model.scan_roots_loading()
            || model.settings().is_locked()
        {
            return;
        }
        let command = if !self.scripted_duplicates_started {
            self.scripted_duplicates_started = true;
            if script == ScenarioDuplicates::Resolver {
                self.scripted_duplicates = None;
            }
            SettingsCommand::StartDuplicates
        } else {
            self.scripted_duplicates = None;
            SettingsCommand::CloseDuplicateDialog
        };
        self.driver.handle(RuntimeInput::settings(command));
    }

    /// Sets the scripted startup-scan switch once nothing else runs and the roots are
    /// there.
    fn run_scripted_auto_scan(&mut self) {
        let model = self.driver.model();
        let Some(enabled) = self.scripted_auto_scan else {
            return;
        };
        if !model.is_started() || model.maintenance_loading() || model.settings().is_locked() {
            return;
        }
        let Some(root) = model.scan_roots().first() else {
            return;
        };
        let path = root.path.clone();
        self.scripted_auto_scan = None;
        self.driver
            .handle(RuntimeInput::settings(SettingsCommand::SetAutoScan {
                path,
                enabled,
            }));
    }

    /// Opens the folder dialog a settings operation asked for (GPUI's dialog, the XDG
    /// portal on Linux) and hands its answer to that operation. A dialog that could not
    /// open answers with the platform's error; one that closed without an answer counts
    /// as cancelled. The title the model asks for (`FolderPickerRequest::title_key`)
    /// stops here, as in [`Self::open_path_dialog`]; `prompt` would name the accept
    /// button, which the Tauri dialog leaves to the toolkit.
    ///
    /// In the E2E build a `dialog` request of the control surface may have queued the
    /// answer: the dialog then does not open and the answer is handed over as the
    /// dialog's would be, on a turn of its own (ADR 0063).
    fn open_folder_picker(&mut self, request: FolderPickerRequest, cx: &mut Context<Self>) {
        let op = request.op;
        if let Some(answer) = crate::control::hooks::dialog_answer() {
            let result = Ok(match answer {
                DialogAnswer::Cancel => None,
                DialogAnswer::Paths(paths) => Some(paths),
            });
            self._folder_picker = Some(cx.spawn(async move |this, cx| {
                this.update(cx, |runtime, cx| {
                    runtime.send(
                        RuntimeInput::Settings(SettingsInput::FoldersPicked { op, result }),
                        cx,
                    )
                })
                .ok();
            }));
            return;
        }
        let answer = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: None,
        });
        self._folder_picker = Some(cx.spawn(async move |this, cx| {
            let result = match answer.await {
                Ok(Ok(paths)) => Ok(paths.map(|paths| {
                    paths
                        .into_iter()
                        .map(|path| path.to_string_lossy().into_owned())
                        .collect()
                })),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Ok(None),
            };
            this.update(cx, |runtime, cx| {
                runtime.send(
                    RuntimeInput::Settings(SettingsInput::FoldersPicked { op, result }),
                    cx,
                )
            })
            .ok();
        }));
    }

    /// Opens the file dialog an import or export asked for and hands its answer to that
    /// operation, as [`Self::open_folder_picker`] does for folders. The title and the
    /// file filter the model asks for (`PathDialogRequest::title`, the extension of its
    /// kind) stop here: the pinned GPUI names its dialogs itself ("Open Folder", "Open
    /// File", "Save File") and gives the portal no filter, and `PathPromptOptions` has
    /// no field for either (ADR 0054). A save dialog starts in the home folder with the
    /// export's default name, which carries the local time.
    ///
    /// A queued answer of the E2E build is taken as in [`Self::open_folder_picker`]; a
    /// dialog that takes one path takes its first.
    ///
    /// The adapter holds one file dialog: a request that arrives while another is open
    /// closes that one, and its owner is told it was cancelled, so that nobody waits for
    /// an answer that cannot come.
    fn open_path_dialog(&mut self, request: PathDialogRequest, cx: &mut Context<Self>) {
        let op = request.op;
        if let Some(previous) = self.path_dialog_owner.replace(op) {
            if previous != op {
                cx.spawn(async move |this, cx| {
                    this.update(cx, |runtime, cx| {
                        runtime.send(
                            RuntimeInput::Settings(SettingsInput::PathPicked {
                                op: previous,
                                result: Ok(None),
                            }),
                            cx,
                        )
                    })
                    .ok();
                })
                .detach();
            }
        }
        if let Some(answer) = crate::control::hooks::dialog_answer() {
            let result = Ok(match answer {
                DialogAnswer::Cancel => None,
                DialogAnswer::Paths(paths) => paths.into_iter().next(),
            });
            self._path_dialog = Some(cx.spawn(async move |this, cx| {
                this.update(cx, |runtime, cx| {
                    runtime.path_dialog_answered(op, result, cx)
                })
                .ok();
            }));
            return;
        }
        let task = match request.kind {
            PathDialogKind::SaveFile { prefix, extension } => {
                // The clock is read off the UI thread.
                let clock = cx.background_spawn(async { export_clock() });
                cx.spawn(async move |this, cx| {
                    let name = export_file_name_at(prefix, extension, clock.await);
                    let directory = home_directory();
                    let Ok(answer) =
                        this.update(cx, |_, cx| cx.prompt_for_new_path(&directory, Some(&name)))
                    else {
                        return;
                    };
                    let result = match answer.await {
                        Ok(Ok(path)) => Ok(path.map(|path| path.to_string_lossy().into_owned())),
                        Ok(Err(error)) => Err(error.to_string()),
                        Err(_) => Ok(None),
                    };
                    this.update(cx, |runtime, cx| {
                        runtime.path_dialog_answered(op, result, cx)
                    })
                    .ok();
                })
            }
            PathDialogKind::OpenFile { .. } | PathDialogKind::OpenFolder => {
                let directories = request.kind == PathDialogKind::OpenFolder;
                let answer = cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: !directories,
                    directories,
                    multiple: false,
                    prompt: None,
                });
                cx.spawn(async move |this, cx| {
                    let result = match answer.await {
                        Ok(Ok(paths)) => Ok(paths
                            .and_then(|paths| paths.into_iter().next())
                            .map(|path| path.to_string_lossy().into_owned())),
                        Ok(Err(error)) => Err(error.to_string()),
                        Err(_) => Ok(None),
                    };
                    this.update(cx, |runtime, cx| {
                        runtime.path_dialog_answered(op, result, cx)
                    })
                    .ok();
                })
            }
        };
        self._path_dialog = Some(task);
    }

    /// The file dialog of `op` closed: its answer goes to its owner.
    fn path_dialog_answered(
        &mut self,
        op: OperationId,
        result: Result<Option<String>, String>,
        cx: &mut Context<Self>,
    ) {
        if self.path_dialog_owner == Some(op) {
            self.path_dialog_owner = None;
        }
        self.send(
            RuntimeInput::Settings(SettingsInput::PathPicked { op, result }),
            cx,
        );
    }

    /// The answers of the lightbox model to the view's commands since the last call
    /// (the settled deletions).
    pub fn take_lightbox_events(&mut self) -> Vec<media_tagger_client::lightbox::LightboxEvent> {
        self.driver.model_mut().take_lightbox_events()
    }

    /// The answers of the bulk model to the dock's commands since the last call.
    pub fn take_bulk_events(&mut self) -> Vec<media_tagger_client::bulk::BulkEvent> {
        self.driver.model_mut().take_bulk_events()
    }

    /// The tag whose button a scenario's tag list starts focused; answers once.
    pub fn take_tag_list_focus(&mut self) -> Option<&'static str> {
        self.scripted_tag_list_focus.take()
    }

    /// Whether a scenario asked for the focus in the search field; answers `true`
    /// once.
    pub fn take_search_focus(&mut self) -> bool {
        std::mem::take(&mut self.scripted_search_focus)
    }

    /// Makes the scripted clicks once, when the query has their rows.
    fn run_scripted_selection(&mut self) {
        // Not before the startup scan and its refreshes have ended: a refresh would
        // cancel the range read of a Shift click that is on its way.
        let model = self.driver.model();
        if self.scripted_selection.is_empty() || !model.is_started() || model.maintenance_loading()
        {
            return;
        }
        let Some(inputs) =
            scenario::selection_inputs(self.scripted_selection, self.driver.model().query())
        else {
            return;
        };
        self.scripted_selection = &[];
        for input in inputs {
            self.driver.handle(RuntimeInput::Selection(input));
        }
    }

    pub fn model(&self) -> &AppRuntime {
        self.driver.model()
    }

    /// Whether a reply waits in the runtime's inbox for the next [`Self::pump`].
    /// Reads only; the E2E control surface asks it (ADR 0053).
    pub fn has_waiting(&self) -> bool {
        self.driver.has_waiting()
    }

    /// The thumbnails of the gallery's tiles.
    pub fn thumbnails(&self) -> &Entity<Thumbnails> {
        &self.thumbnails
    }

    /// The animations of the lightbox's stage and the gallery's tiles.
    pub fn animations(&self) -> &Entity<Animations> {
        &self.animations
    }

    /// The decoded pictures of tag icons (see [`crate::tag_icons`]).
    pub fn tag_icon_images(&self) -> &Entity<TagIcons> {
        &self.tag_icon_images
    }

    /// The backend of the models.
    pub fn backend(&self) -> &Arc<dyn Backend> {
        &self.backend
    }

    /// The executor backend calls run on.
    pub fn executor(&self) -> &Arc<dyn Executor> {
        &self.executor
    }

    /// Texts in the runtime's language.
    pub fn i18n(&self) -> I18n<'static> {
        I18n::new(self.model().language())
    }

    /// The suggestion client's answers to `editor` since the last call.
    pub fn take_suggestion_events_for(
        &mut self,
        editor: media_tagger_client::search::EditorId,
    ) -> Vec<media_tagger_client::search::SuggestionEvent> {
        self.driver.model_mut().take_suggestion_events_for(editor)
    }

    /// Applies a command and starts what it asks for.
    pub fn send(&mut self, input: RuntimeInput, cx: &mut Context<Self>) {
        // Viewport demand only updates internal query demand and queues page loads;
        // visible state changes only when the loaded pages arrive in `pump`.
        let silent = matches!(
            &input,
            RuntimeInput::Query(media_tagger_client::library::QueryInput::SetViewport(_))
        );
        self.driver.handle(input);
        if !silent {
            self.publish(cx);
        }
    }

    /// Applies every reply that is waiting. Returns how many there were.
    pub fn pump(&mut self, cx: &mut Context<Self>) -> usize {
        let applied = self.driver.pump();
        if applied > 0 {
            self.publish(cx);
        }
        applied
    }

    fn publish(&mut self, cx: &mut Context<Self>) {
        self.run_scripted_selection();
        self.run_scripted_auto_scan();
        self.run_scripted_duplicates();
        if let Some(request) = self.driver.model_mut().take_folder_picker_request() {
            self.open_folder_picker(request, cx);
        }
        if let Some(request) = self.driver.model_mut().take_path_dialog_request() {
            self.open_path_dialog(request, cx);
        }
        // The bulk model and the lightbox model get their answers and every commit
        // from the client's runtime itself. What is left belongs to a caller with
        // tickets of its own, and no view is one: dropped here so that it does not
        // pile up with every write.
        self.driver.model_mut().take_library_events();
        // A re-render of video and GIF thumbnails ended: the files behind the same
        // version tokens were replaced, so every decoded thumbnail goes and the tiles
        // ask again.
        if self.driver.model_mut().take_thumbnail_flushes() > 0 {
            self.thumbnails
                .update(cx, |thumbnails, cx| thumbnails.flush(cx));
        }
        // The icons whose bytes the client dropped: their pictures go with them.
        let released = self.driver.model_mut().take_released_tag_icons();
        if !released.is_empty() {
            self.tag_icon_images
                .update(cx, |icons, _| icons.release(&released));
        }
        // The icons whose bytes were evicted: asked for again if nobody has a picture.
        let evicted = self.driver.model_mut().take_evicted_tag_icons();
        if !evicted.is_empty() {
            self.tag_icon_images
                .update(cx, |icons, _| icons.bytes_evicted(&evicted));
        }
        // The icons whose fetch failed: demanded again after a delay.
        let failed = self.driver.model_mut().take_failed_tag_icons();
        if !failed.is_empty() {
            self.tag_icon_images
                .update(cx, |icons, cx| icons.fetch_failed(&failed, cx));
        }
        ui::theme::set_active(self.model().active_theme(), cx);
        ui::motion::set_active(self.model().motion(), cx);
        cx.notify();
    }
}

/// Where a save dialog starts: the home folder, else the working directory.
fn home_directory() -> std::path::PathBuf {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| std::path::PathBuf::from("/"))
}

/// What an export's default name is made from: the system's time, and how far its
/// time zone is from UTC at that moment. The standard library knows no time zone;
/// `chrono` reads it in this process (ADR 0055): from `TZ`, else `/etc/localtime`,
/// else the zone `iana-time-zone` names, else UTC, so a system without a zone gives
/// an offset of zero. The offset is left out, and the name is then in UTC, when
/// `chrono` has no single offset for the moment, when its lookup panics (`chrono`
/// 0.4.42 does for an offset of a day or more, which only a hand-set `TZ` such as
/// `UTC-24` or a crafted zone file gives; real zone data has none), or when the time
/// does not fit an `i64`. Reads files: call it off the UI thread.
fn export_clock() -> ExportClock {
    let unix_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    clock_with(unix_seconds, local_offset)
}

/// The offset of the system's time zone at `seconds` since 1970, as `chrono` reads it.
/// May panic (see [`export_clock`]).
fn local_offset(seconds: i64) -> Option<i32> {
    use chrono::TimeZone as _;

    chrono::Local
        .timestamp_opt(seconds, 0)
        .single()
        .map(|local| local.offset().local_minus_utc())
}

/// The clock of `unix_seconds` with the offset `lookup` gives for it. The lookup runs
/// under [`crate::media::guarded`]: on GPUI's worker threads a panic would drop the
/// task and the awaiting UI task would panic, so one gives no offset instead.
fn clock_with(unix_seconds: u64, lookup: impl FnOnce(i64) -> Option<i32>) -> ExportClock {
    let utc_offset_seconds = i64::try_from(unix_seconds)
        .ok()
        .and_then(|seconds| crate::media::guarded(|| lookup(seconds)));
    ExportClock {
        unix_seconds,
        utc_offset_seconds,
    }
}

/// Sends `input` to `runtime` from a place that only has the `App`.
pub fn send(runtime: &gpui::WeakEntity<Runtime>, input: RuntimeInput, cx: &mut App) {
    runtime
        .update(cx, |runtime, cx| runtime.send(input, cx))
        .ok();
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        },
        task::{Context, Poll, Wake},
    };

    use media_tagger_client::settings::transfer::{export_file_name_at, ExportClock};

    use super::{clock_with, export_clock, WakeSignal};

    /// The clock of an export's name is read in this process: the system's time, an
    /// offset of less than a day (the range of `chrono`'s `FixedOffset`), and a name of
    /// the Tauri interface's length.
    #[test]
    fn the_export_clock_reads_the_system_time_and_a_plausible_offset() {
        let before = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after 1970")
            .as_secs();
        let clock = export_clock();
        assert!(clock.unix_seconds >= before && clock.unix_seconds <= before + 60);
        let offset = clock.utc_offset_seconds.expect("the present has an offset");
        assert!(offset.abs() < 86_400, "{offset}");
        let name = export_file_name_at("tags-export", "zip", clock);
        assert_eq!(
            name.len(),
            "tags-export-2026-11-24_12-34.zip".len(),
            "{name}"
        );
    }

    /// A lookup that panics, as `chrono` 0.4.42 does for a zone whose offset is a day
    /// or more, gives no offset, and the export is named in UTC; the panic does not
    /// leave the clock.
    #[test]
    fn a_panicking_offset_lookup_gives_no_offset_and_a_utc_name() {
        // 2026-11-24T23:30:00Z.
        let seconds = 1_795_563_000;
        let clock = clock_with(seconds, |_| panic!("No such local time"));
        assert_eq!(
            clock,
            ExportClock {
                unix_seconds: seconds,
                utc_offset_seconds: None,
            }
        );
        assert_eq!(
            export_file_name_at("tags-export", "zip", clock),
            "tags-export-2026-11-24_23-30.zip"
        );
    }

    /// The offset a lookup gives is passed through, for the moment it was asked for.
    #[test]
    fn an_offset_lookup_is_asked_for_the_moment_and_passed_through() {
        let seconds = 1_795_563_000;
        let clock = clock_with(seconds, |asked| {
            assert_eq!(asked, 1_795_563_000);
            Some(3_600)
        });
        assert_eq!(clock.utc_offset_seconds, Some(3_600));
        assert_eq!(
            export_file_name_at("tags-export", "zip", clock),
            "tags-export-2026-11-25_00-30.zip"
        );
        assert_eq!(clock_with(seconds, |_| None).utc_offset_seconds, None);
    }

    /// End to end with the real `chrono`: under `TZ=UTC-24` (a POSIX rule, read
    /// without a zone file, whose offset of a day `chrono` 0.4.42 cannot hold) the
    /// clock has no offset instead of ending the process. Runs this test binary again
    /// as a child for this one test, so the zone of this process is not changed.
    #[test]
    fn an_offset_of_a_day_gives_no_offset_instead_of_a_panic() {
        const CHILD: &str = "MEDIATAGGER_GPUI_TEST_EXPORT_CLOCK_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let clock = export_clock();
            assert_eq!(clock.utc_offset_seconds, None, "{clock:?}");
            return;
        }
        let output = std::process::Command::new(std::env::current_exe().expect("test binary"))
            .args([
                "--exact",
                "runtime::tests::an_offset_of_a_day_gives_no_offset_instead_of_a_panic",
                "--test-threads=1",
            ])
            .env(CHILD, "1")
            .env("TZ", "UTC-24")
            .output()
            .expect("the test binary runs");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(stdout.contains("1 passed"), "{stdout}");
    }

    struct CountingWaker(AtomicUsize);

    impl Wake for CountingWaker {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn poll(signal: &WakeSignal, waker: &Arc<CountingWaker>) -> Poll<()> {
        let waker = waker.clone().into();
        let mut cx = Context::from_waker(&waker);
        let mut wait = std::pin::pin!(signal.wait());
        wait.as_mut().poll(&mut cx)
    }

    use std::future::Future as _;

    #[test]
    fn a_raise_before_the_wait_is_kept_and_a_raise_during_it_wakes_once() {
        let signal = WakeSignal::new();
        let waker = Arc::new(CountingWaker(AtomicUsize::new(0)));

        signal.raise();
        signal.raise();
        assert_eq!(poll(&signal, &waker), Poll::Ready(()));
        assert_eq!(poll(&signal, &waker), Poll::Pending);

        let other = signal.clone();
        std::thread::spawn(move || other.raise()).join().unwrap();
        assert_eq!(waker.0.load(Ordering::SeqCst), 1);
        assert_eq!(poll(&signal, &waker), Poll::Ready(()));
    }
}
