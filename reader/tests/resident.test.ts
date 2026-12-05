import { afterAll, describe, expect, test } from "bun:test";

import { openAccount } from "../src/account";
import { Resident, firstReopenMs, longestReopenMs, readResidentFile, writeResidentFile } from "../src/resident";
import { keptService, scratch, standingClock, sweepScratch } from "./support";

import type { Registration } from "../src/config";
import type { OpenedAccount } from "../src/resident";
import type { Service } from "../src/service";

// The resident's own routes (docs/boundary-api.md, 「The resident's routes」): its health, the registration it waits
// for before it opens the account, the pump that carries its queue and the answers, and its standing down.

afterAll(sweepScratch);

const token = "resident-token";
const registration: Registration = { apiId: 1, apiHash: "hash", botId: 7_000_000_001, online: false, testDc: null };

function residentOf(options: { opens?: (service: Service) => Promise<OpenedAccount>; standDownMs?: number } = {}) {
  const clock = standingClock(1_000);
  const exits: number[] = [];
  const opened: Registration[] = [];
  const resident = new Resident({
    clock,
    token,
    standDownMs: options.standDownMs,
    exit: (code) => exits.push(code),
    open: async (given, service) => {
      opened.push(given);

      if (options.opens !== undefined) return await options.opens(service);

      return {
        me: 42,
        routes: {
          client: () => ({}) as never,
          owner: {} as never,
          rooms: async () => [],
          contacts: async () => [],
          start: async () => ({ outcome: "refused", reason: "not here" }),
          messages: async () => [],
          members: async () => [],
          history: { walk: async () => ({ started: true }), fill: async () => ({ started: true }) },
        },
        close: async () => undefined,
      };
    },
  });

  return { resident, clock, exits, opened };
}

function asked(path: string, body?: unknown, bearer = token): Request {
  return new Request(`http://127.0.0.1${path}`, {
    method: body === undefined ? "GET" : "POST",
    headers: { authorization: `Bearer ${bearer}`, "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
}

async function answered(resident: Resident, request: Request): Promise<[number, unknown]> {
  const response = await resident.handle(request);

  return [response.status, await response.json()];
}

describe("the resident", () => {
  test("takes its own token alone, and opens the account once a registration comes", async () => {
    const { resident, opened } = residentOf();

    expect((await answered(resident, asked("/health", undefined, "other")))[0]).toBe(401);
    expect(await answered(resident, asked("/health"))).toEqual([200, { connected: false, reason: "the account waits for its registration", me: null }]);
    expect((await answered(resident, asked("/registration", { apiId: "one" })))[0]).toBe(400);
    expect(await answered(resident, asked("/registration", registration))).toEqual([200, {}]);
    await Bun.sleep(0);
    expect(await answered(resident, asked("/health"))).toEqual([200, { connected: true, reason: null, me: 42 }]);
    expect(opened).toEqual([registration]);
    expect(resident.peers).toEqual({ me: 42, botId: 7_000_000_001 });
  });

  test("answers an account route with not-ready until the account is opened", async () => {
    const { resident } = residentOf();
    const [status] = await answered(resident, asked("/reader/dialogs"));

    expect(status).toBe(503);
  });

  test("a pump hands the answers in, takes the requests the account queued, and carries the registration", async () => {
    let service: Service | null = null;
    const { resident } = residentOf({
      opens: async (given) => {
        service = given;

        return await new Promise<OpenedAccount>(() => undefined);
      },
    });
    const [, first] = await answered(resident, asked("/pump", { answers: [], waitMs: 0, registration }));

    expect(first).toEqual({ requests: [], state: { connected: false, reason: "the account is connecting", me: null } });

    const listening = service!.listened(5);
    const [, taken] = (await answered(resident, asked("/pump", { answers: [], waitMs: 0 }))) as [number, { requests: { id: string; path: string }[] }];

    expect(taken.requests.map((one) => one.path)).toEqual(["/reader/listened"]);

    const [, after] = await answered(resident, asked("/pump", { answers: [{ id: taken.requests[0]!.id, status: 200, body: { listened: true, people: true, tells: true } }], waitMs: 0 }));

    expect(await listening).toEqual({ listened: true, people: true, tells: true });
    expect((after as { requests: unknown[] }).requests).toEqual([]);
    expect((await answered(resident, asked("/pump", { answers: "none", waitMs: 0 })))[0]).toBe(400);
  });

  test("stands down where no pump reached it within its time, and not while pumps come", async () => {
    const { resident, clock, exits } = residentOf({ standDownMs: 600_000 });

    clock.move(500_000);
    await answered(resident, asked("/pump", { answers: [], waitMs: 0 }));
    clock.move(500_000);
    await Bun.sleep(0);
    expect(exits).toEqual([]);

    clock.move(100_000);
    await Bun.sleep(0);
    expect(exits).toEqual([0]);
  });

  test("stops on its stop route", async () => {
    const { resident, exits } = residentOf();

    expect(await answered(resident, asked("/stop", {}))).toEqual([200, {}]);
    await Bun.sleep(0);
    expect(exits).toEqual([0]);
  });
});

test("a resident given no token makes one a secret-shape sweep finds by its prefix", () => {
  const resident = new Resident({ clock: standingClock(1_000), exit: () => undefined, open: async () => await Promise.reject(new Error("unused")) });

  expect(resident.token).toMatch(/^sk-bmo-[0-9a-f]{64}$/);
  expect(resident.token).toMatch(/^sk-[A-Za-z0-9_-]{20,}$/);
});

test("the resident's file is readable by the user alone, and one that does not read is none", () => {
  const folder = scratch("resident");
  const file = `${folder}/resident.json`;

  writeResidentFile(file, { port: 4100, token, pid: 77 });

  expect(readResidentFile(file)).toEqual({ port: 4100, token, pid: 77 });
  expect(Bun.file(file).size).toBeGreaterThan(0);
  expect((require("node:fs") as typeof import("node:fs")).statSync(file).mode & 0o777).toBe(0o600);
  expect(readResidentFile(`${folder}/missing.json`)).toBeNull();
});

describe("an account that does not open", () => {
  const opened = (): OpenedAccount => ({
    me: 42,
    routes: {
      client: () => ({}) as never,
      owner: {} as never,
      rooms: async () => [],
      contacts: async () => [],
      start: async () => ({ outcome: "refused", reason: "not here" }),
      messages: async () => [],
      members: async () => [],
      history: { walk: async () => ({ started: true }), fill: async () => ({ started: true }) },
    },
    close: async () => undefined,
  });

  test("is opened again after a pause that doubles, never twice at once", async () => {
    let tries = 0;
    const { resident, clock, opened: asked } = residentOf({
      opens: async () => {
        tries += 1;

        if (tries < 3) throw new Error("the network is down");

        return opened();
      },
    });

    resident.register(registration);
    await Bun.sleep(0);
    expect(resident.state().reason).toBe("the account did not connect: the network is down");

    // A registration that comes during the pause opens nothing more.
    resident.register(registration);
    clock.move(firstReopenMs - 1);
    await Bun.sleep(0);
    expect(asked.length).toBe(1);

    clock.move(1);
    await Bun.sleep(0);
    expect(asked.length).toBe(2);

    clock.move(firstReopenMs);
    await Bun.sleep(0);
    expect(asked.length).toBe(2);

    clock.move(firstReopenMs);
    await Bun.sleep(0);
    expect(asked.length).toBe(3);
    expect(resident.state()).toEqual({ connected: true, reason: null, me: 42 });
  });

  test("is not opened again where its session is no longer authorized; the resident stands down", async () => {
    const { resident, clock, exits, opened: asked } = residentOf({
      opens: async () => {
        throw Object.assign(new Error("the session was revoked"), { revoked: true });
      },
    });

    resident.register(registration);
    await Bun.sleep(0);
    clock.move(longestReopenMs);
    await Bun.sleep(0);

    expect(asked.length).toBe(1);
    expect(exits).toEqual([0]);
  });

  test("lets go of a connection made before the opening failed", async () => {
    let disconnected = 0;
    const client = {
      session: { save: () => "" },
      getMe: async () => {
        throw new Error("getMe failed");
      },
      disconnect: async () => {
        disconnected += 1;
      },
    };
    const peers = { me: 0, botId: null };

    await expect(openAccount(scratch("open"), registration, keptService(), peers, async () => client as never)).rejects.toThrow("getMe failed");
    expect(disconnected).toBe(1);
  });
});
