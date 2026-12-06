//! The `timeline` seed: 120 plain-colour PNGs with modification times in 30 months of three
//! years and five times before the Unix epoch (`timelineSeedFiles` of `e2e/gpui/seed.js`).
//! Every dated file has its own second, so the gallery order (modification time in whole
//! seconds, newest first) is the order of [`timeline_seed_files`] whatever order a scan hands
//! out asset IDs in. The days lie between the 15th and the 20th at noon UTC, which is the same
//! calendar month in every time zone; the timeline's months are UTC (ADR 0007).

pub const TIMELINE_PREFIX: &str = "timeline";
pub const TIMELINE_YEARS: [i64; 3] = [2023, 2022, 2021];
/// Six of the 36 months hold nothing: a timeline has gaps, and a year need not begin in January.
pub const TIMELINE_EMPTY_MONTHS: [&str; 6] = [
    "2023-08", "2023-03", "2022-10", "2022-05", "2021-12", "2021-07",
];
/// Files a month, repeated along the months from the newest: 115 files in 30 months.
pub const TIMELINE_MONTH_COUNTS: [usize; 6] = [2, 3, 4, 5, 6, 3];
/// The newest file of a month; each further one is a day older.
pub const TIMELINE_NEWEST_DAY: i64 = 20;
/// Files without a date: a modification time before the Unix epoch, which the index stores as
/// 0 and the timeline shows as its last section (ADR 0007).
pub const TIMELINE_UNDATED_COUNT: usize = 5;
/// 1969-12-01T12:00:00Z; each further file is a day older.
pub const TIMELINE_UNDATED_SECONDS: i64 = -31 * 86_400 + 12 * 3_600;
pub const TIMELINE_UNDATED_COLOR: [u8; 3] = [128, 128, 128];
pub const TIMELINE_IMAGE_SIZE: usize = 64;
/// The seed's one media group: the second and the third tile (`seed_library` of the adapter's
/// `scenario.rs` makes it before the window opens).
pub const TIMELINE_GROUP_KEY: &str = "trip";
pub const TIMELINE_GROUP_TILES: [usize; 2] = [1, 2];

/// One file of the seed, in gallery order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineFile {
    pub name: String,
    /// The modification time in seconds since the epoch (negative: before it).
    pub seconds: i64,
    /// The UTC month as yyyymm (0: no date).
    pub month: i64,
    pub color: [u8; 3],
}

/// JavaScript's `Math.round` for the positive numbers here.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// Days from 1970-01-01 to the civil date (proleptic Gregorian), as `Date.UTC` counts them.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// A hue apart by the golden angle for each month, so neighbouring months differ at a glance,
/// and a lighter shade for each older file of a month.
fn timeline_color(month_index: usize, rank: usize) -> [u8; 3] {
    let hue = ((month_index * 137) % 360) as f64;
    let saturation = 0.6;
    let lightness = 0.3 + rank as f64 * 0.08;
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let second = chroma * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
    let floor = lightness - chroma / 2.0;
    let [red, green, blue] = match (hue / 60.0).floor() as u32 {
        0 => [chroma, second, 0.0],
        1 => [second, chroma, 0.0],
        2 => [0.0, chroma, second],
        3 => [0.0, second, chroma],
        4 => [second, 0.0, chroma],
        _ => [chroma, 0.0, second],
    };
    [red, green, blue].map(|part| js_round((part + floor) * 255.0) as u8)
}

/// The files of the timeline seed in gallery order, first tile first.
pub fn timeline_seed_files() -> Vec<TimelineFile> {
    let mut files = Vec::new();
    let mut month_index = 0usize;
    for year in TIMELINE_YEARS {
        for month in (1..=12i64).rev() {
            let label = format!("{year}-{month:02}");
            if TIMELINE_EMPTY_MONTHS.contains(&label.as_str()) {
                continue;
            }
            let count = TIMELINE_MONTH_COUNTS[month_index % TIMELINE_MONTH_COUNTS.len()];
            for rank in 0..count {
                let day = TIMELINE_NEWEST_DAY - rank as i64;
                files.push(TimelineFile {
                    name: format!("{TIMELINE_PREFIX}-{label}-{}.png", rank + 1),
                    seconds: days_from_civil(year, month, day) * 86_400 + 12 * 3_600,
                    month: year * 100 + month,
                    color: timeline_color(month_index, rank),
                });
            }
            month_index += 1;
        }
    }
    for rank in 0..TIMELINE_UNDATED_COUNT {
        files.push(TimelineFile {
            name: format!("{TIMELINE_PREFIX}-undated-{}.png", rank + 1),
            seconds: TIMELINE_UNDATED_SECONDS - rank as i64 * 86_400,
            month: 0,
            color: TIMELINE_UNDATED_COLOR,
        });
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    /// `name, seconds, month, red, green, blue` of every file, recorded from `timelineSeedFiles`
    /// of seed.js before it was ported.
    const GOLDEN: &str = include_str!("timeline.golden.tsv");

    #[test]
    fn the_list_is_the_one_the_javascript_made() {
        let listing: String = timeline_seed_files()
            .iter()
            .map(|file| {
                format!(
                    "{}\t{}\t{}\t{}\t{}\t{}\n",
                    file.name,
                    file.seconds,
                    file.month,
                    file.color[0],
                    file.color[1],
                    file.color[2]
                )
            })
            .collect();
        assert_eq!(listing, GOLDEN);
    }

    #[test]
    fn it_is_120_files_in_30_months_of_three_years_and_five_without_a_date() {
        let files = timeline_seed_files();
        assert_eq!(files.len(), 120);
        let names: BTreeSet<_> = files.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names.len(), 120);
        for file in &files {
            let rest = file.name.strip_prefix("timeline-").expect("the prefix");
            let rest = rest.strip_suffix(".png").expect("the extension");
            let (label, rank) = rest.rsplit_once('-').expect("a rank");
            assert!(
                rank.len() == 1 && rank.bytes().all(|b| b.is_ascii_digit()),
                "{}",
                file.name
            );
            assert!(
                label == "undated"
                    || (label.len() == 7
                        && label
                            .bytes()
                            .enumerate()
                            .all(|(i, b)| (i == 4) == (b == b'-') || b.is_ascii_digit())),
                "{}",
                file.name
            );
        }
        let dated: Vec<_> = files.iter().filter(|file| file.month != 0).collect();
        let undated: Vec<_> = files.iter().filter(|file| file.month == 0).collect();
        assert_eq!(undated.len(), TIMELINE_UNDATED_COUNT);
        assert_eq!(dated.len(), 115);
        // The undated files come last, as the gallery lists them.
        assert!(files[files.len() - TIMELINE_UNDATED_COUNT..]
            .iter()
            .all(|file| file.month == 0));

        let mut per_month: BTreeMap<i64, usize> = BTreeMap::new();
        for file in &dated {
            *per_month.entry(file.month).or_default() += 1;
        }
        assert_eq!(per_month.len(), 30);
        assert!(per_month.values().all(|count| *count >= 2));
        let years: BTreeSet<_> = dated.iter().map(|file| file.month / 100).collect();
        assert_eq!(years, BTreeSet::from(TIMELINE_YEARS));
        assert_eq!(
            TIMELINE_EMPTY_MONTHS.len(),
            TIMELINE_YEARS.len() * 12 - per_month.len()
        );
        for empty in TIMELINE_EMPTY_MONTHS {
            let month: i64 = empty.replace('-', "").parse().expect("yyyymm");
            assert!(TIMELINE_YEARS.contains(&(month / 100)), "{empty}");
            assert!(!per_month.contains_key(&month), "{empty} holds files");
        }
    }

    #[test]
    fn every_dated_file_has_a_second_of_its_own_at_noon_utc_in_its_month() {
        let files = timeline_seed_files();
        let dated: Vec<_> = files.iter().filter(|file| file.month != 0).collect();
        for (index, file) in dated.iter().enumerate() {
            // Strictly older along the list: no tie falls to the asset ID.
            if index > 0 {
                assert!(file.seconds < dated[index - 1].seconds, "{}", file.name);
            }
            // Mid-month at noon UTC: the same calendar month in every time zone.
            let day = file.seconds.div_euclid(86_400);
            assert_eq!(file.seconds.rem_euclid(86_400), 12 * 3_600, "{}", file.name);
            let (year, month, day_of_month) = civil_from_days(day);
            assert_eq!(year * 100 + month, file.month, "{}", file.name);
            assert!((15..=20).contains(&day_of_month), "{}", file.name);
        }
        // A colour each for the dated files.
        let colours: BTreeSet<_> = dated.iter().map(|file| file.color).collect();
        assert_eq!(colours.len(), dated.len());
    }

    /// The inverse of [`days_from_civil`], to check the dates the other way round.
    fn civil_from_days(days: i64) -> (i64, i64, i64) {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let day_of_era = z - era * 146_097;
        let year_of_era =
            (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month_part = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * month_part + 2) / 5 + 1;
        let month = if month_part < 10 {
            month_part + 3
        } else {
            month_part - 9
        };
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        (year, month, day)
    }

    #[test]
    fn the_undated_files_lie_before_the_unix_epoch_and_look_alike() {
        let files = timeline_seed_files();
        let undated: Vec<_> = files.iter().filter(|file| file.month == 0).collect();
        for file in &undated {
            assert!(file.seconds < 0, "{}", file.name);
            assert_eq!(file.color, TIMELINE_UNDATED_COLOR, "{}", file.name);
        }
        let seconds: BTreeSet<_> = undated.iter().map(|file| file.seconds).collect();
        assert_eq!(seconds.len(), undated.len());
    }

    #[test]
    fn the_media_group_lies_across_a_month_boundary() {
        let files = timeline_seed_files();
        assert_eq!(TIMELINE_GROUP_TILES, [1, 2]);
        assert_eq!(TIMELINE_GROUP_KEY, "trip");
        let newer = &files[TIMELINE_GROUP_TILES[0]];
        let older = &files[TIMELINE_GROUP_TILES[1]];
        assert_eq!((newer.month, older.month), (202_312, 202_311));
        // The group stands at the time of its newest member: after the tile before it and
        // before the tile after its last member.
        assert!(files[TIMELINE_GROUP_TILES[0] - 1].seconds > newer.seconds);
        assert!(files[TIMELINE_GROUP_TILES[1] + 1].seconds < older.seconds);
    }

    /// The hover point of the timeline scenarios, 40% down the rail, names August 2022 and no
    /// rounding can change it (the JavaScript driver's `timeline-steps.js` used it; the steps
    /// were not ported, plan tooling-in-rust D7).
    #[test]
    fn the_hover_point_of_the_timeline_scenarios_names_a_month_no_rounding_can_change() {
        let files = timeline_seed_files();
        let rail_top = 4.0;
        let rail_height = 892.0;
        let y = (rail_top + rail_height * 0.4 + 0.5_f64).floor() + 2.0;
        assert_eq!(y, 363.0);
        let fraction = (y - rail_top) / rail_height;
        assert!((fraction - 0.4).abs() < 0.005, "{fraction}");
        let position = fraction * files.len() as f64;
        let index = position.floor();
        assert!(
            position - index > 0.2 && position - index < 0.8,
            "{position}"
        );
        assert_eq!(files[index as usize].month, 202_208);
        assert_eq!(files[0].month, 202_312);
    }
}
