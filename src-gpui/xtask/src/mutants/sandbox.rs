//! The bubblewrap and systemd-run arguments around cargo-mutants (ADR 0073). Their content and
//! their order are the former `scripts/mutants.mjs` (`bwrapArgs`, `scopeArgs`) byte for byte, and the
//! tests below pin them against the output of that script. Never weaken them: a mutant is broken
//! code, and this is what keeps it away from HOME, the profiles and the checkout.
//!
//! Paths are strings and are joined lexically as Node's `path.join` did; a path that is not
//! UTF-8 is refused before anything runs (`super::Layout`, `utf8_variable`).

use super::{Layout, LIMITS, REPO_INPUTS, SANDBOX};

const SYSTEM_DIRS: [&str; 5] = ["/bin", "/sbin", "/lib", "/lib64", "/lib32"];
/// Build outputs of the workspace hidden under an empty tmpfs inside the sandbox, so that
/// cargo-mutants copies neither them nor the scratch directory into itself (and not the
/// `src-gpui/.cargo` of the Flatpak build).
const HIDDEN_IN_WORKSPACE: [&str; 4] = ["target", "target-e2e", "target-mutants", ".cargo"];

/// What a host path is; `None` when it is absent (or cannot be read).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Dir,
    File,
    /// A symbolic link and its target as written.
    Link(String),
}

/// `lstat`: a link is reported with its target, never followed.
pub fn describe_path(candidate: &str) -> Option<Kind> {
    let metadata = std::fs::symlink_metadata(candidate).ok()?;
    if metadata.file_type().is_symlink() {
        let target = std::fs::read_link(candidate).ok()?;
        return Some(Kind::Link(target.to_string_lossy().into_owned()));
    }
    Some(if metadata.is_dir() {
        Kind::Dir
    } else {
        Kind::File
    })
}

/// The three sandboxes: `check` (the probe) and `run` (cargo-mutants) see the tools
/// read-only and have no network; `install` may write the tools and reaches the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Check,
    Run,
    Install,
}

impl Mode {
    /// The mode of a name; the former script refused any other mode by name.
    #[cfg(test)]
    pub fn from_name(name: &str) -> Result<Self, String> {
        match name {
            "check" => Ok(Self::Check),
            "run" => Ok(Self::Run),
            "install" => Ok(Self::Install),
            _ => Err(format!("unknown sandbox mode {name}")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Run => "run",
            Self::Install => "install",
        }
    }
}

/// The host's HOME and toolchain directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub home: String,
    pub cargo_home: String,
    pub rustup_home: String,
}

/// HOME (absolute) and the toolchain directories, `CARGO_HOME` and `RUSTUP_HOME` when set and
/// not empty, otherwise under HOME. `env` reads one variable.
pub fn host_paths(env: &dyn Fn(&str) -> Option<String>) -> Result<Host, String> {
    let home = env("HOME")
        .filter(|home| home.starts_with('/'))
        .ok_or_else(|| "HOME must be an absolute path".to_owned())?;
    let or_default = |name: &str, default: &str| {
        env(name)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| join(&home, default))
    };
    Ok(Host {
        cargo_home: or_default("CARGO_HOME", ".cargo"),
        rustup_home: or_default("RUSTUP_HOME", ".rustup"),
        home,
    })
}

/// The `channel` of `rust-toolchain.toml`, so that cargo inside the copy (which has no
/// `rust-toolchain.toml` of its own) uses the same compiler. The first line of the form
/// `channel = "<value>"` (leading white space allowed).
pub fn toolchain_channel(text: &str) -> Result<String, String> {
    text.split('\n')
        .find_map(|line| {
            let rest = line.trim_start().strip_prefix("channel")?;
            let rest = rest.trim_start().strip_prefix('=')?;
            let rest = rest.trim_start().strip_prefix('"')?;
            let (value, _) = rest.split_once('"')?;
            (!value.is_empty()).then(|| value.to_owned())
        })
        .ok_or_else(|| "rust-toolchain.toml names no channel".to_owned())
}

/// The bwrap arguments of `mode`. Nothing is bound read-write except the scratch directory;
/// the real HOME, the repository root and /run do not exist inside.
pub fn bwrap_args(
    mode: Mode,
    layout: &Layout,
    host: &Host,
    channel: &str,
    term: Option<&str>,
    describe: &dyn Fn(&str) -> Option<Kind>,
) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut push = |items: &[&str]| args.extend(items.iter().map(|item| (*item).to_owned()));
    push(&["--unshare-all"]);
    if mode == Mode::Install {
        push(&["--share-net"]);
    }
    push(&[
        "--die-with-parent",
        "--new-session",
        "--cap-drop",
        "ALL",
        "--clearenv",
        "--ro-bind",
        "/usr",
        "/usr",
    ]);
    for dir in SYSTEM_DIRS {
        match describe(dir) {
            Some(Kind::Link(target)) => push(&["--symlink", &target, dir]),
            Some(Kind::Dir) => push(&["--ro-bind", dir, dir]),
            Some(Kind::File) | None => {}
        }
    }
    push(&["--ro-bind", "/etc", "/etc"]);
    if mode == Mode::Install {
        if let Some(dir) = resolver_dir(describe) {
            push(&["--ro-bind", &dir, &dir]);
        }
    }
    push(&["--proc", "/proc", "--dev", "/dev"]);
    let tmp_bytes = LIMITS.tmp_bytes.to_string();
    push(&["--size", &tmp_bytes, "--tmpfs", "/tmp"]);
    push(&["--dir", "/work"]);
    push(&["--size", &tmp_bytes, "--tmpfs", SANDBOX.home]);
    push(&["--ro-bind", &layout.workspace, SANDBOX.src]);
    for name in HIDDEN_IN_WORKSPACE {
        if describe(&join(&layout.workspace, name)) == Some(Kind::Dir) {
            push(&["--tmpfs", &join(SANDBOX.src, name)]);
        }
    }
    push(&["--bind", &layout.scratch, SANDBOX.out]);
    if mode != Mode::Install {
        push(&["--ro-bind", &join(&layout.scratch, "tools"), SANDBOX.tools]);
    }
    if mode == Mode::Run {
        for entry in REPO_INPUTS {
            let source = join(&layout.root, entry);
            if describe(&source).is_some() {
                push(&["--ro-bind", &source, &join(SANDBOX.tmp, entry)]);
            }
        }
    }
    let cargo_bound = describe(&host.cargo_home) == Some(Kind::Dir);
    let rustup_bound = describe(&host.rustup_home) == Some(Kind::Dir);
    if cargo_bound {
        push(&["--ro-bind", &host.cargo_home, SANDBOX.cargo]);
    }
    if rustup_bound {
        push(&["--ro-bind", &host.rustup_home, SANDBOX.rustup]);
    }

    let mut path = vec![format!("{}/bin", SANDBOX.tools)];
    if cargo_bound {
        path.push(format!("{}/bin", SANDBOX.cargo));
    }
    path.extend(["/usr/local/bin".to_owned(), "/usr/bin".to_owned()]);
    let home = SANDBOX.home;
    let mut vars: Vec<(&str, String)> = vec![
        ("PATH", path.join(":")),
        ("HOME", home.to_owned()),
        ("XDG_DATA_HOME", format!("{home}/.local/share")),
        ("XDG_CONFIG_HOME", format!("{home}/.config")),
        ("XDG_CACHE_HOME", format!("{home}/.cache")),
        ("XDG_STATE_HOME", format!("{home}/.local/state")),
        ("XDG_RUNTIME_DIR", format!("{home}/run")),
        ("TMPDIR", SANDBOX.tmp.to_owned()),
        ("LANG", "C.UTF-8".to_owned()),
        (
            "TERM",
            term.filter(|term| !term.is_empty())
                .unwrap_or("dumb")
                .to_owned(),
        ),
        (
            "CARGO_HOME",
            if mode == Mode::Install {
                format!("{}/install-cargo-home", SANDBOX.out)
            } else {
                SANDBOX.cargo.to_owned()
            },
        ),
        ("CARGO_BUILD_JOBS", LIMITS.build_jobs.to_string()),
    ];
    if mode != Mode::Install {
        vars.push(("CARGO_NET_OFFLINE", "true".to_owned()));
        vars.push(("NEXTEST_PROFILE", "mutants".to_owned()));
    }
    if rustup_bound {
        vars.push(("RUSTUP_HOME", SANDBOX.rustup.to_owned()));
        vars.push(("RUSTUP_TOOLCHAIN", channel.to_owned()));
    }
    for (name, value) in &vars {
        push(&["--setenv", name, value]);
    }
    push(&["--chdir", SANDBOX.src]);
    args
}

/// DNS for the install: `/etc/resolv.conf` is often a link into /run, which the sandbox lacks;
/// the link's directory under /run is bound read-only then.
fn resolver_dir(describe: &dyn Fn(&str) -> Option<Kind>) -> Option<String> {
    let Some(Kind::Link(link)) = describe("/etc/resolv.conf") else {
        return None;
    };
    let target = resolve("/etc", &link);
    if !target.starts_with("/run/") {
        return None;
    }
    let dir = dirname(&target);
    (describe(&dir) == Some(Kind::Dir)).then_some(dir)
}

/// The systemd scope around the sandbox: out of memory stays inside this run, not the desktop
/// (the in-memory /tmp and HOME count against MemoryMax), and the desktop keeps priority for CPU
/// and I/O. `OOMPolicy=continue` (ADR 0083): when the kernel's OOM killer ends a process of the
/// scope (a test that a mutant makes allocate without bound), systemd leaves the rest of the run
/// alone instead of stopping the scope; the killed test fails and its mutant counts as caught.
/// `--collect` removes the unit after a failure.
pub fn scope_args(unit: &str) -> Vec<String> {
    [
        "--user".to_owned(),
        "--scope".to_owned(),
        "--quiet".to_owned(),
        "--collect".to_owned(),
        "--unit".to_owned(),
        unit.to_owned(),
        "-p".to_owned(),
        format!("MemoryMax={}", LIMITS.memory_max),
        "-p".to_owned(),
        "MemorySwapMax=0".to_owned(),
        "-p".to_owned(),
        "OOMPolicy=continue".to_owned(),
        "-p".to_owned(),
        format!("TasksMax={}", LIMITS.tasks_max),
        "-p".to_owned(),
        format!("CPUWeight={}", LIMITS.cpu_weight),
        "-p".to_owned(),
        format!("IOWeight={}", LIMITS.io_weight),
        "--".to_owned(),
    ]
    .to_vec()
}

/// `a/b`, normalized lexically as Node's `path.join` (no trailing slash).
pub fn join(base: &str, name: &str) -> String {
    normalize(&format!("{base}/{name}"))
}

/// Node's `path.resolve(base, name)` for an absolute `base`: lexical, no file system.
fn resolve(base: &str, name: &str) -> String {
    if name.starts_with('/') {
        normalize(name)
    } else {
        join(base, name)
    }
}

/// The directory part of a normalized absolute path.
fn dirname(path: &str) -> String {
    match path.rsplit_once('/') {
        Some(("", _)) | None => "/".to_owned(),
        Some((dir, _)) => dir.to_owned(),
    }
}

/// `.` and empty segments dropped, `..` applied, no trailing slash.
fn normalize(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    match (absolute, joined.is_empty()) {
        (true, _) => format!("/{joined}"),
        (false, true) => ".".to_owned(),
        (false, false) => joined,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const ROOT: &str = "/checkout/repo";

    fn layout() -> Layout {
        Layout::of(ROOT)
    }

    fn host() -> Host {
        Host {
            home: "/srv/someone".to_owned(),
            cargo_home: "/srv/someone/.cargo".to_owned(),
            rustup_home: "/srv/someone/.rustup".to_owned(),
        }
    }

    /// A merged-usr host with a toolchain, two build directories in the workspace and the DNS
    /// stub under /run (`mutants.test.mjs`, `merged`).
    fn merged() -> HashMap<String, Kind> {
        let link = |target: &str| Kind::Link(target.to_owned());
        HashMap::from([
            ("/bin".to_owned(), link("usr/bin")),
            ("/sbin".to_owned(), link("usr/bin")),
            ("/lib".to_owned(), link("usr/lib")),
            ("/lib64".to_owned(), link("usr/lib")),
            (host().cargo_home, Kind::Dir),
            (host().rustup_home, Kind::Dir),
            (format!("{ROOT}/src-gpui/target"), Kind::Dir),
            (format!("{ROOT}/src-gpui/target-mutants"), Kind::Dir),
            (
                "/etc/resolv.conf".to_owned(),
                link("../run/systemd/resolve/stub-resolv.conf"),
            ),
            ("/run/systemd/resolve".to_owned(), Kind::Dir),
        ])
    }

    fn describe_merged(candidate: &str) -> Option<Kind> {
        merged().get(candidate).cloned()
    }

    /// Every repository path is a file, the rest as in `merged`.
    fn describe_all(candidate: &str) -> Option<Kind> {
        if candidate.starts_with(ROOT) {
            Some(Kind::File)
        } else {
            describe_merged(candidate)
        }
    }

    fn args_of(mode: Mode) -> Vec<String> {
        bwrap_args(mode, &layout(), &host(), "1.98.0", None, &describe_merged)
    }

    /// Every (source, destination) pair of a flag with two values.
    fn binds(args: &[String], flag: &str) -> Vec<(String, String)> {
        args.iter()
            .enumerate()
            .filter(|(_, arg)| *arg == flag)
            .map(|(i, _)| (args[i + 1].clone(), args[i + 2].clone()))
            .collect()
    }

    fn env_of(args: &[String]) -> HashMap<String, String> {
        binds(args, "--setenv").into_iter().collect()
    }

    fn tmpfs_of(args: &[String]) -> Vec<String> {
        args.iter()
            .enumerate()
            .filter(|(_, arg)| *arg == "--tmpfs")
            .map(|(i, _)| args[i + 1].clone())
            .collect()
    }

    fn golden(text: &str) -> Vec<String> {
        text.split(' ')
            .map(|arg| arg.replace("<root>", ROOT))
            .collect()
    }

    // The output of `bwrapArgs` of scripts/mutants.mjs for these fixtures, recorded before the
    // script was removed (`<root>` stands for the repository root). The run mode's ro-binds of
    // REPO_INPUTS lack `package.json` and `e2e/gpui`, which left the list with the ports (no test of
    // the core or the client reads them since ADR 0082).
    const GOLDEN_CHECK: &str = "--unshare-all --die-with-parent --new-session --cap-drop ALL --clearenv --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/bin /sbin --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev --size 4294967296 --tmpfs /tmp --dir /work --size 4294967296 --tmpfs /work/home --ro-bind <root>/src-gpui /work/src --tmpfs /work/src/target --tmpfs /work/src/target-mutants --bind <root>/src-gpui/target-mutants /work/out --ro-bind <root>/src-gpui/target-mutants/tools /work/out/tools --ro-bind /srv/someone/.cargo /work/cargo --ro-bind /srv/someone/.rustup /work/rustup --setenv PATH /work/out/tools/bin:/work/cargo/bin:/usr/local/bin:/usr/bin --setenv HOME /work/home --setenv XDG_DATA_HOME /work/home/.local/share --setenv XDG_CONFIG_HOME /work/home/.config --setenv XDG_CACHE_HOME /work/home/.cache --setenv XDG_STATE_HOME /work/home/.local/state --setenv XDG_RUNTIME_DIR /work/home/run --setenv TMPDIR /work/out/tmp --setenv LANG C.UTF-8 --setenv TERM dumb --setenv CARGO_HOME /work/cargo --setenv CARGO_BUILD_JOBS 8 --setenv CARGO_NET_OFFLINE true --setenv NEXTEST_PROFILE mutants --setenv RUSTUP_HOME /work/rustup --setenv RUSTUP_TOOLCHAIN 1.98.0 --chdir /work/src";
    const GOLDEN_RUN: &str = "--unshare-all --die-with-parent --new-session --cap-drop ALL --clearenv --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/bin /sbin --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev --size 4294967296 --tmpfs /tmp --dir /work --size 4294967296 --tmpfs /work/home --ro-bind <root>/src-gpui /work/src --bind <root>/src-gpui/target-mutants /work/out --ro-bind <root>/src-gpui/target-mutants/tools /work/out/tools --ro-bind <root>/LICENSE /work/out/tmp/LICENSE --ro-bind <root>/PRIVACY.md /work/out/tmp/PRIVACY.md --ro-bind <root>/packaging/flatpak/publisher.json /work/out/tmp/packaging/flatpak/publisher.json --ro-bind <root>/docs/design /work/out/tmp/docs/design --ro-bind /srv/someone/.cargo /work/cargo --ro-bind /srv/someone/.rustup /work/rustup --setenv PATH /work/out/tools/bin:/work/cargo/bin:/usr/local/bin:/usr/bin --setenv HOME /work/home --setenv XDG_DATA_HOME /work/home/.local/share --setenv XDG_CONFIG_HOME /work/home/.config --setenv XDG_CACHE_HOME /work/home/.cache --setenv XDG_STATE_HOME /work/home/.local/state --setenv XDG_RUNTIME_DIR /work/home/run --setenv TMPDIR /work/out/tmp --setenv LANG C.UTF-8 --setenv TERM dumb --setenv CARGO_HOME /work/cargo --setenv CARGO_BUILD_JOBS 8 --setenv CARGO_NET_OFFLINE true --setenv NEXTEST_PROFILE mutants --setenv RUSTUP_HOME /work/rustup --setenv RUSTUP_TOOLCHAIN 1.98.0 --chdir /work/src";
    const GOLDEN_INSTALL: &str = "--unshare-all --share-net --die-with-parent --new-session --cap-drop ALL --clearenv --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/bin /sbin --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --ro-bind /run/systemd/resolve /run/systemd/resolve --proc /proc --dev /dev --size 4294967296 --tmpfs /tmp --dir /work --size 4294967296 --tmpfs /work/home --ro-bind <root>/src-gpui /work/src --tmpfs /work/src/target --tmpfs /work/src/target-mutants --bind <root>/src-gpui/target-mutants /work/out --ro-bind /srv/someone/.cargo /work/cargo --ro-bind /srv/someone/.rustup /work/rustup --setenv PATH /work/out/tools/bin:/work/cargo/bin:/usr/local/bin:/usr/bin --setenv HOME /work/home --setenv XDG_DATA_HOME /work/home/.local/share --setenv XDG_CONFIG_HOME /work/home/.config --setenv XDG_CACHE_HOME /work/home/.cache --setenv XDG_STATE_HOME /work/home/.local/state --setenv XDG_RUNTIME_DIR /work/home/run --setenv TMPDIR /work/out/tmp --setenv LANG C.UTF-8 --setenv TERM xterm-256color --setenv CARGO_HOME /work/out/install-cargo-home --setenv CARGO_BUILD_JOBS 8 --setenv RUSTUP_HOME /work/rustup --setenv RUSTUP_TOOLCHAIN 1.98.0 --chdir /work/src";
    const GOLDEN_BARE: &str = "--unshare-all --die-with-parent --new-session --cap-drop ALL --clearenv --ro-bind /usr /usr --ro-bind /etc /etc --proc /proc --dev /dev --size 4294967296 --tmpfs /tmp --dir /work --size 4294967296 --tmpfs /work/home --ro-bind <root>/src-gpui /work/src --bind <root>/src-gpui/target-mutants /work/out --ro-bind <root>/src-gpui/target-mutants/tools /work/out/tools --setenv PATH /work/out/tools/bin:/usr/local/bin:/usr/bin --setenv HOME /work/home --setenv XDG_DATA_HOME /work/home/.local/share --setenv XDG_CONFIG_HOME /work/home/.config --setenv XDG_CACHE_HOME /work/home/.cache --setenv XDG_STATE_HOME /work/home/.local/state --setenv XDG_RUNTIME_DIR /work/home/run --setenv TMPDIR /work/out/tmp --setenv LANG C.UTF-8 --setenv TERM dumb --setenv CARGO_HOME /work/cargo --setenv CARGO_BUILD_JOBS 8 --setenv CARGO_NET_OFFLINE true --setenv NEXTEST_PROFILE mutants --chdir /work/src";
    const GOLDEN_SCOPE: &str = "--user --scope --quiet --collect --unit tagrove-mutants-run-1 -p MemoryMax=16G -p MemorySwapMax=0 -p OOMPolicy=continue -p TasksMax=4096 -p CPUWeight=20 -p IOWeight=20 --";

    #[test]
    fn the_arguments_are_those_of_the_javascript_runner_in_the_same_order() {
        assert_eq!(args_of(Mode::Check), golden(GOLDEN_CHECK));
        assert_eq!(
            bwrap_args(Mode::Run, &layout(), &host(), "1.98.0", None, &describe_all),
            golden(GOLDEN_RUN)
        );
        assert_eq!(
            bwrap_args(
                Mode::Install,
                &layout(),
                &host(),
                "1.98.0",
                Some("xterm-256color"),
                &describe_merged
            ),
            golden(GOLDEN_INSTALL)
        );
        assert_eq!(
            bwrap_args(Mode::Run, &layout(), &host(), "1.98.0", None, &|_| None),
            golden(GOLDEN_BARE)
        );
        assert_eq!(scope_args("tagrove-mutants-run-1"), golden(GOLDEN_SCOPE));
    }

    #[test]
    fn the_only_read_write_bind_is_the_scratch_directory() {
        for mode in [Mode::Check, Mode::Run, Mode::Install] {
            let args = args_of(mode);
            assert_eq!(
                binds(&args, "--bind"),
                [(layout().scratch.clone(), SANDBOX.out.to_owned())],
                "{mode:?}"
            );
            assert!(
                !args
                    .iter()
                    .any(|arg| arg == "--bind-try" || arg == "--dev-bind"),
                "{mode:?}"
            );
            for (source, _) in binds(&args, "--ro-bind") {
                assert_ne!(source, host().home, "the real HOME is never bound");
                assert_ne!(source, ROOT, "the repository root is never bound");
                assert!(
                    source != "/" && source != "/home" && source != "/run",
                    "{source}"
                );
            }
        }
    }

    #[test]
    fn namespaces_session_and_capabilities_are_cut_off() {
        for mode in [Mode::Check, Mode::Run, Mode::Install] {
            let args = args_of(mode);
            for flag in [
                "--unshare-all",
                "--die-with-parent",
                "--new-session",
                "--clearenv",
            ] {
                assert!(args.iter().any(|arg| arg == flag), "{mode:?} {flag}");
            }
            let cap = args
                .iter()
                .position(|arg| arg == "--cap-drop")
                .expect("--cap-drop");
            assert_eq!(args[cap + 1], "ALL");
            assert_eq!(
                args.iter().any(|arg| arg == "--share-net"),
                mode == Mode::Install,
                "{mode:?}"
            );
        }
    }

    #[test]
    fn the_environment_points_at_the_sandbox_and_carries_no_session() {
        for mode in [Mode::Check, Mode::Run, Mode::Install] {
            let env = env_of(&args_of(mode));
            assert_eq!(env["HOME"], SANDBOX.home);
            for name in [
                "XDG_DATA_HOME",
                "XDG_CONFIG_HOME",
                "XDG_CACHE_HOME",
                "XDG_RUNTIME_DIR",
            ] {
                assert!(
                    env[name].starts_with(&format!("{}/", SANDBOX.home)),
                    "{name}"
                );
            }
            assert!(env["TMPDIR"].starts_with(&format!("{}/", SANDBOX.out)));
            for name in [
                "DISPLAY",
                "WAYLAND_DISPLAY",
                "DBUS_SESSION_BUS_ADDRESS",
                "SSH_AUTH_SOCK",
            ] {
                assert!(!env.contains_key(name), "{mode:?} {name}");
            }
            assert_eq!(env["RUSTUP_TOOLCHAIN"], "1.98.0");
        }
    }

    #[test]
    fn check_and_run_see_the_tools_read_only_and_stay_offline_install_writes_its_own_cargo_home() {
        let tools = (join(&layout().scratch, "tools"), SANDBOX.tools.to_owned());
        for mode in [Mode::Check, Mode::Run] {
            let args = args_of(mode);
            assert!(binds(&args, "--ro-bind").contains(&tools), "{mode:?}");
            let env = env_of(&args);
            assert_eq!(env["CARGO_NET_OFFLINE"], "true");
            assert_eq!(env["CARGO_HOME"], SANDBOX.cargo);
            assert_eq!(env["NEXTEST_PROFILE"], "mutants");
        }
        let install = args_of(Mode::Install);
        assert!(!binds(&install, "--ro-bind")
            .iter()
            .any(|(_, destination)| destination == SANDBOX.tools));
        assert!(env_of(&install)["CARGO_HOME"].starts_with(&format!("{}/", SANDBOX.out)));
        assert!(
            binds(&install, "--ro-bind")
                .iter()
                .any(|(source, _)| source == "/run/systemd/resolve"),
            "DNS"
        );
        assert!(!binds(&args_of(Mode::Run), "--ro-bind")
            .iter()
            .any(|(source, _)| source.starts_with("/run")));
    }

    #[test]
    fn the_toolchain_and_the_workspace_are_bound_read_only_build_outputs_inside_are_hidden() {
        let args = args_of(Mode::Run);
        let read_only = binds(&args, "--ro-bind");
        assert!(read_only.contains(&(layout().workspace.clone(), SANDBOX.src.to_owned())));
        assert!(read_only.contains(&(host().cargo_home, SANDBOX.cargo.to_owned())));
        assert!(read_only.contains(&(host().rustup_home, SANDBOX.rustup.to_owned())));
        let tmpfs = tmpfs_of(&args);
        assert!(tmpfs.contains(&format!("{}/target", SANDBOX.src)));
        assert!(
            tmpfs.contains(&format!("{}/target-mutants", SANDBOX.src)),
            "the scratch is not copied into itself"
        );
        assert!(
            !tmpfs.contains(&format!("{}/target-e2e", SANDBOX.src)),
            "an absent directory gets no mount"
        );
        assert!(tmpfs.contains(&"/tmp".to_owned()) && tmpfs.contains(&SANDBOX.home.to_owned()));
        assert!(binds(&args, "--symlink").contains(&("usr/bin".to_owned(), "/bin".to_owned())));
    }

    #[test]
    fn a_real_directory_is_bound_read_only_a_plain_file_is_skipped_a_link_is_recreated() {
        let split = |candidate: &str| match candidate {
            "/bin" | "/lib" => Some(Kind::Dir),
            "/lib64" => Some(Kind::Link("usr/lib".to_owned())),
            "/etc/resolv.conf" => Some(Kind::File),
            _ => None,
        };
        let args = bwrap_args(Mode::Install, &layout(), &host(), "1.98.0", None, &split);
        let read_only = binds(&args, "--ro-bind");
        assert!(read_only.contains(&("/bin".to_owned(), "/bin".to_owned())));
        assert!(read_only.contains(&("/lib".to_owned(), "/lib".to_owned())));
        assert!(binds(&args, "--symlink").contains(&("usr/lib".to_owned(), "/lib64".to_owned())));
        assert!(
            !read_only
                .iter()
                .any(|(source, _)| source.starts_with("/run")),
            "a resolv.conf that is a plain file needs no /run"
        );
    }

    #[test]
    fn run_binds_the_repository_inputs_read_only_where_the_copies_look_for_them() {
        let run = bwrap_args(Mode::Run, &layout(), &host(), "1.98.0", None, &describe_all);
        for entry in REPO_INPUTS {
            assert!(
                binds(&run, "--ro-bind").contains(&(
                    format!("{ROOT}/{entry}"),
                    format!("{}/{entry}", SANDBOX.tmp)
                )),
                "{entry}"
            );
        }
        assert_eq!(env_of(&run)["TMPDIR"], SANDBOX.tmp);
        let check = bwrap_args(
            Mode::Check,
            &layout(),
            &host(),
            "1.98.0",
            None,
            &describe_all,
        );
        assert!(!binds(&check, "--ro-bind")
            .iter()
            .any(|(_, destination)| destination.starts_with(&format!("{}/", SANDBOX.tmp))));
    }

    #[test]
    fn without_rustup_there_is_no_rustup_home_and_no_toolchain_override() {
        let args = bwrap_args(Mode::Run, &layout(), &host(), "1.98.0", None, &|_| None);
        let env = env_of(&args);
        assert!(!env.contains_key("RUSTUP_HOME"));
        assert!(!env.contains_key("RUSTUP_TOOLCHAIN"));
        assert!(!env["PATH"].contains(SANDBOX.cargo));
    }

    #[test]
    fn an_unknown_sandbox_mode_is_refused() {
        assert_eq!(
            Mode::from_name("host"),
            Err("unknown sandbox mode host".to_owned())
        );
        for mode in [Mode::Check, Mode::Run, Mode::Install] {
            assert_eq!(Mode::from_name(mode.name()), Ok(mode));
        }
    }

    #[test]
    fn the_systemd_scope_carries_the_memory_task_cpu_and_io_limits_and_survives_an_oom_kill() {
        let args = scope_args("tagrove-mutants-run-1");
        assert_eq!(&args[..2], ["--user", "--scope"]);
        for property in [
            "MemoryMax=16G",
            "MemorySwapMax=0",
            "OOMPolicy=continue",
            "TasksMax=4096",
            "CPUWeight=20",
            "IOWeight=20",
        ] {
            assert!(args.iter().any(|arg| arg == property), "{property}");
        }
        assert_eq!(args.last().map(String::as_str), Some("--"));
    }

    #[test]
    fn the_channel_comes_from_rust_toolchain_toml() {
        assert_eq!(
            toolchain_channel("[toolchain]\nchannel = \"1.98.0\"\n"),
            Ok("1.98.0".to_owned())
        );
        assert_eq!(
            toolchain_channel("[toolchain]\n  channel=\"nightly\"\n"),
            Ok("nightly".to_owned())
        );
        let real = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../rust-toolchain.toml"
        ))
        .expect("read rust-toolchain.toml");
        let channel = toolchain_channel(&real).expect("a channel");
        assert!(
            channel.starts_with(|c: char| c.is_ascii_digit()),
            "{channel}"
        );
        assert_eq!(
            toolchain_channel("[toolchain]\n"),
            Err("rust-toolchain.toml names no channel".to_owned())
        );
    }

    #[test]
    fn host_paths_needs_an_absolute_home_and_honours_cargo_home_and_rustup_home() {
        let env_of = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_owned())
            }
        };
        let error = Err("HOME must be an absolute path".to_owned());
        assert_eq!(host_paths(&env_of(&[])), error);
        assert_eq!(host_paths(&env_of(&[("HOME", "relative")])), error);
        assert_eq!(host_paths(&env_of(&[("HOME", "")])), error);
        assert_eq!(
            host_paths(&env_of(&[("HOME", "/h")])),
            Ok(Host {
                home: "/h".to_owned(),
                cargo_home: "/h/.cargo".to_owned(),
                rustup_home: "/h/.rustup".to_owned(),
            })
        );
        assert_eq!(
            host_paths(&env_of(&[("HOME", "/h/"), ("CARGO_HOME", "")])).map(|host| host.cargo_home),
            Ok("/h/.cargo".to_owned())
        );
        assert_eq!(
            host_paths(&env_of(&[
                ("HOME", "/h"),
                ("CARGO_HOME", "/c"),
                ("RUSTUP_HOME", "/r")
            ])),
            Ok(Host {
                home: "/h".to_owned(),
                cargo_home: "/c".to_owned(),
                rustup_home: "/r".to_owned(),
            })
        );
    }

    #[test]
    fn paths_are_joined_and_resolved_lexically_as_node_did() {
        assert_eq!(join("/h//x/", ".cargo"), "/h/x/.cargo");
        assert_eq!(join("/a/b", "../c"), "/a/c");
        assert_eq!(join("/work/src", "target"), "/work/src/target");
        assert_eq!(
            resolve("/etc", "../run/systemd/resolve/stub-resolv.conf"),
            "/run/systemd/resolve/stub-resolv.conf"
        );
        assert_eq!(resolve("/etc", "/run/x/../y"), "/run/y");
        assert_eq!(resolve("/etc", "../../.."), "/");
        assert_eq!(dirname("/run/systemd/resolve/stub"), "/run/systemd/resolve");
        assert_eq!(dirname("/run"), "/");
    }

    #[test]
    fn a_path_is_described_without_following_links() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let base = directory.path().to_str().expect("utf-8").to_owned();
        std::fs::write(format!("{base}/file"), "").expect("write a file");
        std::os::unix::fs::symlink("file", format!("{base}/link")).expect("link");
        assert_eq!(describe_path(&base), Some(Kind::Dir));
        assert_eq!(describe_path(&format!("{base}/file")), Some(Kind::File));
        assert_eq!(
            describe_path(&format!("{base}/link")),
            Some(Kind::Link("file".to_owned()))
        );
        assert_eq!(describe_path(&format!("{base}/missing")), None);
    }
}
