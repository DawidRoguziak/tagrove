"""Retain dependency manifests and licence texts alongside each package (ADR 0061).

The application is the GPUI binary of the workspace `src-gpui/`: the manifests of the
workspace and its three application crates (the developer tool `xtask`, the fourth member,
ships in no package), the one lock file, and the licence texts of every Rust
dependency (crates.io and the reviewed Git sources, Zed included) found in the vendor
directories or Cargo's caches. Also kept: the full Apache-2.0 text the GPUI-derived files
of this repository point to (`LICENSES/Apache-2.0.txt`) and the OFL notices of the three
bundled fonts (Plus Jakarta Sans, Sora, JetBrains Mono) with the record of their six
static instances.
"""
import hashlib
import json
import os
from pathlib import Path
import shutil
import sys

MANIFESTS = {
    "src-gpui/Cargo.toml": "Cargo.toml",
    "src-gpui/Cargo.lock": "Cargo.lock",
    "src-gpui/crates/media_tagger_core/Cargo.toml": "media_tagger_core.Cargo.toml",
    "src-gpui/crates/media_tagger_client/Cargo.toml": "media_tagger_client.Cargo.toml",
    "src-gpui/crates/media_tagger_gpui/Cargo.toml": "media_tagger_gpui.Cargo.toml",
}
FONTS = "src-gpui/crates/media_tagger_gpui/assets/fonts"
# Notices of this repository that ship with every package.
OWN_NOTICES = {
    "LICENSES/Apache-2.0.txt": "Apache-2.0.txt",
    f"{FONTS}/PlusJakartaSans-OFL.txt": "fonts/PlusJakartaSans-OFL.txt",
    f"{FONTS}/Sora-OFL.txt": "fonts/Sora-OFL.txt",
    f"{FONTS}/JetBrainsMono-OFL.txt": "fonts/JetBrainsMono-OFL.txt",
    f"{FONTS}/README.md": "fonts/README.md",
    f"{FONTS}/instances.json": "fonts/instances.json",
}


def collect(destination, roots):
    destination.mkdir(parents=True, exist_ok=True)
    for name, target in {**MANIFESTS, **OWN_NOTICES}.items():
        (destination / target).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(name, destination / target)
    records = []
    for root in roots:
        if not root.exists():
            continue
        for folder, dirs, files in os.walk(root):
            dirs[:] = [name for name in dirs if name not in (".git", "target")]
            for name in files:
                if (name.lower().startswith(("license", "licence", "copying", "copyright", "notice"))
                        or name == "Cargo.toml"):
                    source = Path(folder) / name
                    digest = hashlib.sha256(source.read_bytes()).hexdigest()
                    target = destination / "texts" / digest
                    target.parent.mkdir(exist_ok=True)
                    shutil.copyfile(source, target)
                    records.append({"path": str(source), "sha256": digest, "text": "texts/" + digest})
    (destination / "index.json").write_text(json.dumps(records, indent=2) + "\n")
    return records


if __name__ == "__main__":
    cargo_home = Path(os.environ.get("CARGO_HOME", str(Path.home() / ".cargo")))
    collect(Path(sys.argv[1]), [Path("cargo-vendor"), Path("/app/tools/share/doc/rust"),
                                Path("/usr/local/share/doc/rust"), cargo_home / "registry/src",
                                cargo_home / "git/checkouts"])
