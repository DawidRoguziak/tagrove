#!/usr/bin/env python3
"""Check that every package of the one lock file comes from a reviewed source (ADR 0036, ADR 0060).

Every package of `src-gpui/Cargo.lock` comes from crates.io, from the Zed repository at
the one `rev` pinned in `src-gpui/Cargo.toml`, or from a Git repository that this Zed
commit pins itself (`PINNED_BY_ZED`). `gpui-pre` and `gpui-component` are refused under
any source. `reviewed_git_sources` is the list the Flatpak generator emits Git sources
from (`packaging/flatpak/generate.py`, ADR 0061).

Until the cutover (epic E22) this script was `gpui-lock-parity.py` and also checked that
the lock of the Tauri workspace built the same core; that workspace is gone.
"""
import argparse
from pathlib import Path
import re
import sys
import tomllib

CRATES_IO = 'registry+https://github.com/rust-lang/crates.io-index'
ZED = 'https://github.com/zed-industries/zed'
# Git dependencies of the pinned Zed commit (its workspace Cargo.toml and
# crates/gpui_linux/Cargo.toml). Review this list on every Zed rev bump.
PINNED_BY_ZED = {
    'https://github.com/gfx-rs/wgpu': 'cddb2f5d80dc0009b2ef6767635140cacf90a007',
    'https://github.com/zed-industries/font-kit': '94b0f28166665e8fd2f53ff6d268a14955c82269',
    'https://github.com/zed-industries/oo7': '731c1215edb6905876c6137ab300428c7b8d7c13',
    'https://github.com/zed-industries/scap': 'b5c86ec58dd4b6b7732bf6ac8be03d6b1f190a82',
    'https://github.com/zed-industries/xim-rs.git': '16f35a2c881b815a2b6cdfd6687988e84f8447d8',
}
REFUSED_PACKAGES = ('gpui-pre', 'gpui_pre', 'gpui-component', 'gpui_component')
FULL_REV = re.compile(r'[0-9a-f]{40}')


def load_packages(lock_path):
    return tomllib.loads(Path(lock_path).read_text())['package']


def pinned_zed_rev(manifest_path):
    """The one full rev every Zed dependency of the GPUI workspace manifest names."""
    manifest = tomllib.loads(Path(manifest_path).read_text())
    dependencies = manifest.get('workspace', {}).get('dependencies', {})
    revs = set()
    for name, value in dependencies.items():
        if not isinstance(value, dict) or 'git' not in value:
            continue
        if value['git'] != ZED:
            raise ValueError(f"{manifest_path}: {name} comes from {value['git']}; only {ZED} is allowed")
        if set(value) & {'branch', 'tag'} or not FULL_REV.fullmatch(value.get('rev', '')):
            raise ValueError(f'{manifest_path}: {name} must pin a full 40-character rev')
        revs.add(value['rev'])
    if len(revs) != 1:
        raise ValueError(f'{manifest_path}: expected one pinned Zed rev, found {sorted(revs) or "none"}')
    return revs.pop()


def source_problems(gpui_packages, zed_rev):
    allowed = {ZED: zed_rev, **PINNED_BY_ZED}
    problems = []
    for package in gpui_packages:
        name, source = package['name'], package.get('source')
        if name in REFUSED_PACKAGES:
            problems.append(f'{name}: third-party GPUI snapshots and component libraries are refused')
        if source is None or source == CRATES_IO:
            continue
        match = re.fullmatch(r'git\+([^?#]+)\?rev=([0-9a-f]+)#([0-9a-f]{40})', source)
        if not match:
            problems.append(f'{name}: unsupported source {source}')
            continue
        url, rev, commit = match.groups()
        if url not in allowed:
            problems.append(f'{name}: Git source {url} is neither Zed nor pinned by Zed')
        elif commit != allowed[url] or rev != commit:
            problems.append(f'{name}: {url} is locked at {commit} (rev {rev}), expected {allowed[url]}')
    return problems


def reviewed_git_sources(root):
    """Repository URL -> full commit of every reviewed Git source: Zed at the pinned rev and
    the repositories that commit pins itself."""
    return {ZED: pinned_zed_rev(Path(root) / 'src-gpui/Cargo.toml'), **PINNED_BY_ZED}


def check(root):
    packages = load_packages(Path(root) / 'src-gpui/Cargo.lock')
    zed_rev = pinned_zed_rev(Path(root) / 'src-gpui/Cargo.toml')
    return source_problems(packages, zed_rev), len(packages), zed_rev


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    parser.add_argument('--repo', type=Path, default=Path(__file__).resolve().parents[1])
    args = parser.parse_args()
    try:
        found, total, rev = check(args.repo)
    except (ValueError, OSError, KeyError, tomllib.TOMLDecodeError) as error:
        sys.exit(f'Lock source check failed: {error}')
    if found:
        sys.exit('Lock source check failed:\n' + '\n'.join(f'  {problem}' for problem in found))
    print(f'Lock source check passed: {total} packages from reviewed sources; Zed pinned at {rev}')
