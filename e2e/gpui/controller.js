import { execFile, spawn, spawnSync } from "node:child_process";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { parseControllerLine, settlesWithin } from "./controller-support.js";

// The launcher's side of a control session, used by `bun run test:e2e:gpui` (gpui-e2e.js): it starts the
// `start` process of gpui:control, reads its READY line, runs the session's client commands and always stops it.
//
// The window driver is the Rust one, `cargo xtask gpui:control` (src-gpui/xtask/src/gpui_control/).
// The launcher builds the xtask binary once (`cargo build -p xtask`, before the first start) and runs
// that binary directly: <target>/debug/xtask, where <target> is CARGO_TARGET_DIR (relative to the
// checkout when relative) or src-gpui/target. The daemon is started with --exit-with-stdin and
// the launcher never ends its stdin: when this process dies, however it dies, the pipe closes,
// the daemon reads EOF, cleans up its session and exits 1. That replaces the IPC disconnect
// the JavaScript driver used. Client commands are separate runs of the same binary.

const projectRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const execFileAsync = promisify(execFile);
// A cold build of the application can take many minutes.
export const READY_TIMEOUT_MS = 45 * 60_000;
export const COMMAND_TIMEOUT_MS = 200_000;
export const STOP_TIMEOUT_MS = 90_000;
export const signalExitCodes = Object.freeze({ SIGHUP: 129, SIGINT: 130, SIGTERM: 143 });

// The xtask binary, built once per process.
let xtaskBinary = null;
function buildXtask() {
  if (xtaskBinary) return xtaskBinary;
  const built = spawnSync(
    "cargo",
    ["build", "--manifest-path", "src-gpui/Cargo.toml", "--locked", "--quiet", "-p", "xtask"],
    { cwd: projectRoot, stdio: ["ignore", "inherit", "inherit"] }
  );
  if (built.error || built.status !== 0)
    throw new Error(
      `Building the xtask window driver failed (${built.error ?? `exit ${built.status ?? built.signal}`}); run cargo build --manifest-path src-gpui/Cargo.toml --locked -p xtask to see why.`
    );
  const target = process.env.CARGO_TARGET_DIR
    ? path.resolve(projectRoot, process.env.CARGO_TARGET_DIR)
    : path.join(projectRoot, "src-gpui", "target");
  xtaskBinary = path.join(target, "debug", "xtask");
  return xtaskBinary;
}

// One `start` process of gpui:control and the client commands of its session.
export function createController(label, { startArguments = [] } = {}) {
  let binary = null;
  let child;
  let id = null;
  let ready = false;
  let exited = null;
  let stopped = null;
  const log = (line) => console.log(`[${label}] ${line}`);

  async function command(name, ...args) {
    const { stdout } = await execFileAsync(binary, ["gpui:control", name, id, ...args], {
      cwd: projectRoot,
      encoding: "utf8",
      timeout: COMMAND_TIMEOUT_MS,
      maxBuffer: 16 * 1024 * 1024
    }).catch((error) => {
      const detail = String(error.stderr ?? "").trim() || error.message;
      throw new Error(`${label} ${name} ${args.join(" ")} failed: ${detail}`.trim());
    });
    return JSON.parse(stdout);
  }

  return {
    label,
    command,
    start() {
      binary = buildXtask();
      child = spawn(binary, ["gpui:control", "start", "--exit-with-stdin", ...startArguments], {
        cwd: projectRoot,
        stdio: ["pipe", "pipe", "pipe"]
      });
      // Never ended on purpose (see the header); a daemon that is gone must not crash this process.
      child.stdin.on("error", () => {});
      exited = new Promise((resolve) => {
        child.once("exit", (code, signal) => resolve({ code, signal }));
        child.once("error", (error) => resolve({ error }));
      });
      const errors = [];
      readline.createInterface({ input: child.stderr }).on("line", (line) => {
        errors.push(line);
        log(line);
      });
      return new Promise((resolve, reject) => {
        const timer = setTimeout(
          () => reject(new Error(`${label} did not become ready in ${READY_TIMEOUT_MS} ms`)),
          READY_TIMEOUT_MS
        );
        readline.createInterface({ input: child.stdout }).on("line", (line) => {
          const parsed = parseControllerLine(line);
          if (parsed) id = parsed.id;
          if (parsed?.type === "ready") {
            ready = true;
            clearTimeout(timer);
            log(`READY ${id}`);
            resolve(parsed.value);
          } else log(line);
        });
        void exited.then(({ code, signal, error }) => {
          clearTimeout(timer);
          reject(
            new Error(
              `${label} start ended before READY (${error ?? code ?? signal}): ${errors.slice(-5).join(" | ")}`
            )
          );
        });
      });
    },
    // Always ends the session: the stop command once the controller serves it, otherwise the
    // signal its handlers turn into the same cleanup. Only the process this run started is
    // signalled, never anything by name.
    stop() {
      stopped ??= (async () => {
        if (!child) return;
        const gone = () => child.exitCode !== null || child.signalCode !== null;
        if (!gone() && ready) {
          await command("stop").catch((error) => log(String(error)));
        }
        if (!gone() && !(await settlesWithin(exited, ready ? 5000 : 0))) child.kill("SIGTERM");
        if (!(await settlesWithin(exited, STOP_TIMEOUT_MS)))
          throw new Error(
            `${label} controller ${child.pid} did not stop within ${STOP_TIMEOUT_MS} ms; inspect its lock and session before any manual recovery.`
          );
      })();
      return stopped;
    }
  };
}
