//! The memory the machine has available, read once at start for the animations'
//! budgets (ADR 0068, `media_tagger_client::animation::AnimationMemory`).
//!
//! `MemAvailable` of `/proc/meminfo`, and, when the process runs in a cgroup v2 with
//! a memory limit (a container, a Flatpak with one), what the limit leaves
//! (`memory.max - memory.current`): the smaller of the two. Read with `std::fs`
//! only; a file that is missing or does not parse leaves the memory unknown, and the
//! budgets of E20 hold. `MEDIATAGGER_ANIMATION_MEMORY_MIB` replaces the pool for an
//! experiment.

use std::sync::OnceLock;

use media_tagger_client::animation::AnimationMemory;

/// The variable that replaces the pool, in MiB.
pub const OVERRIDE_VARIABLE: &str = "MEDIATAGGER_ANIMATION_MEMORY_MIB";

static MEMORY: OnceLock<AnimationMemory> = OnceLock::new();

/// `MemAvailable` of a `/proc/meminfo`, in bytes.
pub fn mem_available(meminfo: &str) -> Option<u64> {
    let line = meminfo
        .lines()
        .find(|line| line.starts_with("MemAvailable:"))?;
    let mut fields = line.split_whitespace().skip(1);
    let value: u64 = fields.next()?.parse().ok()?;
    match fields.next() {
        Some("kB") | None => value.checked_mul(1024),
        Some(_) => None,
    }
}

/// The path of the process's cgroup v2 from `/proc/self/cgroup` (its `0::` line).
pub fn cgroup_path(cgroup: &str) -> Option<&str> {
    cgroup.lines().find_map(|line| line.strip_prefix("0::"))
}

/// What a cgroup's limit leaves: `memory.max` less `memory.current`. `None` for no
/// limit (`max`) or a value that does not parse.
pub fn cgroup_room(max: &str, current: &str) -> Option<u64> {
    let max: u64 = max.trim().parse().ok()?;
    let current: u64 = current.trim().parse().ok()?;
    Some(max.saturating_sub(current))
}

/// The memory available to the process now: the smaller of what the system and its
/// cgroup leave, `None` when neither is known.
pub fn available() -> Option<u64> {
    let system = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|meminfo| mem_available(&meminfo));
    let cgroup = std::fs::read_to_string("/proc/self/cgroup")
        .ok()
        .and_then(|cgroup| {
            let path = cgroup_path(&cgroup)?.trim_start_matches('/').to_owned();
            let dir = std::path::Path::new("/sys/fs/cgroup").join(path);
            let max = std::fs::read_to_string(dir.join("memory.max")).ok()?;
            let current = std::fs::read_to_string(dir.join("memory.current")).ok()?;
            cgroup_room(&max, &current)
        });
    match (system, cgroup) {
        (Some(system), Some(cgroup)) => Some(system.min(cgroup)),
        (system, cgroup) => system.or(cgroup),
    }
}

/// The override of the pool, when the variable holds a number of MiB.
pub fn override_mib(value: Option<&str>) -> Option<u64> {
    value?.trim().parse().ok()
}

/// Reads the machine's memory once, keeps the budgets for every [`animation_memory`]
/// after it and says them on stderr. Called by the start of the application.
pub fn configure() -> AnimationMemory {
    *MEMORY.get_or_init(|| {
        let available = available();
        let variable = std::env::var(OVERRIDE_VARIABLE).ok();
        let override_mib = override_mib(variable.as_deref());
        let memory = AnimationMemory::from_available(available, override_mib);
        let mib = |bytes: usize| bytes / (1024 * 1024);
        eprintln!(
            "animations: available {}, pool {} MiB{}: frames {} MiB, tile decoders {} MiB",
            available.map_or("unknown".to_owned(), |bytes| format!(
                "{} MiB",
                bytes / (1024 * 1024)
            )),
            mib(memory.pool()),
            if override_mib.is_some() {
                format!(" (from {OVERRIDE_VARIABLE})")
            } else {
                String::new()
            },
            mib(memory.frames),
            mib(memory.tile_decoders),
        );
        memory
    })
}

/// The budgets [`configure`] took, or those of E20 before it ran (a test).
pub fn animation_memory() -> AnimationMemory {
    MEMORY.get().copied().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mem_available_is_read_in_kilobytes() {
        let meminfo =
            "MemTotal:       16314880 kB\nMemFree:  1000 kB\nMemAvailable:   10485760 kB\n";
        assert_eq!(mem_available(meminfo), Some(10 * 1024 * 1024 * 1024));
        assert_eq!(mem_available("MemTotal: 1 kB\n"), None);
        assert_eq!(mem_available("MemAvailable: lots kB\n"), None);
    }

    #[test]
    fn a_cgroup_limit_leaves_its_max_less_what_is_used() {
        assert_eq!(
            cgroup_path("12:cpu:/x\n0::/user.slice/app.scope\n"),
            Some("/user.slice/app.scope")
        );
        assert_eq!(cgroup_path("12:memory:/x\n"), None, "cgroup v1");
        assert_eq!(cgroup_room("2147483648\n", "1073741824\n"), Some(1 << 30));
        assert_eq!(cgroup_room("max\n", "5\n"), None, "no limit");
        assert_eq!(cgroup_room("10", "20"), Some(0));
    }

    #[test]
    fn an_override_is_a_number_of_mib() {
        assert_eq!(override_mib(Some(" 2048 ")), Some(2048));
        assert_eq!(override_mib(Some("much")), None);
        assert_eq!(override_mib(None), None);
    }

    #[test]
    fn before_the_start_the_budgets_of_e20_hold() {
        if MEMORY.get().is_none() {
            assert_eq!(animation_memory(), AnimationMemory::FLOOR);
        }
    }
}
