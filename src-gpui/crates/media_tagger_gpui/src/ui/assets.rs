//! The assets of the adapter: the icons (the 22 of `UiIcon.tsx`, the 14 drawn for
//! design v2, and the 5 drawn for design v3.1) as SVG files in `assets/icons/`, built
//! into the binary. `media_tagger_client::icons` names them; the filled variant of an
//! icon is derived from its file when it is loaded.

use std::borrow::Cow;

use gpui::{AssetSource, SharedString};
use media_tagger_client::icons::{filled_variant, heavy_variant, IconName, IconVariant};

/// Every icon file, by the name of the icon.
const ICON_FILES: [(&str, &[u8]); 41] = [
    ("search", include_bytes!("../../assets/icons/search.svg")),
    (
        "settings",
        include_bytes!("../../assets/icons/settings.svg"),
    ),
    ("palette", include_bytes!("../../assets/icons/palette.svg")),
    (
        "languages",
        include_bytes!("../../assets/icons/languages.svg"),
    ),
    (
        "arrow-left",
        include_bytes!("../../assets/icons/arrow-left.svg"),
    ),
    ("tag", include_bytes!("../../assets/icons/tag.svg")),
    ("group", include_bytes!("../../assets/icons/group.svg")),
    ("info", include_bytes!("../../assets/icons/info.svg")),
    ("copy", include_bytes!("../../assets/icons/copy.svg")),
    ("reset", include_bytes!("../../assets/icons/reset.svg")),
    (
        "window-minimize",
        include_bytes!("../../assets/icons/window-minimize.svg"),
    ),
    (
        "window-maximize",
        include_bytes!("../../assets/icons/window-maximize.svg"),
    ),
    (
        "window-restore",
        include_bytes!("../../assets/icons/window-restore.svg"),
    ),
    (
        "fullscreen",
        include_bytes!("../../assets/icons/fullscreen.svg"),
    ),
    ("close", include_bytes!("../../assets/icons/close.svg")),
    ("heart", include_bytes!("../../assets/icons/heart.svg")),
    (
        "check-circle",
        include_bytes!("../../assets/icons/check-circle.svg"),
    ),
    (
        "check-square",
        include_bytes!("../../assets/icons/check-square.svg"),
    ),
    (
        "bulk-actions",
        include_bytes!("../../assets/icons/bulk-actions.svg"),
    ),
    (
        "grip-vertical",
        include_bytes!("../../assets/icons/grip-vertical.svg"),
    ),
    ("folder", include_bytes!("../../assets/icons/folder.svg")),
    ("trash", include_bytes!("../../assets/icons/trash.svg")),
    (
        "folder-open",
        include_bytes!("../../assets/icons/folder-open.svg"),
    ),
    (
        "folder-plus",
        include_bytes!("../../assets/icons/folder-plus.svg"),
    ),
    ("swap", include_bytes!("../../assets/icons/swap.svg")),
    (
        "duplicates",
        include_bytes!("../../assets/icons/duplicates.svg"),
    ),
    ("trash-x", include_bytes!("../../assets/icons/trash-x.svg")),
    (
        "chevron-up",
        include_bytes!("../../assets/icons/chevron-up.svg"),
    ),
    (
        "chevron-down",
        include_bytes!("../../assets/icons/chevron-down.svg"),
    ),
    ("grid", include_bytes!("../../assets/icons/grid.svg")),
    (
        "checklist",
        include_bytes!("../../assets/icons/checklist.svg"),
    ),
    ("pencil", include_bytes!("../../assets/icons/pencil.svg")),
    (
        "external-link",
        include_bytes!("../../assets/icons/external-link.svg"),
    ),
    ("link", include_bytes!("../../assets/icons/link.svg")),
    ("image", include_bytes!("../../assets/icons/image.svg")),
    ("plus", include_bytes!("../../assets/icons/plus.svg")),
    (
        "reset-zoom",
        include_bytes!("../../assets/icons/reset-zoom.svg"),
    ),
    (
        "sparkles",
        include_bytes!("../../assets/icons/sparkles.svg"),
    ),
    (
        "chevron-left",
        include_bytes!("../../assets/icons/chevron-left.svg"),
    ),
    (
        "chevron-right",
        include_bytes!("../../assets/icons/chevron-right.svg"),
    ),
    ("check", include_bytes!("../../assets/icons/check.svg")),
];

/// The glyphs of the video's control bar (epic E21), served under `video/`: the
/// symbolic icons GTK drew on the native bar of the Tauri player. They are not icons
/// of `UiIcon`, so they are not in `IconName`.
pub const VIDEO_GLYPHS: &[(&str, &[u8])] = &[
    (
        "video/play.svg",
        include_bytes!("../../assets/video/play.svg"),
    ),
    (
        "video/pause.svg",
        include_bytes!("../../assets/video/pause.svg"),
    ),
    (
        "video/volume-high.svg",
        include_bytes!("../../assets/video/volume-high.svg"),
    ),
    (
        "video/volume-low.svg",
        include_bytes!("../../assets/video/volume-low.svg"),
    ),
    (
        "video/volume-muted.svg",
        include_bytes!("../../assets/video/volume-muted.svg"),
    ),
    (
        "video/fullscreen.svg",
        include_bytes!("../../assets/video/fullscreen.svg"),
    ),
    (
        "video/exit-fullscreen.svg",
        include_bytes!("../../assets/video/exit-fullscreen.svg"),
    ),
];

/// The SVG source of an icon.
pub fn icon_svg(icon: IconName) -> &'static str {
    let (_, bytes) = ICON_FILES
        .iter()
        .find(|(name, _)| *name == icon.name())
        .expect("every icon has a file (tested)");
    std::str::from_utf8(bytes).expect("the icon files are UTF-8 (tested)")
}

/// The asset source of the application (`Application::with_assets`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = VIDEO_GLYPHS.iter().find(|(glyph, _)| *glyph == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        let Some((icon, variant)) = IconName::from_asset_path(path) else {
            return Ok(None);
        };
        let svg = icon_svg(icon);
        // Every file has `fill="none"` and the stroke width of `UiIcon` on its root
        // (tested).
        let derived = match variant {
            IconVariant::Plain => return Ok(Some(Cow::Borrowed(svg.as_bytes()))),
            IconVariant::Filled => filled_variant(svg),
            IconVariant::Heavy => heavy_variant(svg),
        };
        Ok(Some(Cow::Owned(
            derived.unwrap_or_else(|| svg.to_owned()).into_bytes(),
        )))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let path = path.trim_end_matches('/');
        Ok(IconName::ALL
            .into_iter()
            .flat_map(|icon| {
                [IconVariant::Plain, IconVariant::Filled, IconVariant::Heavy]
                    .map(|variant| icon.variant_asset_path(variant))
            })
            .filter(|asset| {
                path.is_empty()
                    || asset
                        .strip_prefix(path)
                        .is_some_and(|rest| rest.starts_with('/'))
            })
            .map(SharedString::from)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use gpui::AssetSource as _;
    use media_tagger_client::icons::{IconName, ASSET_DIR, FILLED_ASSET_DIR, HEAVY_ASSET_DIR};

    use super::{icon_svg, Assets, ICON_FILES};

    fn collapse(text: &str) -> String {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn file_elements(svg: &str) -> Vec<String> {
        svg.lines()
            .map(str::trim)
            .filter(|line| {
                !line.starts_with("<svg") && !line.starts_with("</svg") && !line.is_empty()
            })
            .map(collapse)
            .collect()
    }

    /// The icons of the Solid `UiIcon.tsx` with the number of drawing elements of each, in
    /// the order of its `ICONS` table, as it stood when the Solid interface was removed
    /// (E22). Until then this test compared every element of every file with that table.
    const SOLID_ICONS: [(&str, usize); 22] = [
        ("search", 2),
        ("settings", 2),
        ("palette", 5),
        ("languages", 2),
        ("arrow-left", 2),
        ("tag", 2),
        ("group", 6),
        ("info", 3),
        ("copy", 2),
        ("reset", 2),
        ("window-minimize", 1),
        ("window-maximize", 1),
        ("window-restore", 2),
        ("fullscreen", 4),
        ("close", 2),
        ("heart", 1),
        ("check-circle", 2),
        ("check-square", 2),
        ("bulk-actions", 4),
        ("grip-vertical", 6),
        ("folder", 1),
        ("trash", 5),
    ];

    /// The icons drawn for design v2 in the stroke style of `UiIcon` (plan
    /// new-design-v2, D9), with the number of drawing elements of each.
    const DESIGN_V2_ICONS: [(&str, usize); 14] = [
        ("folder-open", 2),
        ("folder-plus", 2),
        ("swap", 4),
        ("duplicates", 2),
        ("trash-x", 5),
        ("chevron-up", 1),
        ("chevron-down", 1),
        ("grid", 4),
        ("checklist", 4),
        ("pencil", 2),
        ("external-link", 3),
        ("link", 2),
        ("image", 3),
        ("plus", 2),
    ];

    /// The icons drawn for design v3.1 in the stroke style of `UiIcon` (plan design-v3,
    /// D9), with the number of drawing elements of each.
    const DESIGN_V3_ICONS: [(&str, usize); 5] = [
        ("reset-zoom", 5),
        ("sparkles", 5),
        ("chevron-left", 1),
        ("chevron-right", 1),
        ("check", 1),
    ];

    #[test]
    fn every_icon_file_draws_what_ui_icon_drew() {
        let names: Vec<_> = SOLID_ICONS
            .iter()
            .chain(&DESIGN_V2_ICONS)
            .chain(&DESIGN_V3_ICONS)
            .map(|(name, _)| *name)
            .collect();
        let ours: Vec<_> = IconName::ALL.iter().map(|icon| icon.name()).collect();
        assert_eq!(names, ours, "the same icons in the same order");
        assert_eq!(ICON_FILES.len(), 41);
        for (index, (name, _)) in ICON_FILES.iter().enumerate() {
            assert_eq!(
                *name, ours[index],
                "ICON_FILES in the order of IconName::ALL"
            );
        }

        for (name, elements) in SOLID_ICONS
            .into_iter()
            .chain(DESIGN_V2_ICONS)
            .chain(DESIGN_V3_ICONS)
        {
            let icon = IconName::from_name(name).expect("known icon");
            let svg = icon_svg(icon);
            assert_eq!(file_elements(svg).len(), elements, "{name}");
            assert!(
                svg.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">"#),
                "{name}: the stroke style of UiIcon"
            );
        }
    }

    #[test]
    fn the_asset_source_serves_both_variants_and_nothing_else() {
        let heart = Assets.load("icons/heart.svg").unwrap().expect("heart");
        assert!(std::str::from_utf8(&heart)
            .unwrap()
            .contains(r#"fill="none""#));
        let filled = Assets
            .load("icons/filled/heart.svg")
            .unwrap()
            .expect("filled heart");
        let filled = std::str::from_utf8(&filled).unwrap();
        assert!(filled.starts_with(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor""#
        ));
        let heavy = Assets
            .load("icons/heavy/close.svg")
            .unwrap()
            .expect("heavy close");
        let heavy = std::str::from_utf8(&heavy).unwrap();
        assert!(
            heavy.contains(r#"stroke-width="2.4""#) && !heavy.contains(r#"stroke-width="1.8""#)
        );
        assert!(heavy.contains(r#"fill="none""#));
        assert!(Assets.load("icons/unknown.svg").unwrap().is_none());
        assert!(Assets.load("icons/heavy/unknown.svg").unwrap().is_none());
        assert!(Assets.load("fonts/Inter.ttf").unwrap().is_none());

        assert_eq!(Assets.list(ASSET_DIR).unwrap().len(), 123);
        assert_eq!(Assets.list(FILLED_ASSET_DIR).unwrap().len(), 41);
        assert_eq!(Assets.list(HEAVY_ASSET_DIR).unwrap().len(), 41);
        assert!(Assets.list("nothing").unwrap().is_empty());
    }
}
