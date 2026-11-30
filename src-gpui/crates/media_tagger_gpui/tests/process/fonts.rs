//! The bundled fonts through the real platform text system, in a process that sees no
//! system font: every weight the interface asks for is drawn by a face of its own.
//!
//! The pinned GPUI draws a variable font in its default instance only, so weights other
//! than 400 are static instances registered by `ui::fonts::register` (ADR 0047). Fonts
//! installed on the machine would hide a missing instance: a system Inter has static
//! faces of its own. The test therefore runs its measurements in a child process whose
//! `FONTCONFIG_FILE` names one empty directory, which is all the text system then loads
//! besides what the application registers. No display and no renderer are needed.

use std::{process::Command, sync::Arc};

use gpui::{
    font, point, px, Font, FontId, FontWeight, HeadlessAppContext, PlatformTextSystem,
    RenderGlyphParams, SharedString, TextRun, WindowTextSystem,
};
use media_tagger_client::theme::{ThemeName, TYPOGRAPHY};
use media_tagger_gpui::{ui::fonts, window::init_application};
use tempfile::tempdir;

/// Set in the child process: the test measures instead of starting a child.
const PROBE: &str = "MEDIATAGGER_GPUI_FONT_PROBE";
const TEST_NAME: &str = "every_weight_is_drawn_by_a_face_of_its_own_without_system_fonts";

/// The libtest name of the test that re-runs itself: its module path inside the test
/// binary (the crate's own segment dropped) and its name, for `--exact`.
fn test_path() -> String {
    match module_path!().split_once("::") {
        Some((_, module)) => format!("{module}::{TEST_NAME}"),
        None => TEST_NAME.to_owned(),
    }
}

/// `gallery.emptyTitle`, the heading the review of epic E06 measured: 224.11 px at
/// 24 px for every weight while only the variable Inter was registered.
const HEADING: &str = "No folders attached";
const HEADING_SIZE: f32 = 24.0;
const HEADING_WIDTH_AT_400: f32 = 224.11;

/// The advance of 'm' in font units (`hmtx` of each file): Inter grows wider with its
/// weight, JetBrains Mono keeps 600 units for every glyph of every weight.
const INTER: &[(f32, f32)] = &[
    (400.0, 1794.0),
    (500.0, 1819.0),
    (600.0, 1844.0),
    (650.0, 1856.0),
    (700.0, 1869.0),
];
const JETBRAINS_MONO: &[(f32, f32)] = &[(400.0, 600.0), (500.0, 600.0), (600.0, 600.0)];

struct Measured {
    font_id: FontId,
    /// The width of [`HEADING`] shaped at [`HEADING_SIZE`].
    width: f32,
    /// The sum of the coverage of a rasterized 'H': more for a heavier face.
    ink: u64,
}

fn weighted(family: &'static str, weight: f32) -> Font {
    Font {
        weight: FontWeight(weight),
        ..font(family)
    }
}

fn ink(platform: &Arc<dyn PlatformTextSystem>, font_id: FontId) -> u64 {
    let params = RenderGlyphParams {
        font_id,
        glyph_id: platform.glyph_for_char(font_id, 'H').expect("the glyph"),
        font_size: px(96.),
        subpixel_variant: point(0, 0),
        scale_factor: 1.0,
        is_emoji: false,
        subpixel_rendering: false,
        dilation: 0,
    };
    let bounds = platform
        .glyph_raster_bounds(&params)
        .expect("the bounds of the glyph");
    let (_, coverage) = platform
        .rasterize_glyph(&params, bounds)
        .expect("the rasterized glyph");
    coverage.iter().map(|alpha| u64::from(*alpha)).sum()
}

/// Runs in the child process, where no system font is visible.
fn probe() {
    let platform = gpui_platform::current_platform(true).text_system();
    assert!(
        platform.all_font_names().is_empty(),
        "the probe must not see system fonts, found {:?}",
        platform.all_font_names()
    );
    let mut cx = HeadlessAppContext::new(platform.clone());
    cx.update(|cx| init_application(ThemeName::Dark, cx))
        .expect("prepare the application");
    assert_eq!(
        cx.text_system().all_font_names(),
        [fonts::SANS, fonts::MONO],
        "only the registered families"
    );

    let text_system = cx.text_system().clone();
    let window_text_system = WindowTextSystem::new(text_system.clone());
    for (family, faces) in [(fonts::SANS, INTER), (fonts::MONO, JETBRAINS_MONO)] {
        let units_per_em = match family {
            fonts::SANS => 2048.0,
            _ => 1000.0,
        };
        let mut measured: Vec<Measured> = Vec::new();
        for (weight, advance_units) in faces {
            let requested = weighted(family, *weight);
            let font_id = text_system.resolve_font(&requested);
            assert_eq!(
                platform.font_id(&requested).ok(),
                Some(font_id),
                "{family} {weight} is a face of the family, not a fallback"
            );
            let advance = text_system
                .advance(font_id, px(units_per_em), 'm')
                .expect("the glyph exists")
                .width;
            assert!(
                (f32::from(advance) - advance_units).abs() < 0.01,
                "{family} {weight}: 'm' advances {advance:?}, expected {advance_units} units"
            );

            let text = SharedString::from(HEADING);
            let line = window_text_system.shape_line(
                text.clone(),
                px(HEADING_SIZE),
                &[TextRun {
                    len: text.len(),
                    font: requested,
                    ..TextRun::default()
                }],
                None,
            );
            assert!(
                line.runs.iter().all(|run| run.font_id == font_id),
                "{family} {weight}: the line is shaped with the face it asked for"
            );
            let face = Measured {
                font_id,
                width: f32::from(line.width),
                ink: ink(&platform, font_id),
            };
            println!(
                "font probe: {family} {weight}: face {}, width {:.2}, ink {}",
                face.font_id.0, face.width, face.ink
            );
            if let Some(lighter) = measured.last() {
                assert!(
                    face.ink > lighter.ink,
                    "{family} {weight} is drawn heavier than the weight before it"
                );
                assert!(
                    measured.iter().all(|other| other.font_id != face.font_id),
                    "{family} {weight} has a face of its own"
                );
                if family == fonts::SANS {
                    assert!(
                        face.width > lighter.width + 0.5,
                        "{family} {weight}: the heading is wider than at the weight before it"
                    );
                } else {
                    assert_eq!(face.width, lighter.width, "{family} is monospaced");
                }
            }
            measured.push(face);
        }
        if family == fonts::SANS {
            assert!(
                (measured[0].width - HEADING_WIDTH_AT_400).abs() < 0.01,
                "the heading at 400 is {} px wide",
                measured[0].width
            );
        }
    }

    // A weight between two faces takes the nearer face instead of failing.
    assert_eq!(
        text_system.resolve_font(&weighted(fonts::SANS, 800.0)),
        text_system.resolve_font(&weighted(fonts::SANS, TYPOGRAPHY.weight_bold)),
    );
    assert_eq!(
        text_system.resolve_font(&weighted(fonts::MONO, TYPOGRAPHY.weight_bold)),
        text_system.resolve_font(&weighted(fonts::MONO, TYPOGRAPHY.weight_semibold)),
    );
}

#[test]
fn every_weight_is_drawn_by_a_face_of_its_own_without_system_fonts() {
    if std::env::var_os(PROBE).is_some() {
        probe();
        return;
    }

    // fontconfig's configuration for the child: one directory without a font in it.
    // (Without any directory the text system falls back to the usual system folders.)
    let tmp = tempdir().expect("tempdir");
    let no_fonts = tmp.path().join("fonts");
    std::fs::create_dir(&no_fonts).expect("the empty font directory");
    let config = tmp.path().join("fonts.conf");
    std::fs::write(
        &config,
        format!(
            "<?xml version=\"1.0\"?>\n<fontconfig>\n  <dir>{}</dir>\n</fontconfig>\n",
            no_fonts.display()
        ),
    )
    .expect("the fontconfig file");

    let output = Command::new(std::env::current_exe().expect("the test binary"))
        .args(["--exact", &test_path(), "--nocapture", "--test-threads=1"])
        .env(PROBE, "1")
        .env("FONTCONFIG_FILE", &config)
        .output()
        .expect("run the probe");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "the probe failed\n{stdout}\n{stderr}"
    );
    // The child ran this test and measured every face, the last one included.
    let measured = stdout
        .lines()
        .filter(|line| line.contains("font probe: "))
        .count();
    assert_eq!(
        measured,
        INTER.len() + JETBRAINS_MONO.len(),
        "{stdout}\n{stderr}"
    );
    assert!(stdout.contains("1 passed"), "{stdout}\n{stderr}");
}

/// The faces the probe measures are the ones the application registers: the variable
/// file at 400 and one static instance for every other weight.
#[test]
fn the_probe_measures_every_registered_face() {
    for (family, faces) in [(fonts::SANS, INTER), (fonts::MONO, JETBRAINS_MONO)] {
        let mut registered: Vec<f32> = fonts::STATIC_FACES
            .iter()
            .filter(|face| face.family == family)
            .map(|face| face.weight)
            .collect();
        registered.insert(0, fonts::VARIABLE_WEIGHT);
        let probed: Vec<f32> = faces.iter().map(|(weight, _)| *weight).collect();
        assert_eq!(probed, registered, "{family}");
    }
}
