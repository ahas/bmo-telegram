// How many people have read the account's own messages (docs/reader.md, 「Read counts」). Telegram tells an account
// only how far its own messages in a chat were read: in a one-to-one the other side read every one up to a number,
// in a group somebody did, and a small group lists who read a recent message when asked. So each of the account's
// own messages the resident sent or saw go out is kept by its chat, and once the chat is read up to it, it is counted:
// read by one in a one-to-one, and in a group by the readers Telegram lists for it but the account, by one where
// Telegram lists none.

import { chatIdOfPeer } from "./aftermath";
import { resolveEntity } from "./history";
import { mtproto } from "./mtproto";
import { basicGroup, providerMessageId } from "./numbering";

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
  // Where the messages are also kept, so one read after the resident restarted is counted too.
  store?: ReadStore;
  log?: (line: string) => void;
}

/** One of the account's own messages kept for its count. */
export interface Own {
  id: number;
  stamp: Stamp;
  // The count last told, or null for none yet.
  told: number | null;
  // Whether the resident's own send answered its number, which the receiving side then holds it under.
  answered: boolean;
}

/** What is kept of one chat. */
export interface KeptChat {
  chatId: number;
  upTo: number;
  own: Own[];
}

export interface ReadStore {
  // Every chat kept, the one kept longest ago first.
  keptReads(): KeptChat[];
  keepReads(chat: KeptChat): void;
  dropReads(chatId: number): void;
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
  private stopped = false;

  /** The chats the store kept taken up, a message read but not told yet counted at once. */
  constructor(private readonly deps: ReadsDeps) {
    for (const { chatId, upTo, own } of deps.store?.keptReads() ?? []) this.chats.set(chatId, { own, upTo, lists: true, counting: null, again: false });

    for (const [chatId, chat] of [...this.chats]) {
      if (chat.own.some((one) => one.told === null && one.id <= chat.upTo)) void this.read(chatId, chat.upTo);
    }
  }

  /** Nothing more kept in the store, which may be closed after. */
  stop(): void {
    this.stopped = true;
  }

  /** One of the account's own messages gone out into `chatId`, under the account's number for it, kept once however
   * often it is heard of; one the chat was read past already, as one caught up after the read, is counted at once. */
  sent(chatId: number, id: number, stamp: Stamp, answered = false): void {
    const chat = this.chatOf(chatId);
    const held = chat.own.find((one) => one.id === id);

    if (held !== undefined) {
      held.answered ||= answered;
      this.keep(chatId, chat);

      return;
    }

    chat.own.push({ id, stamp, told: null, answered });
    chat.own.sort((a, b) => a.id - b.id);
    chat.own.splice(0, Math.max(0, chat.own.length - keptPerChat));
    this.keep(chatId, chat);

    if (id <= chat.upTo) void this.read(chatId, chat.upTo);
  }

  /** `chatId` read up to `maxId`: its kept messages up to it counted and the changed counts told. A chat is counted
   * once at a time, a read heard meanwhile counted right after; what it returns settles once both are, and never
   * fails. */
  read(chatId: number, maxId: number): Promise<void> {
    const chat = this.chatOf(chatId);

    chat.upTo = Math.max(chat.upTo, maxId);
    this.keep(chatId, chat);

    if (chat.counting !== null) {
      chat.again = true;

      return chat.counting;
    }

    chat.counting = (async () => {
      do {
        chat.again = false;

        try {
          await this.count(chatId, chat);
          this.keep(chatId, chat);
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

      if (oldest !== undefined) {
        this.chats.delete(oldest);
        if (!this.stopped) this.deps.store?.dropReads(oldest);
      }
    }

    return chat;
  }

  private keep(chatId: number, chat: Chat): void {
    if (!this.stopped && this.chats.get(chatId) === chat) this.deps.store?.keepReads({ chatId, upTo: chat.upTo, own: chat.own });
  }

  private async count(chatId: number, chat: Chat): Promise<void> {
    const upTo = chat.upTo;
    const read = chat.own.filter((one) => one.id <= upTo);
    // A group's newest messages read are asked for their readers each time, as more people read them; any older
    // one is counted once, and a one-to-one's for good.
    const asked = chatId < 0 ? read.slice(-askedPerRead) : [];
    const due = read.filter((one) => one.told === null || (chat.lists && asked.includes(one)));

    if (due.length === 0) return;

    if (!(await this.deps.tells(chatId))) {
      // Only what was looked at is let go: a message kept meanwhile waits for its own count.
      chat.own = chat.own.filter((one) => !read.includes(one));

      return;
    }

    const counted: [Own, number][] = [];

    for (const one of due) {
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
  }
}

// A basic group's line is named by the number the resident's send answered, and one only seen go out by its stamp.
function messageReads(chatId: number, one: Own, readers: number): MessageReads {
  return basicGroup(chatId) && !one.answered ? { stamp: one.stamp, readers } : { messageId: providerMessageId(chatId, one.id), readers };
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
