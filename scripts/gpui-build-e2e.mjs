import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// The constants and the guard of the isolated E2E profile (ADR 0036) that the window driver
// (e2e/gpui/gpui-control.js) checks before it starts a session. The build itself is
// `cargo xtask gpui:build:e2e` (src-gpui/xtask/src/build_e2e.rs, with the same identifier,
// title and target directory); this file goes when the driver is ported (plan
// docs/plans/tooling-in-rust, stage 5b).

const currentFile = fileURLToPath(import.meta.url);

export const projectRoot = path.resolve(path.dirname(currentFile), "..");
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
