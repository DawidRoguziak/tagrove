//! The diff that `cargo xtask mutants` mutates without `--all`: the Rust sources of the
//! selected crates against merge-base(<base>, HEAD) (the branch's commits, staged and unstaged
//! work) plus untracked new files, with paths relative to `src-gpui` as cargo-mutants' `--dir`
//! expects. `--file` and `--re` do not narrow it; cargo-mutants filters them.

use std::path::Path;

use super::{options::package_of, Layout, SANDBOX};
use crate::process;

/// The written diff: its base commit, whether it holds anything, and its path in the sandbox.
#[derive(Debug, PartialEq, Eq)]
pub struct Diff {
    pub base: String,
    pub empty: bool,
    pub file: String,
}

/// `git <args>` in the root; a failure (other than `git diff` exiting 1) is an error with git's
/// message.
fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = process::command(root, "git")
        .args(args)
        .output()
        .map_err(|error| format!("git {}: {error}", args.join(" ")))?;
    let code = output.status.code();
    if code != Some(0) && !(args[0] == "diff" && code == Some(1)) {
        return Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Writes `<scratch>/run-input/diff.patch` for `crates` against merge-base(`base`, HEAD).
pub fn write_diff(layout: &Layout, base: &str, crates: &[&str]) -> Result<Diff, String> {
    let root = Path::new(&layout.root);
    let merge_base = git(root, &["merge-base", base, "HEAD"])?.trim().to_owned();
    let roots: Vec<String> = crates
        .iter()
        .map(|name| format!("src-gpui/crates/{}/src", package_of(name)))
        .collect();
    let roots: Vec<&str> = roots.iter().map(String::as_str).collect();

    let mut args = vec!["diff", "--relative=src-gpui", &merge_base, "--"];
    args.extend(&roots);
    let mut diff = git(root, &args)?;

    let mut args = vec!["ls-files", "--others", "--exclude-standard", "--"];
    args.extend(&roots);
    let untracked = git(root, &args)?;
    for file in untracked.split('\n').filter(|file| file.ends_with(".rs")) {
        let relative = file.strip_prefix("src-gpui/").unwrap_or(file);
        // Exit 1 is the normal answer of a diff with changes; the output is all that counts.
        if let Ok(output) = process::command(Path::new(&layout.workspace), "git")
            .args(["diff", "--no-index", "--", "/dev/null", relative])
            .output()
        {
            diff.push_str(&String::from_utf8_lossy(&output.stdout));
        }
    }

    let dir = Path::new(&layout.scratch).join("run-input");
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    let path = dir.join("diff.patch");
    std::fs::write(&path, &diff)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(Diff {
        base: merge_base,
        empty: diff.trim().is_empty(),
        file: format!("{}/run-input/diff.patch", SANDBOX.out),
    })
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    fn git_in(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .status()
            .expect("run git");
        assert!(status.success(), "git {args:?}");
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("create the parent");
        std::fs::write(path, text).expect("write");
    }

    /// A repository with a core and a client source on `main`, then a branch that changes the
    /// client, stages a core file and leaves a new client file untracked.
    #[test]
    fn the_diff_holds_the_branch_the_work_tree_and_untracked_files_relative_to_src_gpui() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        let core = root.join("src-gpui/crates/media_tagger_core/src");
        let client = root.join("src-gpui/crates/media_tagger_client/src");
        write(&core.join("lib.rs"), "pub fn a() {}\n");
        write(&client.join("lib.rs"), "pub fn b() {}\n");
        write(&root.join("README.md"), "x\n");
        git_in(root, &["init", "-q", "-b", "main"]);
        git_in(root, &["add", "."]);
        git_in(root, &["commit", "-q", "-m", "base"]);
        git_in(root, &["checkout", "-q", "-b", "work"]);
        write(&client.join("lib.rs"), "pub fn b() { let _ = 1; }\n");
        git_in(root, &["commit", "-q", "-am", "client"]);
        write(&core.join("lib.rs"), "pub fn a() { let _ = 2; }\n");
        write(&client.join("new.rs"), "pub fn c() {}\n");
        write(&client.join("notes.txt"), "not rust\n");
        write(&root.join("README.md"), "y\n");

        let layout = Layout::of(root.to_str().expect("utf-8"));
        let diff = write_diff(&layout, "main", &["core", "client"]).expect("the diff");
        assert!(!diff.empty);
        assert_eq!(diff.file, "/work/out/run-input/diff.patch");
        assert_eq!(diff.base.len(), 40, "{}", diff.base);
        let text =
            std::fs::read_to_string(root.join("src-gpui/target-mutants/run-input/diff.patch"))
                .expect("read the diff");
        assert!(
            text.contains("a/crates/media_tagger_core/src/lib.rs"),
            "{text}"
        );
        assert!(
            text.contains("b/crates/media_tagger_client/src/lib.rs"),
            "{text}"
        );
        assert!(
            text.contains("b/crates/media_tagger_client/src/new.rs"),
            "{text}"
        );
        assert!(
            !text.contains("notes.txt") && !text.contains("README"),
            "{text}"
        );

        let only_core = write_diff(&layout, "main", &["core"]).expect("the diff");
        let text =
            std::fs::read_to_string(root.join("src-gpui/target-mutants/run-input/diff.patch"))
                .expect("read the diff");
        assert!(!only_core.empty);
        assert!(!text.contains("media_tagger_client"), "{text}");

        git_in(root, &["checkout", "-q", "--", "."]);
        std::fs::remove_file(client.join("new.rs")).expect("remove");
        let unchanged = write_diff(&layout, "work", &["core", "client"]).expect("the diff");
        assert!(unchanged.empty);

        let error = write_diff(&layout, "no-such-branch", &["core"]).expect_err("no base");
        assert!(
            error.starts_with("git merge-base no-such-branch HEAD: "),
            "{error}"
        );
    }
}
