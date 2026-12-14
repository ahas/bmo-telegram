// The live reading on the account (docs/reader.md, 「What it is for」). Telegram never delivers one bot's messages
// to another bot, so the bot account alone cannot see what other bots say in a shared room. This reads every new
// message another bot writes in a room the receiver listens to, and a person's in a room the bot is not in where
// the service says it is the account's — its one-to-ones, and the rooms the receiver lists for it — the account's
// own there among them, and hands it to the service, which hands it to the receiver as read in the `human-reader`
// mode. The chat with the provider's own bot is the bot's to read and is never handed over here. A basic group's
// lines cross under the provider's own numbers (「Numbers」).

import bigInt from "big-integer";

import { CatchUp, telegramSource } from "./catchup";
import { fileIdOf, messageFileKind, messageHasPhoto, pictureOf, readerFileOf, seconds } from "./media";
import { deletionsOf, reactionsOf, SeenMessages } from "./aftermath";
import { providerMessageId } from "./numbering";
import { quotedPassageOf } from "./quote";
import { mtproto, mtprotoEvents, mtprotoSessions } from "./mtproto";
import { fill, POLICY } from "./policy";
import { RoomTells, startHearing, systemClock } from "./presence";
import { accountListed, ReadCounts, readUpTo } from "./reads";
import { base64Of, handedMessage, roomFacts } from "./service";

import type { Api, TelegramClient as Client } from "telegram";
import type { NewMessageEvent } from "telegram/events";
import type { AlbumNames } from "./albums";
import type { Entities, UpdateStore } from "./catchup";
import type { TestDc } from "./config";
import type { Peers } from "./media";
import type { ReadStore } from "./reads";
import type { OwnSends } from "./sends";
import type { HandedContext, RoomReading, Service } from "./service";

export interface ReaderDeps {
  peers: Peers;
  service: Service;
  sends: OwnSends;
  albums: AlbumNames;
}

const kinds = POLICY.kinds;

// The mark a wordless message from another bot is handed over under, in the words the bot account's
// reading uses for the same kinds.
export function readerMark(message: Api.Message, carriesPhoto: boolean): string {
  if (carriesPhoto) {
    return fill(kinds.photo, { caption: "" });
  }

  const { Api } = mtproto();
  const attributes = message.document?.attributes ?? [];
  const sticker = attributes.find((one): one is Api.DocumentAttributeSticker => one instanceof Api.DocumentAttributeSticker);

  if (sticker !== undefined) {
    return fill(kinds.sticker, { emoji: ` ${sticker.alt}`, set: "" });
  }

  const video = attributes.find((one): one is Api.DocumentAttributeVideo => one instanceof Api.DocumentAttributeVideo);

  if (video !== undefined) {
    const duration = seconds(Math.round(video.duration));

    if (video.roundMessage === true) {
      return fill(kinds.video_note, { duration });
    }

    return attributes.some((one) => one instanceof Api.DocumentAttributeAnimated)
      ? fill(kinds.gif, { duration })
      : fill(kinds.video, { duration, caption: "" });
  }

  const name = attributes.find((one): one is Api.DocumentAttributeFilename => one instanceof Api.DocumentAttributeFilename);

  return fill(kinds.document, { name: ` ${name?.fileName ?? kinds.unnamed_file}`, caption: "" });
}

// The sticker a message is, in the bot account's reading's shape as far as the account can tell it: its emoji,
// its set's name where Telegram names one, and whether it is an animated scene or a video; null for none.
function stickerOf(message: Api.Message): Record<string, unknown> | null {
  const { Api } = mtproto();
  const document = message.document;
  const sticker = document?.attributes.find((one): one is Api.DocumentAttributeSticker => one instanceof Api.DocumentAttributeSticker);

  if (document === undefined || document === null || sticker === undefined) {
    return null;
  }

  const mime = document.mimeType.toLowerCase();

  return {
    emoji: sticker.alt,
    ...(sticker.stickerset instanceof Api.InputStickerSetShortName ? { set_name: sticker.stickerset.shortName } : {}),
    is_animated: mime === "application/x-tgsticker",
    is_video: mime === "video/webm",
  };
}

// Telegram's own words, the custom emoji among their marks and the sticker the message is, as the bot account's
// reading keeps them, so a room draws the sticker where it can.
function metadataOf(message: Api.Message, text: string): unknown {
  const { Api } = mtproto();

  return {
    text,
    entities: (message.entities ?? []).flatMap((entity) =>
      entity instanceof Api.MessageEntityCustomEmoji
        ? [{ type: "custom_emoji", offset: entity.offset, length: entity.length, custom_emoji_id: String(entity.documentId) }]
        : [],
    ),
    sticker: stickerOf(message),
  };
}

// The file a message from another bot carries, gathered and handed over once it is had, or why not, under the
// same number the message itself crossed with.
async function gather(deps: ReaderDeps, client: Client, message: Api.Message, chatId: number): Promise<void> {
  const document = message.document!;
  const file = readerFileOf(document);
  const messageId = providerMessageId(chatId, message.id);

  try {
    const data = await client.downloadMedia(message);

    if (!(data instanceof Uint8Array)) {
      throw new Error("downloadMedia returned no data");
    }

    await deps.service.inbound({
      kind: "gathered",
      roomId: chatId,
      messageId,
      patch: {
        files: [{
          id: fileIdOf(message),
          name: file.name,
          mime: document.mimeType,
          bytes: base64Of(data),
          kind: messageFileKind(document),
        }],
      },
    });
  } catch (error) {
    console.error(`resident: keeping ${file.name} from chat ${chatId} failed:`, error);
    await deps.service.inbound({
      kind: "gathered",
      roomId: chatId,
      messageId,
      patch: { files: [], gatherFailure: POLICY.gathering.file_not_kept },
    });
  }
}

/** Whether a message from `sender` is the account's to hand over in a room the service says `room` of: another
 * bot's but the provider's own wherever the room is listened to, a person's only where the service says the
 * room's people are the account's, and the account's own (`out`) there too, but for one the resident's own send
 * went out as (`ownSend`). */
export function handsOver(
  sender: { id: number; bot: boolean; out?: boolean; ownSend?: boolean },
  room: RoomReading,
  botId: number | null,
): boolean {
  if (!room.listened) {
    return false;
  }

  if (sender.out === true) {
    return room.people && sender.ownSend !== true;
  }

  return sender.bot ? sender.id !== botId : room.people;
}

/** One new message the account read, handed to the service where it is the reader's to hand over. */
export async function ingest(deps: ReaderDeps, client: Client, event: NewMessageEvent): Promise<void> {
  const { Api } = mtproto();
  const message = event.message;
  const text = message.message;
  const eventChat = event.chatId;

  if (eventChat === undefined) {
    return;
  }

  const chatId = Number(eventChat.toString());

  // The chat with the provider's own bot is the bot account's to read.
  if (chatId === deps.peers.botId) {
    return;
  }

  // A message of an album crosses naming the album, so every picture of it is kept as one send's. The album is
  // named before anything is awaited, so the first of its messages read is the first Telegram delivered.
  const album =
    message.groupedId === undefined || message.groupedId === null
      ? null
      : deps.albums.name(chatId, message.groupedId.toString(), providerMessageId(chatId, message.id));
  const room = await deps.service.listened(chatId);

  if (!room.listened) {
    return;
  }

  const sender = await message.getSender();

  if (!(sender instanceof Api.User)) {
    return;
  }

  // The account's own message goes under the account's own number; one the resident's own send went out as is
  // the sender's already.
  const out = message.out === true;
  const ownSend = out && room.people && (await deps.sends.isOwn(chatId, message.id));
  const senderId = out ? deps.peers.me : Number(sender.id.toString());

  // The provider's own bot is read by the bot account, so its words are not read in again here; a person's
  // words, the account's own among them, are the bot account's to read wherever the bot is.
  if (!handsOver({ id: senderId, bot: !out && sender.bot === true, out, ownSend }, room, deps.peers.botId)) {
    return;
  }

  const chat = await message.getChat();
  const roomTitle = chat instanceof Api.Chat || chat instanceof Api.Channel ? chat.title : undefined;

  const document = message.document;
  const file = document === undefined || document === null ? null : readerFileOf(document);
  const carriesPhoto = file?.svg !== true && messageHasPhoto(message);

  if (text === "" && !carriesPhoto && file === null) {
    return;
  }

  const replyHeader = message.replyTo;
  const messageId = providerMessageId(chatId, message.id);
  const quotedPassage = quotedPassageOf(replyHeader);
  const context: HandedContext = {
    ...(roomTitle === undefined ? {} : { roomTitle }),
    ...(quotedPassage === null ? {} : { quotedPassage }),
    ...(text === "" ? {} : { spokenText: text }),
    metadata: metadataOf(message, text),
  };
  const handed = handedMessage({
    chatId,
    messageId,
    origin: "live",
    senderId,
    senderName: sender.firstName ?? sender.username ?? String(senderId),
    sentAt: message.date,
    text: text === "" ? readerMark(message, carriesPhoto) : text,
    replyToMessageId:
      replyHeader instanceof Api.MessageReplyHeader && replyHeader.replyToMsgId !== null && replyHeader.replyToMsgId !== undefined
        ? providerMessageId(chatId, replyHeader.replyToMsgId)
        : null,
    context,
    room: roomFacts(chatId, deps.peers.botId),
  });

  handed.album = album;

  // A photo, or an image sent as an uncompressed file: handed over as words are, with its bytes where they
  // could be had.
  if (carriesPhoto) {
    const picture = await pictureOf(client, message);

    if (picture !== null) {
      handed.context = { ...context, carriesFile: true };
      handed.files = [picture];
    }

    await deps.service.inbound({ kind: "message", roomId: chatId, messageId, message: handed });

    return;
  }

  if (file === null) {
    await deps.service.inbound({ kind: "message", roomId: chatId, messageId, message: handed });

    return;
  }

  // A file somebody handed over whose bytes are still on their way: the message says so and the files follow
  // once they are had. A caption is words in the room, and the bytes follow all the same.
  handed.context = { ...context, carriesFile: true };
  handed.gathering = true;

  await deps.service.inbound({ kind: "message", roomId: chatId, messageId, message: handed });
  await gather(deps, client, message, chatId);
}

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

// Whether the account's messages of a chat are counted: not in the chat with the provider's bot, which is the
// bot's, nor in the account's own chat, which holds no reader.
function countsReads(peers: Peers, chatId: number): boolean {
  return chatId !== peers.botId && chatId !== peers.me;
}

/** A message one of the resident's sends went out as into `chatId`, kept for its read count: Telegram pushes the
 * session that sent it nothing of it. */
export function keepSent(reads: Pick<ReadCounts, "sent">, peers: Peers, chatId: number, message: { id: number; date: number }): void {
  if (countsReads(peers, chatId)) reads.sent(chatId, message.id, { senderId: peers.me, sentAt: message.date * 1000 }, true);
}

/** Every new message the connected account reads handed on, and what happens to messages afterwards, each update
 * taken in its sequence's order and what the account missed caught up (docs/reader.md, 「Catching up」). `sent`
 * takes each message the resident's own sends go out as, and `stop` ends the catching up. */
export function startReader(
  deps: ReaderDeps,
  client: Client,
  store: UpdateStore & ReadStore,
): { sent(chatId: number, message: { id: number; date: number }): void; stop(): void } {
  // What the resident saw of each message, so a deletion or a reaction the account names by its own number finds
  // the message in a room that numbers it apart (docs/reader.md, 「What it hands over」).
  const seen = new SeenMessages();
  // Whose rooms' people are the account's to tell of: their typing, their presence and their reading.
  const tells = new RoomTells(async (chatId) => (await deps.service.listened(chatId)).tells, systemClock);
  // Who is writing and who is reachable (docs/reader.md, 「Typing and presence」).
  const hearing = startHearing({ client, service: deps.service, peers: deps.peers, tells });
  // How many have read the account's own messages (docs/reader.md, 「Read counts」).
  const reads = new ReadCounts({
    tells: (chatId) => tells.of(chatId),
    listed: accountListed(client, deps.peers.me),
    tell: (heard) => deps.service.reads(heard),
    store,
  });
  const hand = updateHand(deps, client, seen, hearing, reads);
  const catchUp = new CatchUp({
    source: telegramSource(client),
    store,
    clock: systemClock,
    hand,
    listened: async (chatId) => (await deps.service.listened(chatId)).listened,
  });

  client.addEventHandler((update: Api.TypeUpdate) => {
    catchUp.take(update, (update as { _entities?: Entities })._entities ?? new Map());
  }, new (mtprotoEvents().Raw)({}));
  catchUp.start();

  return {
    sent: (chatId, message) => keepSent(reads, deps.peers, chatId, message),
    stop: () => {
      catchUp.stop();
      reads.stop();
    },
  };
}

/** One update handed on, pushed or caught up alike: a new message, made into the event the client would make of
 * it with the users and chats `entities` names, to the live reading, the account's own kept for its read count, a
 * chat read up to the account's message to the counts, and anything else to what follows messages. It throws where
 * what the update carries was not handed over. */
export function updateHand(
  deps: ReaderDeps,
  client: Client,
  seen: SeenMessages,
  hearing: { update(update: { className: string }): Promise<void> },
  reads: Pick<ReadCounts, "sent" | "read">,
): (update: Api.TypeUpdate, entities: Entities) => Promise<void> {
  const { Api } = mtproto();
  const newMessages = new (mtprotoEvents().NewMessage)({});

  return async (update, entities) => {
    const event = newMessages.build(update, undefined, bigInt(deps.peers.me)) as NewMessageEvent | undefined;

    if (event !== undefined) {
      Object.assign(update, { _entities: entities });
      event._setClient(client);

      const message = event.message;
      const chatId = event.chatId === undefined ? null : Number(event.chatId.toString());
      const stamp = {
        senderId: message.out === true ? deps.peers.me : Number(message.senderId?.toString() ?? 0),
        sentAt: message.date * 1000,
      };

      if (chatId !== null) seen.remember(message.id, chatId, stamp);

      await ingest(deps, client, event);

      // Kept only once handed over: the receiving side drops the count of a message it does not hold yet.
      if (chatId !== null && message.out === true && countsReads(deps.peers, chatId)) {
        reads.sent(chatId, message.id, stamp);
      }

      return;
    }

    if (update instanceof Api.UpdateDeleteMessages || update instanceof Api.UpdateDeleteChannelMessages) {
      for (const deletion of deletionsOf(update, seen)) {
        if (deletion.roomId !== deps.peers.botId) await deps.service.deleted(deletion);
      }
    } else if (update instanceof Api.UpdateMessageReactions) {
      const reactions = reactionsOf(update, seen);

      if (reactions !== null && reactions.roomId !== deps.peers.botId) {
        await deps.service.reactions(reactions);
      }
    } else {
      const read = readUpTo(update);

      // Counted apart from the update's sequence, so a wait Telegram sets on asking for readers holds no update back.
      if (read === null) await hearing.update(update);
      else void reads.read(read.chatId, read.maxId);
    }
  };
}
