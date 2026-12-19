//! The notes of the UI thread for the E2E control surface: how many frames the window
//! drew, the tooltip of the last one, and until when a timer of a view keeps the
//! application busy. Written by `control::hooks`, read by `control::facts`.
//!
//! Kept per thread: the application has one UI thread, and every test has its own.

use std::{
    cell::RefCell,
    collections::VecDeque,
    time::{Duration, Instant},
};

use media_tagger_client::probe::{Busy, DialogAnswer, Located};

/// How much later than its delay a tooltip may show and still be waited for: GPUI
/// starts the delay on the pointer move and shows the tooltip with a frame after it.
pub const TOOLTIP_MARGIN: Duration = Duration::from_millis(150);
/// The same for a timer of a view, whose firing draws a frame of its own.
pub const TIMER_MARGIN: Duration = Duration::from_millis(50);

/// The tooltip a frame drew.
struct DrawnTooltip {
    text: String,
    /// The element it belongs to, as `hooks::tooltip_drawn` names it.
    element: Option<usize>,
}

#[derive(Default)]
struct Notes {
    draws: u64,
    /// Frames that drew a new frame of the lightbox's video or of an animation.
    media_draws: u64,
    /// The frame (its number in `draws`) last counted in `media_draws`: a frame that
    /// drew a video frame and an animation frame is one such frame.
    media_marked: Option<u64>,
    tooltip: Option<DrawnTooltip>,
    /// The element whose tooltip `Busy::TooltipDelay` waits for: the last one the
    /// pointer moved over without a button held.
    awaited: Option<usize>,
    /// Until when each reason holds; a reason is listed once.
    deadlines: Vec<(Busy, Instant)>,
    /// What the next file or folder dialogs answer (`control::dialogs`), first first.
    dialog_answers: VecDeque<DialogAnswer>,
    /// Where the frame drew the named targets (`hooks::target`, ADR 0063); forgotten
    /// when the next frame starts.
    targets: Vec<DrawnTarget>,
    /// Targets recorded inside `.cached()` view scopes so a cache-hit frame still
    /// reports their last drawn positions when the parent retains the scope.
    scoped_targets: Vec<(u64, String, Located)>,
    active_target_scope: Option<u64>,
}

/// A named target as a frame drew it.
struct DrawnTarget {
    name: String,
    at: Located,
    scope: Option<u64>,
    /// Drawn again in the same frame somewhere else: no place is the target's.
    twice: bool,
}

/// Whether both name the same element. An element without a name is no other's equal:
/// a wait too many ends by itself, one too few answers before the tooltip shows.
fn same_element(one: Option<usize>, other: Option<usize>) -> bool {
    one.is_some() && one == other
}

thread_local! {
    static NOTES: RefCell<Notes> = RefCell::new(Notes::default());
}

fn with<R>(f: impl FnOnce(&mut Notes) -> R) -> R {
    NOTES.with(|notes| f(&mut notes.borrow_mut()))
}

pub fn frame_drawn() {
    with(|notes| {
        notes.draws += 1;
        notes.tooltip = None;
        notes.targets.clear();
    });
}

/// Frames drawn so far.
pub fn draws() -> u64 {
    with(|notes| notes.draws)
}

/// The frame being drawn shows a new frame of the video or of an animation. Counted
/// once per frame, however many views say so.
pub fn media_frame_drawn() {
    with(|notes| {
        if notes.media_marked != Some(notes.draws) {
            notes.media_marked = Some(notes.draws);
            notes.media_draws += 1;
        }
    });
}

/// Frames drawn so far that showed a new frame of the video or of an animation.
pub fn media_draws() -> u64 {
    with(|notes| notes.media_draws)
}

pub fn tooltip_drawn(text: &str, element: Option<usize>) {
    with(|notes| {
        notes.tooltip = Some(DrawnTooltip {
            text: text.to_owned(),
            element,
        });
        // Only the tooltip that is waited for ends the wait. GPUI keeps a tooltip for
        // each element, and an outer element's is drawn on while the pointer rests on
        // an element inside it for that one's delay.
        if same_element(element, notes.awaited) {
            notes
                .deadlines
                .retain(|(reason, _)| *reason != Busy::TooltipDelay);
        }
    });
}

/// The text of the tooltip the last frame drew.
pub fn tooltip() -> Option<String> {
    with(|notes| notes.tooltip.as_ref().map(|drawn| drawn.text.clone()))
}

pub fn tooltip_may_show(held: bool, delay: Duration, element: Option<usize>) {
    // A held button shows no tooltip, and the tooltip of this element needs no waiting
    // for once it shows. Another element's that shows says nothing about this one: it
    // is still the last one drawn when the pointer arrives here from there, and GPUI
    // starts this element's delay anew.
    let shows = with(|notes| {
        notes
            .tooltip
            .as_ref()
            .is_some_and(|drawn| same_element(drawn.element, element))
    });
    if held || shows {
        return;
    }
    with(|notes| notes.awaited = element);
    until(Busy::TooltipDelay, Instant::now() + delay + TOOLTIP_MARGIN);
}

pub fn busy_for(reason: Busy, duration: Duration) {
    until(reason, Instant::now() + duration + TIMER_MARGIN);
}

/// `reason` holds until `deadline`, or until the later one it already has.
fn until(reason: Busy, deadline: Instant) {
    with(
        |notes| match notes.deadlines.iter_mut().find(|(held, _)| *held == reason) {
            Some((_, at)) => *at = (*at).max(deadline),
            None => notes.deadlines.push((reason, deadline)),
        },
    );
}

pub fn clear(reason: Busy) {
    with(|notes| notes.deadlines.retain(|(held, _)| *held != reason));
}

/// The reasons that hold at `now`; the ones that ran out are forgotten.
pub fn pending(now: Instant) -> Vec<Busy> {
    with(|notes| {
        notes.deadlines.retain(|(_, deadline)| *deadline > now);
        notes.deadlines.iter().map(|(reason, _)| *reason).collect()
    })
}

pub fn push_dialog_answer(answer: DialogAnswer) {
    with(|notes| notes.dialog_answers.push_back(answer));
}

/// The answer the next dialog takes instead of opening, if one waits.
pub fn take_dialog_answer() -> Option<DialogAnswer> {
    with(|notes| notes.dialog_answers.pop_front())
}

/// The frame being drawn drew the target `name` at `at`. The same place again (a
/// second prepaint of the same element) changes nothing; another place makes the
/// name ambiguous for this frame.
pub fn target_drawn(name: String, at: Located) {
    with(|notes| {
        let scope = notes.active_target_scope;
        if let Some(scope) = scope {
            notes.scoped_targets.push((scope, name.clone(), at));
        }
        match notes.targets.iter_mut().find(|drawn| drawn.name == name) {
            Some(drawn) => drawn.twice |= drawn.at != at,
            None => notes.targets.push(DrawnTarget {
                name,
                at,
                scope,
                twice: false,
            }),
        }
    });
}

/// Replays retained target positions of a mounted `.cached()` scope for the current frame.
pub fn retain_cached_targets(scope: u64) {
    with(|notes| {
        let entries: Vec<(String, Located)> = notes
            .scoped_targets
            .iter()
            .filter(|(s, _, _)| *s == scope)
            .map(|(_, name, at)| (name.clone(), *at))
            .collect();
        for (name, at) in entries {
            match notes.targets.iter_mut().find(|drawn| drawn.name == name) {
                Some(drawn) => drawn.twice |= drawn.at != at,
                None => notes.targets.push(DrawnTarget {
                    name,
                    at,
                    scope: Some(scope),
                    twice: false,
                }),
            }
        }
    });
}

/// Begins prepainting a `.cached()` scope: clears stale targets of `scope` so fresh
/// `hooks::target` prepaints replace them without triggering `twice`.
pub fn enter_cached_targets(scope: u64) {
    with(|notes| {
        notes.targets.retain(|drawn| drawn.scope != Some(scope));
        notes.scoped_targets.retain(|(s, _, _)| *s != scope);
        notes.active_target_scope = Some(scope);
    });
}

/// Ends prepainting a `.cached()` scope.
pub fn exit_cached_targets() {
    with(|notes| {
        notes.active_target_scope = None;
    });
}

/// Where the last frame drew the target `name`, or why there is no one place.
pub fn located(name: &str) -> Result<Located, &'static str> {
    with(
        |notes| match notes.targets.iter().find(|drawn| drawn.name == name) {
            None => Err("the last frame did not draw that target where it can be seen"),
            Some(drawn) if drawn.twice => {
                Err("the last frame drew that target in more than one place")
            }
            Some(drawn) => Ok(drawn.at),
        },
    )
}

/// How many dialog answers wait.
pub fn dialog_answers() -> usize {
    with(|notes| notes.dialog_answers.len())
}

#[cfg(test)]
pub fn reset() {
    with(|notes| *notes = Notes::default());
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use media_tagger_client::probe::Busy;

    use media_tagger_client::probe::Located;

    use super::{
        busy_for, clear, draws, frame_drawn, located, media_draws, media_frame_drawn, pending,
        reset, target_drawn, tooltip, tooltip_drawn, tooltip_may_show, TIMER_MARGIN,
        TOOLTIP_MARGIN,
    };

    const DELAY: Duration = Duration::from_millis(500);
    /// Two elements with a tooltip, as `ui::tooltip` names them.
    const FAVORITE: Option<usize> = Some(0x10);
    const SETTINGS: Option<usize> = Some(0x20);

    /// Epic E20: the video and the animations of the grid and the lightbox may all say
    /// that a frame drew a new frame of theirs; it is one such frame.
    #[test]
    fn a_frame_with_new_media_frames_counts_once() {
        reset();
        frame_drawn();
        media_frame_drawn();
        media_frame_drawn();
        media_frame_drawn();
        assert_eq!((draws(), media_draws()), (1, 1));
        frame_drawn();
        assert_eq!(media_draws(), 1, "a frame that drew no media frame");
        frame_drawn();
        media_frame_drawn();
        assert_eq!((draws(), media_draws()), (3, 2));
    }

    /// ADR 0063: a target is where the last frame drew it; a frame that does not draw
    /// it forgets it, and two places in one frame are no place.
    #[test]
    fn a_target_is_where_the_last_frame_drew_it_and_only_there() {
        reset();
        let at = |x: f64| Located {
            x,
            y: 4.0,
            width: 20.0,
            height: 10.0,
        };
        frame_drawn();
        target_drawn("tile:0".to_owned(), at(1.0));
        target_drawn("tile:0".to_owned(), at(1.0));
        target_drawn("tile:1".to_owned(), at(30.0));
        target_drawn("tile:1".to_owned(), at(31.0));
        assert_eq!(located("tile:0"), Ok(at(1.0)), "the same place twice");
        assert!(located("tile:1").is_err(), "two places");
        assert!(located("tile:2").is_err(), "not drawn");

        frame_drawn();
        assert!(located("tile:0").is_err(), "the next frame did not draw it");
        target_drawn("tile:1".to_owned(), at(31.0));
        assert_eq!(located("tile:1"), Ok(at(31.0)));
    }

    #[test]
    fn a_frame_counts_and_forgets_the_tooltip_of_the_one_before() {
        reset();
        frame_drawn();
        tooltip_drawn("Open settings", SETTINGS);
        assert_eq!((draws(), tooltip().as_deref()), (1, Some("Open settings")));

        frame_drawn();
        assert_eq!((draws(), tooltip()), (2, None));
    }

    #[test]
    fn a_resting_pointer_is_busy_until_its_tooltip_shows_or_a_press_cancels_it() {
        reset();
        let start = Instant::now();

        tooltip_may_show(false, DELAY, FAVORITE);
        assert_eq!(pending(start), [Busy::TooltipDelay]);
        // Shown: nothing is waited for, and a move over the shown tooltip's element
        // starts no wait.
        tooltip_drawn("Favorite", FAVORITE);
        assert_eq!(pending(start), []);
        tooltip_may_show(false, DELAY, FAVORITE);
        assert_eq!(pending(start), []);

        // The next frame draws none; the pointer rests again and a press cancels.
        frame_drawn();
        tooltip_may_show(false, DELAY, FAVORITE);
        assert_eq!(pending(start), [Busy::TooltipDelay]);
        clear(Busy::TooltipDelay);
        assert_eq!(pending(start), []);

        // A move with a button held shows nothing.
        tooltip_may_show(true, DELAY, FAVORITE);
        assert_eq!(pending(start), []);
    }

    #[test]
    fn a_pointer_that_moves_from_a_shown_tooltip_to_another_element_waits_for_that_one() {
        reset();
        let start = Instant::now();
        frame_drawn();
        tooltip_drawn("Favorite", FAVORITE);

        // The tooltip of the element the pointer left is still the last one drawn.
        tooltip_may_show(false, DELAY, SETTINGS);
        assert_eq!(pending(start), [Busy::TooltipDelay]);
        assert_eq!(tooltip().as_deref(), Some("Favorite"));

        // The frame after the move draws none, and the wait goes on until the other
        // element's tooltip is drawn.
        frame_drawn();
        assert_eq!(pending(start), [Busy::TooltipDelay]);
        frame_drawn();
        tooltip_drawn("Open settings", SETTINGS);
        assert_eq!(pending(start), []);
        // A move over the element whose tooltip shows starts no wait.
        tooltip_may_show(false, DELAY, SETTINGS);
        assert_eq!(pending(start), []);
    }

    #[test]
    fn two_elements_with_the_same_text_are_two_elements() {
        reset();
        let start = Instant::now();
        let (first_row, second_row) = (Some(0x30), Some(0x40));
        frame_drawn();
        tooltip_drawn("holiday", first_row);

        tooltip_may_show(false, DELAY, second_row);
        assert_eq!(pending(start), [Busy::TooltipDelay]);
        frame_drawn();
        tooltip_drawn("holiday", second_row);
        assert_eq!(pending(start), []);
    }

    /// An element inside another with a tooltip: the outer one's stays drawn while the
    /// pointer rests on the inner element for its delay.
    #[test]
    fn a_tooltip_that_is_not_the_one_waited_for_ends_no_wait() {
        reset();
        let start = Instant::now();
        let (field, clear_button) = (Some(0x50), Some(0x60));
        frame_drawn();
        tooltip_drawn("Search syntax", field);

        tooltip_may_show(false, DELAY, clear_button);
        frame_drawn();
        tooltip_drawn("Search syntax", field);
        assert_eq!(pending(start), [Busy::TooltipDelay]);

        frame_drawn();
        tooltip_drawn("Clear", clear_button);
        assert_eq!(pending(start), []);
    }

    /// An element that could not be named is waited for and ends no wait; its wait
    /// runs out by itself.
    #[test]
    fn an_element_without_a_name_equals_no_other() {
        reset();
        let start = Instant::now();
        frame_drawn();
        tooltip_drawn("Favorite", None);

        tooltip_may_show(false, DELAY, None);
        assert_eq!(pending(start), [Busy::TooltipDelay]);
        tooltip_drawn("Favorite", None);
        assert_eq!(pending(start), [Busy::TooltipDelay]);
        assert_eq!(pending(start + DELAY + TOOLTIP_MARGIN * 2), []);
    }

    #[test]
    fn a_wait_ends_by_itself_after_its_time_and_margin() {
        reset();
        let start = Instant::now();

        tooltip_may_show(false, DELAY, FAVORITE);
        busy_for(Busy::ModalFade, Duration::from_millis(200));

        let after_fade = start + Duration::from_millis(200) + TIMER_MARGIN * 2;
        assert_eq!(pending(after_fade), [Busy::TooltipDelay]);
        let after_tooltip = start + DELAY + TOOLTIP_MARGIN * 2;
        assert_eq!(pending(after_tooltip), []);
    }

    #[test]
    fn a_reason_is_listed_once_and_keeps_its_later_deadline() {
        reset();
        let start = Instant::now();

        busy_for(Busy::ScrollIdle, Duration::from_millis(400));
        busy_for(Busy::ScrollIdle, Duration::from_millis(100));

        assert_eq!(
            pending(start + Duration::from_millis(300)),
            [Busy::ScrollIdle]
        );
    }
}
