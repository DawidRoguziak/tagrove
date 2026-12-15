//! One opening of the lightbox (`LightboxContent` of `LightboxModal.tsx`): what the
//! mounted view decides besides drawing. It owns the machines of
//! [`super::presentation`], the delete confirmation and the image viewer, keeps the
//! state that belongs to the selected asset (the Information panel, the tag draft)
//! and answers the questions that need several of them at once: what Escape and a
//! press on the backdrop do, whether the viewer's keys are on, where the focus goes
//! when the side panel opens or closes.
//!
//! A [`Session`] is made when the lightbox opens and dropped when it has faded out;
//! closing and reopening starts a new one, as the Solid presence owner does. It has
//! no timers and reads no clock: `now` is the duration since any fixed origin, the
//! same for every call. The view owns the focus handles and the window; the session
//! only names what should get the focus ([`FocusTarget`]).

use std::{collections::HashMap, time::Duration};

use super::{
    buckets::{placement, tag_buckets_of, Placement, TagBucket, TagField},
    delete_confirm::{DeleteConfirm, DeleteNotice},
    image_controls::{Fullscreen, ImageControls},
    media::StageKind,
    model::{DeletedAsset, LightboxView, NavigationStatus, SelectedAsset},
    presentation::{
        Activity, CopyRequest, GroupClipboard, PathClipboard, Sidebar, DRAWER_ENTER, SIDEBAR_EXIT,
    },
};
use crate::{
    i18n::I18n,
    library::{is_valid_tag, normalize_tags, MutationError},
    theme::{CubicBezier, MOTION},
};

/// Everything the lightbox draws of the model, copied while it is open: the view
/// keeps showing the last copy while the closed lightbox fades out
/// (`createModalSnapshot`).
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub selected: SelectedAsset,
    pub selected_index: Option<usize>,
    /// Total results in the active query session (for the Action Rail `3 / 30` readout).
    pub total: usize,
    pub navigation: NavigationStatus,
    pub tags: Vec<String>,
    /// `tags` by field: the general one, then one per category ([`TagBucket`]).
    pub buckets: Vec<TagBucket>,
    pub tag_saving: bool,
    pub tag_failed: bool,
    pub tag_details_loading: bool,
    pub tag_details_failed: bool,
    pub tag_editing_disabled: bool,
    pub asset_details_failed: bool,
    pub favorite_pending: bool,
    pub favorite_failed: bool,
    pub group_pending: bool,
    pub group_failed: bool,
    pub group_key: String,
    pub group_order: String,
    pub group_valid: bool,
}

impl Shown {
    /// What an open lightbox shows; `None` while nothing is selected.
    pub fn of(view: &LightboxView<'_>) -> Option<Self> {
        let selected = view.selected()?.clone();
        let total = view.library.query().navigation_snapshot().total;
        Some(Self {
            selected,
            selected_index: view.selected_index(),
            total,
            navigation: view.navigation_status(),
            tags: view.tag_editor().to_vec(),
            buckets: tag_buckets_of(view.tag_editor(), view.library.vocabulary()),
            tag_saving: view.tag_saving(),
            tag_failed: view.tag_failed(),
            tag_details_loading: view.tag_details_loading(),
            tag_details_failed: view.tag_details_failed(),
            tag_editing_disabled: view.tag_editing_disabled(),
            asset_details_failed: view.asset_details_failed(),
            favorite_pending: view.favorite_pending(),
            favorite_failed: view.favorite_failed(),
            group_pending: view.group_pending(),
            group_failed: view.group_failed(),
            group_key: view.media_group_key_editor().to_owned(),
            group_order: view.media_group_order_editor().to_owned(),
            group_valid: view.media_group_valid(),
        })
    }

    pub fn kind(&self) -> StageKind {
        StageKind::of(&self.selected.summary.kind)
    }

    /// Position counter shown in the bottom Action Rail (`"3 / 30"`), when known. Both
    /// numbers are digit-grouped for the language, as every count the user sees.
    pub fn position_text(&self, i18n: &I18n<'_>) -> Option<String> {
        self.selected_index.filter(|_| self.total > 0).map(|index| {
            format!(
                "{} / {}",
                i18n.format_count(index as i64 + 1),
                i18n.format_count(self.total as i64)
            )
        })
    }
}

/// An element of the lightbox the focus is sent to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FocusTarget {
    /// The collapse arrow in the side panel's header (`lightbox-sidebar-close-button`).
    SidebarClose,
    /// The reopen button over the media (`lightbox-sidebar-trigger-button`).
    SidebarTrigger,
    /// The dialog itself.
    Shell,
    /// The field of the delete confirmation (`lightbox-delete-confirm-input`).
    ConfirmInput,
    /// The delete button of the action rail (`lightbox-delete-button`).
    DeleteButton,
    /// The tag field.
    TagInput,
}

/// What Escape did, or asks the view to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dismissal {
    /// Nothing: a deletion runs.
    Nothing,
    /// Fullscreen ends and the lightbox stays, as a browser's Escape ends the
    /// fullscreen of an element. The view toggles the window when `toggle_window`.
    LeftFullscreen { toggle_window: bool },
    /// The delete confirmation closed.
    ConfirmClosed,
    /// The drawer of a narrow window closed.
    SidebarClosed,
    /// The lightbox closes: send `LightboxCommand::Close`.
    Close,
}

/// A key of the viewer (`createImageControls`' key table).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewerKey {
    /// Arrow left.
    Previous,
    /// Arrow right.
    Next,
    /// `f` and `F`.
    ToggleFullscreen,
    /// `0`.
    ResetZoom,
    /// `+` and `=`.
    ZoomIn,
    /// `-`.
    ZoomOut,
}

/// What a viewer key asks of the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyOutcome {
    /// The key is not the viewer's now; it goes on to the next binding.
    Ignored,
    /// The session took it; the view draws again.
    Handled,
    /// Send `LightboxCommand::Previous`.
    Previous,
    /// Send `LightboxCommand::Next`.
    Next,
    /// Toggle the window's fullscreen state, then draw again.
    ToggleWindowFullscreen,
}

/// What a tag field's Enter or a picked suggestion does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddTag {
    /// Editing is disabled, the draft is blank or the tag is assigned already.
    Nothing,
    /// The tag holds a forbidden character: the draft stays and the notice shows.
    Invalid,
    /// The tag belongs to another category's field (or to the general one): the draft
    /// stays and the notice says where it belongs.
    Refused,
    /// Send `LightboxCommand::SaveTags` with this list; the draft was cleared and the
    /// field gets the focus back one frame later.
    Save(Vec<String>),
    /// The same from a category's field: send `LightboxCommand::SaveTagsIn`, which
    /// creates a new name in that category.
    SaveIn { tags: Vec<String>, category: i64 },
}

/// The notice under a tag field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagNotice {
    /// The draft holds a forbidden character.
    Invalid,
    /// `tag` is a tag of the category `category` (`None`: of none), not of this field's.
    Elsewhere { tag: String, category: Option<i64> },
}

/// A value between 0 and 1 that moves to its target over asymmetric enter/exit durations
/// and easing curves.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Transition {
    target: bool,
    from: f32,
    since: Duration,
}

impl Transition {
    fn new(target: bool) -> Self {
        Self {
            target,
            from: Self::goal(target),
            since: Duration::ZERO,
        }
    }

    fn goal(target: bool) -> f32 {
        if target {
            1.0
        } else {
            0.0
        }
    }

    fn value(
        &self,
        now: Duration,
        enter: Duration,
        exit: Duration,
        enter_ease: CubicBezier,
        exit_ease: CubicBezier,
    ) -> f32 {
        let goal = Self::goal(self.target);
        let duration = if self.target { enter } else { exit };
        if duration.is_zero() {
            return goal;
        }
        let progress = now.saturating_sub(self.since).as_secs_f32() / duration.as_secs_f32();
        if progress >= 1.0 {
            goal
        } else {
            let curve = if self.target { enter_ease } else { exit_ease };
            let eased = curve.sample(progress.clamp(0.0, 1.0));
            self.from + (goal - self.from) * eased
        }
    }

    fn settled(
        &self,
        now: Duration,
        enter: Duration,
        exit: Duration,
        enter_ease: CubicBezier,
        exit_ease: CubicBezier,
    ) -> bool {
        self.value(now, enter, exit, enter_ease, exit_ease) == Self::goal(self.target)
    }

    fn set(
        &mut self,
        target: bool,
        now: Duration,
        enter: Duration,
        exit: Duration,
        enter_ease: CubicBezier,
        exit_ease: CubicBezier,
    ) {
        if target != self.target {
            self.from = self.value(now, enter, exit, enter_ease, exit_ease);
            self.target = target;
            self.since = now;
        }
    }
}

/// Auto-fade reveal (`120ms ease-out`) and fade-out (`180ms ease-in`) durations.
pub const CONTROLS_REVEAL: Duration = MOTION.durations.idle_reveal;
pub const CONTROLS_FADE: Duration = MOTION.durations.idle_fade;

/// The state of one opening of the lightbox.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    sidebar: Sidebar,
    activity: Activity,
    clipboard: GroupClipboard,
    path_clipboard: PathClipboard,
    confirm: DeleteConfirm,
    controls: ImageControls,
    fullscreen: Fullscreen,
    /// The generation of the selection whose fullscreen is on, and whether that
    /// selection is a video: a video's fullscreen ends with its selection, an
    /// image's follows the selection to another image.
    fullscreen_owner: Option<(u64, bool)>,
    /// The selected asset is a video.
    video: bool,
    /// The window's fullscreen state when the session last looked.
    window_seen: Option<bool>,
    active: bool,
    selected_id: Option<i64>,
    /// Counts the selected assets of this opening: what was started for one is not
    /// finished for the next.
    generation: u64,
    info: bool,
    /// The general tag field's text.
    draft: String,
    /// The texts of the categories' tag fields.
    category_drafts: HashMap<i64, String>,
    /// The notice under one tag field.
    tag_notice: Option<(TagField, TagNotice)>,
    rail_hovered: bool,
    /// The controls never fade (a comparison scenario).
    pinned: bool,
    /// The side panel as the focus rule last saw it; `None` before the first look.
    was_visible: Option<bool>,
    restore_trigger_focus: bool,
    confirm_was_open: bool,
    confirm_focused: bool,
    reduced_motion: bool,
    rail_fade: Transition,
    controls_fade: Transition,
    sidebar_slide: Transition,
}

impl Session {
    /// The session of a lightbox that opens now, in a window that is `narrow` or not
    /// ([`super::is_narrow`]).
    pub fn new(narrow: bool, reduced_motion: bool, touch_device: bool, now: Duration) -> Self {
        let mut activity = Activity::new();
        activity.set_active(true, touch_device, now);
        let sidebar = Sidebar::new(narrow, reduced_motion);
        Self {
            reduced_motion,
            rail_fade: Transition::new(true),
            controls_fade: Transition::new(true),
            sidebar_slide: Transition::new(sidebar.open()),
            sidebar,
            activity,
            clipboard: GroupClipboard::new("", 0),
            path_clipboard: PathClipboard::new("", 0),
            confirm: DeleteConfirm::new(),
            controls: ImageControls::new(),
            fullscreen: Fullscreen::new(),
            fullscreen_owner: None,
            video: false,
            window_seen: None,
            active: true,
            selected_id: None,
            generation: 0,
            info: false,
            draft: String::new(),
            category_drafts: HashMap::new(),
            tag_notice: None,
            rail_hovered: false,
            pinned: false,
            was_visible: None,
            restore_trigger_focus: true,
            confirm_was_open: false,
            confirm_focused: false,
        }
    }

    pub fn sidebar(&self) -> &Sidebar {
        &self.sidebar
    }

    pub fn confirm(&self) -> &DeleteConfirm {
        &self.confirm
    }

    pub fn controls(&self) -> &ImageControls {
        &self.controls
    }

    /// The image viewer, for the pointer and wheel events of the stage and for what
    /// the adapter measured and decoded.
    pub fn controls_mut(&mut self) -> &mut ImageControls {
        &mut self.controls
    }

    pub fn clipboard(&self) -> &GroupClipboard {
        &self.clipboard
    }

    pub fn path_clipboard(&self) -> &PathClipboard {
        &self.path_clipboard
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// `isFullscreen`.
    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen.is_on()
    }

    /// A video is shown in fullscreen (`videoFullscreen` of `LightboxModal.tsx`): the
    /// backdrop's padding, the floating buttons, the action rail and the side panel
    /// are gone, and the video's controls stay on the picture. The side panel keeps
    /// its choice for when fullscreen ends.
    pub fn video_fullscreen(&self) -> bool {
        self.video && self.fullscreen.is_on()
    }

    /// The Information panel is open.
    pub fn info_open(&self) -> bool {
        self.info
    }

    /// The general tag field's text.
    pub fn draft(&self) -> &str {
        &self.draft
    }

    /// The text of a tag field.
    pub fn draft_in(&self, field: TagField) -> &str {
        match field {
            TagField::General => &self.draft,
            TagField::Category(id) => self.category_drafts.get(&id).map_or("", String::as_str),
        }
    }

    /// The notice under the general tag field: the draft holds a forbidden character.
    pub fn tag_invalid(&self) -> bool {
        self.tag_notice_in(TagField::General) == Some(&TagNotice::Invalid)
    }

    /// The notice under a tag field, with its field.
    pub fn tag_notice(&self) -> Option<(TagField, &TagNotice)> {
        self.tag_notice
            .as_ref()
            .map(|(field, notice)| (*field, notice))
    }

    /// The notice under a tag field.
    pub fn tag_notice_in(&self, field: TagField) -> Option<&TagNotice> {
        self.tag_notice
            .as_ref()
            .filter(|(on, _)| *on == field)
            .map(|(_, notice)| notice)
    }

    /// Counts the selected assets of this opening.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The controls never fade from now on: a comparison scenario is captured at any
    /// time after its state is reached.
    pub fn pin_controls(&mut self) {
        self.pinned = true;
    }

    /// Brings the session in line with what the lightbox shows. Another selected
    /// asset starts the selection-scoped state over: the Information panel and the
    /// confirmation close, the draft and its notice go. A republished selection of
    /// the same asset (a tag or favorite write) keeps all of it.
    pub fn sync(&mut self, shown: &Shown, now: Duration) {
        let id = shown.selected.id();
        if self.selected_id != Some(id) {
            self.selected_id = Some(id);
            self.generation += 1;
            self.info = false;
            self.draft.clear();
            self.category_drafts.clear();
            self.tag_notice = None;
        }
        self.confirm.sync(Some(id));
        self.clipboard.sync(&shown.group_key, id);
        let path = shown
            .selected
            .path
            .as_deref()
            .unwrap_or(&shown.selected.summary.file_name);
        self.path_clipboard.sync(path, id);
        self.video = shown.kind().is_video();
        let summary = &shown.selected.summary;
        self.controls.select(
            id,
            !shown.kind().is_video(),
            summary.width,
            summary.height,
            now,
        );
    }

    /// The lightbox closed logically: it takes no input any more while it fades out.
    /// Returns whether the window's fullscreen has to be toggled back.
    pub fn deactivate(&mut self, window_fullscreen: bool, now: Duration) -> bool {
        if !self.active {
            return false;
        }
        self.active = false;
        self.activity.set_active(false, false, now);
        // The side panel keeps its choice: `LightboxContent` makes its sidebar with
        // `() => true`, so a collapsed panel stays collapsed while the lightbox fades
        // out, and the next opening starts a new session with no choice.
        self.controls.set_active(false, now);
        self.clipboard.dispose();
        self.path_clipboard.dispose();
        self.rail_hovered = false;
        self.fullscreen_owner = None;
        self.fullscreen.leave(window_fullscreen)
    }

    /// The window crossed the narrow breakpoint, or not.
    pub fn set_narrow(&mut self, narrow: bool, now: Duration) {
        self.sidebar.set_narrow(narrow, now);
    }

    pub fn set_reduced_motion(&mut self, reduced_motion: bool) {
        self.reduced_motion = reduced_motion;
        self.sidebar.set_reduced_motion(reduced_motion);
    }

    // ----- motion -----

    fn controls_durations(&self) -> (Duration, Duration) {
        if self.reduced_motion {
            (Duration::ZERO, Duration::ZERO)
        } else {
            (CONTROLS_REVEAL, CONTROLS_FADE)
        }
    }

    fn sidebar_durations(&self) -> (Duration, Duration) {
        if self.reduced_motion {
            (Duration::ZERO, Duration::ZERO)
        } else {
            (DRAWER_ENTER, SIDEBAR_EXIT)
        }
    }

    /// Starts the fades and the sidebar slide that what is shown now asks for. The view
    /// calls it with the time of every frame, before it reads the values below; it returns
    /// whether one of them still moves, so another frame is due.
    pub fn animate(&mut self, now: Duration) -> bool {
        let (reveal, fade) = self.controls_durations();
        let (slide_in, slide_out) = self.sidebar_durations();
        let (out, ease_in) = (MOTION.easings.out, MOTION.easings.ease_in);
        self.rail_fade
            .set(self.rail_visible(now), now, reveal, fade, out, ease_in);
        self.controls_fade
            .set(self.controls_visible(now), now, reveal, fade, out, ease_in);
        self.sidebar_slide
            .set(self.sidebar.open(), now, slide_in, slide_out, out, ease_in);
        !(self.rail_fade.settled(now, reveal, fade, out, ease_in)
            && self.controls_fade.settled(now, reveal, fade, out, ease_in)
            && self
                .sidebar_slide
                .settled(now, slide_in, slide_out, out, ease_in))
    }

    /// The opacity of the action rail.
    pub fn rail_opacity(&self, now: Duration) -> f32 {
        let (reveal, fade) = self.controls_durations();
        self.rail_fade.value(
            now,
            reveal,
            fade,
            MOTION.easings.out,
            MOTION.easings.ease_in,
        )
    }

    /// The opacity of the floating buttons over the media.
    pub fn controls_opacity(&self, now: Duration) -> f32 {
        let (reveal, fade) = self.controls_durations();
        self.controls_fade.value(
            now,
            reveal,
            fade,
            MOTION.easings.out,
            MOTION.easings.ease_in,
        )
    }

    /// How far the sidebar is slid out to the right, as a share of its width: 0 in place,
    /// 1 out of sight. Slides smoothly (`150ms ease-out` in / `110ms ease-in` out) in both
    /// docked and narrow drawer modes (`0ms` under reduced motion).
    pub fn sidebar_shift(&self, now: Duration) -> f32 {
        let (enter, exit) = self.sidebar_durations();
        1.0 - self
            .sidebar_slide
            .value(now, enter, exit, MOTION.easings.out, MOTION.easings.ease_in)
    }

    /// Opacity of the sidebar: always `1.0` in docked mode (width slides cleanly with no
    /// opacity layer), `150ms` / `110ms` opacity paired with slide in narrow drawer mode.
    pub fn sidebar_opacity(&self, now: Duration) -> f32 {
        if self.sidebar.narrow() {
            let (enter, exit) = self.sidebar_durations();
            self.sidebar_slide
                .value(now, enter, exit, MOTION.easings.out, MOTION.easings.ease_in)
        } else {
            1.0
        }
    }

    // ----- activity -----

    /// The pointer is at `(x, y)` of the window.
    pub fn pointer_moved(&mut self, x: f32, y: f32, now: Duration) {
        self.activity.pointer_moved(x, y, now);
    }

    /// A pointer press anywhere in the window.
    pub fn pointer_pressed(&mut self, touch: bool, now: Duration) {
        self.activity.pointer_down(touch, now);
    }

    /// A wheel turn, a scroll or a key press anywhere in the window.
    pub fn input(&mut self, now: Duration) {
        self.activity.input(now);
    }

    /// The floating controls over the media (the reopen and close buttons) are shown.
    /// Pauses auto-fade while the Delete Confirmation popover is open.
    pub fn controls_visible(&self, now: Duration) -> bool {
        self.pinned || self.confirm.is_open() || self.activity.visible(now)
    }

    /// The drawer covers the action rail.
    pub fn rail_covered(&self, now: Duration) -> bool {
        self.sidebar.narrow() && self.sidebar.occupied(now)
    }

    /// The pointer entered (`true`) or left the island of the action rail. Leaving
    /// counts as activity, so the rail does not vanish under the pointer's last
    /// position.
    pub fn rail_hover(&mut self, hovered: bool, now: Duration) {
        if hovered {
            if self.active && !self.rail_covered(now) {
                self.rail_hovered = true;
            }
        } else {
            self.activity.reveal(now);
            self.rail_hovered = false;
        }
    }

    /// The action rail is shown: after activity, while the pointer rests on it, or while
    /// the Delete Confirmation popover is open.
    pub fn rail_visible(&self, now: Duration) -> bool {
        self.controls_visible(now) || (self.rail_hovered && !self.rail_covered(now))
    }

    /// The earliest moment at which something this session shows changes by itself;
    /// the view draws again then. Always later than `now`.
    pub fn deadline(&self, now: Duration) -> Option<Duration> {
        let activity = if self.pinned || self.confirm.is_open() {
            None
        } else {
            self.activity.deadline(now)
        };
        [
            self.sidebar.deadline(now),
            activity,
            self.clipboard.deadline(now),
            self.path_clipboard.deadline(now),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    // ----- the side panel -----

    /// The side panel is drawn in place (not slid out) and takes input.
    pub fn sidebar_visible(&self) -> bool {
        self.sidebar.open()
    }

    /// The media column and the action rail take no input: the drawer of a narrow
    /// window or the anchored delete confirmation popover lies over them.
    pub fn media_inert(&self) -> bool {
        self.confirm.is_open()
            || (!self.video_fullscreen() && self.sidebar.narrow() && self.sidebar.open())
    }

    /// The reopen button over the media.
    pub fn open_sidebar(&mut self, now: Duration) {
        self.sidebar.show(now);
    }

    /// The collapse arrow, the scrim or Escape in a narrow window. `restore_focus`:
    /// the reopen button gets the focus (a keyboard collapse); otherwise the dialog.
    /// The delete confirmation is a popover of its own and does not hold the panel open.
    pub fn close_sidebar(&mut self, restore_focus: bool, now: Duration) {
        self.restore_trigger_focus = restore_focus;
        self.sidebar.hide(now);
    }

    // ----- the Information panel -----

    pub fn toggle_info(&mut self) {
        self.info = !self.info;
    }

    // ----- tags -----

    /// The general tag field's text changed by typing.
    pub fn set_draft(&mut self, draft: impl Into<String>) {
        self.set_draft_in(TagField::General, draft);
    }

    /// A tag field's text changed by typing; its notice goes.
    pub fn set_draft_in(&mut self, field: TagField, draft: impl Into<String>) {
        let draft = draft.into();
        match field {
            TagField::General => self.draft = draft,
            TagField::Category(id) => {
                if draft.is_empty() {
                    self.category_drafts.remove(&id);
                } else {
                    self.category_drafts.insert(id, draft);
                }
            }
        }
        if self.tag_notice.as_ref().is_some_and(|(on, _)| *on == field) {
            self.tag_notice = None;
        }
    }

    /// Enter in the general tag field or a picked suggestion (`addTag`).
    pub fn add_tag(&mut self, value: &str, shown: &Shown) -> AddTag {
        self.add_tag_in(TagField::General, value, shown, |_| None)
    }

    /// Enter in a tag field or a picked suggestion. `known(tag)`: `None` for a name no
    /// tag has, else the category of the tag (`Some(None)`: none); only a category's
    /// field asks ([`placement`]).
    pub fn add_tag_in(
        &mut self,
        field: TagField,
        value: &str,
        shown: &Shown,
        known: impl Fn(&str) -> Option<Option<i64>>,
    ) -> AddTag {
        if !self.active || shown.tag_editing_disabled {
            return AddTag::Nothing;
        }
        let tag = crate::search::text::js_trim(value).to_lowercase();
        if !is_valid_tag(&tag) {
            // The draft stays so that it can be corrected; an empty one stays silent.
            let invalid = !tag.is_empty();
            self.tag_notice = invalid.then_some((field, TagNotice::Invalid));
            return if invalid {
                AddTag::Invalid
            } else {
                AddTag::Nothing
            };
        }
        if field != TagField::General {
            if let Placement::Elsewhere(category) = placement(field, known(&tag)) {
                self.tag_notice = Some((field, TagNotice::Elsewhere { tag, category }));
                return AddTag::Refused;
            }
        }
        self.tag_notice = None;
        if shown.tags.contains(&tag) {
            return AddTag::Nothing;
        }
        let mut tags = shown.tags.clone();
        tags.push(tag);
        self.set_draft_in(field, "");
        let tags = normalize_tags(tags);
        match field {
            TagField::General => AddTag::Save(tags),
            TagField::Category(category) => AddTag::SaveIn { tags, category },
        }
    }

    /// A chip's remove button: the list to save, unless editing is disabled.
    pub fn remove_tag(&self, tag: &str, shown: &Shown) -> Option<Vec<String>> {
        if !self.active || shown.tag_editing_disabled {
            return None;
        }
        Some(
            shown
                .tags
                .iter()
                .filter(|assigned| assigned.as_str() != tag)
                .cloned()
                .collect(),
        )
    }

    // ----- the group name -----

    /// The copy button: what to write to the clipboard.
    pub fn begin_copy(&self) -> Option<CopyRequest> {
        self.clipboard.begin_copy()
    }

    /// The outcome of the write; returns whether the copy is confirmed.
    pub fn finish_copy(&mut self, request: &CopyRequest, written: bool, now: Duration) -> bool {
        self.clipboard.finish_copy(request, written, now)
    }

    /// Copies the selected asset's full path and starts the `1600ms` confirmation.
    pub fn copy_path(&mut self, now: Duration) -> Option<String> {
        self.path_clipboard.copy(now)
    }

    // ----- deletion -----

    /// The delete button of the action rail: opens the anchored confirmation popover
    /// above `🗑` without opening or locking a collapsed sidebar, and pauses auto-fade.
    pub fn open_delete_confirm(&mut self, now: Duration) {
        if !self.active {
            return;
        }
        self.confirm.open();
        self.activity.reveal(now);
    }

    /// Cancel or Escape: closes the anchored popover and restarts the auto-fade timer.
    /// Returns `false` while the deletion runs.
    pub fn close_delete_confirm(&mut self, now: Duration) -> bool {
        let closed = self.confirm.close();
        if closed {
            self.activity.reveal(now);
        }
        closed
    }

    /// The confirmation field's text.
    pub fn set_confirm_text(&mut self, text: impl Into<String>) {
        self.confirm.set_text(text);
    }

    /// Confirm: the request to send as `LightboxCommand::DeleteSelected`.
    pub fn submit_delete(&mut self, word: &str, _now: Duration) -> Option<u64> {
        if !self.active {
            return None;
        }
        self.confirm.submit(word)
    }

    /// The answer to a deletion: the notice to show, if the accepted deletion has
    /// one. A refusal keeps the confirmation open with every exit usable again, and
    /// its field gets the focus back (`FocusTarget::ConfirmInput` of
    /// [`Self::focus_requests`]).
    pub fn delete_settled(
        &mut self,
        request: u64,
        result: &Result<Option<DeletedAsset>, MutationError>,
        now: Duration,
    ) -> Option<DeleteNotice> {
        let was_deleting = self.confirm.deleting();
        self.confirm.settled(request, result);
        if was_deleting && !self.confirm.deleting() && self.confirm.is_open() {
            // The disabled field gave the focus up; it takes it again.
            self.confirm_focused = false;
        }
        if !self.confirm.is_open() {
            self.activity.reveal(now);
        }
        DeleteNotice::of(result)
    }

    // ----- exits -----

    /// The close buttons (`close`): not while a deletion runs.
    pub fn may_close(&self) -> bool {
        self.active && !self.confirm.deleting()
    }

    /// Escape, with this lightbox as the top layer.
    pub fn escape(&mut self, window_fullscreen: bool, now: Duration) -> Dismissal {
        if !self.active {
            return Dismissal::Nothing;
        }
        if self.fullscreen.is_on() {
            self.fullscreen_owner = None;
            return Dismissal::LeftFullscreen {
                toggle_window: self.fullscreen.leave(window_fullscreen),
            };
        }
        if self.confirm.deleting() {
            return Dismissal::Nothing;
        }
        if self.confirm.is_open() {
            self.close_delete_confirm(now);
            return Dismissal::ConfirmClosed;
        }
        self.dismiss_windowed(now)
    }

    fn dismiss_windowed(&mut self, now: Duration) -> Dismissal {
        if self.media_inert() {
            self.close_sidebar(true, now);
            Dismissal::SidebarClosed
        } else {
            Dismissal::Close
        }
    }

    /// A press on the backdrop around the dialog. `top_layer`: no other layer lies
    /// above the lightbox.
    pub fn backdrop_pressed(&mut self, top_layer: bool, now: Duration) -> Dismissal {
        if !self.active || !top_layer || self.confirm.deleting() || self.confirm.is_open() {
            return Dismissal::Nothing;
        }
        if self.media_inert() {
            self.close_sidebar(true, now);
            return Dismissal::SidebarClosed;
        }
        if self.controls.may_close(now) {
            Dismissal::Close
        } else {
            Dismissal::Nothing
        }
    }

    // ----- keys and fullscreen -----

    /// `keyboardEnabled`: the viewer's keys are on. `top_layer`: no other layer lies
    /// above the lightbox.
    pub fn keyboard_enabled(&self, top_layer: bool) -> bool {
        self.active
            && top_layer
            && !self.confirm.is_open()
            && !self.confirm.deleting()
            && !self.media_inert()
    }

    /// A key of the viewer, pressed outside a text field.
    pub fn key(
        &mut self,
        key: ViewerKey,
        kind: StageKind,
        top_layer: bool,
        window_fullscreen: bool,
    ) -> KeyOutcome {
        if !self.keyboard_enabled(top_layer) {
            return KeyOutcome::Ignored;
        }
        match key {
            ViewerKey::Previous => KeyOutcome::Previous,
            ViewerKey::Next => KeyOutcome::Next,
            ViewerKey::ToggleFullscreen => self.toggle_fullscreen(kind, window_fullscreen),
            // The zoom keys are an image's and a GIF's.
            _ if kind.is_video() => KeyOutcome::Ignored,
            ViewerKey::ResetZoom => {
                self.controls.reset();
                KeyOutcome::Handled
            }
            ViewerKey::ZoomIn => {
                self.controls.zoom_in();
                KeyOutcome::Handled
            }
            ViewerKey::ZoomOut => {
                self.controls.zoom_out();
                KeyOutcome::Handled
            }
        }
    }

    /// The fullscreen buttons (the action rail's, the video's) and the `f` key. Every
    /// kind goes fullscreen with the window, and the Information panel closes on the
    /// way in (`enterFullscreen`, also for a video's `onVideoFullscreenChange`).
    pub fn toggle_fullscreen(&mut self, kind: StageKind, window_fullscreen: bool) -> KeyOutcome {
        if !self.active {
            return KeyOutcome::Handled;
        }
        let toggle = if self.fullscreen.is_on() {
            self.fullscreen_owner = None;
            self.fullscreen.leave(window_fullscreen)
        } else {
            self.info = false;
            self.fullscreen_owner = Some((self.generation, kind.is_video()));
            self.fullscreen.enter(window_fullscreen)
        };
        if toggle {
            KeyOutcome::ToggleWindowFullscreen
        } else {
            KeyOutcome::Handled
        }
    }

    /// The window's fullscreen state as it is now, with `kind` selected. Returns
    /// whether the window has to be toggled.
    ///
    /// - Another selection ends a video's fullscreen, and a video that is selected
    ///   ends an image's: an image's fullscreen follows the selection to another
    ///   image only. (The Tauri player's session leaves fullscreen when it is
    ///   replaced.)
    /// - The window manager changed the window's fullscreen state while a video is
    ///   shown: the lightbox follows it both ways (`reconcile_window_fullscreen` of
    ///   the Tauri surface), and Escape or the button take the window back out. Only a
    ///   change is followed, and only when `adopt`: no request of the lightbox is
    ///   waiting for its answer, which would be the change itself. A window that was
    ///   fullscreen before the video was shown is not taken over.
    pub fn sync_fullscreen(
        &mut self,
        kind: StageKind,
        window_fullscreen: bool,
        adopt: bool,
    ) -> bool {
        let seen = self.window_seen.replace(window_fullscreen);
        self.fullscreen.window_changed(window_fullscreen);
        if !self.fullscreen.is_on() {
            self.fullscreen_owner = None;
        }
        if let Some((generation, owner_video)) = self.fullscreen_owner {
            let replaced = generation != self.generation && (owner_video || kind.is_video());
            if replaced || (kind.is_video() && !owner_video) {
                self.fullscreen_owner = None;
                return self.fullscreen.leave(window_fullscreen);
            }
        }
        if !self.active || !kind.is_video() || !adopt || seen != Some(!window_fullscreen) {
            return false;
        }
        if window_fullscreen && !self.fullscreen.is_on() {
            self.info = false;
            self.fullscreen.adopt();
            self.fullscreen_owner = Some((self.generation, true));
        } else if !window_fullscreen && self.fullscreen.is_on() {
            self.fullscreen.leave(false);
            self.fullscreen_owner = None;
        }
        false
    }

    // ----- focus -----

    /// Where the focus should go after what happened since the last call, in order;
    /// the view focuses each one frame later, so the last one wins.
    ///
    /// - The side panel opened: the collapse arrow.
    /// - The side panel closed: the reopen button after a keyboard collapse, else
    ///   the dialog; the floating controls show again.
    /// - The delete confirmation popover opened: its field, once per opening (and again
    ///   after a refusal), regardless of sidebar state.
    /// - The delete confirmation popover closed: the dialog (`FocusTarget::Shell`),
    ///   preserving ADR 0069 so `←`/`→` work immediately.
    pub fn focus_requests(&mut self, now: Duration) -> Vec<FocusTarget> {
        let mut requests = Vec::new();
        if !self.active {
            return requests;
        }
        let open = self.sidebar.open();
        match self.was_visible {
            None => self.was_visible = Some(open),
            Some(previous) if previous != open => {
                self.was_visible = Some(open);
                if open {
                    requests.push(FocusTarget::SidebarClose);
                } else {
                    requests.push(if self.restore_trigger_focus {
                        FocusTarget::SidebarTrigger
                    } else {
                        FocusTarget::Shell
                    });
                    self.activity.reveal(now);
                }
            }
            Some(_) => {}
        }
        if self.confirm.is_open() {
            self.confirm_was_open = true;
            if !self.confirm_focused && !self.confirm.deleting() {
                self.confirm_focused = true;
                requests.push(FocusTarget::ConfirmInput);
            }
        } else {
            if self.confirm_was_open {
                requests.push(FocusTarget::Shell);
            }
            self.confirm_was_open = false;
            self.confirm_focused = false;
        }
        requests
    }
}

#[cfg(test)]
mod tests {
    use media_tagger_core::models::AssetSummary;

    use super::*;
    use crate::library::TagStateError;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    fn shown(id: i64, kind: &str) -> Shown {
        Shown {
            selected: SelectedAsset {
                summary: AssetSummary {
                    id,
                    file_name: format!("asset-{id}.png"),
                    preview_path: None,
                    kind: kind.into(),
                    modified_at: 0,
                    width: Some(800),
                    height: Some(600),
                    duration_ms: None,
                    thumb_version: "0123456789abcdef".into(),
                    is_favorite: false,
                    media_group_key: None,
                    media_group_order: None,
                },
                path: Some(format!("/media/asset-{id}.png")),
                size_bytes: Some(10),
                tags: vec!["cat".into()],
            },
            selected_index: Some(0),
            total: 10,
            navigation: NavigationStatus::Ready,
            tags: vec!["cat".into()],
            buckets: Vec::new(),
            tag_saving: false,
            tag_failed: false,
            tag_details_loading: false,
            tag_details_failed: false,
            tag_editing_disabled: false,
            asset_details_failed: false,
            favorite_pending: false,
            favorite_failed: false,
            group_pending: false,
            group_failed: false,
            group_key: String::new(),
            group_order: String::new(),
            group_valid: true,
        }
    }

    fn session(narrow: bool) -> Session {
        let mut session = Session::new(narrow, false, false, MS(0));
        session.sync(&shown(1, "image"), MS(0));
        assert!(session.focus_requests(MS(0)).is_empty());
        session
    }

    #[test]
    fn the_action_rail_counts_the_position_in_the_results() {
        let mut shown = shown(1, "image");
        shown.selected_index = Some(2);
        shown.total = 30;
        let english = I18n::new(crate::i18n::Language::En);
        let german = I18n::new(crate::i18n::Language::De);
        assert_eq!(shown.position_text(&english), Some("3 / 30".to_owned()));
        shown.selected_index = Some(523_410);
        shown.total = 1_000_000;
        assert_eq!(
            shown.position_text(&english),
            Some("523,411 / 1,000,000".to_owned())
        );
        assert_eq!(
            shown.position_text(&german),
            Some("523.411 / 1.000.000".to_owned())
        );
        shown.selected_index = Some(0);
        shown.total = 0;
        assert_eq!(shown.position_text(&english), None);
        shown.selected_index = None;
        shown.total = 30;
        assert_eq!(shown.position_text(&english), None);
    }

    #[test]
    fn the_session_copies_the_path_of_the_selected_asset() {
        let mut session = session(false);
        assert_eq!(session.copy_path(MS(0)), Some("/media/asset-1.png".into()));
        assert!(session.path_clipboard().confirmed(MS(100)));
        assert_eq!(session.deadline(MS(100)), Some(MS(1600)));

        // Another asset: the confirmation goes and the new path is copied.
        session.sync(&shown(2, "image"), MS(200));
        assert!(!session.path_clipboard().confirmed(MS(200)));
        assert_eq!(
            session.copy_path(MS(300)),
            Some("/media/asset-2.png".into())
        );

        // Without a path the file name is copied.
        let mut nameless = shown(3, "image");
        nameless.selected.path = None;
        session.sync(&nameless, MS(400));
        assert_eq!(session.copy_path(MS(500)), Some("asset-3.png".into()));

        // A republish of the same asset keeps the confirmation; closing ends it.
        session.sync(&nameless, MS(600));
        assert!(session.path_clipboard().confirmed(MS(600)));
        session.deactivate(false, MS(700));
        assert!(!session.path_clipboard().confirmed(MS(700)));
        assert_eq!(session.copy_path(MS(800)), None);
    }

    #[test]
    fn the_narrow_drawer_fades_with_its_slide_and_the_docked_panel_does_not() {
        let mut narrow = session(true);
        narrow.open_sidebar(MS(100));
        assert!(narrow.animate(MS(100)));
        assert_eq!(narrow.sidebar_opacity(MS(100)), 0.0);
        let mid_in = narrow.sidebar_opacity(MS(175));
        assert!(mid_in > 0.0 && mid_in < 1.0, "mid_in={mid_in}");
        assert!((mid_in - (1.0 - narrow.sidebar_shift(MS(175)))).abs() < 1e-6);
        assert!(!narrow.animate(MS(250)));
        assert_eq!(narrow.sidebar_opacity(MS(250)), 1.0);

        narrow.close_sidebar(false, MS(500));
        assert!(narrow.animate(MS(500)));
        let mid_out = narrow.sidebar_opacity(MS(555));
        assert!(mid_out > 0.0 && mid_out < 1.0, "mid_out={mid_out}");
        assert!(!narrow.animate(MS(610)));
        assert_eq!(narrow.sidebar_opacity(MS(610)), 0.0);
    }

    #[test]
    fn a_settled_deletion_restarts_the_auto_fade() {
        let mut session = session(false);
        session.open_delete_confirm(MS(0));
        session.set_confirm_text("yes");
        let request = session.submit_delete("Yes", MS(1)).expect("a request");
        // The popover pins the controls while the deletion runs.
        assert!(session.controls_visible(MS(10_000)));

        assert_eq!(session.delete_settled(request, &Ok(None), MS(2000)), None);
        assert!(!session.confirm().is_open());
        // The countdown starts when the answer comes: hidden 3000 ms later, not before.
        assert_eq!(session.deadline(MS(2000)), Some(MS(5000)));
        assert!(session.controls_visible(MS(4000)));
        assert!(session.rail_visible(MS(4999)));
        assert!(!session.controls_visible(MS(5000)));
    }

    #[test]
    fn a_collapsed_panel_stays_collapsed_while_the_lightbox_fades_out() {
        let mut session = session(false);
        session.close_sidebar(false, MS(0));
        // The frame of the collapse starts the slide.
        session.animate(MS(0));
        assert!(!session.sidebar().occupied(MS(200)));
        session.deactivate(false, MS(300));
        session.animate(MS(300));
        assert!(!session.sidebar().open(), "the choice outlives the close");
        assert!(!session.sidebar().occupied(MS(300)));
        assert_eq!(session.sidebar_shift(MS(300)), 1.0);
    }

    #[test]
    fn another_asset_starts_the_selection_scoped_state_over() {
        let mut session = session(false);
        session.toggle_info();
        session.set_draft("do");
        session.open_delete_confirm(MS(0));
        session.set_confirm_text("ye");
        let generation = session.generation();

        // The same asset, republished by a tag write: everything stays.
        session.sync(&shown(1, "image"), MS(10));
        assert!(session.info_open() && session.confirm().is_open());
        assert_eq!((session.draft(), session.confirm().text()), ("do", "ye"));
        assert_eq!(session.generation(), generation);

        session.sync(&shown(2, "image"), MS(20));
        assert!(!session.info_open() && !session.confirm().is_open());
        assert_eq!((session.draft(), session.confirm().text()), ("", ""));
        assert_eq!(session.generation(), generation + 1);
    }

    #[test]
    fn adding_a_tag_validates_normalizes_and_clears_the_draft() {
        let mut session = session(false);
        let shown = shown(1, "image");
        session.set_draft("  Dog ");
        assert_eq!(
            session.add_tag("  Dog ", &shown),
            AddTag::Save(vec!["cat".into(), "dog".into()])
        );
        assert_eq!(session.draft(), "");

        session.set_draft("a,b");
        assert_eq!(session.add_tag("a,b", &shown), AddTag::Invalid);
        assert!(session.tag_invalid());
        assert_eq!(session.draft(), "a,b", "the draft stays to be corrected");
        session.set_draft("a");
        assert!(!session.tag_invalid(), "typing clears the notice");

        assert_eq!(session.add_tag("   ", &shown), AddTag::Nothing);
        assert!(!session.tag_invalid(), "an empty submit stays silent");
        assert_eq!(session.add_tag("CAT", &shown), AddTag::Nothing);

        let mut disabled = shown.clone();
        disabled.tag_editing_disabled = true;
        assert_eq!(session.add_tag("dog", &disabled), AddTag::Nothing);
        assert_eq!(session.remove_tag("cat", &disabled), None);
        assert_eq!(session.remove_tag("cat", &shown), Some(Vec::new()));
    }

    /// Plan "tags v2": a category's field keeps its own draft and notice, saves with
    /// its category and refuses the tags of another field; the general field assigns
    /// any tag.
    #[test]
    fn a_category_field_has_its_own_draft_and_refuses_other_categories() {
        let mut session = session(false);
        let shown = shown(1, "image");
        session.sync(&shown, MS(0));
        let people = TagField::Category(7);
        // "blond" is a tag of category 3, "cat" has none, "eve" is a person.
        let known = |tag: &str| match tag {
            "blond" => Some(Some(3)),
            "cat" | "dog" => Some(None),
            "eve" => Some(Some(7)),
            _ => None,
        };

        session.set_draft_in(people, "Dana");
        assert_eq!(session.draft_in(people), "Dana");
        assert_eq!(session.draft(), "", "the general field keeps its own");
        assert_eq!(
            session.add_tag_in(people, "Dana", &shown, known),
            AddTag::SaveIn {
                tags: vec!["cat".into(), "dana".into()],
                category: 7,
            },
            "a new name is created in the field's category"
        );
        assert_eq!(session.draft_in(people), "");
        assert_eq!(
            session.add_tag_in(people, "eve", &shown, known),
            AddTag::SaveIn {
                tags: vec!["cat".into(), "eve".into()],
                category: 7,
            }
        );

        session.set_draft_in(people, "blond");
        assert_eq!(
            session.add_tag_in(people, "blond", &shown, known),
            AddTag::Refused
        );
        assert_eq!(
            session.tag_notice_in(people),
            Some(&TagNotice::Elsewhere {
                tag: "blond".into(),
                category: Some(3),
            })
        );
        assert_eq!(session.draft_in(people), "blond", "the draft stays");
        assert_eq!(
            session.tag_notice(),
            Some((
                people,
                &TagNotice::Elsewhere {
                    tag: "blond".into(),
                    category: Some(3),
                }
            ))
        );
        assert_eq!(session.tag_notice_in(TagField::General), None);
        assert!(!session.tag_invalid());
        assert_eq!(
            session.add_tag_in(people, "dog", &shown, known),
            AddTag::Refused,
            "a tag without a category belongs to the general field"
        );
        session.set_draft_in(people, "blon");
        assert_eq!(session.tag_notice_in(people), None, "typing clears it");

        // The general field assigns the exact name of any tag.
        assert_eq!(
            session.add_tag_in(TagField::General, "blond", &shown, known),
            AddTag::Save(vec!["cat".into(), "blond".into()])
        );
        // Another asset starts every field over.
        session.set_draft_in(people, "x");
        session.sync(&self::shown(2, "image"), MS(1));
        assert_eq!(session.draft_in(people), "");
    }

    #[test]
    fn escape_closes_only_the_innermost_thing() {
        let mut session = session(false);
        session.open_delete_confirm(MS(0));
        assert_eq!(session.escape(false, MS(1)), Dismissal::ConfirmClosed);
        assert!(!session.confirm().is_open());
        assert_eq!(session.escape(false, MS(2)), Dismissal::Close);

        // A narrow window: the drawer first, then the lightbox.
        let mut narrow = self::session(true);
        narrow.open_sidebar(MS(0));
        assert_eq!(narrow.escape(false, MS(1)), Dismissal::SidebarClosed);
        assert!(!narrow.sidebar().open());
        assert_eq!(narrow.escape(false, MS(2)), Dismissal::Close);

        // Fullscreen ends before anything closes.
        let mut full = self::session(false);
        assert_eq!(
            full.toggle_fullscreen(StageKind::Image, false),
            KeyOutcome::ToggleWindowFullscreen
        );
        assert!(full.is_fullscreen());
        assert_eq!(
            full.escape(true, MS(1)),
            Dismissal::LeftFullscreen {
                toggle_window: true
            }
        );
        assert!(!full.is_fullscreen());
    }

    #[test]
    fn a_running_deletion_locks_every_exit_and_a_refusal_unlocks_them() {
        let mut session = session(false);
        session.open_delete_confirm(MS(0));
        session.focus_requests(MS(0));
        session.set_confirm_text("yes");
        let request = session.submit_delete("Yes", MS(1)).expect("a request");
        assert!(!session.may_close());
        assert_eq!(session.escape(false, MS(2)), Dismissal::Nothing);
        assert_eq!(session.backdrop_pressed(true, MS(2)), Dismissal::Nothing);
        assert!(!session.close_delete_confirm(MS(2)));
        assert!(!session.keyboard_enabled(true));

        let refused = Err(MutationError::Refused(TagStateError::Unavailable));
        assert_eq!(session.delete_settled(request, &refused, MS(3)), None);
        assert!(session.may_close() && session.confirm().is_open());
        assert_eq!(session.focus_requests(MS(3)), [FocusTarget::ConfirmInput]);
        assert_eq!(session.escape(false, MS(4)), Dismissal::ConfirmClosed);
        assert_eq!(session.focus_requests(MS(4)), [FocusTarget::Shell]);
    }

    #[test]
    fn the_backdrop_closes_unless_something_is_in_the_way() {
        let mut session = session(false);
        assert_eq!(session.backdrop_pressed(false, MS(0)), Dismissal::Nothing);
        assert_eq!(session.backdrop_pressed(true, MS(0)), Dismissal::Close);
        session.open_delete_confirm(MS(0));
        assert_eq!(session.backdrop_pressed(true, MS(0)), Dismissal::Nothing);
        session.close_delete_confirm(MS(0));

        // Right after a zooming click the press is the gesture's, not a close.
        session
            .controls_mut()
            .set_viewport(super::super::image_controls::Viewport {
                left: 0.0,
                top: 0.0,
                width: 800.0,
                height: 600.0,
            });
        session.controls_mut().set_mounted(true);
        assert!(session.controls_mut().click(400.0, 300.0, MS(1000)));
        assert_eq!(session.backdrop_pressed(true, MS(1100)), Dismissal::Nothing);
        assert_eq!(session.backdrop_pressed(true, MS(1360)), Dismissal::Close);

        let mut narrow = self::session(true);
        narrow.open_sidebar(MS(0));
        assert_eq!(
            narrow.backdrop_pressed(true, MS(1)),
            Dismissal::SidebarClosed
        );
    }

    #[test]
    fn the_viewer_keys_follow_the_layer_the_drawer_and_the_kind() {
        let mut session = session(false);
        let image = StageKind::Image;
        assert_eq!(
            session.key(ViewerKey::Next, image, true, false),
            KeyOutcome::Next
        );
        assert_eq!(
            session.key(ViewerKey::Previous, image, true, false),
            KeyOutcome::Previous
        );
        assert_eq!(
            session.key(ViewerKey::Next, image, false, false),
            KeyOutcome::Ignored
        );
        assert_eq!(
            session.key(ViewerKey::ZoomIn, image, true, false),
            KeyOutcome::Handled
        );
        // A video keeps the arrows and takes the fullscreen key for its own fullscreen.
        let video = StageKind::Video;
        assert_eq!(
            session.key(ViewerKey::Next, video, true, false),
            KeyOutcome::Next
        );
        assert_eq!(
            session.key(ViewerKey::ZoomIn, video, true, false),
            KeyOutcome::Ignored
        );
        assert_eq!(
            session.key(ViewerKey::ToggleFullscreen, video, true, false),
            KeyOutcome::ToggleWindowFullscreen
        );
        assert!(session.is_fullscreen());
        assert_eq!(
            session.key(ViewerKey::ToggleFullscreen, video, true, true),
            KeyOutcome::ToggleWindowFullscreen
        );
        assert!(!session.is_fullscreen());

        session.open_delete_confirm(MS(0));
        assert_eq!(
            session.key(ViewerKey::Next, image, true, false),
            KeyOutcome::Ignored
        );

        let mut narrow = self::session(true);
        assert_eq!(
            narrow.key(ViewerKey::Next, image, true, false),
            KeyOutcome::Next
        );
        narrow.open_sidebar(MS(0));
        assert_eq!(
            narrow.key(ViewerKey::Next, image, true, false),
            KeyOutcome::Ignored
        );
    }

    #[test]
    fn fullscreen_closes_the_information_panel_and_ends_with_the_lightbox() {
        let mut session = session(false);
        session.toggle_info();
        assert_eq!(
            session.key(ViewerKey::ToggleFullscreen, StageKind::Image, true, false),
            KeyOutcome::ToggleWindowFullscreen
        );
        assert!(session.is_fullscreen() && !session.info_open());
        // A selected video leaves it.
        assert!(session.sync_fullscreen(StageKind::Video, true, true));
        assert!(!session.is_fullscreen());

        session.toggle_fullscreen(StageKind::Image, false);
        assert!(
            session.deactivate(true, MS(5)),
            "the window is toggled back"
        );
        assert!(!session.is_fullscreen() && !session.is_active());
        assert!(!session.deactivate(true, MS(6)));
        assert_eq!(session.escape(false, MS(7)), Dismissal::Nothing);
        assert!(!session.may_close());
    }

    #[test]
    fn the_focus_follows_the_side_panel_and_the_confirmation() {
        let mut session = session(true);
        session.open_sidebar(MS(0));
        assert_eq!(session.focus_requests(MS(0)), [FocusTarget::SidebarClose]);
        assert!(session.focus_requests(MS(1)).is_empty());
        session.close_sidebar(true, MS(2));
        assert_eq!(session.focus_requests(MS(2)), [FocusTarget::SidebarTrigger]);
        session.open_sidebar(MS(3));
        session.focus_requests(MS(3));
        session.close_sidebar(false, MS(4));
        assert_eq!(session.focus_requests(MS(4)), [FocusTarget::Shell]);

        // The delete button opens the anchored popover without opening the drawer.
        session.open_delete_confirm(MS(5));
        assert!(
            !session.sidebar().open(),
            "popover does not open a collapsed sidebar"
        );
        assert_eq!(session.focus_requests(MS(5)), [FocusTarget::ConfirmInput]);
        // A republished selection asks for nothing again.
        session.sync(&shown(1, "image"), MS(6));
        assert!(session.focus_requests(MS(6)).is_empty());
        // Closing the popover restores focus to the dialog (ADR 0069).
        session.close_delete_confirm(MS(7));
        assert_eq!(session.focus_requests(MS(7)), [FocusTarget::Shell]);
    }

    #[test]
    fn fades_and_the_drawer_slide_take_their_time_and_reduced_motion_takes_none() {
        let mut session = session(false);
        assert!(!session.animate(MS(0)));
        assert_eq!(
            (session.rail_opacity(MS(0)), session.sidebar_shift(MS(0))),
            (1.0, 0.0)
        );
        // The controls hide three seconds after the lightbox opened (180ms ease-in).
        assert!(session.animate(MS(3000)));
        assert_eq!(session.rail_opacity(MS(3000)), 1.0);
        let mid_fade = session.rail_opacity(MS(3090));
        assert!(mid_fade > 0.0 && mid_fade < 1.0, "mid_fade={mid_fade}");
        assert_eq!(session.controls_opacity(MS(3090)), mid_fade);
        assert!(session.animate(MS(3090)));
        assert!(!session.animate(MS(3180)));
        assert_eq!(session.rail_opacity(MS(3180)), 0.0);
        // Activity fades them in again (120ms ease-out).
        session.input(MS(4000));
        assert!(session.animate(MS(4000)));
        let mid_reveal = session.rail_opacity(MS(4060));
        assert!(
            mid_reveal > 0.0 && mid_reveal < 1.0,
            "mid_reveal={mid_reveal}"
        );
        assert!(!session.animate(MS(4120)));
        assert_eq!(session.rail_opacity(MS(4120)), 1.0);

        // Docked sidebar slides smoothly (110ms out / 150ms in) at full opacity.
        session.close_sidebar(false, MS(5000));
        assert!(session.sidebar().occupied(MS(5000)));
        assert!(session.animate(MS(5000)));
        let mid_dock_out = session.sidebar_shift(MS(5055));
        assert!(
            mid_dock_out > 0.0 && mid_dock_out < 1.0,
            "mid_dock_out={mid_dock_out}"
        );
        assert_eq!(session.sidebar_opacity(MS(5055)), 1.0);
        assert!(!session.animate(MS(5110)));
        assert_eq!(session.sidebar_shift(MS(5110)), 1.0);
        assert!(!session.sidebar().occupied(MS(5110)));

        session.open_sidebar(MS(5200));
        assert!(session.animate(MS(5200)));
        let mid_dock_in = session.sidebar_shift(MS(5275));
        assert!(
            mid_dock_in > 0.0 && mid_dock_in < 1.0,
            "mid_dock_in={mid_dock_in}"
        );
        assert_eq!(session.sidebar_opacity(MS(5275)), 1.0);
        assert!(!session.animate(MS(5350)));
        assert_eq!(session.sidebar_shift(MS(5350)), 0.0);

        // Reduced motion snaps docked sidebar immediately with zero frames.
        session.set_reduced_motion(true);
        session.close_sidebar(false, MS(5400));
        assert!(!session.sidebar().occupied(MS(5400)));
        assert!(!session.animate(MS(5400)));
        assert_eq!(session.sidebar_shift(MS(5400)), 1.0);
        session.open_sidebar(MS(5450));
        assert!(!session.animate(MS(5450)));
        assert_eq!(session.sidebar_shift(MS(5450)), 0.0);

        // Narrow drawer slides over 150ms in / 110ms out.
        let mut narrow = self::session(true);
        narrow.open_sidebar(MS(100));
        assert!(narrow.animate(MS(100)));
        let mid_in = narrow.sidebar_shift(MS(175));
        assert!(mid_in > 0.0 && mid_in < 1.0, "mid_in={mid_in}");
        assert!(!narrow.animate(MS(250)));
        assert_eq!(narrow.sidebar_shift(MS(250)), 0.0);

        narrow.close_sidebar(false, MS(500));
        assert!(narrow.animate(MS(500)));
        assert!(narrow.sidebar().occupied(MS(555)));
        let mid_out = narrow.sidebar_shift(MS(555));
        assert!(mid_out > 0.0 && mid_out < 1.0, "mid_out={mid_out}");
        assert!(!narrow.animate(MS(610)));
        assert_eq!(narrow.sidebar_shift(MS(610)), 1.0);
        assert!(!narrow.sidebar().occupied(MS(610)));

        narrow.set_reduced_motion(true);
        narrow.open_sidebar(MS(6000));
        narrow.animate(MS(6000));
        assert_eq!(narrow.sidebar_shift(MS(6000)), 0.0);
    }

    #[test]
    fn delete_popover_pauses_auto_fade_and_restarts_countdown_on_close() {
        let mut session = session(false);
        session.open_delete_confirm(MS(100));
        assert_eq!(session.deadline(MS(100)), None);
        assert!(session.controls_visible(MS(10_000)));
        assert!(session.rail_visible(MS(10_000)));

        session.close_delete_confirm(MS(10_000));
        assert_eq!(session.deadline(MS(10_000)), Some(MS(13_000)));
        assert!(session.controls_visible(MS(12_999)));
        assert!(!session.controls_visible(MS(13_000)));
    }

    #[test]
    fn the_rail_stays_under_the_pointer_and_pinned_controls_never_fade() {
        let mut session = session(false);
        assert!(session.rail_visible(MS(0)));
        assert_eq!(session.deadline(MS(0)), Some(MS(3000)));
        session.rail_hover(true, MS(100));
        assert!(!session.controls_visible(MS(3000)));
        assert!(session.rail_visible(MS(3000)));
        session.rail_hover(false, MS(3100));
        assert!(
            session.controls_visible(MS(3100)),
            "leaving counts as activity"
        );
        assert!(!session.rail_visible(MS(6100)));
        session.pointer_moved(5.0, 5.0, MS(7000));
        assert!(session.rail_visible(MS(7000)));

        session.pin_controls();
        assert!(session.controls_visible(MS(60_000)));
        assert_eq!(session.deadline(MS(7000)), None);
    }

    fn video_session(narrow: bool) -> Session {
        let mut session = Session::new(narrow, false, false, MS(0));
        session.sync(&shown(1, "video"), MS(0));
        assert!(!session.sync_fullscreen(StageKind::Video, false, true));
        session
    }

    /// A video's fullscreen hides the panels but keeps the panel's choice, takes the
    /// drawer's inertness away and ends with the video: another selection takes the
    /// window back out.
    #[test]
    fn a_video_s_fullscreen_ends_with_its_selection_and_keeps_the_panel_s_choice() {
        let video = StageKind::Video;
        let mut session = video_session(true);
        session.open_sidebar(MS(0));
        assert!(session.media_inert());
        session.toggle_info();
        assert_eq!(
            session.toggle_fullscreen(video, false),
            KeyOutcome::ToggleWindowFullscreen
        );
        assert!(session.video_fullscreen() && !session.info_open());
        assert!(!session.media_inert(), "nothing lies over the video");
        assert!(session.keyboard_enabled(true));
        assert!(session.sidebar().open(), "the panel keeps its choice");
        assert!(!session.sync_fullscreen(video, true, false));

        // The next video: fullscreen ends and the window is taken back out.
        session.sync(&shown(2, "video"), MS(10));
        assert!(session.sync_fullscreen(video, true, true));
        assert!(!session.is_fullscreen());
        assert!(session.media_inert() && session.sidebar().open());

        // From a video to an image as well.
        let mut session = video_session(false);
        session.toggle_fullscreen(video, false);
        session.sync_fullscreen(video, true, false);
        session.sync(&shown(2, "image"), MS(10));
        assert!(session.sync_fullscreen(StageKind::Image, true, true));
        assert!(!session.is_fullscreen());

        // An image's fullscreen follows the selection to another image.
        let mut session = self::session(false);
        session.toggle_fullscreen(StageKind::Image, false);
        session.sync_fullscreen(StageKind::Image, true, false);
        session.sync(&shown(2, "image"), MS(10));
        assert!(!session.sync_fullscreen(StageKind::Image, true, true));
        assert!(session.is_fullscreen());
    }

    /// `reconcile_window_fullscreen`: a change the window manager makes while a video
    /// is shown is followed both ways, and Escape then takes the window back out. A
    /// window that was fullscreen before is not taken over, and a change that answers
    /// the lightbox's own request is not followed.
    #[test]
    fn a_window_manager_s_fullscreen_is_followed_while_a_video_is_shown() {
        let video = StageKind::Video;
        let mut session = video_session(false);
        assert!(!session.sync_fullscreen(video, true, true));
        assert!(session.video_fullscreen());
        assert_eq!(
            session.escape(true, MS(1)),
            Dismissal::LeftFullscreen {
                toggle_window: true
            }
        );
        // The window answers; nothing is followed.
        assert!(!session.sync_fullscreen(video, false, false));
        assert!(!session.is_fullscreen());

        // In, then out by the window manager again.
        session.sync_fullscreen(video, true, true);
        assert!(session.is_fullscreen());
        assert!(!session.sync_fullscreen(video, false, true));
        assert!(!session.is_fullscreen());

        // A window that is fullscreen when the video is first seen.
        let mut session = Session::new(false, false, false, MS(0));
        session.sync(&shown(1, "video"), MS(0));
        assert!(!session.sync_fullscreen(video, true, true));
        assert!(!session.is_fullscreen());

        // A request of the lightbox waits for its answer.
        let mut session = video_session(false);
        assert!(!session.sync_fullscreen(video, true, false));
        assert!(!session.is_fullscreen());

        // An image is not followed.
        let mut session = self::session(false);
        session.sync_fullscreen(StageKind::Image, false, true);
        assert!(!session.sync_fullscreen(StageKind::Image, true, true));
        assert!(!session.is_fullscreen());
    }

    #[test]
    fn an_open_lightbox_shows_its_selection_with_the_tags_by_field() {
        use std::sync::Arc;

        use media_tagger_core::models::{
            AssetDetails, AssetQueryPositionResult, StartAssetQueryResult, TagCategory, TagInfo,
            TagListPage,
        };

        use crate::{
            backend::FakeBackend,
            exec::{Executor, ManualExecutor},
            i18n::Language,
            lightbox::LightboxCommand,
            model::Driver,
            prefs::MemoryPrefsStore,
            runtime::{AppRuntime, RuntimeConfig, RuntimeInput, RuntimeRunner},
            theme::ThemeName,
        };

        let summary = shown(1, "image").selected.summary;
        let backend = Arc::new(FakeBackend::new());
        let (listed, described) = (summary.clone(), summary.clone());
        backend
            .on_start_asset_query(move |_| {
                Ok(StartAssetQueryResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: 1,
                    offset: 0,
                    items: vec![listed.clone()],
                })
            })
            .on_get_asset_query_position(|_, _| Ok(AssetQueryPositionResult::Resolved { index: 0 }))
            .on_get_asset_details(move |_| {
                Ok(Some(AssetDetails {
                    summary: described.clone(),
                    path: "/synthetic/asset-1.png".into(),
                    size_bytes: 10,
                    thumb_path: None,
                    tags: vec!["cat".into(), "dana".into()],
                }))
            })
            .on_list_tags(|_, _, _| {
                Ok(TagListPage {
                    items: vec![
                        TagInfo::plain(1, "cat"),
                        TagInfo {
                            category_id: Some(7),
                            ..TagInfo::plain(2, "dana")
                        },
                    ],
                    total: 2,
                })
            })
            .on_list_tag_categories(|| {
                Ok(vec![TagCategory {
                    id: 7,
                    name: "People".into(),
                    position: 0,
                    text_color: None,
                    bg_color: None,
                }])
            });
        let executor = Arc::new(ManualExecutor::new());
        let mut driver = Driver::new(
            AppRuntime::new(RuntimeConfig {
                theme: ThemeName::Dark,
                palette: Default::default(),
                language: Language::En,
                motion: Default::default(),
                tutorial_completed: true,
            }),
            RuntimeRunner::new(backend, Arc::new(MemoryPrefsStore::default())),
            executor.clone() as Arc<dyn Executor>,
        );
        let settle = |driver: &mut Driver<AppRuntime, RuntimeRunner>| {
            while executor.run_all() > 0 || driver.pump() > 0 {}
        };
        driver.handle(RuntimeInput::RefreshLibrary);
        settle(&mut driver);
        assert_eq!(
            Shown::of(&driver.model().lightbox()),
            None,
            "nothing is selected"
        );

        driver.handle(RuntimeInput::lightbox(LightboxCommand::Select {
            asset: Box::new(summary),
            index: Some(0),
        }));
        settle(&mut driver);
        let shown = Shown::of(&driver.model().lightbox()).expect("an open lightbox");
        assert_eq!(shown.selected.id(), 1);
        assert_eq!(shown.selected_index, Some(0));
        assert_eq!(shown.tags, ["cat", "dana"]);
        let fields: Vec<(TagField, Vec<String>)> = shown
            .buckets
            .iter()
            .map(|bucket| (bucket.field, bucket.tags.clone()))
            .collect();
        assert_eq!(
            fields,
            [
                (TagField::General, vec!["cat".to_owned()]),
                (TagField::Category(7), vec!["dana".to_owned()]),
            ]
        );
    }

    #[test]
    fn the_panel_follows_the_window_across_the_breakpoint_until_a_choice() {
        let mut session = session(false);
        assert!(session.sidebar_visible());
        session.set_narrow(true, MS(10));
        assert!(
            !session.sidebar_visible(),
            "a narrow window starts with the drawer closed"
        );
        assert!(!session.media_inert());

        session.open_sidebar(MS(20));
        assert!(session.sidebar_visible() && session.media_inert());
        session.close_sidebar(false, MS(30));
        assert!(!session.sidebar_visible());
    }

    #[test]
    fn a_press_shows_the_controls_again_and_a_touch_keeps_them() {
        let mut session = session(false);
        assert!(!session.controls_visible(MS(3000)));
        session.pointer_pressed(false, MS(3500));
        assert!(session.controls_visible(MS(3500)));
        assert!(!session.controls_visible(MS(6500)));

        session.pointer_pressed(true, MS(7000));
        assert!(session.controls_visible(MS(60_000)));
    }

    /// The drawer of a narrow window lies over the action rail, also while it slides
    /// out; the pointer resting on the rail under it does not keep the rail shown.
    #[test]
    fn the_drawer_covers_the_rail_and_a_hover_under_it_does_not_count() {
        let mut session = session(true);
        assert!(!session.rail_covered(MS(0)));
        session.open_sidebar(MS(0));
        assert!(session.rail_covered(MS(0)));
        session.rail_hover(true, MS(100));

        session.close_sidebar(false, MS(200));
        assert!(session.rail_covered(MS(309)), "while the drawer slides out");
        assert!(!session.rail_covered(MS(310)));
        assert!(!session.controls_visible(MS(4000)));
        assert!(
            !session.rail_visible(MS(4000)),
            "the hover under the drawer"
        );

        let wide = self::session(false);
        assert!(
            !wide.rail_covered(MS(0)),
            "a panel beside the media covers nothing"
        );
    }

    #[test]
    fn the_group_name_is_copied_and_confirmed_for_its_asset_only() {
        let mut session = session(false);
        assert_eq!(session.begin_copy(), None, "no group name");
        let mut grouped = shown(1, "image");
        grouped.group_key = " trip ".into();
        session.sync(&grouped, MS(0));

        let request = session.begin_copy().expect("a group name to copy");
        assert_eq!(request.text, "trip");
        assert!(
            !session.finish_copy(&request, false, MS(10)),
            "the clipboard was not written"
        );
        assert!(session.finish_copy(&request, true, MS(20)));
        assert!(session.clipboard().confirmed(MS(20)));

        let stale = session.begin_copy().expect("a group name to copy");
        let mut other = shown(2, "image");
        other.group_key = "trip".into();
        session.sync(&other, MS(30));
        assert!(!session.finish_copy(&stale, true, MS(40)));
    }

    /// Only the answer of the running deletion that was refused gives the focus back
    /// to the confirmation's field; an answer while nothing is being deleted does not.
    #[test]
    fn an_answer_while_nothing_is_deleted_takes_no_focus() {
        let mut session = session(false);
        session.open_delete_confirm(MS(0));
        assert_eq!(session.focus_requests(MS(0)), [FocusTarget::ConfirmInput]);

        let refused = Err(MutationError::Refused(TagStateError::Unavailable));
        assert_eq!(session.delete_settled(41, &refused, MS(1)), None);
        assert!(session.confirm().is_open());
        assert!(session.focus_requests(MS(1)).is_empty());
    }

    /// Fullscreen entered in a window that was fullscreen already is not the window's
    /// to take back, but the window manager taking the window out ends it.
    #[test]
    fn the_window_manager_taking_the_window_out_ends_a_video_s_fullscreen() {
        let video = StageKind::Video;
        let mut session = Session::new(false, false, false, MS(0));
        session.sync(&shown(1, "video"), MS(0));
        assert!(
            !session.sync_fullscreen(video, true, true),
            "not taken over"
        );
        assert_eq!(
            session.toggle_fullscreen(video, true),
            KeyOutcome::Handled,
            "the window is fullscreen already"
        );
        assert!(session.video_fullscreen());

        assert!(!session.sync_fullscreen(video, false, true));
        assert!(!session.is_fullscreen());
    }

    /// The window going fullscreen while the lightbox is fullscreen already (the late
    /// answer to its own request) leaves it as it is.
    #[test]
    fn a_late_answer_to_the_lightbox_s_own_request_keeps_its_fullscreen() {
        let video = StageKind::Video;
        let mut session = video_session(false);
        assert_eq!(
            session.toggle_fullscreen(video, false),
            KeyOutcome::ToggleWindowFullscreen
        );
        assert!(!session.sync_fullscreen(video, true, true));
        assert!(session.video_fullscreen());
    }
}
