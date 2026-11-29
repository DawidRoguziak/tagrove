// Pure parts of the launcher's side of a control session (controller.js), which the comparison
// harness shared until the cutover (epic E22).

// True once `promise` settles, false after `ms`. The timer is cleared as soon as the wait is
// over, so a wait that the promise won never keeps the process alive for the rest of `ms`.
export function settlesWithin(promise, ms) {
  let timer;
  const timedOut = new Promise((resolve) => {
    timer = setTimeout(resolve, ms, false);
  });
  return Promise.race([promise.then(() => true), timedOut]).finally(() => clearTimeout(timer));
}

// The READY line of a controller (`READY {json}`) and the earlier BUILD line with the session.
export function parseControllerLine(line) {
  const ready = /^READY (\{.*\})\s*$/.exec(line);
  if (ready) {
    try {
      const value = JSON.parse(ready[1]);
      if (/^[a-f0-9]{32}$/.test(value?.id ?? "")) return { type: "ready", id: value.id, value };
    } catch {
      // Not a READY line of a controller.
    }
    return null;
  }
  const build = /^BUILD ([a-f0-9]{32});/.exec(line);
  return build ? { type: "build", id: build[1] } : null;
}
