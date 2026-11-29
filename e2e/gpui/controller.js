import { execFile, spawn } from "node:child_process";
import readline from "node:readline";
import { promisify } from "node:util";
import { projectRoot } from "../../scripts/gpui-build-e2e.mjs";
import { parseControllerLine, settlesWithin } from "./controller-support.js";

// The launcher's side of a control session, shared by `bun run compare:ui` (compare.js) and
// `bun run test:e2e:gpui` (gpui-e2e.js): it starts the `start` process of app:control or
// gpui:control, reads its READY line, runs the session's client commands and always stops it.

const execFileAsync = promisify(execFile);
// A cold build of either application can take many minutes.
export const READY_TIMEOUT_MS = 45 * 60_000;
export const COMMAND_TIMEOUT_MS = 200_000;
export const STOP_TIMEOUT_MS = 90_000;
export const signalExitCodes = Object.freeze({ SIGHUP: 129, SIGINT: 130, SIGTERM: 143 });
const ALERT_PROBE_NOISE = /ERROR webdriver: WebDriverError: no such alert/;

// One `start` process of app:control or gpui:control and the client commands of its session.
export function createController(label, script, { ipc = false, startArguments = [] } = {}) {
  let child;
  let id = null;
  let ready = false;
  let exited = null;
  let stopped = null;
  const log = (line) => console.log(`[${label}] ${line}`);

  async function command(name, ...args) {
    const { stdout } = await execFileAsync(process.execPath, [script, name, id, ...args], {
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
      child = spawn(process.execPath, [script, "start", ...startArguments], {
        cwd: projectRoot,
        stdio: ["ignore", "pipe", "pipe", ...(ipc ? ["ipc"] : [])]
      });
      exited = new Promise((resolve) => {
        child.once("exit", (code, signal) => resolve({ code, signal }));
        child.once("error", (error) => resolve({ error }));
      });
      const errors = [];
      readline.createInterface({ input: child.stderr }).on("line", (line) => {
        // app:control probes for an open alert before every command; the WebDriver client
        // logs each "no such alert" answer.
        if (ALERT_PROBE_NOISE.test(line)) return;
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
