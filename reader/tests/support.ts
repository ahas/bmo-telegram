// What the person program's tests share: neutral numbers, a scratch folder taken down after each test, a service
// that keeps what it is handed, and a clock that stands still until moved.

import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { mtproto } from "../src/mtproto";
import { readerHandler } from "../src/routes";

import type { Clock } from "../src/clock";
import type { OwnerAccount } from "../src/owner";
import type { HandHistory, RoutesDeps } from "../src/routes";
import type { AvatarGone, AvatarPicture, HistoryRoom, Inbound, Rooms, Service } from "../src/service";

export const OWNER_ID = 42;
export const ROOM_ID = -100;
export const BOT_ID = 7_000_000_001;

const made: string[] = [];

/** A fresh folder under the system's temporary one, taken down by `sweepScratch`. */
export function scratch(prefix: string): string {
  const directory = mkdtempSync(join(tmpdir(), `telegram-reader-${prefix}-`));

  made.push(directory);

  return directory;
}

export function sweepScratch(): void {
  for (const directory of made.splice(0)) {
    rmSync(directory, { recursive: true, force: true });
  }
}

export interface KeptService extends Service {
  handed: Inbound[];
  changed: { pictures: AvatarPicture[]; gone: AvatarGone[] }[];
}

/** A message as the account reads it off Telegram's wire, where every optional field left out is null. */
export function offTheWire<T extends { getBytes(): Buffer }>(object: T): T {
  mtproto();

  const { BinaryReader } = require("telegram/extensions") as typeof import("telegram/extensions");

  return new BinaryReader(object.getBytes()).tgReadObject() as T;
}

/** A service that keeps every hand-over, names the rooms it is given, and has seen what it is told. */
export function keptService(options: { rooms?: HistoryRoom[] | string; seen?: { rooms: number[]; people: number[] }; kept?: boolean } = {}): KeptService {
  const handed: Inbound[] = [];
  const changed: { pictures: AvatarPicture[]; gone: AvatarGone[] }[] = [];

  return {
    handed,
    changed,
    inbound: async (inbound) => {
      handed.push(inbound);

      return inbound.kind === "message" && inbound.message.origin === "history"
        ? { kept: options.kept ?? true }
        : {};
    },
    listened: async () => ({ listened: true, people: false, tells: false }),
    rooms: async (): Promise<Rooms> =>
      typeof options.rooms === "string" ? { unanswered: options.rooms } : { rooms: options.rooms ?? [] },
    seen: async () => options.seen ?? { rooms: [], people: [] },
    avatarsChanged: async (pictures, gone) => {
      changed.push({ pictures, gone });
    },
    reactions: async () => {},
    deleted: async () => {},
    typing: async () => {},
    presence: async () => {},
    reads: async () => {},
  };
}

/** A clock that stands still until moved, running what was set to run once its moment has come. */
export function standingClock(start: number): Clock & { move(ms: number): void } {
  let now = start;
  let waiting: { at: number; run: () => void }[] = [];

  return {
    now: () => now,
    after: (ms, run) => {
      const one = { at: now + ms, run };

      waiting.push(one);

      return () => {
        waiting = waiting.filter((other) => other !== one);
      };
    },
    move: (ms) => {
      now += ms;
      const due = waiting.filter((one) => one.at <= now);

      waiting = waiting.filter((one) => one.at > now);
      due.forEach((one) => one.run());
    },
  };
}

/** No walk by hand: every one refused as busy. */
export const noHistory: HandHistory = {
  walk: async () => ({ refused: "busy", error: "no walk in this test" }),
  fill: async () => ({ refused: "busy", error: "no walk in this test" }),
};

/** An account that sends nothing: every act answered as though done, for a test of what only reads. */
export const idleOwner: OwnerAccount = {
  say: async () => ({ id: null, text: "" }),
  album: async () => [],
  typing: async () => {},
  delete: async () => {},
  react: async () => {},
  pin: async () => null,
  edit: async () => ({ id: 0, text: "", edited: false }),
  line: async () => 0,
};

/** The account routes as a listener serves them: a route that is none of theirs answered 404. */
export function servedRoutes(deps: RoutesDeps): (request: Request) => Promise<Response> {
  const handle = readerHandler(deps);

  return async (request) => (await handle(request)) ?? Response.json({ code: "no-route", error: "no route" }, { status: 404 });
}
