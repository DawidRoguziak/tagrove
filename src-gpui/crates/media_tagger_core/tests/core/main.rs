//! The core's integration checks in one test binary (one link instead of one per
//! file). The measurements are in `tests/measure/` behind the feature `measure`.

mod architecture_boundaries;
mod backend_e2e;
mod backend_integration;
mod backend_runtime;
mod support;
mod tag_transfer;
mod tag_vocabulary;
mod thumbnail_bulk;
mod thumbnail_clear;
