# Tag icon from the clipboard (Ctrl+V)

Status: implemented (2026-12-09). Standalone plan, not a port epic.

## Goal

In the tag editor dialog (settings → Tags → edit a tag, section "Icon"), besides
"Choose image…" the user can press **Ctrl+V** to set the tag's icon from a picture on
the clipboard. The result is the same as choosing a file: the core cuts the centred
square, scales it to 32 px and stores a new `icon_version`.

## How it works today

- Button `settings.tags.editor.chooseIcon` → `TagsCommand::ChooseIcon`
  (`media_tagger_client/src/settings/tags.rs`) → `PathDialogRequest` → the adapter's
  `prompt_for_paths` (`media_tagger_gpui/src/runtime.rs`) → `TagsInput::IconPicked` →
  `Write::TagIcon { tag_id, path }` → `TagsCall::SetIcon` → port
  `Backend::set_tag_icon(tag_id, path: String)`.
- Core: `usecases/tags.rs::set_tag_icon_service` = `read_icon_source(path)`
  (file checks, `MAX_TAG_ICON_SOURCE_BYTES` 32 MiB) → `encode_tag_icon(&[u8])`
  (PNG/JPEG/WebP/GIF, `MAX_TAG_ICON_SOURCE_PIXELS`, 32 px PNG) → `db::set_tag_icon`.
- `encode_tag_icon` already works on bytes; only the source differs.

## Decisions

1. **Bytes go through the port, no temporary file.** New additive port method
   `set_tag_icon_bytes(tag_id: i64, bytes: Vec<u8>) -> BackendResult<TagInfo>`, core use
   case `set_tag_icon_bytes_service`: refuses `bytes.len() > MAX_TAG_ICON_SOURCE_BYTES`
   with `ICON_FILE_TOO_LARGE`, then the same `encode_tag_icon` + `db::set_tag_icon`.
   Additive port change → no ADR (docs/adr/README.md criteria); the port table in
   `docs/subsystems/search-tags-and-media-groups.md` gets the row.
2. **What the clipboard may hold** (read on the UI thread with `cx.read_from_clipboard()`,
   which only copies bytes; decoding stays in the core on the executor):
   - `ClipboardEntry::Image` with format Png/Jpeg/Webp/Gif → `set_tag_icon_bytes`;
     other formats (Bmp, Tiff, Svg, Ico) → notice "unsupported picture";
   - text that is exactly one `file://` URI or an absolute path (a file copied in a file
     manager) → the existing `set_tag_icon(path)`; the core's checks stay the guard;
   - anything else / empty → notice `settings.tags.editor.clipboardNoPicture`, no write.
   The adapter turns the clipboard into a client value
   `IconSource::{Bytes(Vec<u8>), Path(String), Unsupported, Empty}` so the client stays
   GUI-free and testable.
3. **Where Ctrl+V works.** The dialog opens with the focus in the name field, so:
   - focus on the dialog outside text fields (container, buttons, previews) → icon;
   - focus in a text field (name, meta-tags): text on the clipboard is pasted as text,
     as today. When the clipboard has **no text**, `TextInput::on_paste` calls
     `cx.propagate()` and the dialog's handler takes it as an icon paste. This is the
     one change in `ui/text_input.rs` (generic: "paste with no text propagates").
   Binding: `ctrl-v` → new action `PasteIcon` in the tag editor dialog's key context,
   registered through `media_tagger_client/src/shortcuts.rs` like other contexts.
4. **No new button** (the user asked for the shortcut). Discoverability: the hint
   `settings.tags.editor.iconHint` gets "… or paste with Ctrl+V". A "Paste" button can
   be added later in one step (same command).
5. **Same rules as the file dialog:** refused while `dialog_waiting`, while the editor is
   not loaded, during maintenance (the write queue waits like every other write), and
   one write at a time through the existing `Write` queue.

## Stage 0 — spike (Opus, 30 min, no commit)

The pinned GPUI rev (`d01b134c`) must read images from the Linux clipboard on X11 and
Wayland. Check in a dev session (`cargo xtask gpui:dev`) with a temporary log: copy an
image from a browser and from an image viewer, log `ClipboardItem::entries()`.
Questions: is `ClipboardEntry::Image` delivered; when a browser offers both
`image/png` and `text/html`, which entries arrive and in what order; what a file copied
in a file manager gives (`text/uri-list` as text?). **If images do not arrive**, stop and
come back to the user (options: a GPUI bump that adds it, or path-only support).

**Result (2026-12-09): images arrive, no GPUI bump needed.**

- X11 (private Xvfb, a GTK owner offering `image/png`, `jpeg`, `webp`, `bmp`, ...):
  one `ClipboardEntry::Image` with format `Png`.
- X11, a `file://` URI set as text: one `ClipboardEntry::String` with the URI.
- Wayland (the developer's session, a picture copied by the user): one
  `ClipboardEntry::Image` with format `Png` (358 KB). GPUI sees the Wayland selection
  only with a focused window, which the dialog always has.
- GPUI's own clipboard write offers text targets only, so a test cannot copy a picture
  with GPUI between two processes; window tests use the test platform's clipboard.
- Not checked: what a browser that offers both `text/html` and `image/png` gives on
  X11; the manual check at the end covers it.

## Stage 1 — core and port (Sonnet high)

- `media_tagger_core/src/usecases/tags.rs`: `set_tag_icon_bytes_service`; unit test:
  too large refused before decoding, valid PNG/JPEG gives a 32 px icon, garbage gives
  `ICON_UNREADABLE`.
- `media_tagger_client/src/backend.rs` method, `core_backend.rs` impl, `fake.rs`
  line in `fake_backend!`, port test in `backend/core_tests.rs`
  (`set_tag_icon_bytes_stores_a_32_pixel_png_that_get_tag_icons_reads`, refusals).
- Docs: port table row in `search-tags-and-media-groups.md`.
- Check: `cargo xtask test:backend`, `cargo xtask test:client`, clippy.

## Stage 2 — client model (Sonnet high)

- `settings/tags.rs`: `TagsCommand::PasteIcon(IconSource)`, `Write::TagIconBytes`,
  `TagsCall::SetIconBytes`; notices for `Empty`/`Unsupported` on `editor.notice`;
  a refusal answer shown like the file path's (`tags.errors.*`).
- Tests in `settings/tags/tests.rs` with `FakeBackend` + `ManualExecutor`: bytes → one
  `set_tag_icon_bytes` call and a published canonical `TagInfo`; path → `set_tag_icon`;
  empty → notice, no call; ignored while the icon dialog waits / no editor loaded;
  a late reply for another tag is dropped.
- Locales: new keys in all 11 locale JSONs (en canonical), `cargo xtask locale:check`.

## Stage 3 — adapter (Opus: focus/keys are the tricky part)

- `views/settings/tags.rs`: action `PasteIcon`, `on_action` on the dialog; reads the
  clipboard, builds `IconSource`, sends the command; disabled while `dialog_pending`.
- `ui/text_input.rs`: `on_paste` propagates when the clipboard has no text.
- Window tests (`tests/views/`, tag editor / settings tags window test): image on the
  test clipboard + Ctrl+V with focus on the Choose button → `set_tag_icon_bytes` called;
  focus in the name field with text on the clipboard → text pasted, no icon call;
  focus in the name field with only an image → icon set; text-input test: paste with an
  image-only clipboard leaves the field unchanged and propagates.
- E2E control surface: Ctrl+V completes asynchronously like the file answer; check that
  the idle rule covers the pending write (it should, the write queue already counts).
- Docs: `docs/subsystems/settings-operations.md` (tags page), `gpui-architecture.md`
  keyboard section if it lists the dialog's keys.

## Verification and what stays manual

- `cargo xtask test:rust`, `cargo xtask quality`.
- A real clipboard cannot be fed reliably on the driver's private Xvfb, so no E2E spec;
  manual check on the dev profile: copy from a browser, from an image viewer, a file
  from the file manager, text only, on X11 and on Wayland.
- /review-changes after every stage, then a commit per stage.

## As built

- Focus: a press on a part of the dialog that takes no focus does not move it, so in
  practice Ctrl+V is pressed in the name field. The text field is unchanged (a field
  never passes its keys on, so no application shortcut fires): the dialog's content
  takes the field's paste in the capture phase when the clipboard holds a picture and
  no text. A button or the header's × with
  the focus also pastes.
- The dialog's content (`ui::modal::Modal`) got `key_context`, `on_action` and `capture_action` for an
  owner's keys; the binding is `TagEditorDialog` ctrl-v / shift-insert → `PasteIcon`.
- Any icon write of one tag replaces a waiting one of the same tag, so a held Ctrl+V
  sends the first and the last picture only.
- The spike program was removed; the manual check on X11 and Wayland is in the app.
