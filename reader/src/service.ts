// The service as the resident reaches it (docs/boundary-api.md, 「The seam over runs」): what the account read,
// handed on to the receiver, and what the receiver says of its rooms, asked through the service, which is the
// only process that talks to another unit. The calls ride on the resident's queue (`queue.ts`).

import type { ReactionsSeen, RoomDeletion } from "./aftermath";
import type { PresenceHeard, TypingHeard } from "./presence";
import type { ReadsHeard } from "./reads";

// A message as it crosses the chat protocol (bmo-chat's `docs/contract.md`, 「Messages」). Its time is an
// integer of epoch milliseconds.
export interface HandedMessage {
  origin: "live" | "edit" | "history";
  senderId: number | null;
  senderName: string;
  sentAt: number;
  text: string;
  replyToMessageId: number | null;
  via: string;
  album: number | null;
  mode: "human-reader";
  context: HandedContext;
  room: RoomFacts;
  files: MessageFile[];
  gathering: boolean;
  gatherFailure?: string | null;
}

export interface HandedContext {
  roomTitle?: string;
  senderUsername?: string;
  replyToSenderId?: number;
  quotedPassage?: string;
  spokenText?: string;
  metadata?: unknown;
  carriesFile?: boolean;
  tag?: string;
  place?: MessagePlace;
}

/** A place a message shares (bmo-chat's `docs/contract.md`, 「Context」). */
export interface MessagePlace {
  latitude: number;
  longitude: number;
  live: boolean;
  title?: string;
  address?: string;
}

/** What the service says of reading a room: whether the receiver listens to it, whether a person's words in it
 * are the account's to hand over — a room the bot is not in that is a one-to-one of the account's or one the
 * receiver lists for it with `read` true — and whether its people's typing and presence are the account's to tell. */
export interface RoomReading {
  listened: boolean;
  people: boolean;
  tells: boolean;
}

export interface RoomFacts {
  identity: number | null;
  privateTo: number | null;
}

// A file as it crosses: its bytes in base64.
export interface FileItem {
  name: string;
  mime: string;
  bytes: string;
}

// A file a message carried, as it crosses: a file item and the id the same file crosses under each time.
export interface MessageFile extends FileItem {
  id: string;
  kind?: "photo" | "video" | "round-video" | "animation" | "audio" | "voice-note" | "sticker" | "document";
}

// The files a message's gathering promised, or why they could not be kept.
export interface GatheredPatch {
  files: MessageFile[];
  gatherFailure?: string;
}

export type Inbound =
  | { kind: "message"; roomId: number; messageId: number; message: HandedMessage }
  | { kind: "gathered"; roomId: number; messageId: number; patch: GatheredPatch };

// A room whose history the resident may walk, with the oldest message the receiver holds of it.
export interface HistoryRoom {
  chatId: number;
  oldestMessageId: number | null;
  oldestSentAt: number | null;
}

// What the service answers about the rooms whose history may be walked.
export type Rooms = { rooms: HistoryRoom[] } | { unanswered: string };

/** One profile picture taken, as it crosses: whose it is, when it was taken, and the JPEG in base64. */
export interface AvatarPicture {
  kind: "room" | "person";
  id: number;
  takenAt: number;
  bytes: string;
}

/** A subject that shows no picture any more. */
export interface AvatarGone {
  kind: "room" | "person";
  id: number;
}

/** What the resident asks of the service, each call a request its queue holds until a pump answers it
 * (docs/boundary-api.md, 「The requests the resident queues」). */
export interface Service {
  // Whether a run has handed the resident its registration, which it waits for before it opens the account.
  reachable(): Promise<boolean>;
  // A hand-over carried on to the receiver; a history line answers whether the receiver kept it.
  inbound(inbound: Inbound): Promise<{ kept?: boolean }>;
  listened(chatId: number): Promise<RoomReading>;
  rooms(): Promise<Rooms>;
  seen(): Promise<{ rooms: number[]; people: number[] }>;
  // The pictures a sweep took, as bytes, and the subjects that show none any more.
  avatarsChanged(pictures: AvatarPicture[], gone: AvatarGone[]): Promise<void>;
  // A message's reactions as the account sees them, carried on as a reaction change.
  reactions(seen: ReactionsSeen): Promise<void>;
  // Messages of one room deleted, carried on as a deletion.
  deleted(deletion: RoomDeletion): Promise<void>;
  // A person writing in a room now, or no longer, carried on as a typing mark.
  typing(heard: TypingHeard): Promise<void>;
  // People's presence, carried on as a presence change.
  presence(heard: PresenceHeard): Promise<void>;
  // How many people have read the account's own messages of one chat, carried on as a read change.
  reads(heard: ReadsHeard): Promise<void>;
}

/** The provider's key, written onto every message it hands over. */
export const via = "telegram";

/** What the provider knows of a room it hands a message of over. */
export function roomFacts(chatId: number, botId: number | null): RoomFacts {
  return {
    identity: botId,
    privateTo: chatId > 0 ? chatId : null,
  };
}

/** Bytes as they cross the wire. */
export function base64Of(bytes: Uint8Array): string {
  return Buffer.from(bytes).toString("base64");
}

/** The message a hand-over carries, with what the resident knows of it. `sentAt` is Telegram's own second; the
 * message crosses in epoch milliseconds. */
export function handedMessage(input: {
  chatId: number;
  messageId: number;
  origin: "live" | "edit" | "history";
  senderId: number | null;
  senderName: string;
  sentAt: number;
  text: string;
  replyToMessageId: number | null;
  context?: HandedContext;
  room: RoomFacts;
  files?: MessageFile[];
  gathering?: boolean;
}): HandedMessage {
  return {
    origin: input.origin,
    senderId: input.senderId,
    senderName: input.senderName,
    sentAt: input.sentAt * 1000,
    text: input.text,
    replyToMessageId: input.replyToMessageId,
    via,
    album: null,
    mode: "human-reader",
    context: input.context ?? {},
    room: input.room,
    files: input.files ?? [],
    gathering: input.gathering ?? false,
  };
}
