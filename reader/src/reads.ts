// How many people have read the account's own messages (docs/reader.md, 「Read counts」). Telegram tells an account
// only how far its own messages in a chat were read: in a one-to-one the other side read every one up to a number,
// in a group somebody did, and a small group lists who read a recent message when asked. So each of the account's
// own messages the resident saw go out is kept by its chat, and once the chat is read up to it, it is counted: read
// by one in a one-to-one, and in a group by the readers Telegram lists for it but the account, by one where Telegram
// lists none.

import { chatIdOfPeer } from "./aftermath";
import { resolveEntity } from "./history";
import { mtproto } from "./mtproto";
import { basicGroup } from "./numbering";

import type { TelegramClient } from "telegram";
import type { Stamp } from "./aftermath";

/** One message's count: by its number, or by its stamp in a basic group, as a reaction names it. */
export interface MessageReads {
  messageId?: number;
  stamp?: Stamp;
  readers: number;
}

/** The counts of one chat's messages, the chat as the account numbers it. */
export interface ReadsHeard {
  roomId: number;
  reads: MessageReads[];
}

/** The most of the account's own messages kept for one chat, and the most chats kept; the oldest go first. */
export const keptPerChat = 100;
export const keptChats = 500;

/** How many of a group's newest messages read are asked for their readers each time the group is read further. */
export const askedPerRead = 5;

/** What Telegram lists of one message's readers: how many there are but the account, none for this message (too
 * old, say), or none for any message of the chat (too large a group, or a channel). */
export type Listed = number | "message" | "chat";

export interface ReadsDeps {
  // Whether the chat's people are the account's to tell of, as for typing.
  tells(chatId: number): Promise<boolean>;
  // The readers Telegram lists for one of the account's messages in a group.
  listed(chatId: number, messageId: number): Promise<Listed>;
  tell(heard: ReadsHeard): Promise<void>;
  log?: (line: string) => void;
}

interface Own {
  id: number;
  stamp: Stamp;
  // The count last told, or null for none yet.
  told: number | null;
}

interface Chat {
  own: Own[];
  // The highest number the chat is read up to.
  upTo: number;
  // Whether Telegram lists readers in the chat; false once it said it never does.
  lists: boolean;
  counting: Promise<void> | null;
  again: boolean;
}

/** The read update's chat, as the account numbers it, and the number it is read up to; null for any other update. */
export function readUpTo(update: { className: string; peer?: unknown; channelId?: unknown; maxId?: number }): { chatId: number; maxId: number } | null {
  if (typeof update.maxId !== "number") return null;

  const peer =
    update.className === "UpdateReadHistoryOutbox"
      ? (update.peer as { className: string })
      : update.className === "UpdateReadChannelOutbox"
        ? { className: "PeerChannel", channelId: update.channelId }
        : null;
  const chatId = peer === null ? null : chatIdOfPeer(peer);

  return chatId === null ? null : { chatId, maxId: update.maxId };
}

/** The account's own messages kept by chat, each counted and told as its chat is read up to it. */
export class ReadCounts {
  private readonly chats = new Map<number, Chat>();

  constructor(private readonly deps: ReadsDeps) {}

  /** One of the account's own messages gone out into `chatId`, under the account's number for it; one the chat
   * was read past already, as one caught up after the read, is counted at once. */
  sent(chatId: number, id: number, stamp: Stamp): void {
    const chat = this.chatOf(chatId);

    chat.own.push({ id, stamp, told: null });
    chat.own.splice(0, Math.max(0, chat.own.length - keptPerChat));

    if (id <= chat.upTo) void this.read(chatId, chat.upTo);
  }

  /** `chatId` read up to `maxId`: its kept messages up to it counted and the changed counts told. A chat is counted
   * once at a time, a read heard meanwhile counted right after; what it returns settles once both are, and never
   * fails. */
  read(chatId: number, maxId: number): Promise<void> {
    const chat = this.chatOf(chatId);

    chat.upTo = Math.max(chat.upTo, maxId);

    if (chat.counting !== null) {
      chat.again = true;

      return chat.counting;
    }

    chat.counting = (async () => {
      do {
        chat.again = false;

        try {
          await this.count(chatId, chat);
        } catch (error) {
          (this.deps.log ?? console.error)(`resident reads of chat ${chatId} were not told: ${error instanceof Error ? error.message : String(error)}`);
        }
      } while (chat.again);

      chat.counting = null;
    })();

    return chat.counting;
  }

  // The chat kept, made the newest; the oldest let go past the bound.
  private chatOf(chatId: number): Chat {
    const chat = this.chats.get(chatId) ?? { own: [], upTo: 0, lists: true, counting: null, again: false };

    this.chats.delete(chatId);
    this.chats.set(chatId, chat);

    if (this.chats.size > keptChats) {
      const oldest = this.chats.keys().next().value;

      if (oldest !== undefined) this.chats.delete(oldest);
    }

    return chat;
  }

  private async count(chatId: number, chat: Chat): Promise<void> {
    const upTo = chat.upTo;
    const read = chat.own.filter((one) => one.id <= upTo);

    if (read.length === 0) return;

    const unread = (one: Own): boolean => one.id > upTo;

    if (!(await this.deps.tells(chatId))) {
      chat.own = chat.own.filter(unread);

      return;
    }

    // A group's newest messages read are asked for their readers each time, as more people read them; any older
    // one is counted once, and a one-to-one's for good.
    const asked = chatId < 0 ? read.slice(-askedPerRead) : [];
    const counted: [Own, number][] = [];

    for (const one of read) {
      let readers: number | null = null;

      if (chat.lists && asked.includes(one)) {
        const listed = await this.deps.listed(chatId, one.id);

        if (listed === "chat") chat.lists = false;

        // Somebody read it, though they may keep their reading from the list.
        if (typeof listed === "number") readers = Math.max(listed, 1);
      }

      // Read by one where nothing is listed, which never takes the place of a count told already.
      if (readers === null && one.told !== null) continue;

      readers ??= 1;

      if (one.told !== readers) counted.push([one, readers]);
    }

    if (counted.length > 0) {
      await this.deps.tell({ roomId: chatId, reads: counted.map(([one, readers]) => messageReads(chatId, one, readers)) });

      for (const [one, readers] of counted) one.told = readers;
    }

    chat.own = chat.own.filter((one) => unread(one) || (chat.lists && asked.includes(one)));
  }
}

function messageReads(chatId: number, one: Own, readers: number): MessageReads {
  return basicGroup(chatId) ? { stamp: one.stamp, readers } : { messageId: one.id, readers };
}

/** The readers Telegram lists for one of the account's messages, read on the account, the account left out. */
export function accountListed(client: TelegramClient, me: number): (chatId: number, messageId: number) => Promise<Listed> {
  return async (chatId, messageId) => {
    const { Api } = mtproto();

    try {
      const peer = await resolveEntity(client, chatId);

      if (peer instanceof Api.Channel && peer.broadcast === true) return "chat";

      const listed = await client.invoke(new Api.messages.GetMessageReadParticipants({ peer, msgId: messageId }));

      return listed.filter((one) => Number(one.userId.toString()) !== me).length;
    } catch (error) {
      const said = (error as { errorMessage?: unknown }).errorMessage;

      if (said === "CHAT_TOO_BIG") return "chat";

      // Telegram lists the readers of its recent messages alone.
      if (said === "MSG_TOO_OLD") return "message";

      console.error(`resident reads: the readers of ${messageId} in chat ${chatId} could not be listed:`, error);

      return "message";
    }
  };
}
