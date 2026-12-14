//! The shared tag chip in the windows that draw it (plan "tags v2", stage 5): the tag
//! editor, the search field with its suggestions and the tag list. A tag's colours and
//! icon come from the vocabulary; the icon's PNG bytes are fetched once, decoded off the
//! UI thread and kept in a byte-bounded cache whose pictures leave the atlas with the
//! frame after they were dropped.

use std::{
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use gpui::{
    div, prelude::*, px, Context, Entity, Modifiers, SharedString, TestAppContext,
    VisualTestContext, Window, WindowHandle, WindowOptions,
};
use media_tagger_client::{
    backend::{fake::Call, BackendError, FakeBackend},
    controls::TagChipSize,
    exec::{Executor, ManualExecutor},
    i18n::Language,
    prefs::MemoryPrefsStore,
    runtime::{RuntimeConfig, RuntimeInput},
    search::tag_list::layout::chip as list_chip,
    tag_icons::TagIconsInput,
    tagging::TagEditorVariant,
    theme::ThemeName,
};
use media_tagger_core::models::{StartAssetQueryResult, TagIcon, TagInfo, TagListPage};
use media_tagger_gpui::{
    profile,
    runtime::{Runtime, RuntimeParts},
    tag_icons::TagIcons,
    ui::layers,
    views::{
        search,
        shell::ShellView,
        tag_editor::{self, TagEditor, TagEditorEvent, TagEditorProps},
        tag_list,
    },
    window::{init_application, open_main_window},
};

/// Tag 1 has a background and an icon, tag 2 nothing, tag 3 an ink and an icon, tag 4 a
/// background and no icon.
fn vocabulary() -> Vec<TagInfo> {
    vec![
        TagInfo {
            bg_color: Some(0x33_66_cc_ff),
            icon_version: Some(1),
            ..TagInfo::plain(1, "dana")
        },
        TagInfo::plain(2, "cat"),
        TagInfo {
            text_color: Some(0xff_cc_00_ff),
            icon_version: Some(2),
            ..TagInfo::plain(3, "blond")
        },
        TagInfo {
            bg_color: Some(0xff_ee_aa_ff),
            ..TagInfo::plain(4, "sand")
        },
    ]
}

/// A `side` by `side` RGBA PNG (8 by 8 is 256 bytes once decoded) with a text chunk of `pad` bytes, so that a few of them
/// are more than the client's cache of PNG bytes holds.
fn sized_png(side: u32, color: [u8; 4], pad: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, side, side);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    if pad > 0 {
        encoder
            .add_text_chunk("padding".to_owned(), "x".repeat(pad))
            .expect("a text chunk");
    }
    let mut writer = encoder.write_header().expect("a PNG header");
    writer
        .write_image_data(&color.repeat((side * side) as usize))
        .expect("PNG pixels");
    writer.finish().expect("a PNG");
    bytes
}

/// An 8 by 8 icon's texture: the picture with its border of one pixel on every side.
const DECODED_ICON_BYTES: usize = 10 * 10 * 4;

fn backend(tags: Vec<TagInfo>, served: &'static [i64]) -> Arc<FakeBackend> {
    backend_with(tags, served, 0, Arc::new(AtomicBool::new(false)))
}

/// A backend whose icons carry `pad` bytes of padding and whose `get_tag_icons` fails
/// while `failing` is set.
fn backend_with(
    tags: Vec<TagInfo>,
    served: &'static [i64],
    pad: usize,
    failing: Arc<AtomicBool>,
) -> Arc<FakeBackend> {
    backend_sized(tags, served, 8, pad, failing)
}

/// [`backend_with`] whose icons are `side` pixels square.
fn backend_sized(
    tags: Vec<TagInfo>,
    served: &'static [i64],
    side: u32,
    pad: usize,
    failing: Arc<AtomicBool>,
) -> Arc<FakeBackend> {
    let backend = Arc::new(FakeBackend::new());
    let total = tags.len() as i64;
    let versions: Vec<(i64, i64)> = tags
        .iter()
        .filter_map(|tag| tag.icon_version.map(|version| (tag.id, version)))
        .collect();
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
        .on_list_tags(move |_, _, _| {
            Ok(TagListPage {
                items: tags.clone(),
                total,
            })
        })
        .on_get_tag_icons(move |ids| {
            if failing.load(Ordering::Relaxed) {
                return Err(BackendError::rejected("down"));
            }
            Ok(ids
                .into_iter()
                .filter(|id| served.contains(id))
                .filter_map(|tag_id| {
                    let (_, version) = versions.iter().find(|(id, _)| *id == tag_id)?;
                    Some(TagIcon {
                        tag_id,
                        version: *version,
                        png: sized_png(side, [200, 40, 160, 255], pad),
                    })
                })
                .collect())
        })
        .on_scan_startup_roots(|| Ok(None))
        .on_list_scan_roots(|| Ok(Vec::new()));
    backend
}

fn parts(backend: &Arc<FakeBackend>, executor: &Arc<ManualExecutor>) -> RuntimeParts {
    RuntimeParts {
        config: RuntimeConfig {
            theme: ThemeName::Dark,
            palette: Default::default(),
            language: Language::En,
            motion: Default::default(),
            tutorial_completed: true,
        },
        backend: backend.clone(),
        prefs: Arc::new(MemoryPrefsStore::default()),
        executor: executor.clone() as Arc<dyn Executor>,
    }
}

fn fetches(backend: &FakeBackend) -> usize {
    backend
        .calls()
        .iter()
        .filter(|call| matches!(call, Call::GetTagIcons { .. }))
        .count()
}

fn leak(selector: String) -> &'static str {
    Box::leak(selector.into_boxed_str())
}

// ---- the tag editor ----

struct Host {
    editor: Entity<TagEditor>,
    events: Vec<TagEditorEvent>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        layers::root(cx)
            .size_full()
            .p(px(20.))
            .child(div().w(px(400.)).child(self.editor.clone()))
    }
}

struct EditorFixture {
    /// The test clock: the retry delay of a failed fetch runs on it.
    clock: gpui::BackgroundExecutor,
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
    runtime: Entity<Runtime>,
    window: WindowHandle<Host>,
    cx: VisualTestContext,
}

impl EditorFixture {
    fn new(tags: &[&str], served: &'static [i64], cx: &mut TestAppContext) -> Self {
        let backend = backend(vocabulary(), served);
        Self::with_backend(tags, backend, cx)
    }

    fn with_backend(tags: &[&str], backend: Arc<FakeBackend>, cx: &mut TestAppContext) -> Self {
        let clock = cx.executor();
        let executor = Arc::new(ManualExecutor::new());
        let parts = parts(&backend, &executor);
        let props = TagEditorProps {
            variant: TagEditorVariant::Bulk,
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            input_label: "Add tag".into(),
            placeholder: "Type to add tag…".into(),
            remove_label: Some(Rc::new(|tag: &str| {
                SharedString::from(format!("Remove {tag}"))
            })),
            ..TagEditorProps::default()
        };
        let mut runtime_out = None;
        let window = cx
            .update(|cx| {
                init_application(ThemeName::Dark, cx)?;
                let runtime = cx.new(|cx| Runtime::new(parts, cx));
                runtime.update(cx, |runtime, cx| {
                    runtime.send(RuntimeInput::RefreshLibrary, cx)
                });
                runtime_out = Some(runtime.clone());
                cx.open_window(WindowOptions::default(), |window, cx| {
                    cx.new(|cx| {
                        let editor = cx.new(|cx| TagEditor::new(runtime, props, window, cx));
                        cx.subscribe(&editor, |host: &mut Host, _, event: &TagEditorEvent, cx| {
                            host.events.push(event.clone());
                            cx.notify();
                        })
                        .detach();
                        Host {
                            editor,
                            events: Vec::new(),
                        }
                    })
                })
            })
            .expect("open a window");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            window.activate_window();
            layers::focus_root(window, cx);
        });
        let mut fixture = Self {
            clock,
            backend,
            executor,
            runtime: runtime_out.expect("the runtime"),
            window,
            cx,
        };
        fixture.settle();
        fixture
    }

    fn settle(&mut self) {
        loop {
            self.cx.run_until_parked();
            if self.executor.run_all() == 0 {
                break;
            }
        }
        self.cx.run_until_parked();
    }

    /// Draws the window again, as every frame does.
    fn redraw(&mut self) {
        self.cx.update(|window, _| window.refresh());
        self.settle();
    }

    fn icons(&mut self) -> Entity<TagIcons> {
        let runtime = self.runtime.clone();
        self.cx
            .update(|_, cx| runtime.read(cx).tag_icon_images().clone())
    }

    fn set_tags(&mut self, tags: &[&str]) {
        let editor = self
            .window
            .update(&mut self.cx, |host, _, _| host.editor.clone())
            .unwrap();
        let props = TagEditorProps {
            variant: TagEditorVariant::Bulk,
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            input_label: "Add tag".into(),
            placeholder: "Type to add tag…".into(),
            remove_label: Some(Rc::new(|tag: &str| {
                SharedString::from(format!("Remove {tag}"))
            })),
            ..TagEditorProps::default()
        };
        self.cx.update(|window, cx| {
            editor.update(cx, |editor, cx| editor.set_props(props, window, cx))
        });
        self.settle();
    }

    fn events(&mut self) -> Vec<TagEditorEvent> {
        self.window
            .update(&mut self.cx, |host, _, _| host.events.clone())
            .unwrap()
    }
}

#[gpui::test]
fn an_editor_chip_is_as_high_with_an_icon_and_colours_as_without(cx: &mut TestAppContext) {
    let mut fx = EditorFixture::new(&["dana", "cat", "blond", "sand"], &[1, 3], cx);
    let metrics = TagChipSize::Editor.metrics();
    let mut widths = Vec::new();
    for index in 0..4 {
        let chip = fx
            .cx
            .debug_bounds(leak(tag_editor::chip_selector(index)))
            .expect("a chip");
        assert_eq!(f32::from(chip.size.height), metrics.height, "chip {index}");
        widths.push(f32::from(chip.size.width));
        let icon = fx.cx.debug_bounds(leak(tag_editor::icon_selector(index)));
        // The tags with an icon draw it round at the class's size; the others none.
        match index {
            0 | 2 => {
                let icon = icon.expect("an icon");
                assert_eq!(f32::from(icon.size.width), metrics.icon);
                assert_eq!(f32::from(icon.size.height), metrics.icon);
                assert!(chip.contains(&icon.center()));
            }
            _ => assert!(icon.is_none(), "chip {index}"),
        }
    }
    // Both pictures were fetched and decoded.
    let icons = fx.icons();
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).cached_images()), 2);
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).decoding()), 0);
    assert!(fx.cx.update(|_, cx| icons.read(cx).image((1, 1)).is_some()));
    assert!(widths.iter().all(|width| *width > 0.0));
}

#[gpui::test]
fn the_remove_button_of_a_coloured_chip_with_an_icon_still_removes(cx: &mut TestAppContext) {
    let mut fx = EditorFixture::new(&["dana", "cat"], &[1], cx);
    for index in 0..2 {
        assert!(fx
            .cx
            .debug_bounds(leak(tag_editor::remove_selector(index)))
            .is_some());
    }
    let at = fx
        .cx
        .debug_bounds(leak(tag_editor::remove_selector(0)))
        .unwrap()
        .center();
    fx.cx.simulate_click(at, Modifiers::none());
    fx.settle();
    assert_eq!(fx.events(), [TagEditorEvent::RemoveTag("dana".into())]);
}

#[gpui::test]
fn icons_are_fetched_once_however_often_the_view_draws(cx: &mut TestAppContext) {
    // Tag 3's icon is not served: its fetch comes back without it.
    let mut fx = EditorFixture::new(&["dana", "blond"], &[1], cx);
    let after_first = fetches(&fx.backend);
    assert!(after_first >= 1);
    for _ in 0..8 {
        fx.redraw();
    }
    assert_eq!(
        fetches(&fx.backend),
        after_first,
        "a tag whose icon is missing is not demanded again by every frame"
    );
    // Its chip keeps the place of the icon and draws a disc there.
    assert!(fx
        .cx
        .debug_bounds(leak(tag_editor::icon_selector(1)))
        .is_some());
    let icons = fx.icons();
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).cached_images()), 1);
    // Only the omitted icon stays asked for.
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).demanded()), 1);
}

#[gpui::test]
fn the_cache_is_bounded_in_bytes_and_a_dropped_picture_leaves_the_atlas(cx: &mut TestAppContext) {
    let mut fx = EditorFixture::new(&["dana"], &[1, 3], cx);
    let icons = fx.icons();
    icons.update(&mut fx.cx, |icons, _| {
        icons.set_budget(DECODED_ICON_BYTES + 1)
    });
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).cached_images()), 1);
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).released_textures()), 0);

    // Another icon needs the room: the first picture is the least recently shown.
    fx.set_tags(&["blond"]);
    fx.redraw();
    let (images, bytes, released, retired) = fx.cx.update(|_, cx| {
        let icons = icons.read(cx);
        (
            icons.cached_images(),
            icons.cached_bytes(),
            icons.released_textures(),
            icons.retired_pictures(),
        )
    });
    assert_eq!((images, bytes), (1, DECODED_ICON_BYTES));
    assert_eq!(released, 1, "its texture was taken out of the atlas");
    assert_eq!(retired, 0);
    assert!(fx.cx.update(|_, cx| icons.read(cx).image((1, 1)).is_none()));
    assert!(fx.cx.update(|_, cx| icons.read(cx).image((3, 2)).is_some()));
}

#[gpui::test]
fn the_pictures_go_when_the_client_drops_their_bytes(cx: &mut TestAppContext) {
    let mut fx = EditorFixture::new(&["dana", "blond"], &[1, 3], cx);
    let icons = fx.icons();
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).cached_images()), 2);
    let fetched = fetches(&fx.backend);

    // The library was replaced: every icon of the client goes.
    let runtime = fx.runtime.clone();
    fx.cx.update(|_, cx| {
        runtime.update(cx, |runtime, cx| {
            runtime.send(RuntimeInput::TagIcons(TagIconsInput::Reset), cx)
        })
    });
    fx.settle();
    fx.redraw();
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).cached_images()), 0);
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).released_textures()), 2);
    assert_eq!(
        fetches(&fx.backend),
        fetched,
        "nothing is fetched again by itself"
    );
    // The chips keep the discs.
    assert!(fx
        .cx
        .debug_bounds(leak(tag_editor::icon_selector(0)))
        .is_some());
}

#[gpui::test]
fn a_picture_on_screen_survives_the_clients_eviction_of_its_bytes(cx: &mut TestAppContext) {
    // Two icons of 2.5 MiB are more than the client's 4 MiB of PNG bytes hold.
    const PAD: usize = 5 * 1024 * 1024 / 2;
    let backend = backend_with(vocabulary(), &[1, 3], PAD, Arc::new(AtomicBool::new(false)));
    let mut fx = EditorFixture::with_backend(&["dana", "blond"], backend, cx);
    let runtime = fx.runtime.clone();
    let client_len = |fx: &mut EditorFixture| {
        let runtime = runtime.clone();
        fx.cx
            .update(|_, cx| runtime.read(cx).model().tag_icons().cached_len())
    };
    assert_eq!(client_len(&mut fx), 1, "the client could keep only one");
    let icons = fx.icons();
    assert_eq!(
        fx.cx.update(|_, cx| icons.read(cx).cached_images()),
        2,
        "both pictures are on screen"
    );
    let fetched = fetches(&fx.backend);
    for _ in 0..6 {
        fx.redraw();
    }
    // Nothing was dropped, decoded again or fetched again: no loop between the caches.
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).cached_images()), 2);
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).released_textures()), 0);
    assert_eq!(fetches(&fx.backend), fetched);
    assert!(fx.cx.update(|_, cx| icons.read(cx).image((1, 1)).is_some()));
    assert!(fx.cx.update(|_, cx| icons.read(cx).image((3, 2)).is_some()));
}

#[gpui::test]
fn a_picture_the_adapter_evicts_is_demanded_again_when_the_client_lost_its_bytes(
    cx: &mut TestAppContext,
) {
    const PAD: usize = 5 * 1024 * 1024 / 2;
    let backend = backend_with(vocabulary(), &[1, 3], PAD, Arc::new(AtomicBool::new(false)));
    let mut fx = EditorFixture::with_backend(&["dana"], backend, cx);
    let icons = fx.icons();
    icons.update(&mut fx.cx, |icons, _| {
        icons.set_budget(DECODED_ICON_BYTES + 1)
    });
    assert!(fx.cx.update(|_, cx| icons.read(cx).image((1, 1)).is_some()));

    // The other icon's bytes push dana's out of the client, and its picture pushes
    // dana's out of the adapter: nothing holds dana's icon any more.
    fx.set_tags(&["blond"]);
    fx.redraw();
    assert!(fx.cx.update(|_, cx| icons.read(cx).image((3, 2)).is_some()));
    assert!(fx.cx.update(|_, cx| icons.read(cx).image((1, 1)).is_none()));
    let fetched = fetches(&fx.backend);

    // Drawing dana again demands the bytes again, once, and the picture returns.
    fx.set_tags(&["dana"]);
    for _ in 0..4 {
        fx.redraw();
    }
    assert_eq!(fetches(&fx.backend), fetched + 1);
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).cached_images()), 1);
    assert!(fx.cx.update(|_, cx| icons.read(cx).image((1, 1)).is_some()));
}

#[gpui::test]
fn a_failed_fetch_is_demanded_again_after_a_delay_and_not_by_every_frame(cx: &mut TestAppContext) {
    let failing = Arc::new(AtomicBool::new(true));
    let backend = backend_with(vocabulary(), &[1, 3], 0, failing.clone());
    let mut fx = EditorFixture::with_backend(&["dana", "blond"], backend, cx);
    let icons = fx.icons();
    let failed = fetches(&fx.backend);
    assert!(failed >= 1);
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).cached_images()), 0);
    for _ in 0..6 {
        fx.redraw();
    }
    assert_eq!(fetches(&fx.backend), failed, "no fetch inside the delay");

    // The backend recovers, but the delay has not ended.
    failing.store(false, Ordering::Relaxed);
    fx.clock.advance_clock(Duration::from_millis(1500));
    fx.settle();
    fx.redraw();
    assert_eq!(fetches(&fx.backend), failed);
    // After it, the next draw demands once and the pictures come.
    fx.clock.advance_clock(Duration::from_millis(600));
    fx.settle();
    fx.redraw();
    assert_eq!(fetches(&fx.backend), failed + 1);
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).cached_images()), 2);
    for _ in 0..4 {
        fx.redraw();
    }
    assert_eq!(fetches(&fx.backend), failed + 1);
}

#[gpui::test]
fn bytes_delivered_by_another_fetch_end_the_retry_delay(cx: &mut TestAppContext) {
    let failing = Arc::new(AtomicBool::new(true));
    let backend = backend_with(vocabulary(), &[1, 3], 0, failing.clone());
    let mut fx = EditorFixture::with_backend(&["dana", "blond"], backend, cx);
    let icons = fx.icons();
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).cached_images()), 0);

    // The backend recovers and the client fetches again (a vocabulary change or a
    // demand of another view does it) before the delay of 2 s has ended.
    failing.store(false, Ordering::Relaxed);
    let runtime = fx.runtime.clone();
    fx.cx.update(|_, cx| {
        runtime.update(cx, |runtime, cx| {
            runtime.send(
                RuntimeInput::TagIcons(TagIconsInput::Demand(vec![1, 3])),
                cx,
            )
        })
    });
    fx.settle();
    fx.redraw();
    assert_eq!(
        fx.cx.update(|_, cx| icons.read(cx).cached_images()),
        2,
        "the pictures decode at once, without waiting for the timer"
    );
}

#[gpui::test]
fn an_icon_declaring_more_than_the_icon_size_is_refused(cx: &mut TestAppContext) {
    use media_tagger_gpui::thumbs::decode_png_picture;
    let renderer = cx.update(|cx| cx.svg_renderer());
    let color = [10, 20, 30, 255];
    assert!(decode_png_picture(sized_png(32, color, 0), renderer.clone()).is_some());
    assert!(decode_png_picture(sized_png(33, color, 0), renderer.clone()).is_none());
    // A 64 px icon of an earlier build, still stored in a development profile.
    assert!(decode_png_picture(sized_png(64, color, 0), renderer.clone()).is_none());
    assert!(decode_png_picture(sized_png(512, color, 0), renderer.clone()).is_none());
    // The texture is the icon and a border of its edge pixels on every side.
    let (picture, bytes) = decode_png_picture(sized_png(32, color, 0), renderer.clone()).unwrap();
    assert_eq!(
        (picture.size(0).width.0, picture.size(0).height.0),
        (34, 34)
    );
    assert_eq!(bytes, 34 * 34 * 4);
    // A header that declares 4 billion pixels a side is refused before any decode.
    let mut huge = sized_png(8, color, 0);
    huge[16..24].copy_from_slice(&[0xff; 8]);
    assert!(decode_png_picture(huge, renderer.clone()).is_none());
    // Too short to have a header, and no PNG at all.
    assert!(decode_png_picture(vec![0x89, b'P', b'N', b'G'], renderer.clone()).is_none());
    assert!(decode_png_picture(vec![0; 64], renderer).is_none());
}

#[gpui::test]
fn an_icon_of_an_earlier_size_is_refused_once_and_keeps_the_disc(cx: &mut TestAppContext) {
    // A 64 px icon that a build before the 32 px size left in a development profile.
    let backend = backend_sized(
        vocabulary(),
        &[1, 3],
        64,
        0,
        Arc::new(AtomicBool::new(false)),
    );
    let mut fx = EditorFixture::with_backend(&["dana", "blond"], backend, cx);
    let icons = fx.icons();
    let fetched = fetches(&fx.backend);
    assert!(fetched >= 1);
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).cached_images()), 0);
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).decoding()), 0);
    // The chip keeps its icon's place, drawn as the disc.
    let icon = fx
        .cx
        .debug_bounds(leak(tag_editor::icon_selector(0)))
        .expect("the place of the icon");
    assert_eq!(
        f32::from(icon.size.width),
        TagChipSize::Editor.metrics().icon
    );
    // Frames neither decode it again nor fetch it again.
    for _ in 0..5 {
        fx.redraw();
    }
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).cached_images()), 0);
    assert_eq!(fx.cx.update(|_, cx| icons.read(cx).decoding()), 0);
    assert_eq!(fetches(&fx.backend), fetched);
}

// ---- the shell: the search field and the tag list ----

struct ShellFixture {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
}

fn open(
    fixture: &ShellFixture,
    cx: &mut TestAppContext,
) -> (WindowHandle<ShellView>, VisualTestContext) {
    let parts = parts(&fixture.backend, &fixture.executor);
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_main_window(profile::E2E, parts, cx)
        })
        .expect("open the main window");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    settle(fixture, &mut cx);
    (window, cx)
}

fn settle(fixture: &ShellFixture, cx: &mut VisualTestContext) {
    for _ in 0..2 {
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

fn shell_fixture(tags: Vec<TagInfo>, served: &'static [i64]) -> ShellFixture {
    ShellFixture {
        backend: backend(tags, served),
        executor: Arc::new(ManualExecutor::new()),
    }
}

#[gpui::test]
fn search_chips_carry_the_icon_at_the_size_of_the_search_class(cx: &mut TestAppContext) {
    let fixture = shell_fixture(vocabulary(), &[1, 3]);
    let (_window, mut cx) = open(&fixture, cx);
    cx.simulate_keystrokes("ctrl-k");
    cx.simulate_input("dana cat -blond ");
    settle(&fixture, &mut cx);

    let metrics = TagChipSize::Search.metrics();
    for (index, has_icon) in [(0, true), (1, false), (2, true)] {
        let chip = cx
            .debug_bounds(leak(search::chip_selector(index)))
            .expect("a chip");
        assert_eq!(f32::from(chip.size.height), metrics.height, "chip {index}");
        let icon = cx.debug_bounds(leak(search::chip_icon_selector(index)));
        assert_eq!(icon.is_some(), has_icon, "chip {index}");
        if let Some(icon) = icon {
            assert_eq!(f32::from(icon.size.width), metrics.icon);
        }
        // The × keeps its place at the end of the chip.
        let remove = cx
            .debug_bounds(leak(search::chip_remove_selector(index)))
            .expect("the ×");
        assert_eq!(f32::from(remove.size.width), metrics.remove_size);
        assert!(remove.right() <= chip.right());
    }
    // The excluded tag is the third chip.
    assert_eq!(search_chip_kinds(&fixture), ["Tag", "Tag", "NegatedTag"]);
}

fn search_chip_kinds(_fixture: &ShellFixture) -> Vec<&'static str> {
    use media_tagger_client::search::{split_draft, ChipKind};
    split_draft("dana cat -blond ")
        .chips
        .iter()
        .map(|chip| match chip.kind {
            ChipKind::Tag => "Tag",
            ChipKind::NegatedTag => "NegatedTag",
            ChipKind::Operator => "Operator",
        })
        .collect()
}

#[gpui::test]
fn suggestion_rows_show_the_icon_of_the_tag(cx: &mut TestAppContext) {
    let fixture = shell_fixture(vocabulary(), &[1, 3]);
    let (_window, mut cx) = open(&fixture, cx);
    cx.simulate_keystrokes("ctrl-k");
    cx.simulate_input("d");
    settle(&fixture, &mut cx);
    cx.simulate_input("a");
    settle(&fixture, &mut cx);

    // "da" matches dana (an icon) and sand; the first row is the one with the icon.
    let mut with_icon = 0;
    let mut rows = 0;
    for index in 0..4 {
        if cx
            .debug_bounds(leak(search::option_selector(index)))
            .is_none()
        {
            break;
        }
        rows += 1;
        if cx
            .debug_bounds(leak(format!("{}-icon", search::option_selector(index))))
            .is_some()
        {
            with_icon += 1;
        }
    }
    assert!(rows >= 1);
    assert_eq!(with_icon, 1, "only dana has an icon");
}

#[gpui::test]
fn the_tag_list_packs_buttons_with_icons_inside_its_width(cx: &mut TestAppContext) {
    // Many tags with an icon each, so the rows must account for the icons' width.
    let tags: Vec<TagInfo> = (1..=40)
        .map(|id| TagInfo {
            icon_version: Some(id),
            ..TagInfo::plain(id, format!("tag{id:02}x"))
        })
        .collect();
    let fixture = shell_fixture(tags, &[]);
    let (_window, mut cx) = open(&fixture, cx);
    let launcher = cx
        .debug_bounds(tag_list::LAUNCHER_ID)
        .expect("the launcher")
        .center();
    cx.simulate_click(launcher, Modifiers::none());
    settle(&fixture, &mut cx);

    let list = cx.debug_bounds(tag_list::LIST_SELECTOR).expect("the list");
    let metrics = TagChipSize::List.metrics();
    let mut drawn = 0;
    let mut tops = Vec::new();
    for index in 0..40 {
        let Some(chip) = cx.debug_bounds(leak(tag_list::chip_selector(index))) else {
            break;
        };
        drawn += 1;
        assert!(
            chip.right() <= list.right(),
            "chip {index} stays inside the list: {chip:?} {list:?}"
        );
        assert_eq!(f32::from(chip.size.height), metrics.height);
        let icon = cx
            .debug_bounds(leak(tag_list::chip_icon_selector(index)))
            .expect("an icon place");
        assert_eq!(f32::from(icon.size.width), metrics.icon);
        assert!(chip.contains(&icon.center()));
        tops.push(f32::from(chip.top()));
    }
    assert!(drawn >= 8, "{drawn} buttons are drawn");
    // Buttons wider than their text by the icon wrap into more than one row.
    let rows = {
        let mut rows = tops.clone();
        rows.dedup_by(|a, b| (*a - *b).abs() < 1.0);
        rows.len()
    };
    assert!(rows >= 2, "{rows} rows");
    // Two buttons of a row stand a gap apart.
    let first = cx.debug_bounds(leak(tag_list::chip_selector(0))).unwrap();
    let second = cx.debug_bounds(leak(tag_list::chip_selector(1))).unwrap();
    assert!((f32::from(second.left() - first.right()) - list_chip::GAP).abs() < 0.5);
}

#[gpui::test]
fn the_tag_list_counts_every_icon_it_draws_once(cx: &mut TestAppContext) {
    let tags: Vec<TagInfo> = (1..=6)
        .map(|id| TagInfo {
            icon_version: Some(id),
            ..TagInfo::plain(id, format!("t{id}"))
        })
        .collect();
    let fixture = shell_fixture(tags, &[1, 2, 3, 4, 5, 6]);
    let (_window, mut cx) = open(&fixture, cx);
    let launcher = cx.debug_bounds(tag_list::LAUNCHER_ID).unwrap().center();
    cx.simulate_click(launcher, Modifiers::none());
    settle(&fixture, &mut cx);
    let fetched = fetches(&fixture.backend);
    for _ in 0..6 {
        cx.update(|window, _| window.refresh());
        settle(&fixture, &mut cx);
    }
    assert_eq!(fetches(&fixture.backend), fetched);
}
