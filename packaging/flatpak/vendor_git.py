#!/usr/bin/env python3
"""Vendor the Git packages of a Cargo lock file from their checkouts, without network (ADR 0061).

The Flatpak manifest checks out every reviewed Git repository the lock names (Zed and the
repositories the pinned Zed commit pins) at its full commit into `cargo-git/<repository>`
(`generate.py`). This step, run inside the offline build, copies each Git package of the
lock (by name and version) from its checkout into `cargo-vendor/<name>-<version>`, next to
the crates.io packages, and turns its manifest into one that stands alone: every
`workspace = true` of the package fields and of the dependency tables is replaced by the
value of the checkout's workspace, path dependencies become version requirements (the
dependency is vendored too), and inherited lints are dropped. `.cargo-checksum.json` gets
`"package": null`, as `cargo vendor` writes it for a Git package. Standard library only.

    python3 vendor_git.py <Cargo.lock> <checkout directory> <vendor directory>
"""
import json
from pathlib import Path
import re
import shutil
import sys
import tomllib

GIT_SOURCE = re.compile(r"git\+([^?#]+)\?rev=([0-9a-f]{40})#([0-9a-f]{40})")
DEPENDENCY_TABLES = ("dependencies", "dev-dependencies", "build-dependencies")
# Inherited package fields that name a file of the workspace: not needed to build a dependency.
DROPPED_FILE_FIELDS = ("readme", "license-file")


def git_checkout_dir(url):
    """Where a Git source is checked out, relative to the build directory (as in generate.py)."""
    return "cargo-git/" + re.sub(r"[^A-Za-z0-9_.-]", "-", url.removeprefix("https://").removesuffix(".git"))


def git_packages(lock_text):
    """(name, version, url, rev) of every Git package of a lock file."""
    packages = []
    for package in tomllib.loads(lock_text)["package"]:
        match = GIT_SOURCE.fullmatch(package.get("source", ""))
        if match:
            packages.append((package["name"], package["version"], match[1], match[2]))
    return packages


def manifests(checkout):
    """Every package manifest below a checkout: (directory, parsed manifest)."""
    found = []
    for path in sorted(checkout.rglob("Cargo.toml")):
        if any(part in (".git", "target") for part in path.relative_to(checkout).parts):
            continue
        manifest = tomllib.loads(path.read_text())
        found.append((path.parent, manifest))
    return found


def workspace_of(directory, checkout):
    """The `[workspace]` table of the nearest workspace manifest at or above `directory`."""
    for candidate in [directory, *directory.parents]:
        manifest = candidate / "Cargo.toml"
        if manifest.is_file():
            parsed = tomllib.loads(manifest.read_text())
            if "workspace" in parsed:
                return candidate, parsed["workspace"]
        if candidate == checkout:
            break
    return directory, {}


def package_version(manifest, workspace):
    version = manifest["package"].get("version", "0.0.0")
    if isinstance(version, dict) and version.get("workspace"):
        return workspace.get("package", {})["version"]
    return version


def expand_dependency(name, spec, workspace, root, versions, directory, source=None):
    """One dependency entry without `workspace = true` and without a path. The lock file names
    a package of a Git checkout by that Git source, so a path dependency becomes a dependency
    on the same repository at the same rev (`source`: url and rev), with the exact version;
    a Git dependency keeps its `git` and `rev`. Cargo's source replacement then finds both
    in the vendor directory and the lock file stays as it is."""
    if isinstance(spec, dict) and spec.get("workspace"):
        inherited = workspace.get("dependencies", {})[name]
        inherited = {"version": inherited} if isinstance(inherited, str) else dict(inherited)
        if "path" in inherited:
            inherited["path"] = str((root / inherited["path"]).resolve())
        merged = dict(inherited)
        features = list(inherited.get("features", [])) + [f for f in spec.get("features", [])
                                                          if f not in inherited.get("features", [])]
        if features:
            merged["features"] = features
        for key in ("optional", "default-features", "package"):
            if key in spec:
                merged[key] = spec[key]
        spec = merged
    if isinstance(spec, dict) and "path" in spec:
        spec = dict(spec)
        target = (Path(directory) / spec.pop("path")).resolve()
        if "version" not in spec:
            spec["version"] = "=" + versions[target]
        if source is None:
            raise ValueError(f"{directory}: path dependency {name} without a Git source")
        spec["git"], spec["rev"] = source
    return spec


def expand_manifest(manifest, directory, workspace_root, workspace, versions, source=None):
    """A standalone copy of a package manifest of a workspace."""
    expanded = json.loads(json.dumps(manifest))
    package = expanded["package"]
    inherited = workspace.get("package", {})
    for key, value in list(package.items()):
        if isinstance(value, dict) and value.get("workspace"):
            if key in DROPPED_FILE_FIELDS:
                del package[key]
            else:
                package[key] = inherited[key]
    package.pop("workspace", None)
    expanded.pop("lints", None)
    expanded.pop("workspace", None)

    def expand_tables(tables, base):
        for table in DEPENDENCY_TABLES:
            if table in tables:
                tables[table] = {name: expand_dependency(name, spec, workspace, workspace_root, versions, base, source)
                                 for name, spec in tables[table].items()}
                for spec in tables[table].values():
                    if isinstance(spec, dict) and "path" in spec:
                        raise ValueError(f"{base}: a path dependency is left")

    expand_tables(expanded, directory)
    for target in expanded.get("target", {}).values():
        expand_tables(target, directory)
    return expanded


def toml_value(value):
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (int, float)):
        return repr(value)
    if isinstance(value, str):
        return json.dumps(value, ensure_ascii=False)
    if isinstance(value, list):
        return "[" + ", ".join(toml_value(item) for item in value) + "]"
    if isinstance(value, dict):
        return "{ " + ", ".join(f"{toml_key(key)} = {toml_value(item)}" for key, item in value.items()) + " }"
    raise ValueError(f"cannot write {value!r} as TOML")


def toml_key(key):
    return key if re.fullmatch(r"[A-Za-z0-9_-]+", key) else json.dumps(key)


def toml_text(document):
    """TOML for a manifest: plain values of a table first, then its tables; arrays of
    tables (`[[bin]]`, `[[test]]`) as such. Tables of dependencies stay inline."""
    lines = []

    def table(path, value):
        plain = {key: item for key, item in value.items()
                 if not (isinstance(item, dict) and not is_inline(path, key))
                 and not (isinstance(item, list) and item and all(isinstance(e, dict) for e in item))}
        if path and (plain or not value):
            lines.append("[" + ".".join(toml_key(part) for part in path) + "]")
        for key, item in plain.items():
            lines.append(f"{toml_key(key)} = {toml_value(item)}")
        if path and (plain or not value):
            lines.append("")
        for key, item in value.items():
            if key in plain:
                continue
            if isinstance(item, list):
                for entry in item:
                    lines.append("[[" + ".".join(toml_key(part) for part in (*path, key)) + "]]")
                    lines.extend(f"{toml_key(k)} = {toml_value(v)}" for k, v in entry.items())
                    lines.append("")
            else:
                table((*path, key), item)

    def is_inline(path, key):
        # A dependency's own table is written inline in its dependency table.
        return bool(path) and path[-1] in DEPENDENCY_TABLES

    table((), document)
    return "\n".join(lines).rstrip() + "\n"


def vendor(lock_path, checkouts, destination):
    """Vendor every Git package of the lock; returns the directories written."""
    written = []
    by_url = {}
    revs = {}
    for name, version, url, rev in git_packages(Path(lock_path).read_text()):
        by_url.setdefault(url, []).append((name, version))
        revs[url] = rev
    for url, wanted in sorted(by_url.items()):
        checkout = (Path(checkouts) / git_checkout_dir(url).removeprefix("cargo-git/")).resolve()
        if not checkout.is_dir():
            raise ValueError(f"no checkout of {url} in {checkout}")
        found = manifests(checkout)
        versions = {}
        packages = {}
        for directory, manifest in found:
            if "package" not in manifest:
                continue
            root, workspace = workspace_of(directory, checkout)
            version = package_version(manifest, workspace)
            versions[directory.resolve()] = version
            packages.setdefault((manifest["package"]["name"], version), (directory, manifest, root, workspace))
        for name, version in wanted:
            if (name, version) not in packages:
                raise ValueError(f"{name} {version} is not in the checkout of {url}")
            directory, manifest, root, workspace = packages[(name, version)]
            target = Path(destination) / f"{name}-{version}"
            if target.exists():
                shutil.rmtree(target)
            shutil.copytree(directory, target, ignore=shutil.ignore_patterns(".git", "target"))
            expanded = expand_manifest(manifest, directory, root, workspace, versions, (url, revs[url]))
            (target / "Cargo.toml").write_text(toml_text(expanded))
            (target / ".cargo-checksum.json").write_text(json.dumps({"package": None, "files": {}}))
            written.append(target)
    return written


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__.strip().splitlines()[-1].strip())
    try:
        done = vendor(*sys.argv[1:])
    except (ValueError, OSError, KeyError, tomllib.TOMLDecodeError) as error:
        sys.exit(f"Vendoring the Git packages failed: {error}")
    print(f"Vendored {len(done)} Git packages")
