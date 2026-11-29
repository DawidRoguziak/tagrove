#!/usr/bin/env bash
set -euo pipefail
mkdir -p /out/licenses /tmp/tagrove-native
version="$(python3 -c 'import tomllib; print(tomllib.load(open("src-gpui/Cargo.toml", "rb"))["workspace"]["package"]["version"])')"
cp src-gpui/target/release/media_tagger_gpui /tmp/tagrove-native/media_tagger
cp packaging/linux/icons/512x512.png /tmp/tagrove-native/tagrove.png
cp packaging/linux/com.example.mediatagger.desktop /tmp/tagrove-native/
cp LICENSE /out/LICENSE
python3 packaging/linux/notices.py /out/licenses/dependencies
cp -aL /usr/share/licenses /out/licenses/arch
{
  echo 'format=native'
  echo 'architecture=x86_64'
  echo "version=$version"
  rustc -vV
  cargo --version
  pacman -Q
  cat /tmp/media-tagger-ldd.txt
} > /out/build-manifest.txt
tar -czf "/out/Tagrove-${version}-x86_64-native.tar.gz" -C /tmp/tagrove-native .
bash packaging/linux/source-info.sh /out
cd /out
find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS
