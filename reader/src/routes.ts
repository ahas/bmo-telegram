// The resident's routes, which the program's runs on the node call alone (docs/boundary-api.md, 「The resident's
// routes」): the chats the account is in, its contacts and a conversation started with them, a chat's members and
// recent messages, a picture or a file fetched through it, a room's history walked or filled by hand, and a send
// through the account, its typing mark, a delete, a reaction, a pin, an edit and the account's own number for a
// line named by its stamp. Every route takes the resident's own token; the resident's own routes, its health,
// registration, pump and stop, stand beside these (`resident.ts`).

import { fetchFile, fetchPicture } from "./media";
import { ChatUnresolved, DEFAULT_MAX, LARGEST_MAX } from "./messages";
import { providerMessageId } from "./numbering";
import { ownerRefusalName } from "./owner";

import type { TelegramClient } from "telegram";
import type { AccountContact, StartAsked, StartOutcome } from "./contacts";
import type { AccountRoom } from "./dialogs";
import type { AccountMember } from "./members";
import type { Peers } from "./media";
import type { MessagesAsked, RecentMessage } from "./messages";
import type { OwnerAccount } from "./owner";

/** A walk or a fill by hand, as the history routes answer it: begun, or refused by its name with why. */
export type HandWalk = { started: true } | { refused: "busy" | "unnamed" | "unresolved" | "unnumbered"; error: string };

/** The room history walked or filled by hand on the connected account. */
export interface HandHistory {
  walk(chatId: number, max: number | null): Promise<HandWalk>;
  fill(chatId: number, days: number): Promise<HandWalk>;
}

export interface RoutesDeps {
  token: string;
  peers: Peers;
  owner: OwnerAccount;
  client: () => TelegramClient | null;
  // Every chat the connected account is in.
  rooms: (client: TelegramClient) => Promise<AccountRoom[]>;
  // Every contact of the connected account.
  contacts: (client: TelegramClient) => Promise<AccountContact[]>;
  // A conversation started on the connected account.
  start: (client: TelegramClient, asked: StartAsked) => Promise<StartOutcome>;
  // A room's history walked or filled by hand.
  history: HandHistory;
  // One chat's recent messages, newest first, without a room standing for it.
  messages: (client: TelegramClient, asked: MessagesAsked) => Promise<RecentMessage[]>;
  // Everyone the connected account lists in one chat.
  members: (client: TelegramClient, chatId: number) => Promise<AccountMember[]>;
  // Why the account is not connected, where it is not.
  missing: () => string | null;
}

type Body = Record<string, unknown>;

const isNumber = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value);
const isText = (value: unknown): value is string => typeof value === "string";

function json(body: unknown, status = 200): Response {
  return Response.json(body, { status });
}

function failure(code: string, error: string, status: number): Response {
  return json({ code, error }, status);
}

// The message a send in the account's voice answers, as it crosses: null where none is named, undefined where
// what was named is not a number.
function replyOf(value: unknown): number | null | undefined {
  if (value === null || value === undefined) return null;

  return isNumber(value) ? value : undefined;
}

// The markup a send in the account's voice carries: null where none is given, undefined where what was given
// is not text.
function markupOf(value: unknown): string | null | undefined {
  if (value === null || value === undefined) return null;

  return isText(value) ? value : undefined;
}

// The passage a send in the account's voice quotes: null where none is given, undefined where what was given is
// not text or is empty.
function quoteOf(value: unknown): string | null | undefined {
  if (value === null || value === undefined) return null;

  return isText(value) && value !== "" ? value : undefined;
}

// A start as it crosses: a one-to-one with a contact, or a group of contacts under a title; null where it is
// neither.
function startOf(body: Body): StartAsked | null {
  const keys = Object.keys(body).sort().join(",");

  if (keys === "contactId" && isNumber(body.contactId)) return { contactId: body.contactId };

  const ids = body.contactIds;

  if (keys === "contactIds,title" && isText(body.title) && Array.isArray(ids) && ids.every(isNumber)) {
    return { title: body.title, contactIds: ids };
  }

  return null;
}

// A send through the account carried, a refusal of the account answered by its name.
async function asOwner(send: () => Promise<Body>): Promise<Response> {
  try {
    return json(await send());
  } catch (error) {
    const refused = ownerRefusalName(error);

    if (refused === null) throw error;

    return json({ refused, error: (error as Error).message });
  }
}

function routes(deps: RoutesDeps): Record<string, (body: Body) => Promise<Response>> {
  return {
    "/reader/picture": async (body) => {
      if (!isNumber(body.chatId) || !isNumber(body.messageId)) return failure("bad-request", "chatId and messageId (numbers) are required", 400);

      const sentAt = isNumber(body.sentAt) ? body.sentAt : null;

      return json(await fetchPicture(deps.client(), deps.peers, { chatId: body.chatId, messageId: body.messageId, sentAt }));
    },

    "/reader/file": async (body) => {
      if (!isNumber(body.chatId) || !isNumber(body.messageId) || !isNumber(body.sentAt)) {
        return failure("bad-request", "chatId, messageId and sentAt (numbers) are required", 400);
      }

      return json(await fetchFile(deps.client(), deps.peers, { chatId: body.chatId, messageId: body.messageId, sentAt: body.sentAt }));
    },

    "/history/walk": async (body) => {
      const max = body.max === null || body.max === undefined ? null : body.max;

      if (!isNumber(body.chatId) || (max !== null && (!isNumber(max) || max < 1))) {
        return failure("bad-request", "chatId (number) and max (a number above zero, or null) are required", 400);
      }

      if (deps.client() === null) return failure("not-ready", deps.missing() ?? notConnectedYet, 503);

      return json(await deps.history.walk(body.chatId, max));
    },

    "/history/fill": async (body) => {
      if (!isNumber(body.chatId) || !isNumber(body.days) || body.days <= 0) {
        return failure("bad-request", "chatId and days (numbers, days above zero) are required", 400);
      }

      if (deps.client() === null) return failure("not-ready", deps.missing() ?? notConnectedYet, 503);

      return json(await deps.history.fill(body.chatId, body.days));
    },

    "/account/say": async (body) => {
      const replyToMessageId = replyOf(body.replyToMessageId);
      const markup = markupOf(body.markup);
      const quote = quoteOf(body.quote);

      if (!isNumber(body.chatId) || !isText(body.text) || replyToMessageId === undefined || markup === undefined || quote === undefined || (quote !== null && replyToMessageId === null)) {
        return failure("bad-request", "chatId (number), text (string), a markup or null, a replyToMessageId or null and a quote (text, with a replyToMessageId) or null are required", 400);
      }

      const words = { chatId: body.chatId, text: body.text, markup, silent: body.silent === true, replyToMessageId, quote };

      return await asOwner(async () => {
        const sent = await deps.owner.say(words);

        return { messageId: sent.id === null ? null : providerMessageId(words.chatId, sent.id), text: sent.text };
      });
    },

    "/account/album": async (body) => {
      const replyToMessageId = replyOf(body.replyToMessageId);
      const files = Array.isArray(body.files) ? (body.files as Body[]) : null;

      const captionMarkup = markupOf(body.captionMarkup);

      if (!isNumber(body.chatId) || files === null || !files.every((file) => isText(file.name) && isText(file.mime) && isText(file.bytes)) || replyToMessageId === undefined || captionMarkup === undefined) {
        return failure("bad-request", "chatId (number), files ({ name, mime, bytes }), a captionMarkup or null and a replyToMessageId or null are required", 400);
      }

      const album = {
        chatId: body.chatId,
        files: files.map((file) => ({ name: file.name as string, mime: file.mime as string, bytes: new Uint8Array(Buffer.from(file.bytes as string, "base64")) })),
        caption: isText(body.caption) ? body.caption : "",
        captionMarkup,
        replyToMessageId,
      };

      return await asOwner(async () => {
        const sent = await deps.owner.album(album);

        return {
          ids: sent.map((one) => (one.id === null ? null : providerMessageId(album.chatId, one.id))),
          texts: sent.map((one) => one.text),
        };
      });
    },

    "/account/typing": async (body) => {
      if (!isNumber(body.chatId) || typeof body.on !== "boolean") return failure("bad-request", "chatId (number) and on (boolean) are required", 400);

      const chatId = body.chatId;
      const on = body.on;

      return await asOwner(async () => {
        await deps.owner.typing(chatId, on);

        return {};
      });
    },

    "/account/delete": async (body) => {
      if (!isNumber(body.chatId) || !isNumber(body.messageId)) return failure("bad-request", "chatId and messageId (numbers) are required", 400);

      const chatId = body.chatId;
      const messageId = body.messageId;

      return await asOwner(async () => {
        await deps.owner.delete(chatId, messageId);

        return {};
      });
    },

    "/account/reaction": async (body) => {
      if (!isNumber(body.chatId) || !isNumber(body.messageId) || !isText(body.emoji)) {
        return failure("bad-request", "chatId and messageId (numbers) and emoji (string) are required", 400);
      }

      const chatId = body.chatId;
      const messageId = body.messageId;
      const emoji = body.emoji;

      return await asOwner(async () => {
        await deps.owner.react(chatId, messageId, emoji);

        return {};
      });
    },

    "/account/pin": async (body) => {
      if (!isNumber(body.chatId) || !isNumber(body.messageId) || typeof body.on !== "boolean" || typeof body.silent !== "boolean") {
        return failure("bad-request", "chatId and messageId (numbers) and on and silent (booleans) are required", 400);
      }

      const chatId = body.chatId;
      const messageId = body.messageId;
      const on = body.on;
      const silent = body.silent;

      return await asOwner(async () => ({ messageId: await deps.owner.pin(chatId, messageId, on, silent) }));
    },

    "/account/line": async (body) => {
      if (!isNumber(body.chatId) || !isNumber(body.senderId) || !isNumber(body.sentAt) || !isText(body.words) || !isNumber(body.place) || !isNumber(body.of)) {
        return failure("bad-request", "chatId, senderId, sentAt, place and of (numbers) and words (string) are required", 400);
      }

      const stamp = { chatId: body.chatId, senderId: body.senderId, sentAt: body.sentAt, words: body.words, place: body.place, of: body.of };

      return await asOwner(async () => ({ messageId: await deps.owner.line(stamp) }));
    },

    "/account/edit": async (body) => {
      const markup = markupOf(body.markup);

      if (!isNumber(body.chatId) || !isNumber(body.messageId) || !isText(body.text) || markup === undefined) {
        return failure("bad-request", "chatId and messageId (numbers), text and a markup or null are required", 400);
      }

      const edit = { chatId: body.chatId, messageId: body.messageId, text: body.text, markup };

      return await asOwner(async () => {
        const line = await deps.owner.edit(edit);

        return { messageId: line.id, text: line.text, edited: line.edited };
      });
    },
  };
}

/** Why the account is not connected, where nothing more is known. */
const notConnectedYet = "the account is not connected yet";

/** The resident's account routes, every one under its token: a response, or null for a route that is not one of
 * them. */
export function readerHandler(deps: RoutesDeps): (request: Request) => Promise<Response | null> {
  const table = routes(deps);

  return async (request) => {
    const { pathname } = new URL(request.url);

    if (request.headers.get("authorization") !== `Bearer ${deps.token}`) {
      return failure("unauthorized", "the token is missing or wrong", 401);
    }

    const notConnected = (): string => deps.missing() ?? notConnectedYet;

    if (request.method === "GET" && pathname === "/reader/dialogs") {
      const client = deps.client();

      if (client === null) return failure("not-ready", notConnected(), 503);

      try {
        return json({ rooms: await deps.rooms(client) });
      } catch (error) {
        return failure("failed", error instanceof Error ? error.message : String(error), 500);
      }
    }

    if (request.method === "GET" && pathname === "/reader/contacts") {
      const client = deps.client();

      if (client === null) return failure("not-ready", notConnected(), 503);

      try {
        return json({ contacts: await deps.contacts(client) });
      } catch (error) {
        return failure("failed", error instanceof Error ? error.message : String(error), 500);
      }
    }

    if (request.method === "GET" && pathname === "/reader/messages") {
      const query = new URL(request.url).searchParams;
      const rawChat = query.get("chat");
      const rawMax = query.get("max");
      const rawSince = query.get("since");
      const chatId = rawChat === null || rawChat.trim() === "" ? Number.NaN : Number(rawChat);
      const max = rawMax === null ? DEFAULT_MAX : Number(rawMax);
      const since = rawSince === null || rawSince.trim() === "" ? null : Number(rawSince);

      if (!Number.isSafeInteger(chatId)) return failure("bad-request", "chat (a whole number) is required", 400);
      if (!Number.isSafeInteger(max) || max < 1 || max > LARGEST_MAX) {
        return failure("bad-request", `max must be a whole number from 1 to ${LARGEST_MAX}`, 400);
      }
      if (since !== null && (!Number.isSafeInteger(since) || since < 0)) {
        return failure("bad-request", "since must be epoch milliseconds", 400);
      }

      const client = deps.client();

      if (client === null) return failure("not-ready", notConnected(), 503);

      try {
        return json({ messages: await deps.messages(client, { chatId, max, since }) });
      } catch (error) {
        if (error instanceof ChatUnresolved) return failure("not-found", error.message, 404);

        return failure("failed", error instanceof Error ? error.message : String(error), 500);
      }
    }

    if (request.method === "GET" && pathname === "/reader/members") {
      const rawChat = new URL(request.url).searchParams.get("chat");
      const chatId = rawChat === null || rawChat.trim() === "" ? Number.NaN : Number(rawChat);

      if (!Number.isSafeInteger(chatId)) return failure("bad-request", "chat (a whole number) is required", 400);

      const client = deps.client();

      if (client === null) return failure("not-ready", notConnected(), 503);

      try {
        return json({ members: await deps.members(client, chatId) });
      } catch (error) {
        if (error instanceof ChatUnresolved) return failure("not-found", error.message, 404);

        return failure("failed", error instanceof Error ? error.message : String(error), 500);
      }
    }

    if (request.method === "POST" && pathname === "/reader/start") {
      const asked = startOf(((await request.json().catch(() => null)) ?? []) as Body);

      if (asked === null) return failure("bad-request", "contactId (number), or title (string) and contactIds (numbers), is required", 400);

      const client = deps.client();

      if (client === null) return failure("not-ready", notConnected(), 503);

      try {
        return json(await deps.start(client, asked));
      } catch (error) {
        return failure("failed", error instanceof Error ? error.message : String(error), 500);
      }
    }

    const route = request.method === "POST" ? table[pathname] : undefined;

    if (route === undefined) return null;

    const body = (await request.json().catch(() => null)) as Body | null;

    if (body === null || typeof body !== "object") return failure("bad-request", "a JSON body is required", 400);

    try {
      return await route(body);
    } catch (error) {
      return failure("failed", error instanceof Error ? error.message : String(error), 500);
    }
  };
}
