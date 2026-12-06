"""Exercise scope collection against disposable Git repositories."""

from pathlib import Path
import subprocess
import tempfile
import unittest

from collect_scope import (GPUI_LENS_PATHS, HOT_PATHS, RUST_LENS_PATHS, TOOLING_LENS_PATHS, ScopeError,
                           collect, glob_regex, load_rules)

RULE = """---
paths:
  - "src-gpui/crates/media_tagger_core/src/db/**"
  - "src-gpui/crates/media_tagger_client/src/library/**"
---

# Database

Read `docs/subsystems/database.md`.
"""


class ScopeTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.email", "synthetic@example.invalid")
        self.git("config", "user.name", "Synthetic fixture")
        self.write(".claude/rules/database.md", RULE)
        self.write("src-gpui/crates/media_tagger_core/src/db/query.rs", "fn query() {}\n")
        self.write("docs/readme.md", "# Synthetic\n")
        self.git("add", ".")
        self.git("commit", "-qm", "fixture")

    def git(self, *args):
        return subprocess.run(["git", "-C", str(self.root), *args], check=True,
                              capture_output=True, text=True).stdout

    def write(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def commit(self, message):
        self.git("add", "-A")
        self.git("commit", "-qm", message)

    def paths(self, scope):
        return {f["path"]: f for f in scope["files"]}

    def test_glob_regex(self):
        self.assertTrue(glob_regex("src-gpui/crates/*/src/library/**").match("src-gpui/crates/c/src/library/a/b.rs"))
        self.assertTrue(glob_regex("src-gpui/**/*worker*").match("src-gpui/x/search_worker.rs"))
        self.assertTrue(glob_regex("src-gpui/**/*worker*").match("src-gpui/worker.rs"))
        self.assertTrue(glob_regex("src-gpui/Cargo*.toml").match("src-gpui/Cargo.toml"))
        self.assertFalse(glob_regex("src-gpui/Cargo*.toml").match("src-gpui/crates/Cargo.toml"))
        self.assertFalse(glob_regex("src-gpui/*.rs").match("src-gpui/a/b.rs"))

    def test_empty_on_clean_main(self):
        scope = collect(self.root)
        self.assertTrue(scope["empty"])
        self.assertEqual(scope["base"], scope["head"])
        self.assertEqual(scope["suggested_lenses"], [])

    def test_branch_includes_committed_and_uncommitted_work(self):
        base = self.git("rev-parse", "HEAD").strip()
        self.git("checkout", "-qb", "feature")
        self.write("src-gpui/crates/media_tagger_core/src/db/query.rs", "fn query() { let _ = 1; }\n")
        self.commit("change query")
        self.write("src-gpui/crates/media_tagger_client/src/library/cache.rs", "pub const CACHE: u8 = 1;\n")  # untracked
        self.write("docs/readme.md", "# Changed\n")  # unstaged
        scope = collect(self.root)
        files = self.paths(scope)
        self.assertEqual(scope["base"], base)
        self.assertEqual(set(files), {"src-gpui/crates/media_tagger_core/src/db/query.rs", "src-gpui/crates/media_tagger_client/src/library/cache.rs", "docs/readme.md"})
        self.assertEqual(files["src-gpui/crates/media_tagger_client/src/library/cache.rs"]["status"], "A?")
        self.assertEqual(files["src-gpui/crates/media_tagger_core/src/db/query.rs"]["category"], "rust")
        self.assertTrue(files["src-gpui/crates/media_tagger_client/src/library/cache.rs"]["hot_path"])
        self.assertTrue(files["src-gpui/crates/media_tagger_core/src/db/query.rs"]["hot_path"])
        self.assertEqual([c["subject"] for c in scope["commits"]], ["change query"])
        self.assertEqual(scope["docs"], ["docs/subsystems/database.md"])
        self.assertEqual(scope["suggested_lenses"],
                         ["review-conventions", "review-rust", "review-gpui", "review-performance"])

    def test_the_interface_gets_the_gpui_lens_and_no_rust_lens(self):
        self.git("checkout", "-qb", "feature")
        self.write("src-gpui/crates/media_tagger_gpui/src/main.rs", "fn main() {}\n")
        self.write("src-gpui/crates/media_tagger_client/tests/query.rs", "#[test]\nfn t() {}\n")
        scope = collect(self.root)
        files = self.paths(scope)
        self.assertEqual(files["src-gpui/crates/media_tagger_gpui/src/main.rs"]["category"], "rust")
        self.assertEqual(files["src-gpui/crates/media_tagger_client/tests/query.rs"]["category"], "tests")
        self.assertEqual(scope["suggested_lenses"], ["review-conventions", "review-gpui"])

    def test_the_core_gets_the_rust_lens_and_no_gpui_lens(self):
        self.git("checkout", "-qb", "feature")
        self.write("src-gpui/crates/media_tagger_core/src/usecases/assets.rs", "pub fn f() {}\n")
        self.assertEqual(collect(self.root)["suggested_lenses"], ["review-conventions", "review-rust"])

    def test_the_port_adapter_and_video_get_both_rust_lenses(self):
        for path in ("src-gpui/crates/media_tagger_client/src/backend/core_backend.rs",
                     "src-gpui/crates/media_tagger_gpui/src/video/player.rs",
                     "src-gpui/crates/media_tagger_gpui/src/boot.rs"):
            with self.subTest(path=path):
                self.git("checkout", "-q", "main")
                self.git("checkout", "-qB", "feature")
                self.write(path, "pub fn f() {}\n")
                self.assertEqual(collect(self.root)["suggested_lenses"],
                                 ["review-conventions", "review-rust", "review-gpui"])
                (self.root / path).unlink()

    def test_scripts_and_packaging_get_the_tooling_lens(self):
        self.git("checkout", "-qb", "feature")
        self.write("scripts/lock-sources.py", "x\n" * 60)
        self.write("packaging/flatpak/generate.py", "x\n")
        self.assertEqual(collect(self.root)["suggested_lenses"], ["review-conventions", "review-tooling"])

    def test_a_lockfile_alone_gets_only_conventions(self):
        self.git("checkout", "-qb", "feature")
        self.write("src-gpui/Cargo.lock", "x\n")
        self.assertEqual(collect(self.root)["suggested_lenses"], ["review-conventions"])

    def test_gpui_gallery_grid_and_thumbnails_are_hot_paths(self):
        self.git("checkout", "-qb", "feature")
        hot = [
            "src-gpui/crates/media_tagger_client/src/gallery.rs",
            "src-gpui/crates/media_tagger_client/src/gallery/virtual_grid.rs",
            "src-gpui/crates/media_tagger_client/src/gallery/picture_cache.rs",
            "src-gpui/crates/media_tagger_client/src/thumbs.rs",
            "src-gpui/crates/media_tagger_gpui/src/thumbs.rs",
            "src-gpui/crates/media_tagger_gpui/src/views/gallery.rs",
            "src-gpui/crates/media_tagger_gpui/src/views/gallery/grid.rs",
            "src-gpui/crates/media_tagger_gpui/src/media/reduce.rs",
            "src-gpui/crates/media_tagger_gpui/src/animations.rs",
            "src-gpui/crates/media_tagger_client/src/animation/schedule.rs",
        ]
        cold = [
            "src-gpui/crates/media_tagger_client/src/prefs.rs",
            "src-gpui/crates/media_tagger_gpui/src/views/settings.rs",
            "src-gpui/crates/media_tagger_gpui/src/ui/button.rs",
        ]
        for path in hot + cold:
            self.write(path, "pub fn f() {}\n")
        scope = collect(self.root)
        files = self.paths(scope)
        for path in hot:
            self.assertTrue(files[path]["hot_path"], path)
        for path in cold:
            self.assertFalse(files[path]["hot_path"], path)
        self.assertEqual(scope["suggested_lenses"],
                         ["review-conventions", "review-gpui", "review-performance"])

    def test_a_gpui_change_off_the_hot_paths_gets_no_performance_lens(self):
        self.git("checkout", "-qb", "feature")
        self.write("src-gpui/crates/media_tagger_gpui/src/views/settings.rs", "pub fn f() {}\n")
        scope = collect(self.root)
        self.assertFalse(self.paths(scope)["src-gpui/crates/media_tagger_gpui/src/views/settings.rs"]["hot_path"])
        self.assertNotIn("review-performance", scope["suggested_lenses"])

    def test_categories_follow_the_gpui_layout(self):
        self.git("checkout", "-qb", "feature")
        for path in ("src-gpui/Cargo.lock", "src-gpui/crates/media_tagger_client/locales/pl.json",
                     "src-gpui/xtask/src/e2e/specs/smoke.rs", "src-gpui/xtask/src/tasks.rs",
                     "src-gpui/crates/media_tagger_core/tests/core/backend_e2e.rs"):
            self.write(path, "x\n")
        files = self.paths(collect(self.root))
        self.assertEqual(files["src-gpui/Cargo.lock"]["category"], "lockfile")
        self.assertEqual(files["src-gpui/crates/media_tagger_client/locales/pl.json"]["category"], "locales")
        self.assertEqual(files["src-gpui/xtask/src/e2e/specs/smoke.rs"]["category"], "tooling")
        self.assertEqual(files["src-gpui/xtask/src/tasks.rs"]["category"], "tooling")
        self.assertEqual(files["src-gpui/crates/media_tagger_core/tests/core/backend_e2e.rs"]["category"], "tests")

    def test_a_driver_change_gets_the_tooling_lens_and_no_frontend_lens(self):
        self.git("checkout", "-qb", "feature")
        self.write("src-gpui/xtask/src/e2e/specs/smoke.rs", "x\n" * 60)
        lenses = collect(self.root)["suggested_lenses"]
        self.assertEqual(lenses, ["review-conventions", "review-tooling"])

    def test_rename_and_delete(self):
        self.git("checkout", "-qb", "feature")
        self.git("mv", "src-gpui/crates/media_tagger_core/src/db/query.rs", "src-gpui/crates/media_tagger_core/src/db/queries.rs")
        self.git("rm", "-q", "docs/readme.md")
        files = self.paths(collect(self.root))
        self.assertEqual(files["src-gpui/crates/media_tagger_core/src/db/queries.rs"]["status"], "R")
        self.assertEqual(files["src-gpui/crates/media_tagger_core/src/db/queries.rs"]["old_path"], "src-gpui/crates/media_tagger_core/src/db/query.rs")
        self.assertEqual(files["docs/readme.md"]["status"], "D")

    def test_small_docs_change_is_solo(self):
        self.write("docs/readme.md", "# Synthetic\n\nOne more line.\n")
        scope = collect(self.root)
        self.assertFalse(scope["empty"])
        self.assertEqual(scope["suggested_lenses"], [])

    def test_large_docs_change_skips_performance(self):
        self.write("docs/plan.md", "line\n" * 400)
        self.assertEqual(collect(self.root)["suggested_lenses"], ["review-conventions"])

    def test_range_staged_and_path_filter(self):
        first = self.git("rev-parse", "HEAD").strip()
        self.write("src-gpui/crates/media_tagger_client/src/library/cache.rs", "pub const CACHE: u8 = 1;\n")
        self.commit("add cache")
        self.write("src-gpui/crates/media_tagger_core/src/db/query.rs", "fn query() { let _ = 2; }\n")
        self.git("add", "src-gpui/crates/media_tagger_core/src/db/query.rs")
        self.write("docs/readme.md", "# Unstaged\n")

        ranged = collect(self.root, [f"{first}..HEAD"])
        self.assertEqual(ranged["mode"], "range")
        self.assertEqual(set(self.paths(ranged)), {"src-gpui/crates/media_tagger_client/src/library/cache.rs"})

        staged = collect(self.root, staged=True)
        self.assertEqual(set(self.paths(staged)), {"src-gpui/crates/media_tagger_core/src/db/query.rs"})

        filtered = collect(self.root, ["src-gpui/crates/media_tagger_core"], base=first)
        self.assertEqual(set(self.paths(filtered)), {"src-gpui/crates/media_tagger_core/src/db/query.rs"})
        self.assertIn("-- src-gpui/crates/media_tagger_core", filtered["diff_command"])

    def test_bare_revision_is_base(self):
        first = self.git("rev-parse", "HEAD").strip()
        self.write("src-gpui/crates/media_tagger_client/src/library/cache.rs", "pub const CACHE: u8 = 1;\n")
        self.commit("add cache")
        scope = collect(self.root, ["HEAD~1"])
        self.assertEqual(scope["base"], first)
        self.assertEqual(scope["path_filter"], [])
        self.assertEqual(set(self.paths(scope)), {"src-gpui/crates/media_tagger_client/src/library/cache.rs"})

    def test_rejects_bad_input(self):
        with self.assertRaises(ScopeError):
            collect(self.root, ["nope..HEAD"])
        with self.assertRaises(ScopeError):
            collect(self.root, ["/etc"])
        with self.assertRaises(ScopeError):
            collect(self.root, base="does-not-exist")


REPO = Path(__file__).resolve().parents[4]


class RepositoryPatternTests(unittest.TestCase):
    """Every pattern names files that exist, so a move cannot silently empty it."""

    @classmethod
    def setUpClass(cls):
        out = subprocess.run(["git", "-C", str(REPO), "ls-files", "-co", "--exclude-standard"],
                             check=True, capture_output=True, text=True).stdout
        cls.files = out.splitlines()

    def assert_matches(self, pattern, owner):
        regex = glob_regex(pattern)
        self.assertTrue(any(regex.match(path) for path in self.files),
                        f"{owner}: {pattern!r} matches no file in the repository")

    def test_every_hot_path_matches_a_file(self):
        for pattern in HOT_PATHS:
            self.assert_matches(pattern, "HOT_PATHS")

    def test_every_lens_path_matches_a_file(self):
        for owner, patterns in (("RUST_LENS_PATHS", RUST_LENS_PATHS), ("GPUI_LENS_PATHS", GPUI_LENS_PATHS),
                                ("TOOLING_LENS_PATHS", TOOLING_LENS_PATHS)):
            for pattern in patterns:
                self.assert_matches(pattern, owner)

    def test_every_rule_glob_matches_a_file(self):
        rules = load_rules(REPO)
        self.assertTrue(rules, "no path-scoped rules found")
        for rule in rules:
            for pattern in rule["globs"]:
                self.assert_matches(pattern, rule["rule"])


if __name__ == "__main__":
    unittest.main()
