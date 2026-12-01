// The person's program (docs/people.md, 「The program on the node」): run with no argument, one act the service
// handed in its environment, answered as the run's last line and in the folder's `answers/`; run as
// `resident <folder>`, the resident holding the account for as long as it is read.

import { spawn } from "node:child_process";
import { mkdirSync } from "node:fs";

import { openAccount } from "../account";
import { places } from "../config";
import { takeLock } from "../lock";
import { systemClock } from "../presence";
import { Resident, removeResidentFile, writeResidentFile } from "../resident";
import { runOnce } from "./runs";
import { signInRun } from "./signin-run";

// A command run to its end, with nothing of the run's own output held open: its exit code.
function spawned(argv: string[]): Promise<number> {
  const [program, ...rest] = argv;

  if (program === undefined) return Promise.resolve(1);

  return new Promise((resolve) => {
    const child = spawn(program, rest, { stdio: "ignore", windowsHide: true });

    child.on("error", () => resolve(127));
    child.on("exit", (code) => resolve(code ?? 1));
  });
}

/** The resident in `folder`, until it stops. */
async function resident(folder: string): Promise<void> {
  const where = places(folder);

  mkdirSync(folder, { recursive: true });

  let lock: ReturnType<typeof takeLock>;

  try {
    lock = takeLock(where.lock);
  } catch (error) {
    console.error("resident: the account's session lock could not be taken; this one ends:", error);
    process.exit(1);
  }

  if (lock === null) {
    console.log("resident: another process holds the account's session; this one ends");
    process.exit(0);
  }

  let server: ReturnType<typeof Bun.serve> | null = null;
  const holder = new Resident({
    clock: systemClock,
    open: (registration, service, peers) => openAccount(folder, registration, service, peers),
    exit: (code) => {
      void (async () => {
        await server?.stop(true);
        removeResidentFile(where.resident);
        await lock.release();
        process.exit(code);
      })();
    },
  });

  // A pump holds its request open while it waits for a request to come, so no idle timer of Bun's cuts it.
  server = Bun.serve({ hostname: "127.0.0.1", port: 0, idleTimeout: 0, fetch: (request) => holder.handle(request) });
  writeResidentFile(where.resident, { port: server.port ?? 0, token: holder.token, pid: process.pid });
  console.log(`resident: listening on the loopback for account ${folder}`);

  process.once("SIGTERM", () => void holder.stop());
  process.once("SIGINT", () => void holder.stop());
}

if (import.meta.main) {
  const [mode, folder] = process.argv.slice(2);

  if (mode === "resident" && folder !== undefined) {
    await resident(folder);
  } else {
    const env = process.env;
    const runFolder = env.TG_PERSON_FOLDER ?? "";

    if (runFolder === "") {
      process.stdout.write(`\n${JSON.stringify({ ok: false, code: "failed", why: "TG_PERSON_FOLDER is not set" })}\n`);
      process.exit(0);
    }

    const line = await runOnce({
      folder: runFolder,
      env,
      now: Date.now,
      sleep: (ms) => Bun.sleep(ms),
      fetch: (url, init) => fetch(url, { ...init, timeout: false }),
      spawn: spawned,
      kill: (pid) => process.kill(pid, "SIGKILL"),
      platform: process.platform,
      execPath: process.execPath,
      signIn: () => signInRun(runFolder, env),
    });

    process.stdout.write(`\n${line}\n`);
    process.exit(0);
  }
}
