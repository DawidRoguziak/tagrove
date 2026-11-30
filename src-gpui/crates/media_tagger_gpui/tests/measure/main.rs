//! Measurements of the adapter: every test is ignored and prints what it measured.
//! Built only with the feature `measure`; run one at a time, in release mode, e.g.
//!
//! ```sh
//! TMPDIR=/var/tmp cargo test --manifest-path src-gpui/Cargo.toml --locked --release \
//!   -p media_tagger_gpui --features measure --test measure million -- --ignored --nocapture
//! ```
//!
//! `million` installs this binary's global allocator (a counter of the bytes Rust code
//! holds); it only observes, so the other measurements run under it unchanged.
//! `large_picture_memory` stays a target of its own: its allocator refuses blocks over
//! 4 GiB and its checks run by default.

mod animation_measure;
mod million;
mod video_mpv;
