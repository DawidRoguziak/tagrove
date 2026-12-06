//! Bakes the application identifier into the binary. `cargo xtask gpui:dev` builds the dev
//! profile; `cargo xtask gpui:build:e2e` sets `MEDIATAGGER_GPUI_IDENTIFIER` for the E2E
//! profile and `cargo xtask build:release` for the release profile. The binary checks the
//! baked value against its allowlist at startup (`src/profile.rs`).
//!
//! The release identifiers (`com.example.mediatagger`, and the `appId` of
//! `packaging/flatpak/publisher.json` for the published Flatpak) are accepted only when
//! Cargo builds the `release` profile; any other build fails here (ADR 0059). The rule is
//! `src/identity.rs`, which the crate compiles and tests too.
//!
//! The same value decides whether the E2E control surface is compiled (ADR 0053): the
//! configuration `e2e_profile` is set exactly when the baked identifier is the E2E
//! one, so no build of another profile contains the surface (`src/control.rs`).

#[path = "src/identity.rs"]
mod identity;

use identity::{check_baked, publisher_app_id, Build, DEV_IDENTIFIER, E2E_IDENTIFIER};

const VARIABLE: &str = "MEDIATAGGER_GPUI_IDENTIFIER";
const PUBLISHER_VARIABLE: &str = "MEDIATAGGER_GPUI_PUBLISHER_ID";
const PUBLISHER_JSON: &str = "../../../packaging/flatpak/publisher.json";

fn main() {
    println!("cargo:rerun-if-env-changed={VARIABLE}");
    println!("cargo:rerun-if-changed={PUBLISHER_JSON}");
    println!("cargo:rustc-check-cfg=cfg(e2e_profile)");
    let publisher_json = std::fs::read_to_string(PUBLISHER_JSON)
        .unwrap_or_else(|error| panic!("read {PUBLISHER_JSON}: {error}"));
    let publisher = publisher_app_id(&publisher_json)
        .unwrap_or_else(|| panic!("{PUBLISHER_JSON} names no well-formed appId"));
    let identifier = std::env::var(VARIABLE).unwrap_or_else(|_| DEV_IDENTIFIER.to_owned());
    let build = Build::from_cargo_profile(&std::env::var("PROFILE").unwrap_or_default());
    if let Err(problem) = check_baked(&identifier, &publisher, build) {
        panic!("{problem}");
    }
    println!("cargo:rustc-env={VARIABLE}={identifier}");
    println!("cargo:rustc-env={PUBLISHER_VARIABLE}={publisher}");
    if identifier == E2E_IDENTIFIER {
        println!("cargo:rustc-cfg=e2e_profile");
    }
}
