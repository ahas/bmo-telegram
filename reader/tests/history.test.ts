import { describe, expect, test } from "bun:test";

import {
  FillUnnumbered,
  fillNamedRoom,
  historyMessageText,
  historyRooms,
  historyStanding,
  HistoryUnreadable,
  PeerUnresolved,
  walkAll,
  walkNamedRoom,
  walkRoom,
} from "../src/history";
import { providerMessageId } from "../src/numbering";
import { mtproto } from "../src/mtproto";
import { ReaderStore } from "../src/store";
import { BOT_ID, keptService, offTheWire, OWNER_ID } from "./support";
import { gatherOneToOnes } from "../src/history";

import type { TelegramClient } from "telegram";

const peers = { me: OWNER_ID, botId: BOT_ID };

describe("a room's walk", () => {
  test("hands each line over as history under the number it is kept by, below the receiver's first message", async () => {
    const { Api } = mtproto();
    const asked: unknown[] = [];
    const photo = new Api.Photo({ id: 1n, accessHash: 2n, fileReference: Buffer.from([]), date: 1, sizes: [], dcId: 2 } as never);
    const lines = [
      new Api.Message({ id: 12, message: "older words", date: 1_700_000_010 } as never),
      new Api.Message({ id: 11, message: "", date: 1_700_000_005, media: new Api.MessageMediaPhoto({ photo }) } as never),
      new Api.Message({ id: 13, message: "newer than the receiver holds", date: 1_700_000_100 } as never),
    ];
    const client = {
      getEntity: async (peer: number) => ({ id: peer }),
      getDialogs: async () => [],
      iterMessages: async function* (entity: unknown, options: unknown) {
        asked.push(entity, options);
        yield* lines;
      },
    } as unknown as TelegramClient;
    const service = keptService({ kept: true });
    const store = new ReaderStore(":memory:");
    const room = { chatId: -5000000002, oldestMessageId: 900, oldestSentAt: 1_700_000_050_000 };

    const outcome = await walkRoom({ client, peers, service, store, pause: async () => undefined }, room);

    expect(outcome).toEqual({ handed: 2, kept: 2, reachedTop: true });
    expect(asked[1]).toEqual({ offsetId: 0, offsetDate: 1_700_000_050, limit: undefined });
    expect(
      service.handed.map((one) =>
        one.kind === "message" && one.message.origin === "history"
          ? [one.messageId, one.message.text, one.message.mode, one.message.sentAt]
          : null,
      ),
    ).toEqual([
      [providerMessageId(-5000000002, 12), "older words", "human-reader", 1_700_000_010_000],
      [providerMessageId(-5000000002, 11), "[Photo]", "human-reader", 1_700_000_005_000],
    ]);
    expect(store.historyProgress(-5000000002)?.doneAt).not.toBeNull();
  });

  test("a line whose reply quotes a passage the sender chose hands it over; a server-added quote stays a plain reply", async () => {
    const { Api } = mtproto();
    const lines = [
      new Api.Message({
        id: 22,
        message: "answers a part",
        date: 1_700_000_020,
        replyTo: new Api.MessageReplyHeader({ replyToMsgId: 10, quote: true, quoteText: "the chosen part" } as never),
      } as never),
      new Api.Message({
        id: 21,
        message: "answers the whole",
        date: 1_700_000_010,
        replyTo: new Api.MessageReplyHeader({ replyToMsgId: 10, quoteText: "added by the server" } as never),
      } as never),
    ];
    const client = {
      getEntity: async (peer: number) => ({ id: peer }),
      getDialogs: async () => [],
      iterMessages: async function* () {
        yield* lines;
      },
    } as unknown as TelegramClient;
    const service = keptService({ kept: true });
    const store = new ReaderStore(":memory:");
    const room = { chatId: -5000000002, oldestMessageId: 900, oldestSentAt: 1_700_000_050_000 };

    await walkRoom({ client, peers, service, store, pause: async () => undefined }, room);

    expect(
      service.handed.map((one) =>
        one.kind === "message" ? [one.messageId, one.message.replyToMessageId, one.message.context?.quotedPassage ?? null] : null,
      ),
    ).toEqual([
      [providerMessageId(-5000000002, 22), providerMessageId(-5000000002, 10), "the chosen part"],
      [providerMessageId(-5000000002, 21), providerMessageId(-5000000002, 10), null],
    ]);
  });

  test("a line out of the history carries the message's entities and links in its metadata", async () => {
    const { Api } = mtproto();
    const lines = [
      new Api.Message({
        id: 31,
        message: "see the page",
        date: 1_700_000_030,
        entities: [new Api.MessageEntityTextUrl({ offset: 4, length: 8, url: "https://example.com/page" })],
      } as never),
    ];
    const client = {
      getEntity: async (peer: number) => ({ id: peer }),
      getDialogs: async () => [],
      iterMessages: async function* () {
        yield* lines;
      },
    } as unknown as TelegramClient;
    const service = keptService({ kept: true });
    const store = new ReaderStore(":memory:");
    const room = { chatId: -5000000002, oldestMessageId: 900, oldestSentAt: 1_700_000_050_000 };

    await walkRoom({ client, peers, service, store, pause: async () => undefined }, room);

    expect(
      service.handed.map((one) => (one.kind === "message" ? one.message.context?.metadata : null)),
    ).toEqual([
      {
        text: "see the page",
        entities: [{ type: "text_link", offset: 4, length: 8, url: "https://example.com/page" }],
        sticker: null,
      },
    ]);
  });

  test("a fill hands over lines as Telegram's wire gives them: a quote, a plain one and a wordless sticker", async () => {
    const { Api } = mtproto();
    const line = (id: number, header?: Record<string, unknown>, fields: Record<string, unknown> = {}) =>
      offTheWire(
        new Api.Message({
          id,
          peerId: new Api.PeerChannel({ channelId: 2n as never }),
          fromId: new Api.PeerUser({ userId: 9n as never }),
          message: `words ${id}`,
          date: 1_700_000_000 + id,
          ...(header === undefined ? {} : { replyTo: new Api.MessageReplyHeader(header as never) }),
          ...fields,
        } as never),
      );
    const sticker = new Api.MessageMediaDocument({
      document: new Api.Document({
        id: 900n as never,
        accessHash: 2n as never,
        fileReference: Buffer.from([]),
        date: 1,
        mimeType: "application/x-tgsticker",
        size: 20n as never,
        dcId: 2,
        attributes: [new Api.DocumentAttributeSticker({ alt: "💭", stickerset: new Api.InputStickerSetEmpty() })],
      } as never),
    });
    const lines = [
      line(32, { replyToMsgId: 30, quote: true, quoteText: "the chosen part" }),
      line(31),
      line(29, undefined, { message: "", media: sticker }),
    ];
    const client = {
      getEntity: async (peer: number) => ({ id: peer }),
      getDialogs: async () => [],
      iterMessages: async function* () {
        yield* lines;
      },
    } as unknown as TelegramClient;
    const chatId = -1_000_000_000_002;
    const service = keptService({ kept: true, rooms: [{ chatId, oldestMessageId: null, oldestSentAt: null }] });

    const outcome = await fillNamedRoom({ client, peers, service, store: new ReaderStore(":memory:") }, chatId, 0);

    expect(outcome).toEqual({ handed: 3, kept: 3, reachedTop: false });
    expect(
      service.handed.map((one) =>
        one.kind === "message"
          ? [one.messageId, one.message.text, one.message.replyToMessageId, one.message.context?.quotedPassage ?? null]
          : null,
      ),
    ).toEqual([
      [32, "words 32", 30, "the chosen part"],
      [31, "words 31", null, null],
      [29, "[Sticker 💭]", null, null],
    ]);
  });

  test("progress remembers the lowest id reached and whether the top was reached", () => {
    const store = new ReaderStore(":memory:");

    expect(store.historyProgress(-1001)).toBeNull();
    store.setHistoryReached(-1001, 900);
    store.setHistoryReached(-1001, 1200);
    expect(store.historyProgress(-1001)).toEqual({ reachedId: 900, doneAt: null });
    store.markHistoryDone(-1001);
    expect(store.historyProgress(-1001)?.doneAt).not.toBeNull();
  });
});

// A picture pulled out of a room's history has no file behind it, so the only thing that says it was a
// picture is the line.
describe("what a line out of the history says it is", () => {
  test("a picture says so, whether or not it was captioned", () => {
    expect(historyMessageText(true, "")).toBe("[Photo]");
    expect(historyMessageText(true, "a diagram of the mechanism")).toBe("[Photo] a diagram of the mechanism");
  });

  test("and a message that is only words is left exactly as it was said", () => {
    expect(historyMessageText(false, "that is not quite it")).toBe("that is not quite it");
    expect(historyMessageText(false, "")).toBe("");
  });
});

// A room handed to the account that resolves to no peer is read by the MTProto library as a search over
// every chat the account is in, which would hand the whole account's history over under that one room.
describe("which rooms the account walks", () => {
  const otherRoomsMessages = () => {
    const { Api } = mtproto();

    return [101, 102, 103].map((id) => new Api.Message({ id, message: `another room's words ${id}`, date: 1_700_000_000 + id } as never));
  };
  // A client that resolves nothing, the way the library answers a number it has no peer for, and that
  // answers a history asked of no peer with messages from other chats.
  const unresolvingClient = (asked: unknown[]) =>
    ({
      getEntity: async () => undefined,
      getDialogs: async () => [],
      iterMessages: async function* (entity: unknown) {
        asked.push(entity);

        if (entity === undefined) {
          yield* otherRoomsMessages();
        }
      },
    }) as unknown as TelegramClient;

  test("the rooms the service names but the chat with the provider's bot, and none where it names none", async () => {
    const named = [
      { chatId: -1000000000003, oldestMessageId: 5, oldestSentAt: 1 },
      { chatId: OWNER_ID, oldestMessageId: 1, oldestSentAt: 1 },
      { chatId: BOT_ID, oldestMessageId: 1, oldestSentAt: 1 },
    ];

    expect(historyRooms(named, peers).map((room) => room.chatId)).toEqual([-1000000000003]);

    const asked: unknown[] = [];
    const service = keptService({ rooms: "the receiver does not answer the route" });

    await walkAll({ client: unresolvingClient(asked), peers, service, store: new ReaderStore(":memory:") });
    expect(historyStanding()).toBe("the named rooms wait: the receiver does not answer the route");
    expect(asked).toEqual([]);
  });

  test("a walk asked of a room the receiver does not name is refused before the account is asked anything", async () => {
    const asked: unknown[] = [];
    const store = new ReaderStore(":memory:");

    await expect(walkNamedRoom({ client: unresolvingClient(asked), peers, service: keptService(), store }, -9_000_000_000_001)).rejects.toBeInstanceOf(
      HistoryUnreadable,
    );
    expect(asked).toEqual([]);
    expect(store.historyProgress(-9_000_000_000_001)).toBeNull();
  });

  test("a room whose peer the account cannot resolve hands nothing over rather than every chat's history", async () => {
    const asked: unknown[] = [];
    const service = keptService();
    const room = { chatId: -5000000002, oldestMessageId: null, oldestSentAt: null };

    await expect(walkRoom({ client: unresolvingClient(asked), peers, service, store: new ReaderStore(":memory:") }, room)).rejects.toBeInstanceOf(PeerUnresolved);
    expect(asked).toEqual([]);
    expect(service.handed).toEqual([]);
  });
});

// A room's recent past (docs/reader.md, 「The history walk」): handed over under the live reading's numbers,
// the owner's own lines among them, in a room the account numbers as the live reading does.
describe("a room's recent past", () => {
  const since = 1_700_000_000_000;
  const linesClient = (asked: unknown[]) => {
    const { Api } = mtproto();
    const lines = [
      new Api.Message({ id: 30, message: "the newest", date: 1_700_000_300 } as never),
      new Api.Message({ id: 29, out: true, message: "the owner's own", date: 1_700_000_200 } as never),
      new Api.Message({ id: 28, message: "", date: 1_700_000_100 } as never),
      new Api.Message({ id: 20, message: "before the span", date: 1_699_999_000 } as never),
    ];

    for (const line of lines) {
      Object.assign(line, { getSender: async () => new Api.User({ id: 1n, firstName: line.out === true ? "Owner" : "Person" } as never) });
    }

    return {
      getEntity: async (peer: number) => ({ id: peer }),
      getDialogs: async () => [],
      iterMessages: async function* (entity: unknown, options: unknown) {
        asked.push(entity, options);
        yield* lines;
      },
    } as unknown as TelegramClient;
  };
  const named = (chatId: number) => [{ chatId, oldestMessageId: -999_000_000, oldestSentAt: 1 }];

  test("a basic group whose people are the account's is filled under the live numbers, the account's lines as its own", async () => {
    const chatId = -5_000_123;
    const asked: unknown[] = [];
    const service = { ...keptService({ rooms: named(chatId) }), listened: async () => ({ listened: true, people: true, tells: false }) };
    const store = new ReaderStore(":memory:");

    const outcome = await fillNamedRoom({ client: linesClient(asked), peers, service, store }, chatId, since);

    expect(outcome).toEqual({ handed: 2, kept: 2, reachedTop: false });
    // A room the account numbers apart is filled under the provider numbering, the same numbers its live
    // hand-overs carry, so the receiver leaves the lines it holds.
    expect(
      service.handed.map((one) => (one.kind === "message" ? [one.messageId, one.message.senderId, one.message.origin] : null)),
    ).toEqual([
      [providerMessageId(chatId, 30), null, "history"],
      [providerMessageId(chatId, 29), OWNER_ID, "history"],
    ]);
    expect(store.historyProgress(chatId)).toBeNull();
  });

  test("a one-to-one is filled under the account's own numbers", async () => {
    const chatId = 5_000_000_123;
    const service = { ...keptService({ rooms: named(chatId) }), listened: async () => ({ listened: true, people: true, tells: false }) };

    await fillNamedRoom({ client: linesClient([]), peers, service, store: new ReaderStore(":memory:") }, chatId, since);

    expect(service.handed.map((one) => one.messageId)).toEqual([30, 29]);
  });

  test("a supergroup is filled whoever reads its people", async () => {
    const chatId = -1000000000003;
    const service = { ...keptService({ rooms: named(chatId) }), listened: async () => ({ listened: true, people: false, tells: false }) };

    const outcome = await fillNamedRoom({ client: linesClient([]), peers, service, store: new ReaderStore(":memory:") }, chatId, since);

    expect(outcome.handed).toBe(2);
  });

  test("a room the bot account numbers is refused before its past is read", async () => {
    const chatId = -5000000002;
    const asked: unknown[] = [];
    const service = { ...keptService({ rooms: named(chatId) }), listened: async () => ({ listened: true, people: false, tells: false }) };

    await expect(fillNamedRoom({ client: linesClient(asked), peers, service, store: new ReaderStore(":memory:") }, chatId, since)).rejects.toBeInstanceOf(
      FillUnnumbered,
    );
    expect(asked).toEqual([]);
    expect(service.handed).toEqual([]);
  });

  test("a room the receiver does not name is refused", async () => {
    const asked: unknown[] = [];

    await expect(fillNamedRoom({ client: linesClient(asked), peers, service: keptService(), store: new ReaderStore(":memory:") }, 5_000_000_123, since)).rejects.toBeInstanceOf(
      HistoryUnreadable,
    );
    expect(asked).toEqual([]);
  });
});

// On the account's first reading its one-to-ones are walked back to their start (docs/reader.md, 「The history
// walk」), under the account's own numbers, and gathered for it once.
describe("the account's one-to-ones", () => {
  const { Api } = mtproto();
  const dialogs = [
    { isUser: true, id: 55n },
    { isUser: true, id: BigInt(BOT_ID) },
    { isUser: false, id: -1000000000003n },
  ];
  const clientOf = (walked: unknown[]) =>
    ({
      getEntity: async (peer: number) => ({ id: peer }),
      getDialogs: async () => dialogs,
      iterMessages: async function* (entity: unknown, options: unknown) {
        walked.push([entity, options]);
        yield new Api.Message({ id: 8, message: "the newest", date: 1_700_000_300 } as never);
        yield new Api.Message({ id: 3, message: "the first", date: 1_700_000_100 } as never);
      },
    }) as unknown as TelegramClient;

  test("are walked from the top down under their own numbers, the chat with the provider's bot left out", async () => {
    const walked: unknown[] = [];
    const service = keptService({ rooms: [] });
    const store = new ReaderStore(":memory:");

    await walkAll({ client: clientOf(walked), peers, service, store, pause: async () => undefined });

    expect(service.handed.map((one) => [one.roomId, one.messageId])).toEqual([
      [55, 8],
      [55, 3],
    ]);
    expect(walked).toEqual([[{ id: 55 }, { offsetId: 0, offsetDate: undefined, limit: undefined }]]);
    expect(store.historyProgress(55)?.doneAt).not.toBeNull();
  });

  test("are gathered once, whatever the dialogs say later", async () => {
    const store = new ReaderStore(":memory:");

    expect(await gatherOneToOnes({ client: clientOf([]), peers, store })).toBe(1);
    expect(await gatherOneToOnes({ client: clientOf([]), peers, store })).toBe(0);
    expect(store.pendingWalks()).toEqual([55]);
  });
});
