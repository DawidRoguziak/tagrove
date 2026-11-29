#!/usr/bin/env bash
set -euo pipefail
export CARGO_HOME="$PWD/cargo-home"
# Every crate is already unpacked from the lockfile-derived sources: crates.io archives in
# cargo-vendor/, the reviewed Git repositories in cargo-git/. The enclosing Flatpak build
# sandbox has no network access. Git packages are copied next to the crates.io ones first.
python3 packaging/flatpak/vendor_git.py src-gpui/Cargo.lock cargo-git cargo-vendor
app_id="$(python3 -c 'import json; print(json.load(open("publisher.json"))["appId"])')"
# The release profile of the binary is the package's identifier: com.example.mediatagger for a
# local build, the publisher's appId for the published Flatpak (ADR 0059).
# Cargo reads .cargo/config.toml from its working directory and the directories above, never
# from beside --manifest-path, so it runs inside src-gpui/: the generated src-gpui/.cargo/config.toml
# points crates.io and every Git source at cargo-vendor/.
(cd src-gpui && MEDIATAGGER_GPUI_IDENTIFIER="$app_id" cargo build --locked --offline --release -p media_tagger_gpui)
[[ "$(src-gpui/target/release/media_tagger_gpui --identifier)" == "$app_id" ]]
install -Dm755 src-gpui/target/release/media_tagger_gpui /app/bin/media_tagger
install -Dm644 tagrove.desktop "/app/share/applications/$app_id.desktop"
install -Dm644 tagrove.metainfo.xml "/app/share/metainfo/$app_id.metainfo.xml"
for size in 32 64 128 256 512; do
  install -Dm644 "packaging/linux/icons/${size}x${size}.png" "/app/share/icons/hicolor/${size}x${size}/apps/$app_id.png"
done
install -Dm644 LICENSE /app/share/licenses/tagrove/LICENSE
python3 packaging/linux/notices.py /app/share/licenses/dependencies
desktop-file-validate "/app/share/applications/$app_id.desktop"
if python3 -c 'import json; raise SystemExit(0 if json.load(open("publisher.json")).get("repository") else 1)'; then
  appstreamcli validate --no-net "/app/share/metainfo/$app_id.metainfo.xml"
else
  # The local publisher intentionally has no public homepage. All other
  # validation severities are unchanged; publication validation has no override.
  appstreamcli validate --no-net --override=url-homepage-missing=info "/app/share/metainfo/$app_id.metainfo.xml"
fi
bash packaging/linux/check-runtime.sh /app/bin/media_tagger /app/bin/ffmpeg /app/bin/ffprobe
