// The session lock (docs/people.md, 「The program on the node」). Telegram ends a session whose string is used from
// two places at once, so the account is opened only by the process holding this lock.
//
// The lock is a folder of generations, each a file named by its number and naming the process that took it and when
// that process started. The highest generation is the lock as it stands; a process takes the lock by linking a file
// it wrote whole under the next number, which only one process can do, so no lock is ever seen half written and two
// processes taking a lock that is free, or clearing one whose process is gone, never both hold it: nothing is ever
// moved or removed to take a lock over. A process that finds a later generation than its own once it linked has
// lost, and takes its own away. The holder takes every earlier generation away; letting go writes the generation
// free and leaves it standing, so the numbers only ever rise. A lock whose process is gone is free, and so is one
// whose number another process took since, told apart by when it started. A lock that names no process, written
// by some other hand, is held for a short while after it was written, then free. A lock left by an earlier make of
// the program, a single file in the folder's place, is read the same way and cleared once its process is gone.

import { randomUUID } from "node:crypto";
import { linkSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

export interface HeldLock {
  release: () => Promise<void>;
}

/** How long a lock that names no process is held after it was last written. */
export const unnamedGraceMs = 10_000;

// What a generation let go says.
const free = "free";

/** What judging a lock stands on; each a seam a test sets. */
export interface LockDeps {
  now(): number;
  // Whether a process of that number runs.
  alive(pid: number): boolean;
  // When the process of that number started, as the system tells it, or null where it cannot be told.
  startOf(pid: number): string | null;
}

function running(pid: number): boolean {
  if (!Number.isInteger(pid) || pid <= 0) {
    return false;
  }

  try {
    process.kill(pid, 0);

    return true;
  } catch (error) {
    return (error as NodeJS.ErrnoException).code === "EPERM";
  }
}

/** When the process `pid` started, as the system tells any user: on Linux its start in clock ticks after boot, on
 * Windows its creation time as Windows Management Instrumentation answers it, which it answers of every user's
 * process; null where it cannot be told. */
export function processStart(pid: number, platform: string = process.platform): string | null {
  try {
    if (platform === "linux") {
      const stat = readFileSync(`/proc/${pid}/stat`, "utf8");

      return stat.slice(stat.lastIndexOf(")") + 2).split(" ")[19] ?? null;
    }

    if (platform === "win32") {
      const asked = Bun.spawnSync(
        [
          "powershell.exe",
          "-NoProfile",
          "-NonInteractive",
          "-Command",
          `(Get-CimInstance Win32_Process -Filter "ProcessId=${pid}").CreationDate.ToFileTimeUtc()`,
        ],
        { windowsHide: true },
      );
      const said = asked.stdout.toString().trim();

      return asked.exitCode === 0 && said !== "" ? said : null;
    }
  } catch {
    // A process the system cannot tell of has no start to compare.
  }

  return null;
}

export const systemLock: LockDeps = { now: Date.now, alive: running, startOf: (pid) => processStart(pid) };

/** A lock as it stands: the process it names and when that process started, or null for neither; whether it was
 * let go; and when it was last written. */
export interface Standing {
  holder: number | null;
  start: string | null;
  free: boolean;
  writtenAt: number;
}

/** The lock file at `file` as it stands, or null where none does. */
export function standing(file: string): Standing | null {
  try {
    const writtenAt = statSync(file).mtimeMs;
    const text = readFileSync(file, "utf8").trim();
    const [named, start] = text.split(" ");
    const holder = Number.parseInt(named ?? "", 10);

    return {
      holder: Number.isInteger(holder) && holder > 0 ? holder : null,
      start: start === undefined || start === "" ? null : start,
      free: text === free,
      writtenAt,
    };
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return null;

    throw error;
  }
}

/** Whether a lock that stands is held: by a living process that started when it says, or, naming none, within the
 * grace after it was written. A lock that names when its process started is free where that start can no longer be
 * read, as of a process that ended and whose number one the system tells nothing of took since. */
export function held(lock: Standing, deps: LockDeps = systemLock): boolean {
  if (lock.free) return false;
  if (lock.holder === null) return deps.now() - lock.writtenAt < unnamedGraceMs;
  if (!deps.alive(lock.holder)) return false;

  return lock.start === null || deps.startOf(lock.holder) === lock.start;
}

// The generations standing in the lock's folder, lowest first.
function generations(path: string): number[] {
  try {
    return readdirSync(path)
      .filter((name) => /^[0-9]+$/.test(name))
      .map(Number)
      .sort((left, right) => left - right);
  } catch {
    return [];
  }
}

// Whether the lock is a single file left by an earlier make of the program.
function oneFile(path: string): boolean {
  try {
    return statSync(path).isFile();
  } catch {
    return false;
  }
}

// The lock as it stands now: the highest generation, or a single file of an earlier make; null where none stands.
function current(path: string): Standing | null {
  if (oneFile(path)) return standing(path);

  const top = generations(path).at(-1);

  return top === undefined ? null : standing(join(path, String(top)));
}

/** The living process holding the lock at `path`, or null where none does. */
export function lockHolder(path: string, deps: LockDeps = systemLock): number | null {
  const lock = current(path);

  return lock !== null && lock.holder !== null && held(lock, deps) ? lock.holder : null;
}

/** The lock at `path`, taken where no living process holds it, or null where one does. */
export function takeLock(path: string, pid: number = process.pid, deps: LockDeps = systemLock): HeldLock | null {
  mkdirSync(dirname(path), { recursive: true });

  // A lock of an earlier make cleared once its process is gone; another process clearing it at the same moment, and
  // making the folder in its place, is a lock already cleared.
  try {
    if (oneFile(path)) {
      const old = standing(path);

      if (old !== null && held(old, deps)) return null;

      rmSync(path, { force: true });
    }
  } catch (error) {
    if (!["EISDIR", "ERR_FS_EISDIR", "ENOENT"].includes((error as NodeJS.ErrnoException).code ?? "")) throw error;
  }

  mkdirSync(path, { recursive: true });

  const written = join(path, `.${randomUUID()}.new`);

  writeFileSync(written, `${pid} ${deps.startOf(pid) ?? ""}`, { mode: 0o600 });

  try {
    for (let tries = 0; tries < 3; tries += 1) {
      const top = generations(path).at(-1) ?? 0;
      const lock = top === 0 ? null : standing(join(path, String(top)));

      if (lock !== null && held(lock, deps)) return null;

      const mine = top + 1;
      const own = join(path, String(mine));

      try {
        linkSync(written, own);
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;

        continue;
      }

      // A later generation means another process took the lock past this one's: this one has lost.
      if ((generations(path).at(-1) ?? 0) > mine) {
        rmSync(own, { force: true });

        return null;
      }

      for (const earlier of generations(path).filter((generation) => generation < mine)) {
        rmSync(join(path, String(earlier)), { force: true });
      }

      return {
        release: async () => {
          if (standing(own)?.holder !== pid) return;

          const letGo = join(path, `.${randomUUID()}.free`);

          writeFileSync(letGo, free, { mode: 0o600 });
          renameSync(letGo, own);
        },
      };
    }

    return null;
  } finally {
    rmSync(written, { force: true });
  }
}
