// The person's program (docs/people.md, 「The program on the node」): one run of one act in the person's own
// account, on their own node. It reads its folder, the act and the sign-in from its environment, signs the account
// in where it must, does the act, keeps the session in its folder and ends with one line of JSON, which it also
// writes to `answer.json` there.

import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { mtproto, mtprotoSessions } from "../mtproto";
import { clientAccount, performed } from "./acts";
import { errorName, signedIn } from "./signin";

import type { TelegramClient } from "telegram";
import type * as TelegramPassword from "telegram/Password";
import type * as TelegramLogger from "telegram/extensions/Logger";
import type { PersonAct } from "./acts";
import type { Pending, PendingStore, SignIn, SignInAccount } from "./signin";

// The longest flood wait a run sleeps through; a longer one ends the run saying how long.
const floodSleepSeconds = 5;

/** What the run is handed, from its environment. */
export interface RunInputs {
  folder: string;
  apiId: number;
  apiHash: string;
  act: PersonAct;
  signIn: SignIn;
  // Telegram's test servers, by the data centre named, in place of its own (docs/people.md, 「The program on the
  // node」); null for Telegram's own.
  testDc: { id: number; address: string } | null;
}

function decoded<T>(value: string | undefined, name: string): T {
  if (value === undefined || value === "") throw new Error(`${name} is not set`);

  return JSON.parse(value) as T;
}

/** The run's inputs as the environment holds them. */
export function inputsOf(env: Record<string, string | undefined>): RunInputs {
  const folder = env.TG_PERSON_FOLDER ?? "";
  const apiId = Number(env.TG_API_ID ?? "");

  if (folder === "") throw new Error("TG_PERSON_FOLDER is not set");
  if (!Number.isInteger(apiId) || apiId <= 0) throw new Error("TG_API_ID is not a number");
  if ((env.TG_API_HASH ?? "") === "") throw new Error("TG_API_HASH is not set");

  return {
    folder,
    apiId,
    apiHash: env.TG_API_HASH as string,
    act: decoded<PersonAct>(env.TG_ACT, "TG_ACT"),
    signIn: decoded<SignIn>(env.TG_SIGN_IN, "TG_SIGN_IN"),
    testDc: (env.TG_TEST_DC ?? "") === "" ? null : decoded<{ id: number; address: string }>(env.TG_TEST_DC, "TG_TEST_DC"),
  };
}

/** The sign-in on its way, kept as `sign-in.json` in the folder. */
export function folderPending(folder: string): PendingStore {
  const file = join(folder, "sign-in.json");

  return {
    read: () => (existsSync(file) ? (JSON.parse(readFileSync(file, "utf8")) as Pending) : null),
    keep: (pending) => (pending === null ? rmSync(file, { force: true }) : writeFileSync(file, JSON.stringify(pending))),
  };
}

function signInAccount(client: TelegramClient, inputs: RunInputs): SignInAccount {
  const { Api } = mtproto();

  return {
    authorized: () => client.checkAuthorization(),
    sendCode: async (phone) => (await client.sendCode({ apiId: inputs.apiId, apiHash: inputs.apiHash }, phone)).phoneCodeHash,
    signIn: async (phoneNumber, phoneCodeHash, phoneCode) => {
      await client.invoke(new Api.auth.SignIn({ phoneNumber, phoneCodeHash, phoneCode }));
    },
    checkPassword: async (password) => {
      const { computeCheck } = require("telegram/Password") as typeof TelegramPassword;
      const asked = await client.invoke(new Api.account.GetPassword());

      await client.invoke(new Api.auth.CheckPassword({ password: await computeCheck(asked, password) }));
    },
  };
}

/** One run: the answer it ends with. */
export async function run(inputs: RunInputs): Promise<object> {
  mkdirSync(inputs.folder, { recursive: true });

  const sessionFile = join(inputs.folder, "session");
  const saved = existsSync(sessionFile) ? readFileSync(sessionFile, "utf8").trim() : "";
  const { Logger, LogLevel } = require("telegram/extensions/Logger") as typeof TelegramLogger;
  const session = new (mtprotoSessions().StringSession)(saved);

  if (inputs.testDc !== null && saved === "") session.setDC(inputs.testDc.id, inputs.testDc.address, 443);

  const client = new (mtproto().TelegramClient)(session, inputs.apiId, inputs.apiHash, {
    connectionRetries: 3,
    floodSleepThreshold: floodSleepSeconds,
    baseLogger: new Logger(LogLevel.NONE),
    testServers: inputs.testDc !== null,
  });

  try {
    await client.connect();

    const notSignedIn = await signedIn(signInAccount(client, inputs), folderPending(inputs.folder), inputs.signIn);

    return notSignedIn !== null ? { ok: false, ...notSignedIn } : await performed(clientAccount(client), inputs.act);
  } catch (error) {
    const name = errorName(error);
    const seconds = (error as { seconds?: unknown }).seconds;

    if (typeof seconds === "number") return { ok: false, code: "flood", seconds };
    if (name === "AUTH_KEY_UNREGISTERED" || name === "SESSION_REVOKED") {
      rmSync(sessionFile, { force: true });

      return { ok: false, code: "signed-out", why: name };
    }

    return { ok: false, code: "failed", why: name };
  } finally {
    const session = client.session.save() as unknown as string;

    if (session !== "") writeFileSync(sessionFile, session);

    await client.disconnect().catch(() => {});
  }
}

if (import.meta.main) {
  let answer: object;
  let folder: string | null = null;

  try {
    const inputs = inputsOf(process.env);

    folder = inputs.folder;
    answer = await run(inputs);
  } catch (error) {
    answer = { ok: false, code: "failed", why: error instanceof Error ? error.message : String(error) };
  }

  const line = JSON.stringify(answer);

  if (folder !== null) writeFileSync(join(folder, "answer.json"), line);
  process.stdout.write(`\n${line}\n`);
  process.exit(0);
}
