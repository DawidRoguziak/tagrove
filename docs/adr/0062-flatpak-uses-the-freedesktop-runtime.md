# 0062: The Flatpak uses the Freedesktop runtime, not GNOME

- Status: Accepted
- Date: 2026-11-29
- Areas: packaging, dependencies
- Related: [Linux packaging](../development/linux-packaging.md), [ADR 0061](0061-packages-ship-the-gpui-binary-with-git-sources-in-the-flatpak.md)

## Context

The Flatpak manifest used `org.gnome.Platform`/`org.gnome.Sdk` 50 because the Tauri binary linked WebKitGTK and GTK, which only the GNOME runtime carries. ADR 0061 kept that runtime for the GPUI binary and deferred the change. The GPUI binary links none of GTK, WebKitGTK or GLib-based UI libraries: it needs X11/xcb, Wayland, xkbcommon, Fontconfig/FreeType and the Vulkan loader (EGL fallback), all in the Freedesktop runtime. libass, ffmpeg, libplacebo and mpv are built from pinned sources by `packaging/flatpak/media.json` against libraries the Freedesktop SDK carries (PulseAudio, Mesa EGL/libdrm, Opus, Vorbis, GnuTLS, HarfBuzz, FriBidi, zlib, bzip2, xz). GNOME 50 is itself built on Freedesktop 25.08.

## Options considered

1. **Keep GNOME 50.** Works, but makes users without it download a larger runtime for libraries the application never loads.
2. **Freedesktop 25.08.** The base the GNOME runtime extends; everything the binary and the media modules need.

## Decision

`packaging/flatpak/generate.py` sets `runtime` `org.freedesktop.Platform`, `sdk` `org.freedesktop.Sdk`, `runtime-version` `25.08`. `Dockerfile.flatpak` and `packaging/tests/Dockerfile.flatpak-smoke` use `ghcr.io/flathub-infra/flatpak-github-actions:freedesktop-25.08`, pinned by digest. `finish-args` and the media modules are unchanged. `packaging/tests/test_packaging.py` checks the runtime, SDK and version of the generated manifest.

## Consequences

- Installing the Flatpak no longer pulls the GNOME runtime.
- The smoke images keep `xdg-desktop-portal-gtk` and `XDG_CURRENT_DESKTOP=GNOME` on the host side: that is the portal backend that serves the folder dialog, not a runtime dependency of the application.
- Whether every module of `media.json` builds against the Freedesktop SDK is proven only by a Docker Flatpak build, which has not run yet.
