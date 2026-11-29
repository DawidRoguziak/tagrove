# Tagrove Flathub preparation notes

These are generated technical notes for the maintainer, not a submission PR
description. Flathub currently requires the human maintainer to author and open
submission interactions and disclose generated application or packaging material.

Tagrove browses and tags local image, GIF and video collections. Its interface is
drawn with GPUI (the Zed editor's UI framework, Apache-2.0) and plays video with
libmpv. Application code is GPL-3.0-or-later.

The manifest targets x86_64 and the Freedesktop 25.08 runtime. Rust dependencies come from the release
lock file: crates.io archives and Git sources of the Zed repository and the
repositories its pinned commit pins, each at a full commit; they compile without
network access. libmpv, ffmpeg and ffprobe are built from pinned sources. Graphics
support (Vulkan, EGL) comes from the runtime and the host's drivers.

Home and removable-media access support scanning collections in place.
Writable access supports user-requested rename/delete operations. Wayland,
fallback X11, IPC, graphics devices and PulseAudio support the desktop and
native video player.

The configured publisher is Tagrove, with the publication identity and repository
in publisher.json. Before submitting, add the release archive and digest, release
reference/date, screenshot links, and links to actual package-verification results. Confirm ownership of the app ID and source
availability for the bundled dependencies. Run a full build and linter against
the actual public release before submitting.

The packaging implementation and these notes were produced with an AI coding
assistant. Review and disclose that assistance according to Flathub's current
submission policy. Include the tests actually run and any remaining limitations.
