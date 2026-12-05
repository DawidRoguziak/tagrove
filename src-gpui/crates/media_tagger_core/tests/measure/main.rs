//! The core's measurements: every test is ignored and prints what it measured. Built
//! only with the feature `measure`:
//!
//! ```sh
//! cargo test --manifest-path src-gpui/Cargo.toml --locked --release -p media_tagger_core \
//!   --features measure --test measure <filter> -- --ignored --nocapture --test-threads=1
//! ```

mod grid_baseline;
mod meta_tag_search;
mod metadata_scale;
mod tag_save_benchmark;
