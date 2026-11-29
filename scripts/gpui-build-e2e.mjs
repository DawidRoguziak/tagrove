import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Builds the GPUI adapter for the isolated E2E profile (ADR 0036), the counterpart of
// e2e/build-e2e.js for the Tauri adapter. The identifier is baked in at build time
// (src-gpui/crates/media_tagger_gpui/build.rs) and the build has its own target directory,
// so the binary of `bun run gpui:dev` is never replaced and never opens the E2E profile.

const currentFile = fileURLToPath(import.meta.url);

export const projectRoot = path.resolve(path.dirname(currentFile), "..");
export const gpuiManifestPath = path.resolve(projectRoot, "src-gpui", "Cargo.toml");
export const gpuiE2eTargetDir = path.resolve(projectRoot, "src-gpui", "target-e2e");
export const gpuiE2eBinaryPath = path.resolve(gpuiE2eTargetDir, "debug", "media_tagger_gpui");
// The same profile and target directory built with optimizations, for measurements
// (`--release`). Tests and captures use the debug binary.
export const gpuiE2eReleaseBinaryPath = path.resolve(
  gpuiE2eTargetDir,
  "release",
  "media_tagger_gpui"
);
export const gpuiE2eBinaryFor = (release) =>
  release ? gpuiE2eReleaseBinaryPath : gpuiE2eBinaryPath;
export const gpuiE2eIdentifier = "com.example.mediatagger.gpui.e2e";
export const gpuiE2eWindowTitle = "Tagrove GPUI E2E";

export function validateGpuiE2eBuildConfiguration() {
  // profile.rs lists the profiles; src/identity.rs (shared with build.rs) spells their
  // identifiers.
  const sourceDir = path.resolve(projectRoot, "src-gpui", "crates", "media_tagger_gpui", "src");
  const profileSource = ["profile.rs", "identity.rs"]
    .map((file) => fs.readFileSync(path.resolve(sourceDir, file), "utf8"))
    .join("\n");

  if (
    !gpuiE2eIdentifier.endsWith(".gpui.e2e") ||
    !profileSource.includes(`"${gpuiE2eIdentifier}"`)
  ) {
    throw new Error(
      `Refusing GPUI E2E build: profile.rs does not allow the isolated identifier ${gpuiE2eIdentifier}`
    );
  }

  if (!profileSource.includes(`"${gpuiE2eWindowTitle}"`)) {
    throw new Error(`Refusing GPUI E2E build without isolated window title: ${gpuiE2eWindowTitle}`);
  }

  const devTargetDir = path.resolve(projectRoot, "src-gpui", "target");
  if (gpuiE2eTargetDir === devTargetDir || !gpuiE2eTargetDir.endsWith(`${path.sep}target-e2e`)) {
    throw new Error(`Refusing GPUI E2E build with unsafe target directory: ${gpuiE2eTargetDir}`);
  }
}

// The script takes nothing, or `--release` alone.
export function parseBuildArguments(args) {
  if (args.length === 0) return { release: false };
  if (args.length === 1 && args[0] === "--release") return { release: true };
  throw new Error("Usage: gpui-build-e2e.mjs [--release]");
}

export function buildGpuiE2eApp({ release = false } = {}) {
  validateGpuiE2eBuildConfiguration();
  const binaryPath = gpuiE2eBinaryFor(release);
  fs.rmSync(binaryPath, { force: true });

  const result = spawnSync(
    "cargo",
    [
      "build",
      "--manifest-path",
      gpuiManifestPath,
      "--locked",
      "-p",
      "media_tagger_gpui",
      ...(release ? ["--release"] : [])
    ],
    {
      cwd: projectRoot,
      stdio: "inherit",
      env: {
        ...process.env,
        CARGO_TARGET_DIR: gpuiE2eTargetDir,
        MEDIATAGGER_GPUI_IDENTIFIER: gpuiE2eIdentifier
      }
    }
  );

  if (result.status !== 0) {
    throw new Error("GPUI E2E build failed");
  }

  if (!fs.existsSync(binaryPath)) {
    throw new Error(`GPUI E2E build did not create the isolated binary: ${binaryPath}`);
  }

  // The binary answers `--identifier` before it touches a display or the disk.
  const baked = spawnSync(binaryPath, ["--identifier"], { encoding: "utf8" });
  const bakedIdentifier = baked.status === 0 ? baked.stdout.trim() : "";
  if (bakedIdentifier !== gpuiE2eIdentifier) {
    fs.rmSync(binaryPath, { force: true });
    throw new Error(
      `GPUI E2E build produced a binary for ${JSON.stringify(bakedIdentifier)} instead of ${gpuiE2eIdentifier}`
    );
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === currentFile) {
  buildGpuiE2eApp(parseBuildArguments(process.argv.slice(2)));
}
