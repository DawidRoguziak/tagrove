//! Whether the video tier can run here (port of `findLibmpv` and `libmpvListed` of
//! `e2e/gpui/gpui-e2e-support.js`): libmpv in ldconfig's cache, or one of the usual files.

use std::path::{Path, PathBuf};

use crate::gpui_control::tool;

/// The ldconfig programs tried in order; the first that runs decides what its cache says.
pub const LDCONFIG: [&str; 3] = ["ldconfig", "/sbin/ldconfig", "/usr/sbin/ldconfig"];
const LDCONFIG_TIMEOUT_MS: u64 = 10_000;
const LIBRARY_DIRECTORIES: [&str; 4] = [
    "/usr/lib",
    "/usr/lib64",
    "/usr/lib/x86_64-linux-gnu",
    "/usr/local/lib",
];
const LIBRARY_NAMES: [&str; 2] = ["libmpv.so.2", "libmpv.so.1"];

/// The files that count as libmpv when no ldconfig lists it.
pub fn libmpv_files() -> Vec<PathBuf> {
    LIBRARY_DIRECTORIES
        .iter()
        .flat_map(|directory| {
            LIBRARY_NAMES
                .iter()
                .map(move |name| Path::new(directory).join(name))
        })
        .collect()
}

/// True when ldconfig's cache lists a libmpv shared object: a line `libmpv.so`, then any
/// number of `.<digits>`, then a white space (the regular expression
/// `/^\s*libmpv\.so(\.\d+)*\s/m` with ASCII digits).
pub fn libmpv_listed(text: &str) -> bool {
    let starts = std::iter::once(0).chain(
        text.char_indices()
            .filter(|(_, c)| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
            .map(|(index, c)| index + c.len_utf8()),
    );
    starts.into_iter().any(|start| {
        let rest = text[start..].trim_start_matches(is_js_space);
        let Some(mut rest) = rest.strip_prefix("libmpv.so") else {
            return false;
        };
        while let Some(after) = rest.strip_prefix('.') {
            let digits = after.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 {
                break;
            }
            rest = &after[digits..];
        }
        rest.chars().next().is_some_and(is_js_space)
    })
}

/// JavaScript's `\s`: Unicode white space and the line terminators, U+FEFF, without U+0085.
fn is_js_space(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}

/// Whether libmpv is here: `list(program)` is the output of `program -p`, or `None` when
/// it does not run; `exists` asks for a file. As in the JavaScript, the first ldconfig that
/// runs decides the cache, and the files are looked at when it lists no libmpv.
pub fn find_libmpv(
    list: &mut dyn FnMut(&str) -> Option<String>,
    exists: &dyn Fn(&Path) -> bool,
) -> bool {
    for program in LDCONFIG {
        if let Some(text) = list(program) {
            if libmpv_listed(&text) {
                return true;
            }
            break;
        }
    }
    libmpv_files().iter().any(|file| exists(file))
}

/// [`find_libmpv`] on this machine: `ldconfig -p` with a timeout of 10 s.
pub fn find_libmpv_here() -> bool {
    find_libmpv(
        &mut |program| {
            tool::exec(
                program,
                &["-p".to_owned()],
                None,
                Some(LDCONFIG_TIMEOUT_MS),
                None,
            )
            .ok()
            .map(|output| output.stdout)
        },
        &|file| file.exists(),
    )
}
