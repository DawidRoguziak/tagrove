#!/usr/bin/env bash
set -euo pipefail
for binary in "$@"; do
  file "$binary" | grep -q 'ELF 64-bit.*x86-64'
  dependencies="$(ldd "$binary")"
  printf '%s\n%s\n' "$binary" "$dependencies"
  if grep -q 'not found' <<< "$dependencies"; then exit 1; fi
done
ldd "$1" | grep 'libmpv'
# The GPUI binary draws without GTK and WebKitGTK.
# (An explicit test: `set -e` ignores the status of a pipeline negated with `!`.)
if ldd "$1" | grep -E 'libgtk-3|libwebkit2gtk'; then
  echo "$1 links GTK or WebKitGTK" >&2
  exit 1
fi
"$2" -v error -f lavfi -i color=c=red:s=64x64 -frames:v 1 -y /tmp/tagrove-package-frame.png
# AV1 decodes in software: the native av1 decoder of FFmpeg needs a hardware decoder.
if ! "$2" -hide_banner -decoders | grep -q ' libdav1d '; then
  echo "$2 has no libdav1d decoder (AV1)" >&2
  exit 1
fi
"$3" -v error -show_entries stream=width,height /tmp/tagrove-package-frame.png
