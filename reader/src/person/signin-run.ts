// The `sign-in` act (docs/people.md, 「Signing a person in」): under the folder's lock, the account connected from
// the folder's session and signed in with what the person's secret holds where it is not signed in yet; the
// session kept in the folder, and the account's own number answered once it is signed in. A flood wait longer
// than a few seconds is not slept through: the run ends saying how long.

import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";

import { appOf, places, testDcOf } from "../config";
import { takeLock } from "../lock";
import { mtproto, mtprotoSessions } from "../mtproto";
import { errorName, signedIn } from "./signin";

import type { TelegramClient } from "telegram";
import type * as TelegramPassword from "telegram/Password";
import type * as TelegramLogger from "telegram/extensions/Logger";
import type { Answer } from "./runs";
import type { Pending, PendingStore, SignIn, SignInAccount } from "./signin";

// The longest flood wait a run sleeps through; a longer one ends the run saying how long.
const floodSleepSeconds = 5;

type Environment = Record<string, string | undefined>;

/** The sign-in secret as `TG_SIGN_IN` hands it; none where it hands nothing. */
export function signInOf(env: Environment): SignIn {
  const value = env.TG_SIGN_IN?.trim() ?? "";

  return value === "" ? {} : (JSON.parse(value) as SignIn);
}

/** The sessions of the folder as a sign-in keeps them: the session read from, the authorized one where it stands,
 * else the one a sign-in on its way stands on; and the session kept after a sign-in, as the readable one only once
 * Telegram authorized it. A session not authorized yet is kept apart, in `session.pending`, so nothing reads the
 * account from it and nothing drops it as revoked: the code on its way was asked for on that session's key. */
export function folderSessions(folder: string): { saved(): { session: string; pending: boolean }; keep(session: string, authorized: boolean): void; drop(pending: boolean): void } {
  const where = places(folder);
  const read = (file: string): string => (existsSync(file) ? readFileSync(file, "utf8").trim() : "");

  return {
    saved: () => {
      const session = read(where.session);

      return session !== "" ? { session, pending: false } : { session: read(where.pendingSession), pending: true };
    },
    keep: (session, authorized) => {
      if (session === "") return;

      if (authorized) {
        writeFileSync(where.session, session, { mode: 0o600 });
        rmSync(where.pendingSession, { force: true });
      } else {
        writeFileSync(where.pendingSession, session, { mode: 0o600 });
        rmSync(where.session, { force: true });
      }
    },
    drop: (pending) => rmSync(pending ? where.pendingSession : where.session, { force: true }),
  };
}

/** The sign-in on its way, kept as `sign-in.json` in the folder. */
export function folderPending(folder: string): PendingStore {
  const file = places(folder).signIn;

  return {
    read: () => (existsSync(file) ? (JSON.parse(readFileSync(file, "utf8")) as Pending) : null),
    keep: (pending) => (pending === null ? rmSync(file, { force: true }) : writeFileSync(file, JSON.stringify(pending), { mode: 0o600 })),
  };
}

function signInAccount(client: TelegramClient, app: { apiId: number; apiHash: string }): SignInAccount {
  const { Api } = mtproto();

  return {
    authorized: () => client.checkAuthorization(),
    sendCode: async (phone) => (await client.sendCode(app, phone)).phoneCodeHash,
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

/** The account signed in on the node from `folder`, under its lock: `me` once it is, or why not. */
export async function signInRun(folder: string, env: Environment): Promise<Answer> {
  const where = places(folder);

  mkdirSync(folder, { recursive: true });

  let lock: ReturnType<typeof takeLock>;

  try {
    lock = takeLock(where.lock);
  } catch (error) {
    return { ok: false, code: "failed", why: `the session lock could not be taken: ${errorName(error)}` };
  }

  if (lock === null) return { ok: false, code: "held" };

  const app = appOf(env);
  const testDc = testDcOf(env);
  const sessions = folderSessions(folder);
  const { session: saved, pending } = sessions.saved();
  const { Logger, LogLevel } = require("telegram/extensions/Logger") as typeof TelegramLogger;
  const session = new (mtprotoSessions().StringSession)(saved);

  if (testDc !== null && saved === "") session.setDC(testDc.id, testDc.address, 443);

  const client = new (mtproto().TelegramClient)(session, app.apiId, app.apiHash, {
    connectionRetries: 3,
    floodSleepThreshold: floodSleepSeconds,
    baseLogger: new Logger(LogLevel.NONE),
    testServers: testDc !== null,
  });

  let revoked = false;
  let authorized = false;

  try {
    await client.connect();

    const notSignedIn = await signedIn(signInAccount(client, app), folderPending(folder), signInOf(env));

    if (notSignedIn !== null) return { ok: false, ...notSignedIn };

    authorized = true;

    const me = await client.getMe();

    return { ok: true, me: Number(me.id.toString()) };
  } catch (error) {
    const name = errorName(error);
    const seconds = (error as { seconds?: unknown }).seconds;

    if (typeof seconds === "number") return { ok: false, code: "flood", seconds };
    if (name === "AUTH_KEY_UNREGISTERED" || name === "SESSION_REVOKED") {
      revoked = true;
      sessions.drop(pending);

      return { ok: false, code: "signed-out", why: name };
    }

    return { ok: false, code: "failed", why: name };
  } finally {
    const kept = client.session.save() as unknown as string;

    if (!revoked) sessions.keep(kept, authorized);

    await client.disconnect().catch(() => {});
    await lock.release();
  }
}
