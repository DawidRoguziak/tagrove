#!/usr/bin/env bash
set -euo pipefail
# The AppImage of the GPUI binary (ADR 0061): linuxdeploy assembles the AppDir from the
# release binary, the desktop entry, the icon and the extra files below, and
# linuxdeploy-plugin-appimage makes the image with the pinned type-2 runtime. Vulkan
# loaders and drivers always come from the host.
mkdir -p .packaging
python3 - <<'PYTHON'
import importlib.util, json
from pathlib import Path
root = Path.cwd()
spec = importlib.util.spec_from_file_location("generate", root / "packaging/flatpak/generate.py")
generate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(generate)
publisher = json.loads((root / "packaging/flatpak/publisher.json").read_text())
publisher = generate.build_publisher(root, publisher)
metadata = generate.metadata(root, publisher).replace(publisher["appId"] + ".desktop", "Tagrove.desktop")
(root / ".packaging/Tagrove.appdata.xml").write_text(metadata)
desktop = generate.desktop_entry(root, publisher["appId"]).replace("Icon=" + publisher["appId"], "Icon=tagrove")
(root / ".packaging/Tagrove.desktop").write_text(desktop)
PYTHON
python3 packaging/linux/notices.py .packaging/dependencies
MEDIATAGGER_GPUI_IDENTIFIER=com.example.mediatagger cargo build --manifest-path src-gpui/Cargo.toml \
  --locked --offline --release -p media_tagger_gpui
[[ "$(src-gpui/target/release/media_tagger_gpui --identifier)" == com.example.mediatagger ]]
appdir="$PWD/.packaging/AppDir"
rm -rf "$appdir"
install -Dm755 src-gpui/target/release/media_tagger_gpui "$appdir/usr/bin/media_tagger"
install -Dm755 /usr/bin/ffmpeg "$appdir/usr/bin/ffmpeg"
install -Dm755 /usr/bin/ffprobe "$appdir/usr/bin/ffprobe"
install -Dm644 LICENSE "$appdir/usr/share/licenses/tagrove/LICENSE"
cp -a packaging/linux/licenses "$appdir/usr/share/licenses/tagrove/packaging"
cp -a .packaging/dependencies "$appdir/usr/share/licenses/tagrove/dependencies"
install -Dm644 .packaging/Tagrove.appdata.xml "$appdir/usr/share/metainfo/Tagrove.appdata.xml"
mkdir -p "$appdir/usr/share"
cp -a /usr/share/mime "$appdir/usr/share/mime"
for size in 32 64 128 256 512; do
  install -Dm644 "packaging/linux/icons/${size}x${size}.png" "$appdir/usr/share/icons/hicolor/${size}x${size}/apps/tagrove.png"
done
mkdir -p .packaging/out
cd .packaging/out
export LDAI_RUNTIME_FILE=/opt/appimage-tools/runtime-x86_64
export LINUXDEPLOY_OUTPUT_VERSION
LINUXDEPLOY_OUTPUT_VERSION="$(python3 -c 'import tomllib; print(tomllib.load(open("../../src-gpui/Cargo.toml", "rb"))["workspace"]["package"]["version"])')"
cp /opt/appimage-tools/linuxdeploy-plugin-appimage.AppImage /opt/appimage-tools/linuxdeploy-plugin-appimage-x86_64.AppImage
PATH="/opt/appimage-tools:$PATH" /opt/appimage-tools/linuxdeploy-x86_64.AppImage --appimage-extract-and-run \
  --appdir "$appdir" \
  --executable "$appdir/usr/bin/media_tagger" \
  --executable "$appdir/usr/bin/ffmpeg" --executable "$appdir/usr/bin/ffprobe" \
  --desktop-file ../Tagrove.desktop \
  --icon-file ../../packaging/linux/icons/256x256.png --icon-filename tagrove \
  --exclude-library 'libvulkan.so*' \
  --output appimage
cd ../..
bash packaging/linux/export-appimage.sh
