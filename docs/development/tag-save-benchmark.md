# Tag-save benchmark

Measured 2026-10-03 with [tag_save_benchmark.rs](../../src-gpui/crates/media_tagger_core/tests/measure/tag_save_benchmark.rs).
The baseline is `d634c2efad4801747833307dde3f5dc32cb67ae1`; the second run uses the
uncommitted tag-save changes over that revision. Both runs used the same benchmark
source, SHA-256 `affba36e0e7d4cb37458b2b3639995a567bdbc831d885db2c55ece3e8e7f0b36`.
The archived baseline had only that Rust test added. At the time the benchmark was a
test of the Tauri workspace (`src-tauri/`, before the cutover in epic E22); both test
builds embedded the same generated frontend assets, and neither started an interface.

The baseline and current measurements ran sequentially, in that order, after the
full verification suite finished. No other repository tests or builds were launched
during timing. These are single diagnostic runs without fixed CPU frequency,
release optimization or timing assertions; small differences are not precise ratios.

## Environment and method

| Property | Value |
| --- | --- |
| Host | x86-64 desktop, 8 cores / 16 threads |
| System | Arch-based Linux, 7.x kernel |
| Rust | rustc 1.98.0, 88d9e12ae, 2026-08-18 |
| Cargo profile | Default `test`, unoptimized with debug information, identical target directory |
| SQLite binding | rusqlite 0.32.1, bundled libsqlite3-sys 0.30.1, identical Cargo.lock |
| Database | A fresh file-backed WAL database for each scenario, `synchronous=NORMAL` |
| Storage | Temporary databases under `/tmp`, a tmpfs on this host |
| Samples | Twelve calls per operation, fixture construction excluded |

Each row crosses 1,000/10,000/50,000 vocabulary names with 1/15/30 initial tags per
target asset and 1/4/16 background assignments per name. The mean is the elapsed
microseconds divided by twelve, truncated to an integer. Single replacements
alternate the original list and an equally sized replacement. Bulk calls target
ten assets. Bulk additions use an existing vocabulary name on each call and grow
the target tag sets. Background assets retain every vocabulary name throughout.

The [CSV](tag-save-benchmark.csv) includes all 27 cases per version for each date.
Filter `measured_on=2026-10-03` for this run. The table below selects 30 initial tags
per target and sixteen background assignments per vocabulary name.

| Vocabulary | Operation | Before, ms | After, ms |
| --- | --- | ---: | ---: |
| 1,000 | Single no-op | 8.122 | 0.565 |
| 1,000 | Single replacement | 8.768 | 1.295 |
| 1,000 | Bulk no-op, ten assets | 68.135 | 5.815 |
| 1,000 | Bulk existing-name addition, ten assets | 87.834 | 14.603 |
| 10,000 | Single no-op | 76.450 | 0.566 |
| 10,000 | Single replacement | 77.409 | 1.334 |
| 10,000 | Bulk no-op, ten assets | 629.106 | 5.916 |
| 10,000 | Bulk existing-name addition, ten assets | 751.455 | 15.131 |
| 50,000 | Single no-op | 387.295 | 0.566 |
| 50,000 | Single replacement | 388.703 | 1.314 |
| 50,000 | Bulk no-op, ten assets | 3167.515 | 5.824 |
| 50,000 | Bulk existing-name addition, ten assets | 3745.505 | 15.235 |

The optimized measurements no longer show the baseline's growth with vocabulary
and background-assignment size. Cost still increases with the target tag count.
This benchmark measures backend mutation helpers. It does not measure desktop
interaction latency, worker transfer time, disk-backed production storage, or
long-session behavior.

## Reproduction

The benchmark is an ignored test of the core. Run it alone, with no other build or test
on the host:

```sh
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_core \
  --features measure --test measure tag_save_benchmark -- --ignored --nocapture
```

The log must report one passed diagnostic test and contain 27 numeric CSV rows. Keep
raw logs locally.

To compare two revisions, run the same benchmark source in a `git archive` export of
each revision, one after the other, with the same Cargo profile and host conditions.
The 2026-10-03 baseline predates the cutover, so its export builds the Tauri workspace;
the commands used for it are in the Git history of this page. No worktree, schema
migration, or benchmark-only production code is needed.

## Verification and historical samples

The separate 2026-10-03 verification (in the Git history of `testing.md`, section "Tag-save verification on 2026-10-03")
passed the full `bun run test:all` command of that time with tag-editor E2E enabled.
That desktop scenario, removed with the Tauri application, verified zero
vocabulary-page requests for unchanged names and one page for changed names in its
small initialized dictionary, plus persistence after an interface reload. These
checks established behavior rather than latency.

Rows dated 2026-09-17 in the CSV retain the earlier measurements. That run used the
same baseline and unoptimized test profile, but verification processes overlapped
parts of the measurements and its complete environment metadata was not recorded.
Those historical rows are not evidence of the new full-suite verification.
