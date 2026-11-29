#!/usr/bin/env bash
set -euo pipefail
cd /tmp
python3 /inputs/packaging/linux/download.py /inputs/packaging/linux/toolchains.json /tmp/toolchains
mkdir rust-install
tar -xJf toolchains/rust --strip-components=1 -C rust-install
./rust-install/install.sh --prefix=/usr/local --disable-ldconfig --components=rustc,cargo,rust-std-x86_64-unknown-linux-gnu,rustfmt-preview,clippy-preview
rm -rf toolchains rust-install
rustc -vV
