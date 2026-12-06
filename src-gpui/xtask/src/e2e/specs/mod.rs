//! The specs of the session test (port of `e2e/gpui/specs/`, plan tooling-in-rust, stages 6a and
//! 6b): the smoke, the eight other specs of the `core` tier, `video` and `scale`. The compiler
//! checks what the JavaScript checked of a module's exports; [`specs`] checks the rest.

pub mod appearance;
pub mod common;
pub mod groups;
pub mod library_edits;
pub mod scale;
pub mod selection;
pub mod settings_ops;
pub mod smoke;
pub mod startup;
pub mod tags_v2;
pub mod timeline;
pub mod video;

use super::select::{order_specs, validate_spec, Spec};

/// Every spec, in no particular order; [`specs`] checks and orders them.
pub static SPECS: &[&Spec] = &[
    &smoke::SMOKE,
    &appearance::APPEARANCE,
    &groups::GROUPS,
    &library_edits::LIBRARY_EDITS,
    &selection::SELECTION,
    &settings_ops::SETTINGS_OPS,
    &startup::STARTUP,
    &tags_v2::TAGS_V2,
    &timeline::TIMELINE,
    &video::VIDEO,
    &scale::SCALE,
];

/// Every spec, checked, in the order of a run: tier, the smoke first, then the name.
pub fn specs() -> Result<Vec<&'static Spec>, String> {
    let mut specs = SPECS.to_vec();
    for spec in &specs {
        validate_spec(spec)?;
    }
    order_specs(&mut specs);
    Ok(specs)
}
