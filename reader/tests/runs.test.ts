import { afterAll, describe, expect, test } from "bun:test";
import { existsSync, mkdirSync, readFileSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { actOf, pruned, runOnce, startCommands, written } from "../src/person/runs";
import { takeLock } from "../src/lock";
import { folderSessions } from "../src/person/signin-run";
import { writeResidentFile } from "../src/resident";
import { scratch, sweepScratch } from "./support";

import type { RunDeps } from "../src/person/runs";

// One run of the person's program (docs/boundary-api.md, 「The seam over runs」): the act read from its environment
// or its file, its answer written to the folder and printed where it is short, and each act done against stand-ins
// of the resident, the start command and the clock.

afterAll(sweepScratch);

const app = { TG_API_ID: "12345", TG_API_HASH: "hash", TG_BOT_ID: "7000000001", TG_ONLINE: "true" };

interface Stand {
  deps: RunDeps;
  spawned: string[][];
  killed: number[];
  calls: { path: string; body: unknown }[];
}

// A run over `folder` whose clock moves only by its own pauses, the resident answering `answer` for each path.
function stand(folder: string, act: unknown, answer: (path: string, body: unknown) => Response | null | "never", spawnCode = 0): Stand {
  let now = 1_000_000;
  const spawned: string[][] = [];
  const killed: number[] = [];
  const calls: { path: string; body: unknown }[] = [];

  return {
    spawned,
    killed,
    calls,
    deps: {
      folder,
      env: { ...app, TG_PERSON_FOLDER: folder, TG_ACT: JSON.stringify(act) },
      now: () => now,
      sleep: async (ms) => {
        // The four-minute wait on the resident never ends in these runs, so a call that never answers is told by
        // its own stand-in; every shorter pause passes at once.
        if (ms >= 60_000) return await new Promise<void>(() => undefined);

        now += ms;
      },
      fetch: async (url, init) => {
        const path = new URL(url).pathname;
        const body = init.body === undefined ? null : JSON.parse(String(init.body));

        calls.push({ path, body });

        const answered = answer(path, body);

        if (answered === "never") return await new Promise<Response>(() => undefined);
        if (answered === null) throw new Error("connection refused");

        return answered;
      },
      spawn: async (argv) => {
        spawned.push(argv);

        return spawnCode;
      },
      kill: (pid) => killed.push(pid),
      platform: "linux",
      execPath: "/node/bmo-telegram-person",
      signIn: async () => ({ ok: true, me: 42 }),
    },
  };
}

function folderOf(account = "4100"): string {
  const folder = join(scratch("runs"), account);

  mkdirSync(join(folder, "answers"), { recursive: true });
  mkdirSync(join(folder, "acts"), { recursive: true });

  return folder;
}

const healthy = Response.json({ connected: true, reason: null, me: 42 });

describe("the act a run is handed", () => {
  test("reads inline, or from its file under acts/, which it then removes", () => {
    const folder = folderOf();

    expect(actOf({ TG_ACT: JSON.stringify({ id: "r-1", act: "relay", method: "GET", path: "/reader/dialogs" }) }, folder)).toEqual({
      id: "r-1",
      act: "relay",
      method: "GET",
      path: "/reader/dialogs",
      body: null,
    });

    writeFileSync(join(folder, "acts", "r-2.json"), JSON.stringify({ id: "r-2", act: "pump", answers: [{ id: "a", status: 200, body: {} }], waitMs: 5 }));

    expect(actOf({ TG_ACT: JSON.stringify({ id: "r-2", file: "acts/r-2.json" }) }, folder)).toEqual({
      id: "r-2",
      act: "pump",
      answers: [{ id: "a", status: 200, body: {} }],
      waitMs: 5,
    });
    expect(existsSync(join(folder, "acts", "r-2.json"))).toBe(false);
  });

  test("refuses an id that is no plain name, an unknown act and a file outside acts/", () => {
    const folder = folderOf();

    expect(() => actOf({ TG_ACT: JSON.stringify({ id: "../x", act: "stop" }) }, folder)).toThrow("letters, digits and hyphens");
    expect(() => actOf({ TG_ACT: JSON.stringify({ id: "a", act: "dance" }) }, folder)).toThrow("no act dance");
    expect(() => actOf({ TG_ACT: JSON.stringify({ id: "a", file: "../session" }) }, folder)).toThrow("acts/");
  });
});

describe("a run's answer", () => {
  test("is printed whole where it is short, and named by its file where it is long", () => {
    const folder = folderOf();

    expect(written(folder, "short", { ok: true, status: 200 })).toBe('{"ok":true,"status":200}');
    expect(written(folder, "long", { ok: true, body: "x".repeat(40_000) })).toBe('{"ok":true,"file":"answers/long.json"}');
    expect(JSON.parse(readFileSync(join(folder, "answers", "long.json"), "utf8")).body).toHaveLength(40_000);
  });

  test("files older than an hour go, and a pump takes away every earlier pump's answer", () => {
    const folder = folderOf();
    const now = Date.now();

    written(folder, "old", { ok: true });
    utimesSync(join(folder, "answers", "old.json"), new Date(now - 2 * 3_600_000), new Date(now - 2 * 3_600_000));
    written(folder, "pump-1", { ok: true });
    pruned(folder, now, "pump-1");
    written(folder, "pump-2", { ok: true });
    pruned(folder, now, "pump-2");

    expect(existsSync(join(folder, "answers", "old.json"))).toBe(false);
    expect(existsSync(join(folder, "answers", "pump-1.json"))).toBe(false);
    expect(existsSync(join(folder, "answers", "pump-2.json"))).toBe(true);
  });
});

describe("ensure", () => {
  test("with no session starts nothing and asks Telegram nothing", async () => {
    const folder = folderOf();
    const run = stand(folder, { id: "e-1", act: "ensure" }, () => null);

    expect(JSON.parse(await runOnce(run.deps))).toEqual({ ok: true, resident: "no-session" });
    expect(run.spawned).toEqual([]);
  });

  test("finds a resident that answers, and hands it the registration", async () => {
    const folder = folderOf();

    writeFileSync(join(folder, "session"), "kept");
    writeResidentFile(join(folder, "resident.json"), { port: 4101, token: "t", pid: 1 });

    const run = stand(folder, { id: "e-2", act: "ensure" }, (path) => (path === "/health" ? healthy.clone() : Response.json({})));

    expect(JSON.parse(await runOnce(run.deps))).toEqual({ ok: true, resident: "running", state: { connected: true, reason: null, me: 42 } });
    expect(run.spawned).toEqual([]);
    expect(run.calls.find((call) => call.path === "/registration")?.body).toEqual({
      apiId: 12345,
      apiHash: "hash",
      botId: 7_000_000_001,
      online: true,
      testDc: null,
    });
  });

  test("starts one as a unit of its own where none answers, and waits for it to answer", async () => {
    const folder = folderOf("4102");
    let started = false;

    writeFileSync(join(folder, "session"), "kept");

    const run = stand(folder, { id: "e-3", act: "ensure" }, (path) => {
      if (!started) return null;

      return path === "/health" ? healthy.clone() : Response.json({});
    });
    const spawn = run.deps.spawn;

    run.deps.spawn = async (argv) => {
      if (argv[0] === "systemd-run") {
        started = true;
        writeResidentFile(join(folder, "resident.json"), { port: 4102, token: "t", pid: 1 });
      }

      return await spawn(argv);
    };

    expect(JSON.parse(await runOnce(run.deps))).toMatchObject({ ok: true, resident: "started" });
    expect(run.spawned).toEqual([
      ["systemctl", "--user", "reset-failed", "bmo-telegram-4102"],
      [
        "systemd-run",
        "--user",
        "--unit=bmo-telegram-4102",
        "--collect",
        "--quiet",
        "--property=KillMode=mixed",
        "--property=TimeoutStopSec=15",
        "/node/bmo-telegram-person",
        "resident",
        folder,
      ],
    ]);
  });

  test("fails saying so where the start fails, or the resident never answers", async () => {
    const folder = folderOf();

    writeFileSync(join(folder, "session"), "kept");

    expect(JSON.parse(await runOnce(stand(folder, { id: "e-4", act: "ensure" }, () => null, 1).deps))).toMatchObject({ ok: false, code: "failed" });
    expect(JSON.parse(await runOnce(stand(folder, { id: "e-5", act: "ensure" }, () => null).deps))).toEqual({
      ok: false,
      code: "failed",
      why: "the resident did not answer within twenty seconds of its start",
    });
  });
});

describe("relay and pump", () => {
  test("a relay carries the call and answers the resident's status and body, absent where none answers", async () => {
    const folder = folderOf();
    const act = { id: "r-1", act: "relay", method: "POST", path: "/account/say", body: { chatId: 5, text: "hi" } };

    expect(JSON.parse(await runOnce(stand(folder, act, () => null).deps))).toEqual({ ok: false, code: "absent" });

    writeResidentFile(join(folder, "resident.json"), { port: 4103, token: "t", pid: 1 });

    const run = stand(folder, act, () => Response.json({ messageId: 7, text: "hi" }));

    expect(JSON.parse(await runOnce(run.deps))).toEqual({ ok: true, status: 200, body: { messageId: 7, text: "hi" } });
    expect(run.calls).toEqual([{ path: "/account/say", body: { chatId: 5, text: "hi" } }]);
  });

  test("a relay the resident does not answer in time answers timeout", async () => {
    const folder = folderOf();

    writeResidentFile(join(folder, "resident.json"), { port: 4104, token: "t", pid: 1 });

    const run = stand(folder, { id: "r-2", act: "relay", method: "GET", path: "/reader/dialogs" }, () => "never");

    run.deps.sleep = async () => undefined;

    expect(JSON.parse(await runOnce(run.deps))).toMatchObject({ ok: false, code: "timeout" });
  });

  test("a pump hands the answers and the registration, and answers the requests and the state", async () => {
    const folder = folderOf();

    writeResidentFile(join(folder, "resident.json"), { port: 4105, token: "t", pid: 1 });

    const requests = [{ id: "q-1", method: "GET", path: "/reader/seen", body: null }];
    const run = stand(folder, { id: "p-1", act: "pump", answers: [{ id: "q-0", status: 200, body: {} }], waitMs: 20_000 }, () =>
      Response.json({ requests, state: { connected: true, reason: null, me: 42 } }),
    );

    expect(JSON.parse(await runOnce(run.deps))).toEqual({ ok: true, requests, state: { connected: true, reason: null, me: 42 } });
    expect(run.calls[0]?.body).toMatchObject({ answers: [{ id: "q-0", status: 200, body: {} }], waitMs: 20_000, registration: { apiId: 12345 } });
  });
});

describe("stop", () => {
  test("answers that nothing was running where no resident answers and nothing holds the lock", async () => {
    expect(JSON.parse(await runOnce(stand(folderOf(), { id: "s-1", act: "stop" }, () => null).deps))).toEqual({ ok: true, stopped: false });
  });

  test("ends a resident that does not let the lock go in time", async () => {
    const folder = folderOf();

    // This process stands in for a resident that holds the lock and never lets it go.
    expect(takeLock(join(folder, "lock"), process.pid)).not.toBeNull();
    writeResidentFile(join(folder, "resident.json"), { port: 4106, token: "t", pid: process.pid });

    const run = stand(folder, { id: "s-2", act: "stop" }, () => Response.json({}));

    expect(JSON.parse(await runOnce(run.deps))).toEqual({ ok: true, stopped: true });
    expect(run.calls.map((call) => call.path)).toEqual(["/stop"]);
    expect(run.killed).toEqual([process.pid]);
  });

  test("kills nothing where the resident let the lock go", async () => {
    const folder = folderOf();

    writeResidentFile(join(folder, "resident.json"), { port: 4107, token: "t", pid: 1 });

    const run = stand(folder, { id: "s-3", act: "stop" }, () => Response.json({}));

    expect(JSON.parse(await runOnce(run.deps))).toEqual({ ok: true, stopped: true });
    expect(run.killed).toEqual([]);
  });
});

test("on Windows the resident is created hidden through Windows Management Instrumentation, a quote in a path doubled", () => {
  const [command] = startCommands("win32", "D:\\apps\\team's\\bmo-telegram-person.exe", "D:\\apps\\team's\\bmo-telegram\\4100");

  expect(command?.slice(0, 4)).toEqual(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command"]);
  expect(command?.[4]).toContain("Win32_Process");
  expect(command?.[4]).toContain("team''s\\bmo-telegram-person.exe");
  expect(command?.[4]).not.toContain("team's");
});

test("a sign-in answers the account's own number", async () => {
  expect(JSON.parse(await runOnce(stand(folderOf(), { id: "i-1", act: "sign-in" }, () => null).deps))).toEqual({ ok: true, me: 42 });
});

describe("a sign-in on its way", () => {
  test("keeps its session apart, so ensure starts nothing on it and the code still signs in on the same session", async () => {
    const folder = folderOf("4110");
    const sessions = folderSessions(folder);

    // The first sign-in asked Telegram for a code: its session is not authorized yet.
    expect(sessions.saved()).toEqual({ session: "", pending: true });
    sessions.keep("key-asked-for-the-code", false);
    expect(existsSync(join(folder, "session"))).toBe(false);

    const run = stand(folder, { id: "e-9", act: "ensure" }, () => null);

    expect(JSON.parse(await runOnce(run.deps))).toEqual({ ok: true, resident: "no-session" });
    expect(run.spawned).toEqual([]);

    // The next sign-in stands on the same session, the one the code was asked for, and once Telegram took the code
    // that session is the one read.
    expect(sessions.saved()).toEqual({ session: "key-asked-for-the-code", pending: true });
    sessions.keep("key-signed-in", true);
    expect(sessions.saved()).toEqual({ session: "key-signed-in", pending: false });
    expect(existsSync(join(folder, "session.pending"))).toBe(false);
    expect(readFileSync(join(folder, "session"), "utf8")).toBe("key-signed-in");
  });

  test("moves a session that turned out not authorized out of the way of the resident", () => {
    const folder = folderOf("4111");
    const sessions = folderSessions(folder);

    writeFileSync(join(folder, "session"), "not-authorized");
    sessions.keep("not-authorized", false);

    expect(existsSync(join(folder, "session"))).toBe(false);
    expect(sessions.saved()).toEqual({ session: "not-authorized", pending: true });
  });
});

test("stop ends no sign-in run that holds the lock, only a resident", async () => {
  const folder = folderOf("4112");

  // This process stands in for a sign-in run holding the lock; the resident file names another process.
  expect(takeLock(join(folder, "lock"), process.pid)).not.toBeNull();
  writeResidentFile(join(folder, "resident.json"), { port: 4108, token: "t", pid: 1 });

  const run = stand(folder, { id: "s-4", act: "stop" }, () => Response.json({}));

  expect(JSON.parse(await runOnce(run.deps))).toEqual({ ok: true, stopped: true });
  expect(run.killed).toEqual([]);
});
