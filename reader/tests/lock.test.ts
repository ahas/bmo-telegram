import { afterAll, describe, expect, test } from "bun:test";
import { existsSync, linkSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { lockHolder, processStart, takeLock, unnamedGraceMs } from "../src/lock";
import { scratch, sweepScratch } from "./support";

import type { LockDeps } from "../src/lock";

// The session lock (docs/people.md, 「The program on the node」): a folder of generations, each linked in whole, the
// highest the lock as it stands; free once its process is gone or its number taken by another process; held a while
// where it names no process.

afterAll(sweepScratch);

// The processes the tests name: which run, and when each started.
function processes(starts: Record<number, string>, now = 1_000_000): LockDeps {
  return {
    now: () => now,
    alive: (pid) => pid in starts,
    startOf: (pid) => starts[pid] ?? null,
  };
}

const [a, b, c] = [101, 102, 103];

function lockIn(prefix: string): string {
  return join(scratch(prefix), "lock");
}

// The generations the lock's folder holds, its files written whole and linked in already taken away.
function standingIn(path: string): string[] {
  return readdirSync(path).sort();
}

describe("the session lock", () => {
  test("is taken where none stands, names its process and when it started, and is let go as free", async () => {
    const path = lockIn("lock-free");
    const deps = processes({ [a]: "500" });
    const lock = takeLock(path, a, deps);

    expect(lock).not.toBeNull();
    expect(standingIn(path)).toEqual(["1"]);
    expect(readFileSync(join(path, "1"), "utf8")).toBe(`${a} 500`);
    expect(lockHolder(path, deps)).toBe(a);

    await lock!.release();

    expect(readFileSync(join(path, "1"), "utf8")).toBe("free");
    expect(lockHolder(path, deps)).toBeNull();

    // The next taking comes after it, and the generation let go is taken away by its holder.
    expect(takeLock(path, a, deps)).not.toBeNull();
    expect(standingIn(path)).toEqual(["2"]);
  });

  test("is not taken while a living process holds it", () => {
    const path = lockIn("lock-held");
    const deps = processes({ [a]: "500", [b]: "600" });

    expect(takeLock(path, a, deps)).not.toBeNull();
    expect(takeLock(path, b, deps)).toBeNull();
    expect(lockHolder(path, deps)).toBe(a);
  });

  test("is taken past a lock whose process is gone, or whose number another process took since", () => {
    const gone = lockIn("lock-gone");

    expect(takeLock(gone, a, processes({ [a]: "500" }))).not.toBeNull();
    expect(takeLock(gone, b, processes({ [b]: "600" }))).not.toBeNull();
    expect(standingIn(gone)).toEqual(["2"]);

    const reused = lockIn("lock-reused");

    expect(takeLock(reused, a, processes({ [a]: "500" }))).not.toBeNull();
    // The number is a process's again, one that started later: not the holder.
    expect(lockHolder(reused, processes({ [a]: "900", [b]: "600" }))).toBeNull();
    expect(takeLock(reused, b, processes({ [a]: "900", [b]: "600" }))).not.toBeNull();
  });

  test("goes to one process alone where several take a gone lock at once", () => {
    const path = lockIn("lock-race");
    const deps = processes({ [b]: "600", [c]: "700" });

    expect(takeLock(path, a, processes({ [a]: "500" }))).not.toBeNull();

    // Two processes judged the lock gone and both mean to take the second generation: the one that links it first
    // holds, the other finds it taken and held.
    const first = takeLock(path, b, deps);
    const second = takeLock(path, c, deps);

    expect(first).not.toBeNull();
    expect(second).toBeNull();
    expect(lockHolder(path, deps)).toBe(b);
  });

  test("is lost by a process that finds a later generation once it linked its own", () => {
    const path = lockIn("lock-late");

    expect(takeLock(path, a, processes({ [a]: "500" }))).not.toBeNull();

    // While this process judges the first generation gone, another takes the lock past it, under the third.
    const deps: LockDeps = {
      ...processes({ [b]: "600", [c]: "700" }),
      alive: (pid) => {
        if (pid === a) {
          writeFileSync(join(path, ".later"), `${c} 700`);
          linkSync(join(path, ".later"), join(path, "3"));
        }

        return pid === b || pid === c;
      },
    };

    expect(takeLock(path, b, deps)).toBeNull();
    expect(standingIn(path).filter((name) => !name.startsWith("."))).toEqual(["1", "3"]);
    expect(lockHolder(path, deps)).toBe(c);
  });

  test("goes to the process that linked the next number first, the other taking again and finding it held", () => {
    const path = lockIn("lock-collide");

    expect(takeLock(path, a, processes({ [a]: "500" }))).not.toBeNull();

    // While this process judges the first generation gone, another links the second: this one's link collides, and
    // its next try finds the second held.
    const deps: LockDeps = {
      ...processes({ [b]: "600", [c]: "700" }),
      alive: (pid) => {
        if (pid === a && !existsSync(join(path, "2"))) {
          writeFileSync(join(path, ".other"), `${c} 700`);
          linkSync(join(path, ".other"), join(path, "2"));
        }

        return pid === b || pid === c;
      },
    };

    expect(takeLock(path, b, deps)).toBeNull();
    expect(lockHolder(path, deps)).toBe(c);
  });

  test("whose process's start can no longer be read is free, though a process of its number runs", () => {
    const path = lockIn("lock-unreadable");

    expect(takeLock(path, a, processes({ [a]: "500" }))).not.toBeNull();

    // The number runs again as a process the system tells this one nothing of.
    const deps: LockDeps = { ...processes({ [b]: "600" }), alive: (pid) => pid === a || pid === b, startOf: (pid) => (pid === b ? "600" : null) };

    expect(lockHolder(path, deps)).toBeNull();
    expect(takeLock(path, b, deps)).not.toBeNull();
  });

  test("of an earlier make, cleared by another process at the same moment, is taken past without failing", () => {
    const path = lockIn("lock-migrate");

    writeFileSync(path, String(a));

    // While this process judges the old lock, another clears it, makes the folder and takes the lock there.
    const deps: LockDeps = {
      ...processes({ [b]: "600", [c]: "700" }),
      alive: (pid) => {
        if (pid === a && !statSync(path).isDirectory()) {
          rmSync(path);
          mkdirSync(path);
          writeFileSync(join(path, "1"), `${c} 700`);
        }

        return pid === b || pid === c;
      },
    };

    expect(takeLock(path, b, deps)).toBeNull();
    expect(lockHolder(path, deps)).toBe(c);
  });

  test("that names no process is held while fresh, and free once its grace has passed", () => {
    const path = lockIn("lock-empty");
    const deps = processes({ [a]: "500" });

    writeFileSync(path, "");

    const written = statSync(path).mtimeMs;

    expect(takeLock(path, a, { ...deps, now: () => written + unnamedGraceMs - 1 })).toBeNull();
    expect(takeLock(path, a, { ...deps, now: () => written + unnamedGraceMs })).not.toBeNull();
  });

  test("left by an earlier make as one file is read, and cleared once its process is gone", () => {
    const path = lockIn("lock-old");

    writeFileSync(path, String(a));
    expect(lockHolder(path, processes({ [a]: "500" }))).toBe(a);
    expect(takeLock(path, b, processes({ [a]: "500", [b]: "600" }))).toBeNull();

    utimesSync(path, new Date(0), new Date(0));
    expect(takeLock(path, b, processes({ [b]: "600" }))).not.toBeNull();
    expect(standingIn(path)).toEqual(["1"]);
  });

  test("is let go only by its own process", async () => {
    const path = lockIn("lock-release");
    const deps = processes({ [a]: "500", [b]: "600" });
    const lock = takeLock(path, a, deps);

    writeFileSync(join(path, "1"), `${b} 600`);
    await lock!.release();

    expect(readFileSync(join(path, "1"), "utf8")).toBe(`${b} 600`);
  });
});

test("this process's start is told on Linux, and the same each time", () => {
  if (process.platform !== "linux") return;

  expect(processStart(process.pid)).not.toBeNull();
  expect(processStart(process.pid)).toBe(processStart(process.pid));
});
