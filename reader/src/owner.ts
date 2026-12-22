// What is sent through the account, in the account's own voice or the avatar's (docs/telegram.md, 「The
// owner's voice」): one part of words, and one album of files, each answering an earlier message where it
// names one, in the markup the service gives as HTML; the typing mark; a message deleted; and the owner's own
// reaction on a message, a message pinned and his own line edited; and the account's own number for a line the
// service names by its stamp. The service divides a send into the parts and
// albums Telegram takes, and puts the avatar's prefix before its words, before it asks; this is what the account
// is told for each, and what each went out as.

import { createHash } from "node:crypto";

import { accountMessageId } from "./numbering";
import { mtproto, mtprotoParse, mtprotoUploads } from "./mtproto";
import { POLICY } from "./policy";
import { peerOf, resolveEntity } from "./peers";

import type { Api, TelegramClient } from "telegram";
import type { OwnSends } from "./sends";
import type { Peers } from "./peers";

// The kinds a room receives a file as.
export type AttachmentKind = "photo" | "animation" | "video" | "audio" | "document";

// The image types Telegram shows as a photo. Everything else that is an image — a WebP, an HEIC, an SVG —
// goes as a file instead: Telegram would either recompress it into something else or refuse it, and the
// owner attached the file they meant.
const PHOTO_TYPES = new Set(["image/jpeg", "image/jpg", "image/png"]);
const PHOTO_EXTENSIONS: Record<string, string> = { "image/jpeg": ".jpg", "image/jpg": ".jpg", "image/png": ".png" };
const ANIMATION_TYPE = "image/gif";

// A file with no type of its own — some browsers send none for an unusual extension — is read off its name
// instead, which is the only other thing the upload carries.
const NAME_TYPES: Record<string, string> = {
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  png: "image/png",
  gif: "image/gif",
  webp: "image/webp",
  mp4: "video/mp4",
  mov: "video/quicktime",
  webm: "video/webm",
  mp3: "audio/mpeg",
  m4a: "audio/mp4",
  ogg: "audio/ogg",
  wav: "audio/wav",
};

function typeFromName(name: string): string {
  const extension = name.toLowerCase().split(".").pop() ?? "";

  return NAME_TYPES[extension] ?? "";
}

// A file's type as it carries one, or as its name says where it carries none.
function typeOf(mime: string, name: string): string {
  const type = mime.trim().toLowerCase();

  return type === "" ? typeFromName(name) : type;
}

/** What Telegram makes of a file: the kind follows the file's own type rather than the room it goes to. */
export function attachmentKind(mime: string, name: string): AttachmentKind {
  const guessed = typeOf(mime, name);

  if (guessed === ANIMATION_TYPE) {
    return "animation";
  }

  if (PHOTO_TYPES.has(guessed)) {
    return "photo";
  }

  if (guessed.startsWith("video/")) {
    return "video";
  }

  if (guessed.startsWith("audio/")) {
    return "audio";
  }

  return "document";
}

// The name the file travels under, the policy's name for a file with none of its own where it has none. A photo
// is only shown as one when its name says what it is, so a JPEG that arrived as "clipboard" is given the ending
// it already had by type; a photo whose type has no photo ending is refused rather than named for another type.
export function attachmentName(kind: AttachmentKind, name: string, mime: string): string {
  const trimmed = name.trim() === "" ? POLICY.kinds.unnamed_file : name.trim();

  if (kind !== "photo" || /\.(jpe?g|png)$/i.test(trimmed)) {
    return trimmed;
  }

  const type = typeOf(mime, name);
  const wanted = PHOTO_EXTENSIONS[type];

  if (wanted === undefined) throw new Error(`a photo of type "${type}" has no photo ending to be named with`);

  return `${trimmed}${wanted}`;
}

// What the account is told about the file: whether to keep it whole as a document, whether the room may
// stream it, and the one attribute a moving picture needs to move.
export interface AttachmentSendOptions {
  forceDocument: boolean;
  supportsStreaming: boolean;
  animated: boolean;
}

export function attachmentSendOptions(kind: AttachmentKind): AttachmentSendOptions {
  return {
    forceDocument: kind === "document",
    supportsStreaming: kind === "video",
    animated: kind === "animation",
  };
}

// What the account is told about an album of several: kept whole where it is one of documents, and streamed
// where it carries a video. An animation never stands in one.
export function albumSendOptions(kinds: readonly AttachmentKind[]): AttachmentSendOptions {
  return {
    forceDocument: kinds.includes("document"),
    supportsStreaming: kinds.includes("video"),
    animated: false,
  };
}

// One file sent in the account's voice.
export interface OwnerFile {
  name: string;
  mime: string;
  bytes: Uint8Array;
}

// One part of words on its way into a room in the account's voice: the plain words, and the dialect's HTML
// where they carry marks; `quote` is the passage of the message it answers that it quotes, where it quotes one.
export interface OwnerWords {
  chatId: number;
  text: string;
  markup: string | null;
  silent: boolean;
  replyToMessageId: number | null;
  quote: string | null;
}

// One album — or one file alone — on its way into a room in the account's voice, its caption plain and in the
// dialect's HTML where it carries marks.
export interface OwnerAlbum {
  chatId: number;
  files: OwnerFile[];
  caption: string;
  captionMarkup: string | null;
  replyToMessageId: number | null;
}

// One message a send went out as: the number the account gave it, where Telegram named it, and the words
// Telegram holds for it.
export interface OwnerSent {
  id: number | null;
  text: string;
}

// A line of the bot account's as the service names it: who sent it, when to the second in epoch milliseconds, the
// SHA-256 of its words, how many lines of the room the service holds so, and its place among them from zero in
// number order.
export interface LineStamp {
  chatId: number;
  senderId: number;
  sentAt: number;
  words: string;
  place: number;
  of: number;
}

/** The SHA-256 of a line's words, in lowercase hex, as the service reckons it too. */
export function wordsHash(words: string): string {
  return createHash("sha256").update(words, "utf8").digest("hex");
}

// The owner's own line given new words, the plain words and the dialect's HTML where they carry marks.
export interface OwnerEdit {
  chatId: number;
  messageId: number;
  text: string;
  markup: string | null;
}

// The line as an edit left it: the account's own number for it, the words Telegram now holds for it, and
// whether the edit changed them.
export interface OwnerEdited {
  id: number;
  text: string;
  edited: boolean;
}

export class ReaderUnavailable extends Error {
  constructor() {
    super("the account is not connected");
  }
}

export class ReplyUnreachable extends Error {
  constructor() {
    super("Telegram has no message here for the account to reply to");
  }
}

// What the account was asked to do to a message, as its refusal names it.
export type MessageAct = "delete" | "react to" | "pin" | "unpin" | "edit";

export class MessageGone extends Error {
  constructor(act: MessageAct) {
    super(`Telegram has no message here for the account to ${act}`);
  }
}

// A passage the account could not quote: the message it answers does not hold it, or Telegram turned the quote
// down. The service then sends the words as a whole reply with the passage written into them.
export class QuoteRefused extends Error {}

// A line the service names by its stamp that the account holds another number of times than the service does.
export class LineUnmatched extends Error {
  constructor(held: number, named: number) {
    super(`the account holds ${held} lines from that sender at that second with those words, and the service ${named}`);
  }
}

export class NotOwnLine extends Error {
  constructor() {
    super("the message is not the account's own, so it cannot edit it");
  }
}

// An act Telegram turned down for what it asked, in Telegram's own words.
export class TurnedDown extends Error {}

/** A refusal Telegram gives for what an act asked, its 400s, as the act turned down in Telegram's own words;
 * anything else, its flood limit and its own fault among them, as it came. */
export function turnedDown(error: unknown): unknown {
  const { code, errorMessage } = error as { code?: unknown; errorMessage?: unknown };

  return code === 400 && typeof errorMessage === "string" ? new TurnedDown(errorMessage) : error;
}

/** Whether Telegram answered that the act would change nothing: a reaction, a pin or words the message has
 * already. */
export function isUnchanged(error: unknown): boolean {
  return (error as { errorMessage?: unknown }).errorMessage === "MESSAGE_NOT_MODIFIED";
}

/** The number of the service message Telegram wrote for a pin, out of its answer to the pin; null where it wrote
 * none, as for an unpin or a message pinned already. */
export function pinServiceMessageId(answer: unknown): number | null {
  const { updates, update } = answer as { updates?: unknown; update?: unknown };
  const listed: unknown[] = Array.isArray(updates) ? updates : update === undefined ? [] : [update];

  for (const one of listed) {
    const message = (one as { message?: { className?: unknown; id?: unknown; action?: { className?: unknown } } }).message;

    if (message?.className === "MessageService" && message.action?.className === "MessageActionPinMessage" && typeof message.id === "number") {
      return message.id;
    }
  }

  return null;
}

/** What is sent through the account: one part of words, one album of files, the typing mark shown or
 * taken off, a message deleted for everyone, the account's own reaction put on a message or taken off, a message
 * pinned for everyone or unpinned, answering the service message Telegram wrote for a pin, the account's own
 * line edited, and the account's own number for the one line it holds with a stamp. */
export interface OwnerAccount {
  say(words: OwnerWords): Promise<OwnerSent>;
  album(album: OwnerAlbum): Promise<OwnerSent[]>;
  typing(chatId: number, on: boolean): Promise<void>;
  delete(chatId: number, messageId: number): Promise<void>;
  react(chatId: number, messageId: number, emoji: string): Promise<void>;
  pin(chatId: number, messageId: number, on: boolean, silent: boolean): Promise<number | null>;
  edit(edit: OwnerEdit): Promise<OwnerEdited>;
  line(stamp: LineStamp): Promise<number>;
}

// How the account reads what it is given: the service's markup as HTML, plain words as they stand. The
// client's own default would read them as markdown.
function parseModeOf(markup: string | null): "html" | false {
  return markup === null ? false : "html";
}

// Where the account sends into a room: the account, the peer and the number of the message it answers. The
// number the provider holds is turned into the account's own number where the room numbers messages per
// account, and the line is read back from the account to make sure it is there. A reply that cannot be named
// to Telegram is refused rather than sent as an ordinary message: the owner asked for the reference, and a
// message without it would read as something else.
async function readerTarget(
  client: TelegramClient | null,
  peers: Peers,
  chatId: number,
  replyToMessageId: number | null,
) {
  if (client === null) {
    throw new ReaderUnavailable();
  }

  const entity = await resolveEntity(client, peerOf(chatId, peers));

  if (replyToMessageId === null) {
    return { client, entity, replyTo: undefined, line: undefined };
  }

  const line = await heldMessage(client, entity, chatId, replyToMessageId);

  if (line === null) {
    throw new ReplyUnreachable();
  }

  return { client, entity, replyTo: line.id, line };
}

// The line the account holds under the number the provider names; null where it holds none.
async function heldMessage(client: TelegramClient, entity: Awaited<ReturnType<typeof resolveEntity>>, chatId: number, messageId: number) {
  const own = accountMessageId(chatId, messageId);

  if (own <= 0) return null;

  const [line] = await client.getMessages(entity, { ids: [own] });

  return line === undefined || line.id !== own ? null : line;
}

// The account's own number for a message the provider names, where the account holds a line under it; null
// where it holds none.
async function heldLine(client: TelegramClient, entity: Awaited<ReturnType<typeof resolveEntity>>, chatId: number, messageId: number): Promise<number | null> {
  return (await heldMessage(client, entity, chatId, messageId))?.id ?? null;
}

// A message a send answered: its number and the words Telegram holds for it.
interface SentMessage {
  id: number;
  date: number;
  message?: string;
}

// Where a passage stands in the message it quotes, in UTF-16 units as Telegram counts, and the marks of the
// message that fall within it, moved to start at the passage.
export interface QuotePlace {
  offset: number;
  entities: Api.TypeMessageEntity[];
}

/** Where `quote` first stands in the words of `line`, with the marks of the line that touch it cut to it; null
 * where the line does not hold the passage. */
export function quotePlace(line: { message?: string; entities?: Api.TypeMessageEntity[] }, quote: string): QuotePlace | null {
  const offset = (line.message ?? "").indexOf(quote);

  if (quote === "" || offset < 0) return null;

  const end = offset + quote.length;
  const entities: Api.TypeMessageEntity[] = [];

  for (const entity of line.entities ?? []) {
    const from = Math.max(entity.offset, offset);
    const to = Math.min(entity.offset + entity.length, end);

    if (to > from) {
      entities.push(new (entity.constructor as new (args: object) => Api.TypeMessageEntity)({ ...entity, offset: from - offset, length: to - from }));
    }
  }

  return { offset, entities };
}

// What turning the quote down comes to: Telegram's 400 as the quote's refusal, anything else as it came.
function quoteRefusal(error: unknown): unknown {
  const refused = turnedDown(error);

  return refused instanceof TurnedDown ? new QuoteRefused(refused.message) : error;
}

// One message sent as the account's reply quoting a passage: the client's own send names the message it answers
// by its number alone, so the request is made with the quote in it.
async function quoting(
  account: TelegramClient,
  entity: Awaited<ReturnType<typeof resolveEntity>>,
  asked: { message: string; markup: string | null; silent: boolean; replyTo: number; quote: string; place: QuotePlace },
): Promise<SentMessage> {
  const { Api } = mtproto();
  const peer = await account.getInputEntity(entity);
  const [message, entities] = await mtprotoParse()._parseMessageText(account, asked.message, parseModeOf(asked.markup));
  const request = new Api.messages.SendMessage({
    peer,
    message,
    entities,
    silent: asked.silent,
    replyTo: new Api.InputReplyToMessage({
      replyToMsgId: asked.replyTo,
      quoteText: asked.quote,
      quoteOffset: asked.place.offset,
      quoteEntities: asked.place.entities.length === 0 ? undefined : asked.place.entities,
    }),
  });
  const result = await account.invoke(request);

  if (result instanceof Api.UpdateShortSentMessage) return { id: result.id, date: result.date, message };

  const sent = account._getResponseMessage(request, result, peer) as SentMessage | undefined;

  if (sent === undefined) throw new Error("Telegram did not name the message the quoting reply went out as");

  return sent;
}

/** The account as this process's own connection to it, asked for at each send; every message a send
 * goes out as is noted in `sends`, so the live reading does not hand it over again, and handed to `went` with the
 * room it went into. */
export function heldOwnerAccount(
  client: () => TelegramClient | null,
  peers: Peers,
  sends: OwnSends,
  went: (chatId: number, message: { id: number; date: number }) => void,
): OwnerAccount {
  // The room reached and the account's own number for the line an act names; `MessageGone` where it holds none.
  const actedOn = async (chatId: number, messageId: number, act: MessageAct) => {
    const { client: account, entity } = await readerTarget(client(), peers, chatId, null);
    const own = await heldLine(account, entity, chatId, messageId);

    if (own === null) throw new MessageGone(act);

    return { account, entity, own };
  };
  const account: OwnerAccount = {
    // The markup where there is one, and the plain words where the account refuses it.
    // A quote goes as the account's own reply to the message with the passage, its place and its marks in it.
    say: async (words) => {
      const target = await readerTarget(client(), peers, words.chatId, words.replyToMessageId);
      const place = words.quote === null || target.line === undefined ? null : quotePlace(target.line, words.quote);

      if (words.quote !== null && place === null) throw new QuoteRefused("the message does not hold the passage the reply quotes");

      const send = (message: string, markup: string | null): Promise<SentMessage> =>
        place === null || target.replyTo === undefined
          ? target.client.sendMessage(target.entity, { message, replyTo: target.replyTo, parseMode: parseModeOf(markup), silent: words.silent })
          : quoting(target.client, target.entity, { message, markup, silent: words.silent, replyTo: target.replyTo, quote: words.quote!, place });
      let sent;

      try {
        try {
          sent = await send(words.markup ?? words.text, words.markup);
        } catch (error) {
          if (words.markup === null) throw error;

          sent = await send(words.text, null);
        }
      } catch (error) {
        throw place === null ? error : quoteRefusal(error);
      }

      went(words.chatId, sent);

      return { id: sent.id, text: sent.message ?? "" };
    },

    // An album of one is a file sent alone, which alone may be an animation.
    album: async (album) => {
      const { client: account, entity, replyTo } = await readerTarget(client(), peers, album.chatId, album.replyToMessageId);
      const kinds = album.files.map((file) => attachmentKind(file.mime, file.name));
      const uploads = album.files.map(
        (file, at) => new (mtprotoUploads().CustomFile)(attachmentName(kinds[at]!, file.name, file.mime), file.bytes.length, "", Buffer.from(file.bytes)),
      );
      const caption = album.caption === "" ? undefined : (album.captionMarkup ?? album.caption);
      const parseMode = parseModeOf(album.captionMarkup);

      if (uploads.length === 1) {
        const options = attachmentSendOptions(kinds[0]!);
        const sent = await account.sendFile(entity, {
          file: uploads[0]!,
          caption,
          parseMode,
          replyTo,
          forceDocument: options.forceDocument,
          supportsStreaming: options.supportsStreaming,
          attributes: options.animated ? [new (mtproto().Api.DocumentAttributeAnimated)()] : undefined,
          workers: 1,
        });

        went(album.chatId, sent);

        return [{ id: sent.id, text: sent.message ?? "" }];
      }

      const options = albumSendOptions(kinds);
      // Given several files the client sends one album and answers each of its messages, where the
      // platform's answer named it.
      const sent = (await account.sendFile(entity, {
        file: uploads,
        caption,
        parseMode,
        replyTo,
        forceDocument: options.forceDocument,
        supportsStreaming: options.supportsStreaming,
      })) as unknown as (SentMessage | undefined)[];

      for (const one of sent) {
        if (one !== undefined) went(album.chatId, one);
      }

      return album.files.map((_, at) => ({ id: sent[at]?.id ?? null, text: sent[at]?.message ?? "" }));
    },

    typing: async (chatId, on) => {
      const { client: account, entity } = await readerTarget(client(), peers, chatId, null);
      const { Api } = mtproto();
      const action = on ? new Api.SendMessageTypingAction() : new Api.SendMessageCancelAction();

      await account.invoke(new Api.messages.SetTyping({ peer: entity, action }));
    },

    // Deleted for everyone in the room, as a person deleting their own message would ask.
    delete: async (chatId, messageId) => {
      const { account, entity, own } = await actedOn(chatId, messageId, "delete");

      await account.deleteMessages(entity, [own], { revoke: true });
    },

    // The account's own reaction, as a person reacting would put it on: the emoji alone, or none to take it off.
    // A reaction the message already carries from the account is Telegram's MESSAGE_NOT_MODIFIED, and no failure.
    react: async (chatId, messageId, emoji) => {
      const { account, entity, own } = await actedOn(chatId, messageId, "react to");

      const { Api } = mtproto();
      const reaction = emoji === "" ? undefined : [new Api.ReactionEmoji({ emoticon: emoji })];

      try {
        await account.invoke(new Api.messages.SendReaction({ peer: entity, msgId: own, reaction }));
      } catch (error) {
        if (!isUnchanged(error)) throw error;
      }
    },

    // Pinned for everyone in the room, never for the account alone, as a person pinning in the room would ask.
    // The request is made by hand: the client's own pin reads a message numbered 0 as every pin taken off.
    pin: async (chatId, messageId, on, silent) => {
      const { account, entity, own } = await actedOn(chatId, messageId, on ? "pin" : "unpin");

      const { Api } = mtproto();

      try {
        return pinServiceMessageId(await account.invoke(new Api.messages.UpdatePinnedMessage({ peer: entity, id: own, silent, unpin: !on, pmOneside: false })));
      } catch (error) {
        if (isUnchanged(error)) return null;

        throw turnedDown(error);
      }
    },

    // The markup where there is one, and the plain words where the account refuses it; only the account's own
    // line takes new words. Words the line already says are Telegram's MESSAGE_NOT_MODIFIED, and no failure.
    edit: async (edit) => {
      const { client: account, entity } = await readerTarget(client(), peers, edit.chatId, null);
      const line = await heldMessage(account, entity, edit.chatId, edit.messageId);

      if (line === null) throw new MessageGone("edit");
      if (line.out !== true) throw new NotOwnLine();

      const unchanged = { id: line.id, text: line.message ?? "", edited: false };
      const change = async (text: string, markup: string | null) => {
        const edited = await account.editMessage(entity, { message: line.id, text, parseMode: parseModeOf(markup) });

        return { id: line.id, text: edited.message ?? "", edited: true };
      };

      try {
        return await change(edit.markup ?? edit.text, edit.markup);
      } catch (error) {
        if (isUnchanged(error)) return unchanged;
        if (edit.markup === null) throw turnedDown(error);
      }

      try {
        return await change(edit.text, null);
      } catch (error) {
        if (isUnchanged(error)) return unchanged;

        throw turnedDown(error);
      }
    },

    // Of the room's lines of that second from that sender with those words, the one at the stamp's place in number
    // order; the account's own lines are the owner's, under the number the bot account knows him by.
    line: async (stamp) => {
      const { client: account, entity } = await readerTarget(client(), peers, stamp.chatId, null);
      const second = Math.floor(stamp.sentAt / 1000);
      const lines = await account.getMessages(entity, { offsetDate: second + 1, limit: 100 });
      const matching = lines.filter(
        (line) => line.date === second && (line.out === true ? peers.me : Number(line.senderId?.toString())) === stamp.senderId && wordsHash(line.message ?? "") === stamp.words,
      );

      if (matching.length !== stamp.of) throw new LineUnmatched(matching.length, stamp.of);

      return matching.map((line) => line.id).sort((a, b) => a - b)[stamp.place]!;
    },
  };

  return {
    say: async (words) => await sends.sending(words.chatId, () => account.say(words), (sent) => [sent.id]),
    album: async (album) => await sends.sending(album.chatId, () => account.album(album), (sent) => sent.map((one) => one.id)),
    typing: account.typing,
    delete: account.delete,
    react: account.react,
    pin: account.pin,
    edit: account.edit,
    line: account.line,
  };
}

/** The name a refusal of the account crosses the seam under, or null where it is none. */
export function ownerRefusalName(error: unknown): "unavailable" | "unreachable" | "quote-refused" | "gone" | "not-own" | "turned-down" | null {
  if (error instanceof ReaderUnavailable) return "unavailable";
  if (error instanceof ReplyUnreachable) return "unreachable";
  if (error instanceof QuoteRefused) return "quote-refused";
  if (error instanceof MessageGone || error instanceof LineUnmatched) return "gone";
  if (error instanceof NotOwnLine) return "not-own";
  if (error instanceof TurnedDown) return "turned-down";

  return null;
}
