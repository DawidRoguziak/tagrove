//! Cargo for the development commands (`test:*`, `rust:check`, `gpui:dev`, the xtask tests of
//! `test:tools`), linked with mold when it is installed: `mold -run cargo <args>`. mold links
//! the large test binaries with about half the CPU and less memory than the default rust-lld,
//! at the same wall time (ADR 0065, `docs/development/testing.md` "Build cost").
//! `TAGROVE_LINKER=default` turns it off.
//!
//! It changes no Cargo configuration and no fingerprint: the one `.cargo/config.toml` holds
//! only the `cargo xtask` alias (ADR 0082), so a build with and without mold shares one target
//! directory. `build:release`, `gpui:build:e2e` and the packages never go through here and
//! always link with the toolchain's default.

use std::{
    ffi::{OsStr, OsString},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use crate::process;

/// The variable that turns mold off with the value `default`.
pub const LINKER_VARIABLE: &str = "TAGROVE_LINKER";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Linker {
    Mold,
    Default,
}

/// The program and arguments that run `cargo <args>`.
#[derive(Debug, PartialEq, Eq)]
pub struct CargoCommand {
    pub program: OsString,
    pub args: Vec<OsString>,
    pub linker: Linker,
}

/// The command for `cargo <args>`: mold wraps cargo when `which("mold")` finds it and
/// `linker` (the value of [`LINKER_VARIABLE`]) is not `default`; otherwise plain cargo with
/// the same arguments. With `default`, `which` is not called.
pub fn cargo_command(
    args: &[OsString],
    linker: Option<&OsStr>,
    which: impl FnOnce(&str) -> Option<PathBuf>,
) -> CargoCommand {
    if linker != Some(OsStr::new("default")) {
        if let Some(mold) = which("mold") {
            let mut wrapped = vec![OsString::from("-run"), OsString::from("cargo")];
            wrapped.extend(args.iter().cloned());
            return CargoCommand {
                program: mold.into_os_string(),
                args: wrapped,
                linker: Linker::Mold,
            };
        }
    }
    CargoCommand {
        program: OsString::from("cargo"),
        args: args.to_vec(),
        linker: Linker::Default,
    }
}

/// The first file called `name` in the directories of `path` (a `PATH` value) that
/// `is_executable` accepts; empty entries are skipped.
pub fn find_on_path(
    name: &str,
    path: Option<&OsStr>,
    is_executable: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    path?
        .as_bytes()
        .split(|byte| *byte == b':')
        .filter(|directory| !directory.is_empty())
        .map(|directory| Path::new(OsStr::from_bytes(directory)).join(name))
        .find(|candidate| is_executable(candidate))
}

/// A regular file (after symlinks) that this process may execute.
pub fn executable_file(candidate: &Path) -> bool {
    let Ok(path) = std::ffi::CString::new(candidate.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: access(2) reads the NUL-terminated path and nothing else.
    let executable = unsafe { libc::access(path.as_ptr(), libc::X_OK) } == 0;
    executable && std::fs::metadata(candidate).is_ok_and(|metadata| metadata.is_file())
}

/// Runs `cargo <args>` in `root` through mold when it is installed, and returns the exit code
/// of xtask.
pub fn run(root: &Path, args: &[OsString]) -> u8 {
    let path = std::env::var_os("PATH");
    let command = cargo_command(args, std::env::var_os(LINKER_VARIABLE).as_deref(), |name| {
        find_on_path(name, path.as_deref(), executable_file)
    });
    process::run(root, &command.program, &command.args)
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::HashSet};

    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn found(name: &str) -> Option<PathBuf> {
        (name == "mold").then(|| PathBuf::from("/opt/tools/mold"))
    }

    fn missing(_: &str) -> Option<PathBuf> {
        None
    }

    const ARGS: [&str; 5] = [
        "nextest",
        "run",
        "--manifest-path",
        "src-gpui/Cargo.toml",
        "--locked",
    ];

    #[test]
    fn wraps_cargo_in_mold_run_when_mold_is_on_path() {
        let mut wrapped = os(&["-run", "cargo"]);
        wrapped.extend(os(&ARGS));
        assert_eq!(
            cargo_command(&os(&ARGS), None, found),
            CargoCommand {
                program: OsString::from("/opt/tools/mold"),
                args: wrapped,
                linker: Linker::Mold,
            }
        );
    }

    #[test]
    fn any_tagrove_linker_other_than_default_keeps_mold() {
        for value in ["mold", ""] {
            assert_eq!(
                cargo_command(&os(&ARGS), Some(OsStr::new(value)), found).linker,
                Linker::Mold,
                "{value:?}"
            );
        }
    }

    #[test]
    fn tagrove_linker_default_runs_plain_cargo_and_does_not_look_for_mold() {
        let looked = RefCell::new(Vec::new());
        let command = cargo_command(&os(&ARGS), Some(OsStr::new("default")), |name| {
            looked.borrow_mut().push(name.to_owned());
            Some(PathBuf::from("/opt/tools/mold"))
        });
        assert_eq!(
            command,
            CargoCommand {
                program: OsString::from("cargo"),
                args: os(&ARGS),
                linker: Linker::Default,
            }
        );
        assert!(looked.borrow().is_empty());
    }

    #[test]
    fn without_mold_on_path_it_runs_plain_cargo_with_the_same_arguments() {
        assert_eq!(
            cargo_command(&os(&ARGS), None, missing),
            CargoCommand {
                program: OsString::from("cargo"),
                args: os(&ARGS),
                linker: Linker::Default,
            }
        );
        assert_eq!(
            cargo_command(&[], None, missing),
            CargoCommand {
                program: OsString::from("cargo"),
                args: Vec::new(),
                linker: Linker::Default,
            }
        );
    }

    #[test]
    fn find_on_path_takes_the_first_executable_entry_and_skips_empty_ones() {
        let executable: HashSet<PathBuf> = ["/b/mold", "/c/mold"].map(PathBuf::from).into();
        let is_executable = |candidate: &Path| executable.contains(candidate);
        assert_eq!(
            find_on_path("mold", Some(OsStr::new(":/a:/b:/c")), is_executable),
            Some(PathBuf::from("/b/mold"))
        );
        assert_eq!(
            find_on_path("mold", Some(OsStr::new("/a")), is_executable),
            None
        );
        assert_eq!(find_on_path("mold", None, is_executable), None);
    }

    #[test]
    fn an_executable_file_is_a_file_with_the_execute_permission() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().expect("temporary directory");
        let program = directory.path().join("program");
        std::fs::write(&program, "#!/bin/sh\n").expect("write the program");
        assert!(!executable_file(&program), "not executable yet");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .expect("make it executable");
        assert!(executable_file(&program));
        assert!(!executable_file(directory.path()), "a directory");
        assert!(!executable_file(&directory.path().join("missing")));
    }
}
