// The one connection on the account (docs/reader.md, 「Connecting」).

import { mtproto, mtprotoSessions } from "./mtproto";

import type { TelegramClient as Client } from "telegram";
import type { TestDc } from "./config";

/** The session Telegram no longer authorizes: the folder's session is dropped and the resident stands down. */
export class SessionRevoked extends Error {
  constructor() {
    super("Telegram no longer authorizes the session");
  }
}

// One connection on the account. A session must not be used from two places at once, so everything that needs
// the account — the live reading, the history walk, the profile pictures, the account's sends — shares the client
// this returns.
export async function connectAccount(account: { apiId: number; apiHash: string; session: string; testDc: TestDc | null }): Promise<Client> {
  const session = new (mtprotoSessions().StringSession)(account.session);

  if (account.testDc !== null && account.session === "") session.setDC(account.testDc.id, account.testDc.address, 443);

  const client = new (mtproto().TelegramClient)(
    session,
    account.apiId,
    account.apiHash,
    // A connection is tried again as often as it takes, and a flood wait Telegram names is slept through,
    // however long, the request then asked again as often as it is answered with one.
    { connectionRetries: Infinity, requestRetries: Infinity, floodSleepThreshold: Infinity, testServers: account.testDc !== null },
  );

  await client.connect();

  if (!(await client.isUserAuthorized())) {
    await client.disconnect();
    throw new SessionRevoked();
  }

  return client;
}
