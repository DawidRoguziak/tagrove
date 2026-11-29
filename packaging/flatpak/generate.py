"""Generate both local and publication manifests from the same locked inputs (ADR 0061).

The application is the GPUI binary of the one Cargo workspace `src-gpui/`. Its crates come
from `src-gpui/Cargo.lock`: crates.io packages as archives, Git packages (Zed and the
repositories the pinned Zed commit pins) as Git sources at their full commit, vendored by
`vendor_git.py` inside the offline build. No Git repository outside the reviewed list of
`scripts/lock-sources.py` is accepted.
"""
import argparse
from datetime import date
import importlib.util
import json
from pathlib import Path
import re
import tomllib
from urllib.parse import unquote, urlparse
import xml.etree.ElementTree as ET

CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"
# The release profile of the binary (RELEASE in src-gpui/crates/media_tagger_gpui/src/profile.rs):
# the identifier the Tauri release used, so a local Flatpak opens the same library.
LOCAL_APP_ID = "com.example.mediatagger"
GIT_SOURCE = re.compile(r"git\+([^?#]+)\?rev=([0-9a-f]{40})#([0-9a-f]{40})")


def inline_file(name, contents, dest=None):
    source = {"type": "inline", "dest-filename": name, "contents": contents}
    if dest:
        source["dest"] = dest
    return source


def app_version(root):
    """The version of the application: `[workspace.package].version` of the workspace."""
    return tomllib.loads((root / "src-gpui/Cargo.toml").read_text())["workspace"]["package"]["version"]


def reviewed_git_sources(root):
    spec = importlib.util.spec_from_file_location("lock_sources", root / "scripts/lock-sources.py")
    lock_sources = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(lock_sources)
    return lock_sources.reviewed_git_sources(root)


def git_checkout_dir(url):
    """Where a Git source is checked out in the build directory (shared with vendor_git.py)."""
    spec = importlib.util.spec_from_file_location("vendor_git", Path(__file__).with_name("vendor_git.py"))
    vendor_git = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(vendor_git)
    return vendor_git.git_checkout_dir(url)


def dependency_sources(root):
    sources = []
    reviewed = reviewed_git_sources(root)
    used_git = {}
    lock = tomllib.loads((root / "src-gpui/Cargo.lock").read_text())
    for package in lock["package"]:
        if "source" not in package:
            continue
        source = package["source"]
        if source.startswith("git+"):
            match = GIT_SOURCE.fullmatch(source)
            if not match:
                raise ValueError(f"Unsupported Git source (a full rev is required): {source}")
            url, rev, commit = match.groups()
            if reviewed.get(url) != commit or rev != commit:
                raise ValueError(f"Unreviewed Git source: {source}")
            used_git[url] = commit
            continue
        if source != CRATES_IO:
            raise ValueError(f"Unsupported Cargo source: {source}")
        name, version = package["name"], package["version"]
        dest = f"cargo-vendor/{name}-{version}"
        sources.extend([{
            "type": "archive",
            "archive-type": "tar-gzip",
            "url": f"https://static.crates.io/crates/{name}/{name}-{version}.crate",
            "sha256": package["checksum"],
            "dest": dest,
        }, inline_file(".cargo-checksum.json", json.dumps({
            "package": package["checksum"], "files": {},
        }), dest)])
    config = ['[source.crates-io]', 'replace-with = "vendored-sources"']
    for url, commit in sorted(used_git.items()):
        sources.append({"type": "git", "url": url, "commit": commit, "dest": git_checkout_dir(url)})
        config += ["", f'[source."git+{url}?rev={commit}"]', f'git = "{url}"', f'rev = "{commit}"',
                   'replace-with = "vendored-sources"']
    config += ["", "[source.vendored-sources]", 'directory = "../cargo-vendor"', "", "[net]", "offline = true", ""]
    sources.append(inline_file("config.toml", "\n".join(config), "src-gpui/.cargo"))
    return sources


def validate_publisher(publisher, publication=False):
    app_id = publisher["appId"]
    if (len(app_id) > 255
            or not re.fullmatch(r"[a-z_][a-z0-9_]*(?:\.[a-z_][a-z0-9_]*){1,3}\.[A-Za-z_][A-Za-z0-9_-]*", app_id)
            or app_id.endswith((".dev", ".e2e"))):
        raise ValueError("Release appId must be a reverse-DNS identity outside dev/E2E")
    if not publication:
        return
    if any(word in app_id.lower().split(".") for word in ("example", "test", "placeholder")):
        raise ValueError("Publication requires a non-placeholder appId")
    if app_id.rsplit(".", 1)[1].lower() in ("desktop", "app", "linux"):
        raise ValueError("Publication appId must not end in a generic platform term")
    missing = [key for key in ("repository", "releaseUrl", "releaseRef", "releaseDate", "developerId", "developerName")
               if not publisher.get(key)]
    if not re.fullmatch(r"[0-9a-f]{64}", publisher.get("releaseSha256") or ""):
        missing.append("releaseSha256 (pinned SHA-256)")
    if not publisher.get("screenshots"):
        missing.append("screenshots (public URLs)")
    if missing:
        raise ValueError("Publication requires: " + ", ".join(missing))
    for url in [publisher["repository"], publisher["releaseUrl"], *publisher["screenshots"]]:
        parsed = urlparse(url)
        if (parsed.scheme != "https" or not parsed.hostname or parsed.username
                or "." not in parsed.hostname or parsed.hostname.endswith((".local", ".localhost"))
                or parsed.hostname in ("example.com", "example.org", "127.0.0.1", "0.0.0.0")
                or re.fullmatch(r"[\d.:]+", parsed.hostname)):
            raise ValueError(f"Publication requires public HTTPS sources: {url}")
    if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", publisher["releaseDate"]):
        raise ValueError("releaseDate must be YYYY-MM-DD")
    date.fromisoformat(publisher["releaseDate"])
    for prefix, host in (("io.github.", "github.com"), ("io.gitlab.", "gitlab.com"),
                         ("page.codeberg.", "codeberg.org"), ("io.frama.", "framagit.org")):
        if app_id.startswith(prefix):
            components = app_id[len(prefix):].split(".")
            if len(components) < 2:
                raise ValueError("Code-hosting appId requires an owner and repository")
            namespace = [part.lstrip("_").replace("_", "-") for part in components[:-1]]
            product = re.sub(r"^_(?=[0-9])", "", components[-1])
            expected = "/" + "/".join([*namespace, product])
            repository = urlparse(publisher["repository"])
            actual = repository.path.rstrip("/").removesuffix(".git")
            if host == "github.com":
                actual, expected = actual.casefold(), expected.casefold()
            if repository.hostname != host or actual != expected:
                raise ValueError(f"Code-hosting appId requires repository https://{host}{expected}")
    release_names = [publisher["releaseRef"] + suffix for suffix in ("", ".tar.gz", ".tar.xz", ".tgz")]
    if not any(part in release_names for part in unquote(urlparse(publisher["releaseUrl"]).path).split("/")):
        raise ValueError("releaseUrl must identify releaseRef in its path")


def metadata(root, publisher):
    component = ET.Element("component", type="desktop-application")
    for key, value in [
        ("id", publisher["appId"]), ("name", "Tagrove"),
        ("summary", "Browse and tag images, videos and GIFs"),
        ("metadata_license", "CC0-1.0"), ("project_license", "GPL-3.0-or-later"),
    ]:
        ET.SubElement(component, key).text = value
    description = ET.SubElement(component, "description")
    ET.SubElement(description, "p").text = (
        "Organize large local media collections with tags, favorites and media groups. "
        "Browse images and GIFs, play videos, and search your library without moving your files.")
    ET.SubElement(component, "launchable", type="desktop-id").text = publisher["appId"] + ".desktop"
    ET.SubElement(component, "content_rating", type="oars-1.1")
    if publisher.get("repository"):
        ET.SubElement(component, "url", type="homepage").text = publisher["repository"]
    if publisher.get("developerName"):
        developer = ET.SubElement(component, "developer", id=publisher["developerId"])
        ET.SubElement(developer, "name").text = publisher["developerName"]
    version = app_version(root)
    release = {"version": version, "date": publisher.get("releaseDate") or date.today().isoformat()}
    ET.SubElement(ET.SubElement(component, "releases"), "release", release)
    if publisher.get("screenshots"):
        screenshots = ET.SubElement(component, "screenshots")
        for index, url in enumerate(publisher["screenshots"]):
            screenshot = ET.SubElement(screenshots, "screenshot", {"type": "default"} if index == 0 else {})
            ET.SubElement(screenshot, "image", type="source").text = url
    ET.indent(component)
    return '<?xml version="1.0" encoding="UTF-8"?>\n' + ET.tostring(component, encoding="unicode") + "\n"


def build_publisher(root, publisher, publication=False):
    validate_publisher(publisher, publication)
    if publication:
        return dict(publisher)
    return dict(publisher, appId=LOCAL_APP_ID)


def desktop_entry(root, app_id):
    """The desktop entry of a package whose binary was built for `app_id`: its icon is named
    after it, and GPUI sets the window's class to it (`app_id` of the window)."""
    desktop = (root / "packaging/linux/com.example.mediatagger.desktop").read_text()
    desktop = desktop.replace("Icon=tagrove", "Icon=" + app_id)
    return re.sub(r"(?m)^StartupWMClass=.*$", "StartupWMClass=" + app_id, desktop)


def generate(root, publisher, publication=False):
    publisher = build_publisher(root, publisher, publication)
    tools = json.loads((root / "packaging/linux/toolchains.json").read_text())
    tool_sources = [dict(type="archive", dest="toolchain-rust", **tools["rust"])]
    app_sources = [{"type": "archive", "url": publisher["releaseUrl"],
                    "sha256": publisher["releaseSha256"]}] if publication else [
                        {"type": "dir", "path": str(root.resolve())}]
    app_sources += dependency_sources(root)
    app_sources.extend([
        inline_file("tagrove.desktop", desktop_entry(root, publisher["appId"])),
        inline_file("tagrove.metainfo.xml", metadata(root, publisher)),
        inline_file("publisher.json", json.dumps(publisher)),
    ])
    return {
        "app-id": publisher["appId"], "runtime": "org.freedesktop.Platform",
        "runtime-version": "25.08", "sdk": "org.freedesktop.Sdk", "command": "media_tagger",
        "default-branch": "stable",
        "finish-args": ["--share=ipc", "--socket=wayland", "--socket=fallback-x11",
                        "--socket=pulseaudio", "--device=dri", "--filesystem=home",
                        "--filesystem=/mnt", "--filesystem=/media", "--filesystem=/run/media"],
        "build-options": {"build-args": ["--unshare=network"], "env": {
            "PATH": "/app/tools/bin:/app/bin:/usr/bin", "CARGO_NET_OFFLINE": "true",
            "CARGO_BUILD_JOBS": "4", "CARGO_PROFILE_RELEASE_DEBUG": "0",
            "RUSTFLAGS": "-L native=/app/lib -C link-arg=-Wl,-rpath,/app/lib",
        }},
        "cleanup": ["/tools", "/include", "/lib/pkgconfig", "*.a", "*.la", "/share/man"],
        "modules": [{
            "name": "build-tools", "buildsystem": "simple", "cleanup": ["*"],
            "build-options": {"no-debuginfo": True, "strip": False},
            "build-commands": [
                "mkdir -p /app/tools/bin",
                "toolchain-rust/install.sh --prefix=/app/tools --disable-ldconfig --components=rustc,cargo,rust-std-x86_64-unknown-linux-gnu",
            ], "sources": tool_sources,
        }, *json.loads((root / "packaging/flatpak/media.json").read_text()), {
            "name": "tagrove", "buildsystem": "simple",
            "build-commands": ["bash packaging/flatpak/install.sh"], "sources": app_sources,
        }],
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--publisher", type=Path)
    parser.add_argument("--publication", action="store_true")
    parser.add_argument("--metadata-output", type=Path)
    args = parser.parse_args()
    publisher_path = args.publisher or args.root / "packaging/flatpak/publisher.json"
    publisher = json.loads(publisher_path.read_text())
    manifest = generate(args.root, publisher, args.publication)
    args.output.write_text(json.dumps(manifest, indent=4) + "\n")
    if args.metadata_output:
        args.metadata_output.write_text(metadata(args.root, build_publisher(args.root, publisher, args.publication)))
