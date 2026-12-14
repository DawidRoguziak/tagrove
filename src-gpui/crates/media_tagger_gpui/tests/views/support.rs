//! Helpers shared by the test modules of this binary.

#[path = "../common/render.rs"]
mod render;

pub use render::{renderer_available, screenshot_target};

use gpui::{Bounds, Focusable as _, Modifiers, Pixels, Point, VisualTestContext, WindowHandle};
use media_tagger_gpui::{views::settings, views::shell::ShellView};

pub fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not drawn"))
}

pub fn hover(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.run_until_parked();
}

pub fn drawn(selector: &str, cx: &mut VisualTestContext) -> bool {
    let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
    cx.debug_bounds(selector).is_some()
}

pub fn view(
    window: &WindowHandle<ShellView>,
    cx: &VisualTestContext,
) -> gpui::Entity<settings::SettingsView> {
    window
        .read_with(cx, |shell, _| shell.settings().cloned())
        .unwrap()
        .expect("the settings page is shown")
}

pub const FIELD_WIDTH: f32 = 160.0;

/// Shared by `shell_window` and `shell_ported`.
pub mod shell_helpers {
    #[allow(unused_imports)]
    use super::*;
    use gpui::VisualTestContext;
    use media_tagger_client::{
        backend::FakeBackend, exec::Executor, exec::ManualExecutor, i18n::Language,
        prefs::MemoryPrefsStore, runtime::RuntimeConfig, theme::ThemeName,
    };
    use media_tagger_core::models::StartAssetQueryResult;
    use media_tagger_gpui::runtime::RuntimeParts;
    use std::sync::Arc;

    pub fn settle(fixture: &Fixture, cx: &mut VisualTestContext) {
        loop {
            cx.run_until_parked();
            if fixture.executor.run_all() == 0 {
                break;
            }
        }
        cx.run_until_parked();
    }

    pub struct Fixture {
        pub backend: Arc<FakeBackend>,
        pub executor: Arc<ManualExecutor>,
        pub prefs: Arc<MemoryPrefsStore>,
    }

    impl Fixture {
        /// An empty library: no assets, no roots, no startup work.
        pub fn empty() -> Self {
            let backend = Arc::new(FakeBackend::new());
            backend
                .on_start_asset_query(|_| {
                    Ok(StartAssetQueryResult::Ready {
                        session_id: 1,
                        revision: 1,
                        total: 0,
                        offset: 0,
                        items: Vec::new(),
                    })
                })
                .on_scan_startup_roots(|| Ok(None))
                .on_list_scan_roots(|| Ok(Vec::new()));
            Self {
                backend,
                executor: Arc::new(ManualExecutor::new()),
                prefs: Arc::new(MemoryPrefsStore::default()),
            }
        }

        pub fn parts(&self, theme: ThemeName) -> RuntimeParts {
            RuntimeParts {
                config: RuntimeConfig {
                    theme,
                    palette: Default::default(),
                    language: Language::En,
                    motion: Default::default(),
                    tutorial_completed: true,
                },
                backend: self.backend.clone(),
                prefs: self.prefs.clone(),
                executor: self.executor.clone() as Arc<dyn Executor>,
            }
        }

        pub fn calls(&self, method: &str) -> usize {
            self.backend
                .called_methods()
                .into_iter()
                .filter(|called| *called == method)
                .count()
        }
    }
}

/// Shared by `search_window` and `search_ported`.
pub mod search_helpers {
    #[allow(unused_imports)]
    use super::*;

    use gpui::{VisualTestContext, WindowHandle};

    use media_tagger_gpui::views::shell::ShellView;

    pub fn field_focused(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) -> bool {
        window
            .update(cx, |shell, window, cx| {
                let gallery = shell.gallery().expect("the gallery").read(cx);
                gallery
                    .search()
                    .read(cx)
                    .input()
                    .focus_handle(cx)
                    .is_focused(window)
            })
            .unwrap()
    }

    pub fn text(window: &WindowHandle<ShellView>, cx: &mut VisualTestContext) -> String {
        window
            .update(cx, |shell, _, cx| {
                let gallery = shell.gallery().expect("the gallery").read(cx);
                // The chips and the input together (ADR 0072).
                gallery.search().read(cx).field_text(cx)
            })
            .unwrap()
    }
}

/// Shared by `settings_data_window` and `settings_data_ported`.
pub mod settings_data_helpers {
    #[allow(unused_imports)]
    use super::*;

    use gpui::{VisualTestContext, WindowHandle};
    use media_tagger_client::{
        i18n::I18n, i18n::Language, settings::OperationSection, settings::SettingsSection,
    };
    use media_tagger_core::{
        models::DuplicateAsset, models::DuplicateGroup, models::DuplicateScanSummary,
    };
    use media_tagger_gpui::{
        views::settings, views::settings::AssetControl, views::shell::ShellView,
    };

    pub fn asset(id: i64, path: &str) -> DuplicateAsset {
        DuplicateAsset {
            id,
            path: path.to_owned(),
            record_version: id + 2,
            size_bytes: 10,
            thumb_version: format!("{id:016x}"),
        }
    }

    pub fn groups(count: usize) -> DuplicateScanSummary {
        let groups: Vec<DuplicateGroup> = (0..count)
            .map(|index| {
                let first = i64::try_from(index).expect("a small index") * 2 + 1;
                DuplicateGroup {
                    file_name: format!("same-{index}.jpg"),
                    assets: vec![
                        asset(first, &format!("/media/a/same-{index}.jpg")),
                        asset(first + 1, &format!("/media/b/same-{index}.jpg")),
                    ],
                }
            })
            .collect();
        DuplicateScanSummary {
            duplicate_groups: groups.len(),
            duplicate_assets: groups.len() * 2,
            groups,
            revision: 7,
        }
    }

    /// Shows `section`'s page, as its navigation link does, and lets the `110ms`
    /// page-switch cross-reveal settle.
    pub fn show(
        window: &WindowHandle<ShellView>,
        section: SettingsSection,
        cx: &mut VisualTestContext,
    ) {
        let page = view(window, cx);
        page.update(cx, |page, cx| page.show_page(section, cx));
        cx.run_until_parked();
        cx.executor()
            .advance_clock(media_tagger_client::settings::layout::PAGE_TRANSITION_DURATION);
        cx.run_until_parked();
    }

    /// Lets a dialog that was just closed finish fading out.
    pub fn fade_out(cx: &mut VisualTestContext) {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(500));
        cx.run_until_parked();
    }

    pub fn model<T>(
        window: &WindowHandle<ShellView>,
        cx: &VisualTestContext,
        read: impl FnOnce(&media_tagger_client::settings::Settings) -> T,
    ) -> T {
        window
            .read_with(cx, |shell, cx| {
                read(shell.runtime().read(cx).model().settings())
            })
            .expect("the window is open")
    }

    pub fn line(
        window: &WindowHandle<ShellView>,
        section: OperationSection,
        cx: &VisualTestContext,
    ) -> String {
        model(window, cx, |settings| {
            settings
                .status(section)
                .message
                .resolve(&I18n::new(Language::En))
        })
    }

    pub fn control(control: AssetControl, asset_id: i64) -> String {
        settings::asset_control_id(control, asset_id).to_string()
    }
}

/// Shared by `settings_window` and `settings_ported`.
pub mod settings_helpers {
    #[allow(unused_imports)]
    use super::*;

    use gpui::{VisualTestContext, WindowHandle};
    use media_tagger_client::runtime::RuntimeInput;

    use media_tagger_gpui::views::shell::ShellView;

    pub fn send(window: &WindowHandle<ShellView>, input: RuntimeInput, cx: &mut VisualTestContext) {
        let runtime = window
            .read_with(cx, |shell, _| shell.runtime().clone())
            .expect("the window is open");
        runtime.update(cx, |runtime, cx| runtime.send(input, cx));
        cx.run_until_parked();
    }
}
