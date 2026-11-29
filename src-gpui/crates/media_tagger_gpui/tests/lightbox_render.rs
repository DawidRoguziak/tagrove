//! The picture of the lightbox drawn by the headless renderer: a small picture
//! enlarged many times has a sharp edge all round, with nothing of another texture
//! mixed into it (ADR 0050, "The edge of a small picture"). Skipped without a GPU or
//! software driver, unless `MEDIATAGGER_GPUI_REQUIRE_RENDERER` is set. With
//! `MEDIATAGGER_GPUI_SCREENSHOT_DIR` set it leaves the frame there for review.

use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui::{AnyWindowHandle, HeadlessAppContext, WindowHandle};
use media_tagger_client::{
    backend::{FakeBackend, ThumbnailImage, ThumbnailReply},
    exec::{Executor, ManualExecutor},
    i18n::Language,
    lightbox::LoadState,
    prefs::MemoryPrefsStore,
    runtime::RuntimeConfig,
    scenario::ScenarioLightbox,
    theme::ThemeName,
};
use media_tagger_core::models::{
    AssetDetails, AssetQueryPageResult, AssetQueryPositionResult, AssetQuerySectionsResult,
    AssetSummary, ScanRoot, StartAssetQueryResult, TagListPage,
};
use media_tagger_gpui::{
    profile,
    runtime::RuntimeParts,
    ui::assets::Assets,
    views::shell::ShellView,
    window::{init_application, open_main_window_started, ShellStart},
};

const TOTAL: usize = 6;
/// The side of the picture: on a stage of some 780 px one of its pixels is drawn
/// almost 200 px wide, so half a pixel of a wrong edge is a band of 100 px.
const SIDE: u32 = 4;
/// The picture's colour (red, green, blue), unlike anything of the theme.
const PICTURE: [u8; 3] = [200, 40, 160];
/// The colour of the thumbnails, which share the picture's texture page.
const THUMBNAIL: [u8; 3] = [20, 230, 220];

fn png(side: u32, color: [u8; 3]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, side, side);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("a PNG header");
    writer
        .write_image_data(&color.repeat((side * side) as usize))
        .expect("PNG pixels");
    writer.finish().expect("a PNG");
    bytes
}

fn jpeg(side: u32, color: [u8; 3]) -> Vec<u8> {
    use image::ImageEncoder as _;
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 95)
        .write_image(
            &color.repeat((side * side) as usize),
            side,
            side,
            image::ExtendedColorType::Rgb8,
        )
        .expect("a JPEG");
    bytes
}

fn asset(index: usize) -> AssetSummary {
    let id = index as i64 + 1;
    AssetSummary {
        id,
        file_name: format!("asset-{id}.png"),
        preview_path: None,
        kind: "image".to_owned(),
        modified_at: 0,
        width: Some(i64::from(SIDE)),
        height: Some(i64::from(SIDE)),
        duration_ms: None,
        thumb_version: format!("{id:016x}"),
        is_favorite: false,
        media_group_key: None,
        media_group_order: None,
    }
}

/// A library of six small pictures in a temporary directory, with thumbnails of
/// another colour.
fn parts(media: &std::path::Path, executor: Arc<ManualExecutor>) -> RuntimeParts {
    for index in 0..TOTAL {
        std::fs::write(media.join(asset(index).file_name), png(SIDE, PICTURE))
            .expect("write a synthetic picture");
    }
    let root = media.to_path_buf();
    let rows = || (0..TOTAL).map(asset).collect::<Vec<_>>();
    let thumbnail = jpeg(64, THUMBNAIL);
    let backend = Arc::new(FakeBackend::new());
    backend
        .on_start_asset_query(move |_| {
            Ok(StartAssetQueryResult::Ready {
                session_id: 1,
                revision: 1,
                total: TOTAL,
                offset: 0,
                items: rows(),
            })
        })
        .on_get_asset_query_page(move |_, offset, _| {
            Ok(AssetQueryPageResult::Ready {
                session_id: 1,
                revision: 1,
                total: TOTAL,
                offset,
                items: rows().split_off(offset.min(TOTAL)),
            })
        })
        .on_get_asset_query_sections(|_| {
            Ok(AssetQuerySectionsResult::Ready {
                session_id: 1,
                total: TOTAL,
                sections: Vec::new(),
            })
        })
        .on_get_asset_query_position(|_, asset_id| {
            Ok(usize::try_from(asset_id - 1)
                .ok()
                .filter(|index| *index < TOTAL)
                .map_or(AssetQueryPositionResult::Missing, |index| {
                    AssetQueryPositionResult::Resolved { index }
                }))
        })
        .on_get_asset_details(move |asset_id| {
            let summary = asset(usize::try_from(asset_id - 1).expect("an asset of the library"));
            let path = root.join(&summary.file_name);
            Ok(Some(AssetDetails {
                summary,
                path: path.to_string_lossy().into_owned(),
                size_bytes: 100,
                thumb_path: None,
                tags: Vec::new(),
            }))
        })
        .on_list_tags(|_, _, _| {
            Ok(TagListPage {
                items: Vec::new(),
                total: 0,
            })
        })
        .on_request_thumbnail(move |request, responder| {
            responder.respond(ThumbnailReply::Ready(ThumbnailImage {
                bytes: thumbnail.clone(),
                version: request.version,
            }));
        })
        .on_scan_startup_roots(|| Ok(None))
        .on_list_scan_roots(|| {
            Ok(vec![ScanRoot {
                path: "/media".into(),
                auto_scan_on_startup: false,
            }])
        });
    RuntimeParts {
        config: RuntimeConfig {
            theme: ThemeName::Dark,
            language: Language::En,
        },
        backend,
        prefs: Arc::new(MemoryPrefsStore::default()),
        executor: executor as Arc<dyn Executor>,
    }
}

fn renderer_available() -> bool {
    match gpui_platform::current_headless_renderer() {
        Ok(_) => true,
        Err(error) => {
            if std::env::var_os("MEDIATAGGER_GPUI_REQUIRE_RENDERER").is_some() {
                panic!("no headless renderer: {error:#}");
            }
            eprintln!("skipped: no GPU adapter for the headless renderer ({error:#})");
            false
        }
    }
}

struct Headless {
    cx: HeadlessAppContext,
    executor: Arc<ManualExecutor>,
    window: WindowHandle<ShellView>,
}

impl Headless {
    /// The main window with the lightbox open on the first tile, as a `lightbox-`
    /// scenario starts it.
    fn open(media: &std::path::Path) -> Self {
        let text_system = gpui_platform::current_platform(true).text_system();
        let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
            gpui_platform::current_headless_renderer()
        });
        let executor = Arc::new(ManualExecutor::new());
        let window = cx
            .update(|cx| {
                init_application(ThemeName::Dark, cx)?;
                open_main_window_started(
                    profile::E2E,
                    parts(media, executor.clone()),
                    ShellStart {
                        lightbox: Some(ScenarioLightbox::open(0)),
                        settings: None,
                        ..ShellStart::default()
                    },
                    cx,
                )
            })
            .expect("open the main window");
        let mut this = Self {
            cx,
            executor,
            window,
        };
        // The scripted click, the details, the decode, and the dialog's fade.
        for _ in 0..4 {
            this.settle();
            this.cx.advance_clock(Duration::from_millis(500));
        }
        this.settle();
        this
    }

    fn handle(&self) -> AnyWindowHandle {
        self.window.into()
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            loop {
                self.cx.run_until_parked();
                if self.executor.run_all() == 0 {
                    break;
                }
            }
            self.cx
                .update_window(self.handle(), |_, window, cx| {
                    window.simulate_next_frame(cx);
                    window.refresh();
                })
                .expect("the window is open");
        }
        self.cx.run_until_parked();
    }

    /// The window as it is drawn now: its width in pixels and its RGBA rows.
    fn capture(&mut self, name: &str) -> (usize, Vec<u8>) {
        let image = self
            .cx
            .capture_screenshot(self.handle())
            .expect("capture the window");
        if let Some(dir) = std::env::var_os("MEDIATAGGER_GPUI_SCREENSHOT_DIR") {
            let target = PathBuf::from(dir).join(name);
            image.save(&target).expect("write the screenshot");
            eprintln!("screenshot: {}", target.display());
        }
        (image.width() as usize, image.into_raw())
    }
}

fn close(pixel: &[u8], color: [u8; 3], tolerance: u8) -> bool {
    pixel
        .iter()
        .zip(color)
        .all(|(channel, expected)| channel.abs_diff(expected) <= tolerance)
}

/// GPUI puts a small picture on a texture page beside the thumbnails and samples
/// the page with linear filtering, so the outer half of the picture's edge pixels
/// used to be mixed with what lay beside it on the page: the edge faded out over
/// half a picture pixel, or showed a line in a thumbnail's colour (seen in the
/// captures of `lightbox-image` and `lightbox-delete-confirm`). With the border of
/// its own edge pixels around it, the picture is its colour from edge to edge, and
/// the stage beside it is the stage.
#[test]
fn a_small_picture_enlarged_on_the_stage_has_a_sharp_edge_all_round() {
    if !renderer_available() {
        return;
    }
    let media = tempfile::tempdir().expect("a temporary media directory");
    let mut window = Headless::open(media.path());

    let shell = window.window;
    let (state, rect, border) = window.cx.update(|cx| {
        let shell_view = shell.read(cx).expect("the window is open");
        let view = shell_view.lightbox().read(cx);
        let originals = view.originals().read(cx);
        let rect = view
            .session()
            .and_then(|session| session.controls().image_rect());
        (originals.state(), rect, originals.border())
    });
    let scale = f64::from(
        window
            .cx
            .update_window(window.handle(), |_, window, _| window.scale_factor())
            .expect("the window is open"),
    );
    assert_eq!(state, LoadState::Ready, "the picture is decoded");
    assert_eq!(
        border, 1,
        "a picture this small has a border in its texture"
    );
    let rect = rect.expect("the picture is on the stage");
    assert!(rect.width > 400.0, "enlarged many times: {rect:?}");

    let (width, pixels) = window.capture("lightbox-small-picture.png");
    let height = pixels.len() / 4 / width;
    let at = |x: usize, y: usize| &pixels[(y * width + x) * 4..][..3];

    // Every pixel in the picture's colour, and the box around them.
    let (mut left, mut top, mut right, mut bottom, mut count) = (width, height, 0, 0, 0usize);
    for y in 0..height {
        for x in 0..width {
            if close(at(x, y), PICTURE, 3) {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x);
                bottom = bottom.max(y);
                count += 1;
            }
        }
    }
    assert!(count > 0, "the picture is drawn in its colour");
    let (box_width, box_height) = (right - left + 1, bottom - top + 1);
    // The picture's colour fills the rectangle the viewer laid out, to the pixel
    // the layout rounds to: no faded band along an edge.
    let (laid_width, laid_height) = (rect.width * scale, rect.height * scale);
    assert!(
        (box_width as f64 - laid_width).abs() <= 1.5
            && (box_height as f64 - laid_height).abs() <= 1.5,
        "the picture's colour covers {box_width} x {box_height} of the {laid_width} x \
         {laid_height} px it is laid out in"
    );
    assert_eq!(
        count,
        box_width * box_height,
        "every pixel of the picture's rectangle has its colour"
    );
    // Beside the picture the stage is the stage: nothing of the picture or of a
    // thumbnail leaks out, and the pixel right at the edge is the same as one far
    // from it.
    let middle_y = (top + bottom) / 2;
    let stage = at(left - 40, middle_y).to_vec();
    assert!(!close(&stage, PICTURE, 40) && !close(&stage, THUMBNAIL, 40));
    for (x, y) in [
        (left - 1, middle_y),
        (right + 1, middle_y),
        (left - 1, top + 2),
        (right + 1, top + 2),
        (left - 1, bottom),
        (right + 1, bottom),
    ] {
        assert_eq!(at(x, y), &stage[..], "the stage at {x}, {y}");
    }
}
