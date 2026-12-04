//! Helpers shared by the test modules of this binary.

// `screenshot_target` is not used by this binary.
#[allow(dead_code)]
#[path = "../common/render.rs"]
mod render;

pub use render::renderer_available;

use gpui::{VisualTestContext, WindowHandle};
use media_tagger_client::{lightbox::LightboxCommand, runtime::RuntimeInput};
use media_tagger_gpui::views::shell::ShellView;

pub fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
}

pub const JPEG: [u8; 285] = [
    0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x0d, 0x09, 0x0a, 0x0b, 0x0a, 0x08, 0x0d,
    0x0b, 0x0a, 0x0b, 0x0e, 0x0e, 0x0d, 0x0f, 0x13, 0x20, 0x15, 0x13, 0x12, 0x12, 0x13, 0x27, 0x1c,
    0x1e, 0x17, 0x20, 0x2e, 0x29, 0x31, 0x30, 0x2e, 0x29, 0x2d, 0x2c, 0x33, 0x3a, 0x4a, 0x3e, 0x33,
    0x36, 0x46, 0x37, 0x2c, 0x2d, 0x40, 0x57, 0x41, 0x46, 0x4c, 0x4e, 0x52, 0x53, 0x52, 0x32, 0x3e,
    0x5a, 0x61, 0x5a, 0x50, 0x60, 0x4a, 0x51, 0x52, 0x4f, 0xff, 0xdb, 0x00, 0x43, 0x01, 0x0e, 0x0e,
    0x0e, 0x13, 0x11, 0x13, 0x26, 0x15, 0x15, 0x26, 0x4f, 0x35, 0x2d, 0x35, 0x4f, 0x4f, 0x4f, 0x4f,
    0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f,
    0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f,
    0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0xff, 0xc0,
    0x00, 0x11, 0x08, 0x00, 0x08, 0x00, 0x08, 0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11,
    0x01, 0xff, 0xc4, 0x00, 0x14, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0xff, 0xc4, 0x00, 0x14, 0x10, 0x01, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xc4, 0x00,
    0x15, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x05, 0x06, 0xff, 0xc4, 0x00, 0x14, 0x11, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xda, 0x00, 0x0c, 0x03, 0x01,
    0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00, 0x32, 0x80, 0x43, 0xff, 0xd9,
];

pub fn command(
    window: &WindowHandle<ShellView>,
    command: LightboxCommand,
    cx: &mut VisualTestContext,
) {
    window
        .update(cx, |shell, _, cx| {
            shell.runtime().clone().update(cx, |runtime, cx| {
                runtime.send(RuntimeInput::lightbox(command), cx)
            })
        })
        .expect("the window is open");
}

pub const TOTAL: usize = 6;

pub fn selected_id(window: &WindowHandle<ShellView>, cx: &VisualTestContext) -> Option<i64> {
    window
        .read_with(cx, |shell, cx| {
            shell
                .runtime()
                .read(cx)
                .model()
                .lightbox()
                .selected()
                .map(|selected| selected.id())
        })
        .expect("the window is open")
}

pub fn drawn(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(selector).is_some()
}

/// Shared by `lightbox_window` and `lightbox_ported`.
pub mod lightbox_helpers {
    #[allow(unused_imports)]
    use super::*;

    use gpui::{Entity, Modifiers, VisualTestContext, WindowHandle};

    use media_tagger_gpui::{views::lightbox::LightboxView, views::shell::ShellView};

    pub fn lightbox_view(
        window: &WindowHandle<ShellView>,
        cx: &VisualTestContext,
    ) -> Entity<LightboxView> {
        window
            .read_with(cx, |shell, _| shell.lightbox().clone())
            .expect("the window is open")
    }

    pub fn click_selector(selector: &'static str, cx: &mut VisualTestContext) {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"));
        cx.simulate_click(bounds.center(), Modifiers::none());
    }
}

/// Shared by `video_window` and `video_ported`.
pub mod video_helpers {
    #[allow(unused_imports)]
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle};
    use media_tagger_client::{
        backend::FakeBackend, backend::ThumbnailImage, backend::ThumbnailReply, exec::Executor,
        exec::ManualExecutor, i18n::Language, lightbox::video::FakePlayer,
        lightbox::video::VideoPhase, lightbox::LightboxCommand, prefs::MemoryPrefsStore,
        runtime::RuntimeConfig, runtime::RuntimeInput, theme::ThemeName,
    };
    use media_tagger_core::{
        models::AssetDetails, models::AssetQueryPageResult, models::AssetQueryPositionResult,
        models::AssetQuerySectionsResult, models::AssetSummary, models::ScanRoot,
        models::StartAssetQueryResult, models::TagListPage,
    };
    use media_tagger_gpui::{
        profile, runtime::RuntimeParts, video, views::lightbox::LightboxView,
        views::shell::ShellView, window::init_application, window::open_main_window,
    };
    use std::sync::Arc;

    pub const TOTAL: usize = 3;

    /// Two videos and an image.
    pub const KINDS: [&str; TOTAL] = ["video", "video", "image"];

    pub fn summary(index: usize) -> AssetSummary {
        let id = index as i64 + 1;
        let kind = KINDS[index];
        let name = if kind == "video" {
            format!("clip-{id}.mp4")
        } else {
            format!("picture-{id}.jpg")
        };
        AssetSummary {
            id,
            file_name: name.clone(),
            preview_path: (kind == "video").then(|| format!("/media/{name}")),
            kind: kind.to_owned(),
            modified_at: 0,
            width: Some(640),
            height: Some(360),
            duration_ms: (kind == "video").then_some(6_000),
            thumb_version: format!("{id:016x}"),
            is_favorite: false,
            media_group_key: None,
            media_group_order: None,
        }
    }

    pub struct Fixture {
        pub backend: Arc<FakeBackend>,
        pub executor: Arc<ManualExecutor>,
    }

    impl Fixture {
        pub fn new() -> Self {
            let rows = || (0..TOTAL).map(summary).collect::<Vec<_>>();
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
                .on_get_asset_details(|asset_id| {
                    let summary = summary(usize::try_from(asset_id - 1).unwrap());
                    Ok(Some(AssetDetails {
                        path: format!("/media/{}", summary.file_name),
                        summary,
                        size_bytes: 2048,
                        thumb_path: None,
                        tags: vec!["cat".to_owned()],
                    }))
                })
                .on_list_tags(|_, _, _| {
                    Ok(TagListPage {
                        items: vec!["cat".into()],
                        total: 1,
                    })
                })
                .on_request_thumbnail(|request, responder| {
                    responder.respond(ThumbnailReply::Ready(ThumbnailImage {
                        bytes: JPEG.to_vec(),
                        version: request.version,
                    }));
                })
                .on_resolve_video_source(
                    |asset_id| Ok(format!("/media/clip-{asset_id}.mp4").into()),
                )
                .on_scan_startup_roots(|| Ok(None))
                .on_list_scan_roots(|| {
                    Ok(vec![ScanRoot {
                        path: "/media".into(),
                        auto_scan_on_startup: false,
                    }])
                });
            Self {
                backend,
                executor: Arc::new(ManualExecutor::new()),
            }
        }

        pub fn parts(&self) -> RuntimeParts {
            RuntimeParts {
                config: RuntimeConfig {
                    theme: ThemeName::Dark,
                    palette: Default::default(),
                    language: Language::En,
                },
                backend: self.backend.clone(),
                prefs: Arc::new(MemoryPrefsStore::default()),
                executor: self.executor.clone() as Arc<dyn Executor>,
            }
        }
    }

    pub fn open_with(
        fixture: &Fixture,
        player: Arc<dyn media_tagger_client::lightbox::video::VideoPlayer>,
        cx: &mut TestAppContext,
    ) -> (WindowHandle<ShellView>, VisualTestContext) {
        let window = cx
            .update(|cx| {
                init_application(ThemeName::Dark, cx)?;
                video::install(player, cx);
                open_main_window(profile::E2E, fixture.parts(), cx)
            })
            .expect("open the main window");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, _| window.activate_window());
        settle(fixture, &mut cx);
        (window, cx)
    }

    pub fn settle(fixture: &Fixture, cx: &mut VisualTestContext) {
        for _ in 0..3 {
            loop {
                cx.run_until_parked();
                if fixture.executor.run_all() == 0 {
                    break;
                }
            }
            cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        cx.run_until_parked();
    }

    pub fn view(
        window: &WindowHandle<ShellView>,
        cx: &VisualTestContext,
    ) -> gpui::Entity<LightboxView> {
        window
            .read_with(cx, |shell, _| shell.lightbox().clone())
            .expect("the window is open")
    }

    pub fn select(window: &WindowHandle<ShellView>, index: usize, cx: &mut VisualTestContext) {
        window
            .update(cx, |shell, _, cx| {
                shell.runtime().clone().update(cx, |runtime, cx| {
                    runtime.send(
                        RuntimeInput::lightbox(LightboxCommand::Select {
                            asset: Box::new(summary(index)),
                            index: Some(index),
                        }),
                        cx,
                    )
                })
            })
            .expect("the window is open");
    }

    pub fn click(selector: &'static str, cx: &mut VisualTestContext) {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"));
        cx.simulate_click(bounds.center(), Modifiers::none());
    }

    pub fn phase(view: &gpui::Entity<LightboxView>, cx: &VisualTestContext) -> VideoPhase {
        view.read_with(cx, |view, cx| view.video().read(cx).model().phase())
    }

    pub fn fullscreen(cx: &mut VisualTestContext) -> bool {
        cx.update(|window, _| window.is_fullscreen())
    }

    /// A video selected, its session committed and a snapshot of a playing six-second
    /// clip at half volume.
    pub fn playing(
        fixture: &Fixture,
        player: &Arc<FakePlayer>,
        index: usize,
        cx: &mut TestAppContext,
    ) -> (WindowHandle<ShellView>, VisualTestContext) {
        let (window, mut cx) = open_with(fixture, player.clone(), cx);
        select(&window, index, &mut cx);
        settle(fixture, &mut cx);
        player.emit_snapshot(|snapshot| {
            snapshot.duration = 6.0;
            snapshot.current_time = 1.0;
            snapshot.paused = false;
            snapshot.volume = 0.5;
        });
        settle(fixture, &mut cx);
        (window, cx)
    }
}
