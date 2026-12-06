//! The private Xvfb of a session: which display number it takes (port of
//! `chooseDisplayNumber›). The controller never takes the lowest free display (which can be
//! `:0› or `:1›, refused by every native check); it probes the numbers of a high range and
//! starts Xvfb on an explicit one.

use std::collections::HashSet;

pub const DISPLAY_FIRST: u32 = 90;
pub const DISPLAY_LAST: u32 = 189;

/// The first number of the range that was not tried and that `is_taken› does not call taken.
pub fn choose_display_number(
    is_taken: &dyn Fn(u32) -> bool,
    skip: &HashSet<u32>,
) -> Result<u32, String> {
    (DISPLAY_FIRST..=DISPLAY_LAST)
        .find(|number| !skip.contains(number) && !is_taken(*number))
        .ok_or_else(|| {
            format!(
                "No free X display between :{DISPLAY_FIRST} and :{DISPLAY_LAST} for the private Xvfb."
            )
        })
}

/// Whether a display number is in use on this machine: its socket or its lock file exists.
pub fn display_is_taken(number: u32) -> bool {
    std::path::Path::new(&format!("/tmp/.X11-unix/X{number}")).exists()
        || std::path::Path::new(&format!("/tmp/.X{number}-lock")).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    // session-support.test.js: "the private display is allocated from a high range, never :0
    // or :1".
    #[test]
    fn the_private_display_is_allocated_from_a_high_range_never_0_or_1() {
        const { assert!(DISPLAY_FIRST > 1) };
        let none = HashSet::new();
        assert_eq!(choose_display_number(&|_| false, &none), Ok(DISPLAY_FIRST));
        assert_eq!(
            choose_display_number(&|n| n < DISPLAY_FIRST + 3, &none),
            Ok(DISPLAY_FIRST + 3)
        );
        assert_eq!(
            choose_display_number(&|_| false, &HashSet::from([DISPLAY_FIRST])),
            Ok(DISPLAY_FIRST + 1)
        );
        let none_free = "No free X display between :90 and :189 for the private Xvfb.";
        assert_eq!(
            choose_display_number(&|_| true, &none),
            Err(none_free.to_owned())
        );
        assert_eq!(
            choose_display_number(&|n| n != DISPLAY_LAST + 1, &HashSet::from([DISPLAY_LAST])),
            Err(none_free.to_owned())
        );
    }
}
