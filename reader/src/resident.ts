// The resident (docs/people.md, 「The resident」; docs/reader.md): the person's program holding one account on its
// node for as long as it is read. It listens on the node's loopback alone, on a port the system gives it and with
// a token of its own, both written to `resident.json` in its folder; it waits for a run to hand it the app
// registration, then opens the account and runs the reader's machinery on it. What it asks of the service waits
// in its queue for the next `pump` run, and it stands down by itself where no pump has reached it for ten
// minutes.

import { randomBytes } from "node:crypto";
import { chmodSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";

import { registrationOf } from "./config";
import { ReaderUnavailable } from "./owner";
import { readerHandler } from "./routes";
import { RequestQueue, queuedService } from "./queue";

import type { Registration } from "./config";
import type { Peers } from "./media";
import type { Clock } from "./presence";
import type { RequestAnswer } from "./queue";
import type { RoutesDeps } from "./routes";
import type { Service } from "./service";

/** How long the resident waits for a pump before it stands down. */
export const standDownMs = 10 * 60 * 1000;

/** The first pause before an account that did not open is opened again, and the longest, the pause doubling
 * between them (docs/reader.md, 「Connecting」). */
export const firstReopenMs = 2_000;
export const longestReopenMs = 60_000;

/** The longest a pump may hold its request waiting for one to come. */
export const longestPumpWaitMs = 60_000;

/** What the resident's own token opens with, so a secret-shape sweep finds it by its prefix alone; random hex
 * follows it. */
export const residentTokenPrefix = "sk-bmo-";

/** What the resident says of the account: whether it is connected, why not, and its own number once known. */
export interface ResidentState {
  connected: boolean;
  reason: string | null;
  me: number | null;
}

/** What `resident.json` holds. */
export interface ResidentFile {
  port: number;
  token: string;
  pid: number;
}

/** The account as it is opened on a registration: its own number, and what lets it go. */
export interface OpenedAccount {
  me: number;
  // The routes' side of the account, the connection and what is sent through it.
  routes: Omit<RoutesDeps, "token" | "peers" | "missing">;
  close(): Promise<void>;
}

/** What the resident stands on; each a seam a test sets. */
export interface ResidentDeps {
  clock: Clock;
  // The account opened with the registration, its people's words handed to `service`, `peers` filled in.
  open(registration: Registration, service: Service, peers: Peers): Promise<OpenedAccount>;
  // The process ended, once everything is let go.
  exit(code: number): void;
  token?: string;
  standDownMs?: number;
}

type Body = Record<string, unknown>;

function json(body: unknown, status = 200): Response {
  return Response.json(body, { status });
}

function failure(code: string, error: string, status: number): Response {
  return json({ code, error }, status);
}

// The answers a pump brings, each `id`, `status` and `body`; null where they are not that.
function answersOf(value: unknown): RequestAnswer[] | null {
  if (value === undefined || value === null) return [];
  if (!Array.isArray(value)) return null;

  const answers: RequestAnswer[] = [];

  for (const one of value as Body[]) {
    if (typeof one?.id !== "string" || typeof one.status !== "number") return null;

    answers.push({ id: one.id, status: one.status, body: one.body ?? null });
  }

  return answers;
}

/** The resident's state and routes, with what it stands on. */
export class Resident {
  readonly token: string;
  readonly queue: RequestQueue;
  readonly service: Service;
  readonly peers: Peers = { me: 0, botId: null };
  private registration: Registration | null = null;
  private opened: OpenedAccount | null = null;
  private opening: Promise<void> | null = null;
  private reason: string | null = "the account waits for its registration";
  private lastPump: number;
  private callOff: () => void = () => undefined;
  private reopenMs = firstReopenMs;
  private callOffReopen: () => void = () => undefined;
  private stopping: Promise<void> | null = null;
  private readonly accountRoutes: (request: Request) => Promise<Response | null>;

  constructor(private readonly deps: ResidentDeps) {
    this.token = deps.token ?? residentTokenPrefix + randomBytes(32).toString("hex");
    this.queue = new RequestQueue(deps.clock);
    this.service = queuedService(this.queue, () => this.registration !== null);
    this.lastPump = deps.clock.now();
    this.watch();
    this.accountRoutes = readerHandler({
      token: this.token,
      peers: this.peers,
      missing: () => this.reason,
      // Every account route answers not-ready until the account is opened.
      client: () => this.opened?.routes.client() ?? null,
      owner: {
        say: async (words) => await this.routes().owner.say(words),
        album: async (album) => await this.routes().owner.album(album),
        typing: async (chatId, on) => await this.routes().owner.typing(chatId, on),
        delete: async (chatId, messageId) => await this.routes().owner.delete(chatId, messageId),
        react: async (chatId, messageId, emoji) => await this.routes().owner.react(chatId, messageId, emoji),
        pin: async (chatId, messageId, on, silent) => await this.routes().owner.pin(chatId, messageId, on, silent),
        line: async (stamp) => await this.routes().owner.line(stamp),
        edit: async (edit) => await this.routes().owner.edit(edit),
      },
      rooms: async (client) => await this.routes().rooms(client),
      contacts: async (client) => await this.routes().contacts(client),
      start: async (client, asked) => await this.routes().start(client, asked),
      messages: async (client, asked) => await this.routes().messages(client, asked),
      members: async (client, chatId) => await this.routes().members(client, chatId),
      history: {
        walk: async (chatId, max) => await this.routes().history.walk(chatId, max),
        fill: async (chatId, days) => await this.routes().history.fill(chatId, days),
      },
    });
  }

  private routes(): OpenedAccount["routes"] {
    if (this.opened === null) throw new ReaderUnavailable();

    return this.opened.routes;
  }

  /** What the resident says of the account now. */
  state(): ResidentState {
    return { connected: this.opened !== null && this.opened.routes.client() !== null, reason: this.opened === null ? this.reason : null, me: this.opened?.me ?? null };
  }

  // The stand-down watch: armed again at each pump, it stops the resident once none came in time.
  private watch(): void {
    this.callOff();

    const limit = this.deps.standDownMs ?? standDownMs;

    this.callOff = this.deps.clock.after(limit, () => {
      if (this.deps.clock.now() - this.lastPump >= limit) {
        console.log("resident: no pump reached it in time; it stands down");
        void this.stop();
      } else {
        this.watch();
      }
    });
  }

  /** The registration kept in memory, and the account opened on it where it is not open and no opening goes on
   * or waits to be tried again. */
  register(registration: Registration): void {
    this.registration = registration;
    this.peers.botId = registration.botId;

    if (this.opening === null && this.opened === null && this.stopping === null) this.opening = this.open(registration);
  }

  // The account opened once. One that does not open is opened again, on the latest registration, after a pause that
  // doubles up to a minute; the opening stands until then, so no two go at once. A session Telegram no longer
  // authorizes is not tried again: the resident stands down.
  private async open(registration: Registration): Promise<void> {
    this.reason = "the account is connecting";

    try {
      this.opened = await this.deps.open(registration, this.service, this.peers);
      this.peers.me = this.opened.me;
      this.reason = null;
      this.reopenMs = firstReopenMs;
      console.log("resident: the account is connected");
    } catch (error) {
      this.reason = `the account did not connect: ${error instanceof Error ? error.message : String(error)}`;
      console.error(`resident: ${this.reason}`);

      if ((error as { revoked?: boolean }).revoked === true) {
        await this.stop();

        return;
      }

      if (this.stopping !== null) return;

      const pause = this.reopenMs;

      this.reopenMs = Math.min(pause * 2, longestReopenMs);
      this.callOffReopen = this.deps.clock.after(pause, () => {
        this.opening = null;

        if (this.registration !== null) this.register(this.registration);
      });
    }
  }

  /** The resident's own routes, then the account's, each under its token. */
  async handle(request: Request): Promise<Response> {
    if (request.headers.get("authorization") !== `Bearer ${this.token}`) {
      return failure("unauthorized", "the token is missing or wrong", 401);
    }

    const { pathname } = new URL(request.url);

    if (request.method === "GET" && pathname === "/health") return json(this.state());

    if (request.method === "POST" && pathname === "/registration") {
      const registration = registrationOf(await request.json().catch(() => null));

      if (registration === null) return failure("bad-request", "apiId (number), apiHash (string), botId, online and testDc are required", 400);

      this.register(registration);

      return json({});
    }

    if (request.method === "POST" && pathname === "/pump") return await this.pump((await request.json().catch(() => null)) as Body | null);

    if (request.method === "POST" && pathname === "/stop") {
      void this.stop();

      return json({});
    }

    return (await this.accountRoutes(request)) ?? failure("no-route", `no route ${request.method} ${pathname}`, 404);
  }

  private async pump(body: Body | null): Promise<Response> {
    const answers = answersOf(body?.answers);
    const waitMs = typeof body?.waitMs === "number" ? Math.min(Math.max(body.waitMs, 0), longestPumpWaitMs) : 0;

    if (body === null || answers === null) return failure("bad-request", "answers (each id, status and body) and waitMs are required", 400);

    const registration = body.registration === undefined ? null : registrationOf(body.registration);

    if (registration !== null) this.register(registration);

    this.lastPump = this.deps.clock.now();
    this.watch();
    this.queue.answer(answers);

    const requests = await this.queue.take(waitMs);

    return json({ requests, state: this.state() });
  }

  /** The account let go and the process ended: said offline, disconnected, the lock released. */
  async stop(): Promise<void> {
    this.stopping ??= (async () => {
      this.callOff();
      this.callOffReopen();

      try {
        await this.opened?.close();
      } catch (error) {
        console.error("resident: the account was not let go cleanly:", error);
      }

      this.deps.exit(0);
    })();

    await this.stopping;
  }
}

/** The resident's file in its folder, written readable by the user alone. */
export function writeResidentFile(path: string, file: ResidentFile): void {
  writeFileSync(path, JSON.stringify(file), { mode: 0o600 });
  chmodSync(path, 0o600);
}

/** The resident's file as its folder holds it, or null where none stands or it does not read. */
export function readResidentFile(path: string): ResidentFile | null {
  if (!existsSync(path)) return null;

  try {
    const file = JSON.parse(readFileSync(path, "utf8")) as Partial<ResidentFile>;

    return typeof file.port === "number" && typeof file.token === "string" && typeof file.pid === "number"
      ? { port: file.port, token: file.token, pid: file.pid }
      : null;
  } catch {
    return null;
  }
}

/** The resident's file taken away, where it is still this process's. */
export function removeResidentFile(path: string, pid: number = process.pid): void {
  if (readResidentFile(path)?.pid === pid) rmSync(path, { force: true });
}
