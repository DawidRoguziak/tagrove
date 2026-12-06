//! A capture of the private display (port of `capture` of `gpui-control.js`): `import` writes
//! the root window into a file through the guarded X tool runner, and a second program
//! describes the file (`magick identify`; a parameter, so a test needs no ImageMagick).

use std::path::Path;

use super::{
    settle::{parse_image_info, ImageInfo},
    xtool::{ToolError, XTool},
};

/// Captures the display of `xtool`'s session into `file` and returns what `describe` says of
/// it: signature and size.
pub fn capture(
    xtool: &XTool,
    describe: &dyn Fn(&Path) -> Result<String, String>,
    file: &Path,
) -> Result<ImageInfo, String> {
    let manifest = xtool.manifest();
    let display = manifest
        .get("display")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let arguments = [
        "-display".to_owned(),
        display,
        "-window".to_owned(),
        "root".to_owned(),
        format!("png:{}", file.display()),
    ];
    xtool
        .run("import", &arguments, None)
        .map_err(|ToolError { message, .. }| message)?;
    parse_image_info(Some(&describe(file)?))
}
