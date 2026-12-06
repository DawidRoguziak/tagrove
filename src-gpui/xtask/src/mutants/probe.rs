//! The sandbox probe of `mutants:sandbox-check` (ADR 0073): a sh script run inside the sandbox
//! with the real paths it must not see passed in. Every line it prints is `ok <name>` or
//! `FAIL <name>`. The script is the former `scripts/mutants.mjs` `PROBE` byte for byte; never
//! weaken a check.

/// The checks of [`PROBE`], in the order it reports them.
pub const PROBE_CHECKS: [&str; 19] = [
    "repo-hidden",
    "home-hidden",
    "profiles-hidden",
    "run-hidden",
    "workspace-read-only",
    "usr-read-only",
    "etc-read-only",
    "toolchain-read-only",
    "tools-read-only",
    "no-network",
    "own-pid-namespace",
    "no-session-bus",
    "no-display",
    "sandbox-home",
    "scratch-writable",
    "tmp-writable",
    "home-writable",
    "cargo-runs",
    "nextest-runs",
];

/// Run as `/usr/bin/env PROBE_REPO=<root> PROBE_HOME=<host HOME> /bin/sh -c PROBE`.
pub const PROBE: &str = r#"
check() { if eval "$2" >/dev/null 2>&1; then echo "ok $1"; else echo "FAIL $1"; fi; }
cannot_write() { ! ( : > "$1/.tagrove-probe" ) 2>/dev/null; }
can_write() { ( : > "$1/.tagrove-probe" ) && rm -f "$1/.tagrove-probe"; }
check repo-hidden '[ ! -e "$PROBE_REPO" ]'
check home-hidden '[ ! -e "$PROBE_HOME" ] && [ ! -e /home ]'
check profiles-hidden '[ ! -e "$PROBE_HOME/.local/share" ] && [ -z "$(ls -A "$XDG_DATA_HOME" 2>/dev/null)" ]'
check run-hidden '[ ! -e /run ] && [ ! -e /var ]'
check workspace-read-only 'cannot_write /work/src && cannot_write /work/src/crates'
check usr-read-only 'cannot_write /usr && cannot_write /usr/bin'
check etc-read-only 'cannot_write /etc'
check toolchain-read-only '{ [ ! -d /work/cargo ] || cannot_write /work/cargo; } && { [ ! -d /work/rustup ] || cannot_write /work/rustup; }'
check tools-read-only 'cannot_write /work/out/tools'
check no-network '[ "$(grep -c : /proc/net/dev)" = 1 ] && grep -q "lo:" /proc/net/dev'
check own-pid-namespace '[ "$(cat /proc/1/comm)" = bwrap ]'
check no-session-bus '[ -z "$DBUS_SESSION_BUS_ADDRESS" ] && [ -z "$SSH_AUTH_SOCK" ]'
check no-display '[ -z "$DISPLAY" ] && [ -z "$WAYLAND_DISPLAY" ] && [ ! -e /tmp/.X11-unix ]'
check sandbox-home '[ "$HOME" = /work/home ]'
check scratch-writable 'can_write /work/out && can_write "$TMPDIR"'
check tmp-writable 'can_write /tmp'
check home-writable 'can_write "$HOME"'
check cargo-runs 'cargo --version'
check nextest-runs 'cargo nextest --version'
"#;

/// The names of [`PROBE_CHECKS`] that did not report `ok`, in their order; a missing line is a
/// failure.
pub fn probe_failures(output: &str) -> Vec<&'static str> {
    let ok: Vec<&str> = output
        .split('\n')
        .filter_map(|line| line.strip_prefix("ok "))
        .map(str::trim)
        .collect();
    PROBE_CHECKS
        .into_iter()
        .filter(|name| !ok.contains(name))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probe_reports_every_check_and_a_missing_line_counts_as_a_failure() {
        for name in PROBE_CHECKS {
            assert!(PROBE.contains(&format!("check {name} ")), "{name}");
        }
        let all = PROBE_CHECKS
            .iter()
            .map(|name| format!("ok {name}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(probe_failures(&all).is_empty());
        assert_eq!(
            probe_failures(&all.replace("ok repo-hidden", "FAIL repo-hidden")),
            ["repo-hidden"]
        );
        assert_eq!(
            probe_failures(&all.replace("ok no-network\n", "")),
            ["no-network"]
        );
        assert_eq!(probe_failures(""), PROBE_CHECKS);
    }

    #[test]
    fn the_probe_defines_its_helpers_before_the_checks_and_has_one_check_per_name() {
        let lines: Vec<&str> = PROBE.lines().filter(|line| !line.is_empty()).collect();
        assert!(
            lines[0].starts_with("check() { if eval \"$2\""),
            "{}",
            lines[0]
        );
        assert!(lines[1].starts_with("cannot_write() "));
        assert!(lines[2].starts_with("can_write() "));
        let names: Vec<&str> = lines[3..]
            .iter()
            .map(|line| line.split(' ').nth(1).unwrap_or(""))
            .collect();
        assert_eq!(names, PROBE_CHECKS);
    }
}
