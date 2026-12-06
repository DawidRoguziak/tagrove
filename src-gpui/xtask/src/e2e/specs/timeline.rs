//! The timeline spec (port of `e2e/gpui/specs/timeline.js`): GAL-10, the month timeline's keys
//! land on the months of the files' real modification times. The `timeline` seed has 115 files
//! in 30 UTC months of 2021 to 2023 and five without a date; the labels are computed here from
//! the seed, and the application read the same times from the files it indexed.

use super::super::{
    context::Cx,
    select::{Check, Spec, Step, Tier},
    snap::{check, check_eq, Snap},
};
use crate::{gpui_control::js_json, seed::timeline::timeline_seed_files};

pub static TIMELINE: Spec = Spec {
    name: "timeline",
    tier: Tier::Core,
    scenario: "gallery-timeline",
    steps: &[
        Step {
            name: "the rail spans every month and the undated section",
            run: the_rail_spans_every_month_and_the_undated_section,
        },
        Step {
            name: "a click focuses the rail and moves the gallery",
            run: a_click_focuses_the_rail_and_moves_the_gallery,
        },
        Step {
            name: "End lands on the undated section at the end of the gallery",
            run: end_lands_on_the_undated_section,
        },
        Step {
            name: "ArrowUp from there lands on the oldest dated month",
            run: arrow_up_lands_on_the_oldest_dated_month,
        },
        Step {
            name: "Home lands on the newest month at the top",
            run: home_lands_on_the_newest_month,
        },
        Step {
            name: "PageDown lands on the first month of the next older year",
            run: page_down_lands_on_the_next_older_year,
        },
        Step {
            name: "ArrowDown moves one month on and PageUp returns to the year's start",
            run: arrow_down_moves_one_month_and_page_up_returns,
        },
    ],
};

const NO_DATE: &str = "No date";
const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// A month of the seed as the rail labels it (en-US, long month and year, UTC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Month {
    pub label: String,
    pub year: i64,
}

/// The seed's months, newest first, as the rail labels them (the section without a date comes
/// after them and is not in the list).
pub fn dated_months() -> Vec<Month> {
    let mut months: Vec<Month> = Vec::new();
    for file in timeline_seed_files() {
        if file.month == 0 {
            continue;
        }
        let year = file.month / 100;
        let name = MONTH_NAMES[usize::try_from(file.month % 100 - 1).unwrap_or(0) % 12];
        let label = format!("{name} {year}");
        if months.last().map(|month| month.label.as_str()) != Some(label.as_str()) {
            months.push(Month { label, year });
        }
    }
    months
}

/// The labels the steps expect: the newest and the oldest month, the first month of the next
/// older year (PageDown from the newest) and the one after it.
pub struct Landmarks {
    pub months: Vec<Month>,
    pub first: Month,
    pub last: Month,
    pub next_year: Month,
    pub after_next_year: Month,
}

pub fn landmarks() -> Landmarks {
    let months = dated_months();
    let first = months.first().cloned().expect("the seed has dated months");
    let last = months.last().cloned().expect("the seed has dated months");
    let position = months
        .iter()
        .position(|month| month.year < first.year)
        .expect("the seed spans two years");
    Landmarks {
        next_year: months[position].clone(),
        after_next_year: months[position + 1].clone(),
        months,
        first,
        last,
    }
}

fn timeline(snapshot: &Snap) -> Snap {
    snapshot.part("gallery.timeline")
}

fn the_rail_spans_every_month_and_the_undated_section(cx: &mut Cx<'_>) -> Check {
    let snapshot = cx.probe()?;
    check_eq!(snapshot.at("library.results"), 120);
    let rail = timeline(&snapshot);
    check_eq!(
        rail.at("months"),
        (landmarks().months.len() + 1),
        "{}",
        js_json(&rail.0)
    );
    check_eq!(rail.at("focused"), false);
    check_eq!(snapshot.at("gallery.scrollTop"), 0);
    Ok(())
}

fn a_click_focuses_the_rail_and_moves_the_gallery(cx: &mut Cx<'_>) -> Check {
    let clicked = cx.input("click", &["@timeline-rail"])?;
    check_eq!(timeline(&clicked).at("focused"), true);
    check!(
        clicked
            .f64("gallery.scrollTop")
            .is_some_and(|top| top > 0.0),
        "the click jumped into the library"
    );
    // Off the rail: the label then names the month of the focused rail, not of the pointer.
    let parked = cx.input("move", &["247", "460"])?;
    check_eq!(
        timeline(&parked).at("focused"),
        true,
        "a pointer move leaves the focus alone"
    );
    let label = timeline(&parked).at("label").clone();
    let known = landmarks()
        .months
        .iter()
        .map(|month| month.label.as_str())
        .chain([NO_DATE])
        .any(|each| label.as_str() == Some(each));
    check!(known, "the label names a seeded month: {}", js_json(&label));
    Ok(())
}

fn end_lands_on_the_undated_section(cx: &mut Cx<'_>) -> Check {
    let snapshot = cx.input("keys", &["End"])?;
    check_eq!(timeline(&snapshot).at("label"), NO_DATE);
    check_eq!(
        snapshot.at("gallery.scrollTop"),
        (snapshot.at("gallery.maxScroll"))
    );
    Ok(())
}

fn arrow_up_lands_on_the_oldest_dated_month(cx: &mut Cx<'_>) -> Check {
    let snapshot = cx.input("keys", &["ArrowUp"])?;
    check_eq!(timeline(&snapshot).at("label"), (landmarks().last.label));
    Ok(())
}

fn home_lands_on_the_newest_month(cx: &mut Cx<'_>) -> Check {
    let snapshot = cx.input("keys", &["Home"])?;
    check_eq!(timeline(&snapshot).at("label"), (landmarks().first.label));
    check!(
        snapshot
            .f64("gallery.scrollTop")
            .is_some_and(|top| top <= 40.0),
        "the top of the gallery: {}",
        js_json(snapshot.at("gallery.scrollTop"))
    );
    Ok(())
}

fn page_down_lands_on_the_next_older_year(cx: &mut Cx<'_>) -> Check {
    let snapshot = cx.input("keys", &["PageDown"])?;
    check_eq!(
        timeline(&snapshot).at("label"),
        (landmarks().next_year.label)
    );
    check!(
        snapshot
            .f64("gallery.scrollTop")
            .is_some_and(|top| top > 0.0),
        "the gallery moved on"
    );
    Ok(())
}

fn arrow_down_moves_one_month_and_page_up_returns(cx: &mut Cx<'_>) -> Check {
    let marks = landmarks();
    let down = cx.input("keys", &["ArrowDown"])?;
    check_eq!(timeline(&down).at("label"), (marks.after_next_year.label));
    let up = cx.input("keys", &["PageUp"])?;
    check_eq!(timeline(&up).at("label"), (marks.next_year.label));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The labels the plan names (spec-e2e-runner §6.8) and the JavaScript spec computed with
    /// `Intl.DateTimeFormat` from the same seed.
    #[test]
    fn the_landmarks_of_the_seed_are_the_ones_the_javascript_spec_computed() {
        let marks = landmarks();
        assert_eq!(marks.months.len(), 30);
        assert_eq!(marks.first.label, "December 2023");
        assert_eq!(marks.last.label, "January 2021");
        assert_eq!(marks.next_year.label, "December 2022");
        assert_eq!(marks.after_next_year.label, "November 2022");
    }
}
