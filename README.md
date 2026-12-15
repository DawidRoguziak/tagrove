<div align="center">

<img src="packaging/linux/icons/128x128.png" alt="Tagrove logo" width="112">

# Tagrove

**Browse, tag and rediscover huge local media collections, without the cloud.**

A fast native desktop app for images, GIFs and videos, with tags, categories,
favorites and media groups. Written in Rust on GPUI, the UI framework of the Zed editor.

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)
![Platform: Linux](https://img.shields.io/badge/platform-Linux-informational)
![Rust](https://img.shields.io/badge/rust-1.98-orange)
![Version](https://img.shields.io/badge/version-0.1.1-success)

<img src="github-assets/02-gallery.png" alt="Tagrove gallery with a grid of neon artwork and winter landscapes" width="100%">

</div>

## Why Tagrove

- **Your files stay where they are.** Tagrove indexes folders in place and never uploads your media. Files change only when you ask, for example to rename or delete a duplicate.
- **Built for big libraries.** A virtual grid and paged queries over SQLite keep scrolling smooth, even with a million results.
- **Tags that mean something.** Categories, colors, circular icons and meta-tags turn a flat tag list into a real vocabulary.
- **Everything moves.** GIFs, WebP and APNG animate right in the grid, and videos play in the lightbox through libmpv.
- **Native and fast.** One Rust binary, drawn on the GPU with Vulkan (EGL fallback). No browser engine inside.
- **Made for you.** Light and Dark modes, 4 color palettes, adjustable motion and 11 interface languages.

---

## A quick tour

### 📁 Add your folders
Attach any local folder in **Settings → Scan settings** and Tagrove indexes it in the background. You can rescan by hand or on every start, and thumbnails are rendered with ffmpeg.

<img src="github-assets/01-folders.png" alt="Scan settings with an attached folder and a finished scan" width="100%">

### 🖼️ Browse & resize
A full-bleed square grid that stays responsive however big the library gets. Drag the tile-size slider or use **Ctrl + Wheel** to change density. A timeline rail jumps straight to any month.

<img src="github-assets/02-gallery.png" alt="Gallery grid" width="100%">

### 🔎 Instant tag search
Press **Ctrl + K** and type. Live suggestions complete tag names, and every term becomes a chip. Prefix a tag with `-` to exclude it, or use `tags:0` to find untagged media.

<img src="github-assets/03-search.png" alt="Search bar with neon and -animal chips and a live suggestion" width="100%">

### 🏷️ Visual tag list
Open **Tag list** to see every tag grouped by category, in its own colors. Click a tag once to include it, double-click to exclude it, then apply.

<img src="github-assets/04-tag-list.png" alt="Tag list dialog with mist included and road excluded" width="100%">

### 🌌 Darkroom lightbox
Click any item for a distraction-free view. Step through items with **← / →**, zoom with the wheel and drag to pan. The inspector beside the image shows the file's details and tags.

<img src="github-assets/05-lightbox.png" alt="Lightbox showing a snowy mountain lake with the inspector open" width="100%">

### ✍️ Fast inline tagging
Tag without leaving the lightbox. Each category has its own field with suggestions from your vocabulary, and the buckets fold away when you don't need them.

<img src="github-assets/06-tagging.png" alt="Lightbox inspector suggesting the tag mountains while typing" width="100%">

### ❤️ Favorites & filters
Heart standout pieces straight from the grid or the lightbox. **Favorites only** and the media tabs (All, Images, GIF, Video) narrow the view in one click.

<img src="github-assets/07-favorites.png" alt="Gallery filtered to favorites only" width="100%">

### ✅ Bulk selection & tagging
Turn on **Bulk actions** to select with clicks, Shift-ranges or a drag marquee. The floating dock tags or favorites the whole selection at once.

<img src="github-assets/08-bulk.png" alt="Nine selected tiles and the bulk dock adding the tag showcase" width="100%">

### 🧩 Media groups & custom order
Link related shots into a **media group** from the bulk dock and drag them into the order you want. Grouped tiles sit together in the gallery inside one shared frame.

<img src="github-assets/09-groups.png" alt="Bulk dock group tab with a group key and a reorderable board of three items" width="100%">

### 🎨 Custom tags & categories
In **Settings → Tags**, give every tag a category, a color from quick swatches or a full RGBA picker, a circular icon and meta-tags. Searching for a meta-tag also finds the tags linked to it.

<img src="github-assets/10-tags-v2.png" alt="Tag editor with category, color swatches and the advanced RGBA picker" width="100%">

### 🧹 Resolve files with the same name
The **Duplicate manager** finds files with the same name across your folders, even when their contents differ. Queue a rename or a delete for each file, then apply them all at once after a confirmation.

<img src="github-assets/11-duplicates.png" alt="Duplicate resolver with a queued delete and a queued rename" width="100%">

### 🌗 Themes, palettes & a guided tour
Choose Light or Dark mode, four palettes (Indigo & Amber, Primer, Obsidian, Teal & Coral), your motion preference and one of 11 languages. A built-in quick tour introduces every feature and can be replayed from **Settings → About**.

<img src="github-assets/12-appearance.png" alt="Appearance settings in light mode with the Teal & Coral palette" width="100%">

---

## License & privacy

Tagrove is free software, licensed under [GPL-3.0-or-later](LICENSE). Third-party components keep their own licenses; see [licenses and corresponding sources](docs/development/linux-packaging.md#licenses-and-corresponding-sources).

Everything stays on your machine: the library is a local SQLite database, with no account, no cloud service and no telemetry. Tagrove can rename and permanently delete files, so **back up your media** before bulk changes. Read the [privacy notice](PRIVACY.md) for details. The license and privacy notice are also available offline in **Settings → About**.

Questions, ideas and bug reports are welcome in [GitHub issues](https://github.com/DawidRoguziak/tagrove/issues). Please use synthetic examples, and remove private paths and media from reports.

---

## Installation & building

Tagrove targets **Linux x86_64**. Builds are made from source.

### Requirements

- The Rust toolchain pinned in [`rust-toolchain.toml`](rust-toolchain.toml) (Rust 1.98).
- GPUI build dependencies: `libxkbcommon` (with X11), `libxcb`, Wayland, Fontconfig and FreeType.
- `libmpv` for video playback, and `ffmpeg` / `ffprobe` for thumbnails and probing.
- A working Vulkan or EGL driver at run time.

On Arch / CachyOS:

```bash
sudo pacman -S rustup mpv libxkbcommon libxkbcommon-x11 libxcb wayland fontconfig vulkan-icd-loader ffmpeg
```

### Build and run

Run every command from the repository root:

```bash
# Development build with its own, separate data profile
cargo xtask gpui:dev

# Optimized release binary: src-gpui/target/release/media_tagger_gpui
cargo xtask build:release

# List every developer command
cargo xtask help
```

The development and test builds keep their data apart from the release library, so experimenting never touches your real collection.

### Linux packages (Flatpak, AppImage, native)

Packages are built in Docker:

```bash
./scripts/build-linux-docker.sh --format flatpak    # or: appimage | native
flatpak install --user ./artifacts/linux/flatpak/Tagrove-*.flatpak
```

More detail: [setup and build](docs/development/setup-and-build.md) · [Linux packaging](docs/development/linux-packaging.md) · [architecture](docs/architecture/system-overview.md) · [testing](docs/development/testing.md)
