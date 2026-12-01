// One run of the person's program (docs/boundary-api.md, 「The seam over runs」): the act the service handed in
// `TG_ACT`, or in the act's file where it was too long for the environment, done against the folder and the
// resident there, its answer written to `answers/<id>.json` and printed as the run's last line where it is short
// enough, else a line naming that file. Every wait goes through `RunDeps`, so a test sets each one.

import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

import { registrationFromEnvironment } from "../config";
import { places } from "../config";
import { lockHolder } from "../lock";
import { POLICY, fill } from "../policy";
import { readResidentFile } from "../resident";

import type { ResidentState } from "../resident";

/** The act a run is handed. */
export type Act =
  | { id: string; act: "sign-in" }
  | { id: string; act: "ensure" }
  | { id: string; act: "relay"; method: string; path: string; body: unknown }
  | { id: string; act: "pump"; answers: unknown[]; waitMs: number }
  | { id: string; act: "stop" };

/** What a run answers: `ok`, and with what the act came to. */
export type Answer = { ok: boolean } & Record<string, unknown>;

/** The longest answer printed as the run's last line; a longer one is named by its file. */
export const printedBytes = 32 * 1024;

/** How old an answer or an act file grows before a run removes it. */
export const keptForMs = 60 * 60 * 1000;

/** How long `ensure` waits for a resident it started to answer. */
export const ensureWaitMs = 20_000;

/** How long `stop` waits for the resident to let the account go before it ends it. */
export const stopWaitMs = 10_000;

/** How long a run waits for the resident's answer, below the hub's ceiling on a run. */
export const residentWaitMs = 4 * 60 * 1000;

/** How often a waiting run looks again. */
export const lookEveryMs = 250;

// The file in answers/ naming the pumps whose answers stand there.
const pumpsFile = "pumps.txt";

type Environment = Record<string, string | undefined>;

/** What a run stands on; each a seam a test sets. */
export interface RunDeps {
  folder: string;
  env: Environment;
  now(): number;
  // A pause of `ms`, which a test makes pass at once.
  sleep(ms: number): Promise<void>;
  fetch(url: string, init: RequestInit): Promise<Response>;
  // A command run to its end: its exit code.
  spawn(argv: string[]): Promise<number>;
  kill(pid: number): void;
  platform: string;
  // The program's own path, the resident's executable.
  execPath: string;
  // The account signed in from the folder's session and the sign-in secret, as `signin-run.ts` does it.
  signIn(): Promise<Answer>;
}

function fieldsOf(value: unknown): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new Error("TG_ACT is no JSON object");

  return value as Record<string, unknown>;
}

/** The act as `TG_ACT` hands it, read from its file under the folder where it went up as one, which is then
 * removed. */
export function actOf(env: Environment, folder: string): Act {
  const raw = env.TG_ACT;

  if (raw === undefined || raw.trim() === "") throw new Error("TG_ACT is not set");

  let fields = fieldsOf(JSON.parse(raw));

  if (typeof fields.file === "string") {
    const file = join(folder, fields.file);

    if (!file.startsWith(places(folder).acts)) throw new Error("the act's file is not in the folder's acts/");

    fields = fieldsOf(JSON.parse(readFileSync(file, "utf8")));
    rmSync(file, { force: true });
  }

  const id = fields.id;

  if (typeof id !== "string" || !/^[A-Za-z0-9-]+$/.test(id)) throw new Error("the act names no id of letters, digits and hyphens");

  switch (fields.act) {
    case "sign-in":
    case "ensure":
    case "stop":
      return { id, act: fields.act };
    case "relay":
      if (typeof fields.method !== "string" || typeof fields.path !== "string" || !fields.path.startsWith("/")) {
        throw new Error("a relay names its method and its path");
      }

      return { id, act: "relay", method: fields.method, path: fields.path, body: fields.body ?? null };
    case "pump":
      return {
        id,
        act: "pump",
        answers: Array.isArray(fields.answers) ? fields.answers : [],
        waitMs: typeof fields.waitMs === "number" ? fields.waitMs : 20_000,
      };
    default:
      throw new Error(`no act ${String(fields.act)}`);
  }
}

/** The answers and acts older than an hour removed, and for a pump the answers of every earlier pump, whose
 * requests the service took already. */
export function pruned(folder: string, now: number, pumpId: string | null = null): void {
  const where = places(folder);

  for (const directory of [where.answers, where.acts]) {
    if (!existsSync(directory)) continue;

    for (const name of readdirSync(directory)) {
      const file = join(directory, name);

      if (name !== pumpsFile && now - statSync(file).mtimeMs > keptForMs) rmSync(file, { force: true });
    }
  }

  if (pumpId === null) return;

  const list = join(where.answers, pumpsFile);
  const earlier = existsSync(list) ? readFileSync(list, "utf8").split("\n").filter((id) => id !== "" && id !== pumpId) : [];

  for (const id of earlier) rmSync(join(where.answers, `${id}.json`), { force: true });

  mkdirSync(where.answers, { recursive: true });
  writeFileSync(list, `${pumpId}\n`);
}

/** The answer written to `answers/<id>.json`, and the line the run prints: the answer itself where it is short
 * enough, else a line naming its file. */
export function written(folder: string, id: string, answer: Answer): string {
  const where = places(folder);
  const line = JSON.stringify(answer);

  mkdirSync(where.answers, { recursive: true });
  writeFileSync(join(where.answers, `${id}.json`), line);

  return Buffer.byteLength(line) <= printedBytes ? line : JSON.stringify({ ok: true, file: `answers/${id}.json` });
}

// The resident's answer to one call, or null where no resident answers.
async function asked(deps: RunDeps, method: string, path: string, body: unknown): Promise<{ status: number; body: unknown } | null> {
  const resident = readResidentFile(places(deps.folder).resident);

  if (resident === null) return null;

  try {
    const response = await deps.fetch(`http://127.0.0.1:${resident.port}${path}`, {
      method,
      headers: { authorization: `Bearer ${resident.token}`, "content-type": "application/json" },
      body: method === "GET" || body === null || body === undefined ? undefined : JSON.stringify(body),
    });
    const text = await response.text();

    return { status: response.status, body: text === "" ? null : (JSON.parse(text) as unknown) };
  } catch {
    return null;
  }
}

// The resident's call answered, or `timeout` once the wait is over.
async function waited<T>(deps: RunDeps, call: Promise<T>): Promise<T | "timeout"> {
  return await Promise.race([call, deps.sleep(residentWaitMs).then(() => "timeout" as const)]);
}

// The resident's state, where one answers.
async function health(deps: RunDeps): Promise<ResidentState | null> {
  const answer = await asked(deps, "GET", "/health", null);

  return answer !== null && answer.status === 200 ? (answer.body as ResidentState) : null;
}

/** The start command for the node's system, with the account, the program and the folder filled in: the argv
 * to run, each in turn. */
export function startCommands(platform: string, program: string, folder: string): string[][] {
  const people = POLICY.people;
  const values = { account: basename(folder), program, folder };

  if (platform === "win32") {
    const quoted = Object.fromEntries(Object.entries(values).map(([name, value]) => [name, value.replaceAll("'", "''")]));

    return [["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", fill(people.resident_powershell, quoted)]];
  }

  return [people.resident_linux_clear.map((part) => fill(part, values)), people.resident_linux.map((part) => fill(part, values))];
}

async function ensure(deps: RunDeps): Promise<Answer> {
  const where = places(deps.folder);
  const registration = registrationFromEnvironment(deps.env);
  const registered = async (resident: "running" | "started"): Promise<Answer> => {
    await asked(deps, "POST", "/registration", registration);

    return { ok: true, resident, state: (await health(deps)) ?? undefined };
  };

  if (!existsSync(where.session) || readFileSync(where.session, "utf8").trim() === "") return { ok: true, resident: "no-session" };

  if ((await health(deps)) !== null) return await registered("running");

  const [clear, start] = startCommands(deps.platform, deps.execPath, deps.folder);

  // On Linux a failed unit of the same name is cleared first, whatever that answers.
  if (start !== undefined && clear !== undefined) await deps.spawn(clear).catch(() => 1);

  const code = await deps.spawn(start ?? clear ?? []);

  if (code !== 0) return { ok: false, code: "failed", why: `the resident's start ended with ${code}` };

  for (const deadline = deps.now() + ensureWaitMs; deps.now() < deadline; ) {
    if ((await health(deps)) !== null) return await registered("started");

    await deps.sleep(lookEveryMs);
  }

  return { ok: false, code: "failed", why: "the resident did not answer within twenty seconds of its start" };
}

async function relay(deps: RunDeps, act: Extract<Act, { act: "relay" }>): Promise<Answer> {
  const answer = await waited(deps, asked(deps, act.method, act.path, act.body));

  if (answer === "timeout") return { ok: false, code: "timeout", why: "the resident did not answer within four minutes" };
  if (answer === null) return { ok: false, code: "absent" };

  return { ok: true, status: answer.status, body: answer.body };
}

async function pump(deps: RunDeps, act: Extract<Act, { act: "pump" }>): Promise<Answer> {
  const body = { answers: act.answers, waitMs: act.waitMs, registration: registrationFromEnvironment(deps.env) };
  const answer = await waited(deps, asked(deps, "POST", "/pump", body));

  if (answer === "timeout") return { ok: false, code: "timeout", why: "the resident did not answer within four minutes" };
  if (answer === null) return { ok: false, code: "absent" };
  if (answer.status !== 200) return { ok: false, code: "failed", why: `the resident answered its pump with ${answer.status}` };

  const taken = answer.body as { requests?: unknown; state?: unknown };

  return { ok: true, requests: taken.requests ?? [], state: taken.state ?? null };
}

// The resident asked to stop, and ended where it does not let the account go in time. Only the resident is ever
// ended: a sign-in run holding the lock is left to end by itself.
async function stop(deps: RunDeps): Promise<Answer> {
  const where = places(deps.folder);
  const resident = readResidentFile(where.resident);
  const holds = (): boolean => resident !== null && lockHolder(where.lock) === resident.pid;

  if ((await asked(deps, "POST", "/stop", null)) === null && !holds()) return { ok: true, stopped: false };

  for (const deadline = deps.now() + stopWaitMs; deps.now() < deadline; ) {
    if (!holds()) return { ok: true, stopped: true };

    await deps.sleep(lookEveryMs);
  }

  if (resident !== null && holds()) deps.kill(resident.pid);

  return { ok: true, stopped: true };
}

/** The act done: what the run answers. */
export async function performed(act: Act, deps: RunDeps): Promise<Answer> {
  switch (act.act) {
    case "sign-in":
      return await deps.signIn();
    case "ensure":
      return await ensure(deps);
    case "relay":
      return await relay(deps, act);
    case "pump":
      return await pump(deps, act);
    case "stop":
      return await stop(deps);
  }
}

/** One whole run: the act read, done and answered, the folder pruned; the line the run prints last. */
export async function runOnce(deps: RunDeps): Promise<string> {
  let id = `failed-${deps.now()}`;
  let answer: Answer;
  let pumpId: string | null = null;

  try {
    const act = actOf(deps.env, deps.folder);

    id = act.id;
    pumpId = act.act === "pump" ? act.id : null;
    answer = await performed(act, deps);
  } catch (error) {
    answer = { ok: false, code: "failed", why: error instanceof Error ? error.message : String(error) };
  }

  try {
    pruned(deps.folder, deps.now(), pumpId);
  } catch (error) {
    console.error("the folder's old answers were not removed:", error);
  }

  return written(deps.folder, id, answer);
}
