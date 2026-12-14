// The account opened in the resident (docs/reader.md): the one connection on it from the folder's session, the
// account's own number read from Telegram, and on that connection the live reading, the history walk, the profile
// pictures, typing and presence with the account kept online, and the routes the service relays to it. The session
// is written back to the folder, so the folder's copy stays current.

import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";

import { AlbumNames } from "./albums";
import { startAvatarSweeper } from "./avatars";
import { places } from "./config";
import { contactLister, makeGroup, startChat } from "./contacts";
import { roomLister } from "./dialogs";
import { FillUnnumbered, HistoryUnreadable, PeerUnresolved, fillNamedRoom, namedRoom, resolveEntity, startHistory, walkRoom } from "./history";
import { peerOf } from "./media";
import { chatMembers } from "./members";
import { recentMessages } from "./messages";
import { basicGroup } from "./numbering";
import { accountStatus, renewalOf, standOnline } from "./online";
import { heldOwnerAccount } from "./owner";
import { systemClock } from "./presence";
import { SessionRevoked, connectAccount, startReader } from "./reader";
import { OwnSends } from "./sends";
import { ReaderStore } from "./store";

import type { TelegramClient } from "telegram";
import type { Registration } from "./config";
import type { HistoryDeps, HistoryOutcome } from "./history";
import type { Peers } from "./media";
import type { Online } from "./online";
import type { OpenedAccount } from "./resident";
import type { HandHistory, HandWalk } from "./routes";
import type { Service } from "./service";

/** The session as the folder keeps it; empty where it holds none. */
export function folderSession(folder: string): string {
  const file = places(folder).session;

  return existsSync(file) ? readFileSync(file, "utf8").trim() : "";
}

/** The walks and fills by hand: one at a time on the account, each begun once the room is named and resolved, and
 * going on after the route has answered. `run` carries a walk on and logs how it ended. */
export function handHistory(deps: HistoryDeps, run: (going: Promise<HistoryOutcome>) => void = logged): HandHistory {
  let busy = false;

  const begin = async (chatId: number, checked: () => Promise<void>, walking: () => Promise<HistoryOutcome>): Promise<HandWalk> => {
    if (busy) return { refused: "busy", error: "a walk by hand already goes on the account" };

    busy = true;

    try {
      await checked();
      await resolveEntity(deps.client, peerOf(chatId, deps.peers));
    } catch (error) {
      busy = false;

      if (error instanceof HistoryUnreadable) return { refused: "unnamed", error: error.message };
      if (error instanceof FillUnnumbered) return { refused: "unnumbered", error: error.message };
      if (error instanceof PeerUnresolved) return { refused: "unresolved", error: error.message };

      return { refused: "unresolved", error: error instanceof Error ? error.message : String(error) };
    }

    run(walking().finally(() => {
      busy = false;
    }));

    return { started: true };
  };

  return {
    walk: async (chatId, max) => {
      let room: Awaited<ReturnType<typeof namedRoom>> | null = null;

      return await begin(
        chatId,
        async () => {
          room = await namedRoom(deps, chatId);
        },
        async () => await walkRoom(deps, room!, max === null ? {} : { maxMessages: max }),
      );
    },
    fill: async (chatId, days) =>
      await begin(
        chatId,
        async () => {
          await namedRoom(deps, chatId);

          if (basicGroup(chatId) && !(await deps.service.listened(chatId)).people) throw new FillUnnumbered(chatId);
        },
        async () => await fillNamedRoom(deps, chatId, Date.now() - days * 86_400_000),
      ),
  };
}

function logged(going: Promise<HistoryOutcome>): void {
  going.then(
    (outcome) => console.log(`history by hand: ${outcome.handed} messages handed over, ${outcome.kept} kept`),
    (error: unknown) => console.error("history by hand stopped:", error),
  );
}

/** The account opened from `folder` on `registration`: its machinery started on one connection, its own number
 * filled into `peers`. A session Telegram no longer authorizes is dropped from the folder, and the error says so.
 * Where anything fails once the connection stands, the connection is let go before the error goes on, so no client
 * is left on the session. `connect` is a seam a test sets. */
export async function openAccount(
  folder: string,
  registration: Registration,
  service: Service,
  peers: Peers,
  connect: typeof connectAccount = connectAccount,
): Promise<OpenedAccount> {
  const where = places(folder);
  let client: TelegramClient;

  try {
    client = await connect({ ...registration, session: folderSession(folder) });
  } catch (error) {
    if (error instanceof SessionRevoked) {
      rmSync(where.session, { force: true });
      Object.assign(error, { revoked: true });
    }

    throw error;
  }

  const keepSession = (): void => {
    const saved = client.session.save() as unknown as string;

    if (saved !== "") writeFileSync(where.session, saved, { mode: 0o600 });
  };
  let store: ReaderStore;
  let renewalMs: number | null = null;

  try {
    keepSession();

    const me = await client.getMe();

    peers.me = Number(me.id.toString());
    peers.botId = registration.botId;
    store = new ReaderStore(where.store);

    // Telegram pushes typing and a change of status only to a session that stands online (docs/reader.md,
    // 「Typing and presence」).
    if (registration.online) renewalMs = await renewalOf(client);
  } catch (error) {
    await client.disconnect().catch(() => undefined);
    throw error;
  }

  const sends = new OwnSends();
  const rooms = roomLister(peers);
  const contacts = contactLister(peers, rooms);
  const history: HistoryDeps = { client, peers, service, store };
  let online: Online | null = null;

  const reading = startReader({ peers, service, sends, albums: new AlbumNames(store) }, client, store);
  startHistory(history);
  startAvatarSweeper({ client, store, service, avatarDir: where.avatars, me: peers.me, botId: peers.botId });

  if (renewalMs !== null) online = standOnline(accountStatus(client), renewalMs, systemClock);

  return {
    me: peers.me,
    routes: {
      client: () => client,
      owner: heldOwnerAccount(() => client, peers, sends, reading.sent),
      rooms,
      contacts,
      start: (account, asked) =>
        startChat(asked, { contacts: () => contacts(account), makeGroup: (title, ids) => makeGroup(account, title, ids), forgetRooms: rooms.forget }, peers),
      messages: (account, asked) => recentMessages(account, peers, asked),
      members: (account, chatId) => chatMembers(account, peers, chatId),
      history: handHistory(history),
    },
    close: async () => {
      reading.stop();
      await online?.stop();
      keepSession();
      await client.disconnect().catch(() => undefined);
      store.close();
    },
  };
}
