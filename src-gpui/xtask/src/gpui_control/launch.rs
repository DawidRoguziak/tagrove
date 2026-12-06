//! How a launch begins (port of `beginLaunch›). The first steps of a launch that touch the
//! display come in the order they must have: the pointer goes to `home›, where a fresh
//! private display has it, before anything else. `scenario <id>› restarts the application and
//! not the display, and the pinned GPUI draws whatever lies under the pointer hovered from its
//! first frame on, so a pointer left behind by the input of the launch before (also of an
//! application that died before its script could move it back) would show in this launch's
//! captures. Then the display is captured as the baseline of the settle loop, and only then is
//! the application started. A move that is refused or fails starts nothing.
//!
//! The JavaScript pinned the order with a test that read its own source. Here the structure
//! pins it: the application can only be started with a [`SpawnPermit›], and the one place
//! that makes a permit is [`begin_launch›], after the move and the capture.

use std::process::Command;

use super::{
    input::pointer_rest_arguments,
    procs::{OwnedChild, OwnedChildren, SpawnError},
    settle::ImageInfo,
    xtool::XTool,
};

/// The right to start the application of a launch. Only [`begin_launch›] makes one.
#[derive(Debug)]
pub struct SpawnPermit(());

/// The baseline of the settle loop (the signature of the display before the window opened)
/// and what `spawn› returned.
pub fn begin_launch<T>(
    xtool: &XTool,
    home: &[&str],
    capture: impl FnOnce() -> Result<ImageInfo, String>,
    spawn: impl FnOnce(SpawnPermit) -> Result<T, String>,
) -> Result<(String, T), String> {
    xtool
        .run("xdotool", &pointer_rest_arguments(home)?, None)
        .map_err(|error| error.message)?;
    let baseline = capture()?.signature;
    let application = spawn(SpawnPermit(()))?;
    Ok((baseline, application))
}

/// Starts the application of a launch in an owned process group of `children›. The only way
/// the driver starts the application.
pub fn spawn_application(
    _permit: SpawnPermit,
    children: &OwnedChildren,
    command: &mut Command,
) -> Result<std::sync::Arc<OwnedChild>, SpawnError> {
    children.spawn(command)
}

#[cfg(test)]
mod tests;
