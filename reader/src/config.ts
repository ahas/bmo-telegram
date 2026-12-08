// What the person's program stands on (docs/boundary-api.md, 「The seam over runs」): the app registration and the
// provider's bot as a run hands them, which the resident keeps in its memory alone, and where each file of the
// program's folder on the node stands.

import { join } from "node:path";

/** Telegram's test data centre, where a run names one. */
export interface TestDc {
  id: number;
  address: string;
}

/** What a run hands the resident: the deployment's app registration, the provider's bot's number, whether the
 * account is kept online, and Telegram's test data centre where one is named. */
export interface Registration {
  apiId: number;
  apiHash: string;
  botId: number | null;
  online: boolean;
  testDc: TestDc | null;
}

type Environment = Record<string, string | undefined>;

function given(env: Environment, name: string): string | null {
  const value = env[name]?.trim();

  return value === undefined || value === "" ? null : value;
}

/** Telegram's test data centre as `TG_TEST_DC` names it, or null where it names none. */
export function testDcOf(env: Environment): TestDc | null {
  const value = given(env, "TG_TEST_DC");

  if (value === null) return null;

  const named = JSON.parse(value) as Partial<TestDc>;

  if (typeof named.id !== "number" || typeof named.address !== "string") throw new Error("TG_TEST_DC names no id and address");

  return { id: named.id, address: named.address };
}

/** The app registration as a run's environment hands it. */
export function appOf(env: Environment): { apiId: number; apiHash: string } {
  const apiId = Number(given(env, "TG_API_ID") ?? "");
  const apiHash = given(env, "TG_API_HASH");

  if (!Number.isInteger(apiId) || apiId <= 0) throw new Error("TG_API_ID is not a number");
  if (apiHash === null) throw new Error("TG_API_HASH is not set");

  return { apiId, apiHash };
}

/** The whole registration as a run's environment hands it to the resident. */
export function registrationFromEnvironment(env: Environment): Registration {
  const botNamed = given(env, "TG_BOT_ID");
  const botId = botNamed === null ? null : Number(botNamed);
  const online = given(env, "TG_ONLINE");

  if (botId !== null && !Number.isSafeInteger(botId)) throw new Error("TG_BOT_ID is not a number");
  if (online === null) throw new Error("TG_ONLINE is not set");
  if (online !== "true" && online !== "false") throw new Error("TG_ONLINE must be true or false");

  return { ...appOf(env), botId, online: online === "true", testDc: testDcOf(env) };
}

/** A registration as a route's body carries it, or null where it is not one. */
export function registrationOf(value: unknown): Registration | null {
  if (typeof value !== "object" || value === null) return null;

  const body = value as Record<string, unknown>;
  const testDc = body.testDc as Partial<TestDc> | null | undefined;

  if (typeof body.apiId !== "number" || typeof body.apiHash !== "string" || body.apiHash === "") return null;
  if (typeof body.online !== "boolean") return null;
  if (body.botId !== null && body.botId !== undefined && typeof body.botId !== "number") return null;
  if (testDc !== null && testDc !== undefined && (typeof testDc.id !== "number" || typeof testDc.address !== "string")) return null;

  return {
    apiId: body.apiId,
    apiHash: body.apiHash,
    botId: typeof body.botId === "number" ? body.botId : null,
    online: body.online,
    testDc: testDc === null || testDc === undefined ? null : { id: testDc.id as number, address: testDc.address as string },
  };
}

/** Where each file of the program's folder stands (docs/people.md, 「The program on the node」). */
export function places(folder: string): {
  store: string;
  avatars: string;
  lock: string;
  session: string;
  pendingSession: string;
  signIn: string;
  resident: string;
  answers: string;
  acts: string;
} {
  return {
    store: join(folder, "reader.db"),
    avatars: join(folder, "avatars"),
    lock: join(folder, "lock"),
    session: join(folder, "session"),
    pendingSession: join(folder, "session.pending"),
    signIn: join(folder, "sign-in.json"),
    resident: join(folder, "resident.json"),
    answers: join(folder, "answers"),
    acts: join(folder, "acts"),
  };
}
