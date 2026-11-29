import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Builds the release binary of Tagrove (epic E22, ADR 0059): the GPUI adapter with the
// release identifier, optimized, in the workspace's own target directory. The
// identifier is the one the Tauri release used, so the binary opens the user's library;
// src-gpui/crates/media_tagger_gpui/build.rs accepts it only in a release build. The
// packages bake the same identifier (or the publisher's appId for the published
// Flatpak) with their own cargo call.

const currentFile = fileURLToPath(import.meta.url);

export const projectRoot = path.resolve(path.dirname(currentFile), "..");
export const manifestPath = path.resolve(projectRoot, "src-gpui", "Cargo.toml");
export const releaseTargetDir = path.resolve(projectRoot, "src-gpui", "target");
export const releaseBinaryPath = path.resolve(releaseTargetDir, "release", "media_tagger_gpui");
export const releaseIdentifier = "com.example.mediatagger";

// The script takes no argument.
export function parseBuildArguments(args) {
  if (args.length === 0) return {};
  throw new Error("Usage: build-release.mjs");
}

export function validateReleaseBuildConfiguration() {
  const identity = fs.readFileSync(
    path.resolve(projectRoot, "src-gpui", "crates", "media_tagger_gpui", "src", "identity.rs"),
    "utf8"
  );
  if (!identity.includes(`pub const RELEASE_IDENTIFIER: &str = "${releaseIdentifier}";`)) {
    throw new Error(
      `Refusing release build: identity.rs does not name the release identifier ${releaseIdentifier}`
    );
  }
  const e2eTargetDir = path.resolve(projectRoot, "src-gpui", "target-e2e");
  if (releaseTargetDir === e2eTargetDir || !releaseTargetDir.endsWith(`${path.sep}target`)) {
    throw new Error(
      `Refusing release build with an unexpected target directory: ${releaseTargetDir}`
    );
  }
}

export function buildRelease() {
  validateReleaseBuildConfiguration();
  fs.rmSync(releaseBinaryPath, { force: true });

  const result = spawnSync(
    "cargo",
    ["build", "--manifest-path", manifestPath, "--locked", "--release", "-p", "media_tagger_gpui"],
    {
      cwd: projectRoot,
      stdio: "inherit",
      env: {
        ...process.env,
        CARGO_TARGET_DIR: releaseTargetDir,
        MEDIATAGGER_GPUI_IDENTIFIER: releaseIdentifier
      }
    }
  );
  if (result.status !== 0) {
    throw new Error("Release build failed");
  }
  if (!fs.existsSync(releaseBinaryPath)) {
    throw new Error(`Release build did not create the binary: ${releaseBinaryPath}`);
  }

  // The binary answers `--identifier` before it touches a display or the disk.
  const baked = spawnSync(releaseBinaryPath, ["--identifier"], { encoding: "utf8" });
  const bakedIdentifier = baked.status === 0 ? baked.stdout.trim() : "";
  if (bakedIdentifier !== releaseIdentifier) {
    fs.rmSync(releaseBinaryPath, { force: true });
    throw new Error(
      `Release build produced a binary for ${JSON.stringify(bakedIdentifier)} instead of ${releaseIdentifier}`
    );
  }
  console.log(
    `Release binary for ${releaseIdentifier}: ${path.relative(projectRoot, releaseBinaryPath)}`
  );
}

if (process.argv[1] && path.resolve(process.argv[1]) === currentFile) {
  parseBuildArguments(process.argv.slice(2));
  buildRelease();
}
