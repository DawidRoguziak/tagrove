//! The specs of the session test (port of `e2e/gpui/specs/`). Stage 6a of the plan
//! tooling-in-rust registers the smoke alone; the other specs follow in stage 6b, until then
//! they run through the JavaScript runner (`bun run test:e2e:gpui`).

pub mod smoke;

use super::select::{order_specs, validate_spec, Spec};

/// Every spec, in no particular order; [`specs`] checks and orders them.
pub static SPECS: &[&Spec] = &[&smoke::SMOKE];

/// Every spec, checked, in the order of a run: tier, the smoke first, then the name.
pub fn specs() -> Result<Vec<&'static Spec>, String> {
    let mut specs = SPECS.to_vec();
    for spec in &specs {
        validate_spec(spec)?;
    }
    order_specs(&mut specs);
    Ok(specs)
}
