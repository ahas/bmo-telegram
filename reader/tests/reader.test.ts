// Which messages the live reading hands over (docs/reader.md, 「What it is for」): another bot's wherever the
// room is listened to, never the provider's own bot's, a person's only where the service says the room's
// people are the account's, and the account's own there too, but for the messages the resident's own sends went
// out as; nothing of the chat with the provider's bot. A basic group's lines go under the provider's own number,
// below every bot number; a one-to-one's and a channel's under their own (「Numbers」).

import { describe, expect, test } from "bun:test";
import bigInt from "big-integer";

import { AlbumNames } from "../src/albums";
import { mtproto } from "../src/mtproto";
import { providerMessageId } from "../src/numbering";
import { entitiesOf, messageUpdate } from "../src/catchup";
import { SeenMessages } from "../src/aftermath";
import { handsOver, ingest, updateHand } from "../src/reader";
import { OwnSends } from "../src/sends";
import { keptService, offTheWire, OWNER_ID } from "./support";

import type { TelegramClient } from "telegram";
import type { NewMessageEvent } from "telegram/events";
import type { RoomReading } from "../src/service";

const botId = 7_000_000_001;
const otherBot = { id: 9, bot: true };
const person = { id: 55, bot: false };

describe("handsOver", () => {
  test("another bot's words go wherever the room is listened to", () => {
    expect(handsOver(otherBot, { listened: true, people: false, tells: false }, botId)).toBe(true);
    expect(handsOver(otherBot, { listened: false, people: true, tells: false }, botId)).toBe(false);
  });

  test("the provider's own bot is the bot account's to read", () => {
    expect(handsOver({ id: botId, bot: true }, { listened: true, people: true, tells: false }, botId)).toBe(false);
  });

  test("a person's words go only where the room's people are the account's", () => {
    expect(handsOver(person, { listened: true, people: true, tells: false }, botId)).toBe(true);
    expect(handsOver(person, { listened: true, people: false, tells: false }, botId)).toBe(false);
    expect(handsOver(person, { listened: false, people: true, tells: false }, botId)).toBe(false);
  });

  test("the account's own words go where the room's people are the account's, but for the resident's own sends", () => {
    const owner = { id: OWNER_ID, bot: false, out: true };

    expect(handsOver(owner, { listened: true, people: true, tells: false }, botId)).toBe(true);
    expect(handsOver({ ...owner, ownSend: true }, { listened: true, people: true, tells: false }, botId)).toBe(false);
    expect(handsOver(owner, { listened: true, people: false, tells: false }, botId)).toBe(false);
    expect(handsOver(owner, { listened: false, people: true, tells: false }, botId)).toBe(false);
  });
});

describe("ingest", () => {
  // A basic group, whose lines the account numbers its own way.
  const roomId = -5_000_123;
  const client = {} as TelegramClient;

  // A message the account read in the room, from the account itself where `out`.
  const eventOf = (id: number, out: boolean): NewMessageEvent => {
    const { Api } = mtproto();
    const message = new Api.Message({ id, out, message: `words ${id}`, date: 1_700_000_000 } as never);
    const sender = out
      ? new Api.User({ id: bigInt(OWNER_ID), firstName: "Owner", self: true } as never)
      : new Api.User({ id: bigInt(55), firstName: "Person" } as never);

    Object.assign(message, { getSender: async () => sender, getChat: async () => sender });

    return { message, chatId: bigInt(roomId) } as unknown as NewMessageEvent;
  };
  const readerOf = (room: RoomReading, sends = new OwnSends()) => {
    const service = { ...keptService(), listened: async () => room };

    return { service, sends, deps: { peers: { me: OWNER_ID, botId }, service, sends, albums: new AlbumNames() } };
  };

  test("an outgoing message in a room whose people are the account's goes as its own words, under the provider's number", async () => {
    const { service, deps } = readerOf({ listened: true, people: true, tells: false });

    await ingest(deps, client, eventOf(301, true));
    await ingest(deps, client, eventOf(302, false));

    expect(
      service.handed.map((one) => (one.kind === "message" ? [one.messageId, one.message.senderId, one.message.origin, one.message.mode] : null)),
    ).toEqual([
      [providerMessageId(roomId, 301), OWNER_ID, "live", "human-reader"],
      [providerMessageId(roomId, 302), 55, "live", "human-reader"],
    ]);
  });

  test("a reply reference crosses under the provider's numbering too, and a channel's line keeps its own number", async () => {
    const { Api } = mtproto();
    const { service, deps } = readerOf({ listened: true, people: true, tells: false });
    const channel = -1_000_000_000_003;
    const withReply = (id: number, replyTo: number, chatId: number): NewMessageEvent => {
      const message = new Api.Message({
        id,
        out: false,
        message: `words ${id}`,
        date: 1_700_000_000,
        replyTo: new Api.MessageReplyHeader({ replyToMsgId: replyTo } as never),
      } as never);
      const sender = new Api.User({ id: bigInt(9), firstName: "Other", bot: true } as never);

      Object.assign(message, { getSender: async () => sender, getChat: async () => sender });

      return { message, chatId: bigInt(chatId) } as unknown as NewMessageEvent;
    };

    await ingest(deps, client, withReply(310, 305, roomId));
    await ingest(deps, client, withReply(12, 9, channel));

    expect(
      service.handed.map((one) => (one.kind === "message" ? [one.messageId, one.message.replyToMessageId] : null)),
    ).toEqual([
      [providerMessageId(roomId, 310), providerMessageId(roomId, 305)],
      [12, 9],
    ]);
  });

  test("a passage the sender chose to quote crosses with the number of the message it answers; a server-added quote, a plain reply and another chat's reply stay plain", async () => {
    const { Api } = mtproto();
    const { service, deps } = readerOf({ listened: true, people: true, tells: false });
    const withHeader = (id: number, header: Record<string, unknown>): NewMessageEvent => {
      const message = new Api.Message({
        id,
        out: false,
        message: `words ${id}`,
        date: 1_700_000_000,
        replyTo: new Api.MessageReplyHeader(header as never),
      } as never);
      const sender = new Api.User({ id: bigInt(9), firstName: "Other", bot: true } as never);

      Object.assign(message, { getSender: async () => sender, getChat: async () => sender });

      return { message, chatId: bigInt(roomId) } as unknown as NewMessageEvent;
    };

    await ingest(deps, client, withHeader(320, { replyToMsgId: 305, quote: true, quoteText: "the chosen part" }));
    await ingest(deps, client, withHeader(321, { replyToMsgId: 305, quoteText: "added by the server" }));
    await ingest(deps, client, withHeader(322, { replyToMsgId: 305 }));
    await ingest(deps, client, withHeader(323, { replyToMsgId: 305, quote: true, quoteText: "another chat's part", replyToPeerId: new Api.PeerChannel({ channelId: bigInt(77) }) }));

    expect(
      service.handed.map((one) =>
        one.kind === "message" ? [one.messageId, one.message.replyToMessageId, one.message.context?.quotedPassage ?? null] : null,
      ),
    ).toEqual([
      [providerMessageId(roomId, 320), providerMessageId(roomId, 305), "the chosen part"],
      [providerMessageId(roomId, 321), providerMessageId(roomId, 305), null],
      [providerMessageId(roomId, 322), providerMessageId(roomId, 305), null],
      [providerMessageId(roomId, 323), providerMessageId(roomId, 305), null],
    ]);
  });

  test("another bot's messages as Telegram's wire gives them cross: a plain one, a reply and a quote", async () => {
    const { Api } = mtproto();
    const { service, deps } = readerOf({ listened: true, people: false, tells: false });
    const supergroup = -1_000_000_000_007;
    const sender = new Api.User({ id: bigInt(9), firstName: "Other", bot: true } as never);
    const read = (id: number, header?: Record<string, unknown>): NewMessageEvent => {
      const message = offTheWire(
        new Api.Message({
          id,
          peerId: new Api.PeerChannel({ channelId: bigInt(7) }),
          fromId: new Api.PeerUser({ userId: bigInt(9) }),
          message: `words ${id}`,
          date: 1_700_000_000,
          ...(header === undefined ? {} : { replyTo: new Api.MessageReplyHeader(header as never) }),
        } as never),
      );

      Object.assign(message, { getSender: async () => sender, getChat: async () => sender });

      return { message, chatId: bigInt(supergroup) } as unknown as NewMessageEvent;
    };

    await ingest(deps, client, read(330));
    await ingest(deps, client, read(331, { replyToMsgId: 305 }));
    await ingest(deps, client, read(332, { replyToMsgId: 305, quote: true, quoteText: "the chosen part" }));

    expect(
      service.handed.map((one) =>
        one.kind === "message"
          ? [one.messageId, one.message.text, one.message.replyToMessageId, one.message.context?.quotedPassage ?? null]
          : null,
      ),
    ).toEqual([
      [330, "words 330", null, null],
      [331, "words 331", 305, null],
      [332, "words 332", 305, "the chosen part"],
    ]);
  });

  test("a message the resident's own send went out as is not handed over", async () => {
    const sends = new OwnSends();
    const { service, deps } = readerOf({ listened: true, people: true, tells: false }, sends);

    sends.note(roomId, [401]);
    await ingest(deps, client, eventOf(401, true));
    await ingest(deps, client, eventOf(402, true));

    expect(service.handed.map((one) => one.messageId)).toEqual([providerMessageId(roomId, 402)]);
  });

  test("an outgoing message read while the resident's own send into the room is still going waits for it", async () => {
    const sends = new OwnSends();
    const { service, deps } = readerOf({ listened: true, people: true, tells: false }, sends);
    let answer = () => {};
    const sending = sends.sending(roomId, async () => await new Promise<number>((resolve) => (answer = () => resolve(501))), (id) => [id]);
    const read = ingest(deps, client, eventOf(501, true));

    answer();
    await sending;
    await read;

    expect(service.handed).toEqual([]);
  });

  test("every picture of another bot's album sent within one second crosses, each naming the album's first", async () => {
    const { Api } = mtproto();
    const { service, deps } = readerOf({ listened: true, people: false, tells: false });
    const supergroup = -1_000_000_000_007;
    const sender = new Api.User({ id: bigInt(9), firstName: "Other", bot: true } as never);
    const reading = { downloadMedia: async () => new Uint8Array([1, 2, 3]) } as unknown as TelegramClient;
    const picture = (id: number, group: number): NewMessageEvent => {
      const message = new Api.Message({
        id,
        message: "",
        date: 1_700_000_000,
        groupedId: bigInt(group),
        media: new Api.MessageMediaPhoto({
          photo: new Api.Photo({ id: bigInt(id), accessHash: bigInt(1), fileReference: Buffer.from([]), date: 1_700_000_000, sizes: [], dcId: 2 } as never),
        }),
      } as never);

      Object.assign(message, { getSender: async () => sender, getChat: async () => sender });

      return { message, chatId: bigInt(supergroup) } as unknown as NewMessageEvent;
    };
    const ids = Array.from({ length: 10 }, (_, at) => 1_000 + at);

    await Promise.all([...ids.map((id) => ingest(deps, reading, picture(id, 77))), ingest(deps, reading, picture(2_000, 78))]);

    expect(
      service.handed.map((one) => (one.kind === "message" ? [one.messageId, one.message.album, one.message.files.length] : null)),
    ).toEqual([...ids.map((id) => [id, 1_000, 1]), [2_000, 2_000, 1]]);
  });

  test("a sticker goes under its placeholder with the sticker in its metadata, its scene following as a sticker", async () => {
    const { Api } = mtproto();
    const { service, deps } = readerOf({ listened: true, people: true, tells: false });
    const message = new Api.Message({
      id: 701,
      message: "",
      date: 1_700_000_000,
      media: new Api.MessageMediaDocument({
        document: new Api.Document({
          id: bigInt(900),
          accessHash: bigInt(2),
          fileReference: Buffer.from([]),
          date: 1_700_000_000,
          mimeType: "application/x-tgsticker",
          size: bigInt(20),
          dcId: 2,
          attributes: [new Api.DocumentAttributeSticker({ alt: "💭", stickerset: new Api.InputStickerSetShortName({ shortName: "Pack" }) })],
        } as never),
      }),
    } as never);
    const sender = new Api.User({ id: bigInt(55), firstName: "Person" } as never);
    const reading = { downloadMedia: async () => new Uint8Array([1, 2, 3]) } as unknown as TelegramClient;

    Object.assign(message, { getSender: async () => sender, getChat: async () => sender });
    await ingest(deps, reading, { message, chatId: bigInt(roomId) } as unknown as NewMessageEvent);

    const [said, gathered] = service.handed;

    expect(said?.kind === "message" ? [said.message.text, said.message.context?.metadata] : null).toEqual([
      "[Sticker 💭]",
      { text: "", entities: [], sticker: { emoji: "💭", set_name: "Pack", is_animated: true, is_video: false } },
    ]);
    expect(gathered?.kind === "gathered" ? gathered.patch.files?.map((file) => [file.name, file.mime, file.kind]) : null).toEqual([
      ["sticker-900.tgs", "application/x-tgsticker", "sticker"],
    ]);
  });

  test("formatting, links and inline URL buttons cross in the message's metadata, non-URL buttons left out", async () => {
    const { Api } = mtproto();
    const { service, deps } = readerOf({ listened: true, people: true, tells: false });
    const message = new Api.Message({
      id: 702,
      out: false,
      message: "bold italic under strike spoil code pre link url quote folded",
      date: 1_700_000_000,
      entities: [
        new Api.MessageEntityBold({ offset: 0, length: 4 }),
        new Api.MessageEntityItalic({ offset: 5, length: 6 }),
        new Api.MessageEntityUnderline({ offset: 12, length: 5 }),
        new Api.MessageEntityStrike({ offset: 18, length: 6 }),
        new Api.MessageEntitySpoiler({ offset: 25, length: 5 }),
        new Api.MessageEntityCode({ offset: 31, length: 4 }),
        new Api.MessageEntityPre({ offset: 36, length: 3, language: "ts" }),
        new Api.MessageEntityTextUrl({ offset: 40, length: 4, url: "https://example.com/link" }),
        new Api.MessageEntityUrl({ offset: 45, length: 3 }),
        new Api.MessageEntityBlockquote({ offset: 49, length: 5 }),
        new Api.MessageEntityBlockquote({ offset: 55, length: 6, collapsed: true }),
      ],
      replyMarkup: new Api.ReplyInlineMarkup({
        rows: [
          new Api.KeyboardButtonRow({
            buttons: [
              new Api.KeyboardButtonUrl({ text: "Open", url: "https://example.com/open" }),
              new Api.KeyboardButtonCallback({ text: "Act", data: Buffer.from([1]) }),
            ],
          }),
          new Api.KeyboardButtonRow({
            buttons: [new Api.KeyboardButtonUrl({ text: "Docs", url: "https://example.com/docs" })],
          }),
        ],
      }),
    } as never);
    const sender = new Api.User({ id: bigInt(55), firstName: "Person" } as never);

    Object.assign(message, { getSender: async () => sender, getChat: async () => sender });
    await ingest(deps, client, { message, chatId: bigInt(roomId) } as unknown as NewMessageEvent);

    expect(service.handed.map((one) => (one.kind === "message" ? one.message.context?.metadata : null))).toEqual([
      {
        text: "bold italic under strike spoil code pre link url quote folded",
        entities: [
          { type: "bold", offset: 0, length: 4 },
          { type: "italic", offset: 5, length: 6 },
          { type: "underline", offset: 12, length: 5 },
          { type: "strikethrough", offset: 18, length: 6 },
          { type: "spoiler", offset: 25, length: 5 },
          { type: "code", offset: 31, length: 4 },
          { type: "pre", offset: 36, length: 3, language: "ts" },
          { type: "text_link", offset: 40, length: 4, url: "https://example.com/link" },
          { type: "url", offset: 45, length: 3 },
          { type: "blockquote", offset: 49, length: 5 },
          { type: "expandable_blockquote", offset: 55, length: 6 },
        ],
        buttons: [
          { text: "Open", url: "https://example.com/open" },
          { text: "Docs", url: "https://example.com/docs" },
        ],
        sticker: null,
      },
    ]);
  });

  test("a location, a live one and a venue cross under their placeholders with the place beside them", async () => {
    const { Api } = mtproto();
    const { service, deps } = readerOf({ listened: true, people: true, tells: false });
    const geo = new Api.GeoPoint({ lat: 37.5, long: 127, accessHash: bigInt(1) } as never);
    const sender = new Api.User({ id: bigInt(55), firstName: "Person" } as never);
    const read = async (id: number, media: unknown) => {
      const message = offTheWire(
        new Api.Message({ id, peerId: new Api.PeerUser({ userId: bigInt(55) }), message: "", date: 1_700_000_000, media } as never),
      );

      Object.assign(message, { getSender: async () => sender, getChat: async () => sender });
      await ingest(deps, client, { message, chatId: bigInt(55) } as unknown as NewMessageEvent);
    };

    await read(901, new Api.MessageMediaGeo({ geo }));
    await read(902, new Api.MessageMediaGeoLive({ geo, period: 60 }));
    await read(903, new Api.MessageMediaVenue({ geo, title: "Cafe", address: "1 Main St", provider: "", venueId: "", venueType: "" }));
    await read(904, new Api.MessageMediaGeo({ geo: new Api.GeoPointEmpty() }));

    const link = "https://maps.google.com/?q=37.5,127";

    expect(
      service.handed.map((one) =>
        one.kind === "message" ? [one.messageId, one.message.text, one.message.context.place, one.message.context.spokenText] : null,
      ),
    ).toEqual([
      [901, `[Location] latitude 37.5, longitude 127 ${link}`, { latitude: 37.5, longitude: 127, live: false }, undefined],
      [902, `[Location] latitude 37.5, longitude 127, shared live ${link}`, { latitude: 37.5, longitude: 127, live: true }, undefined],
      [903, `[Venue] Cafe, 1 Main St ${link}`, { latitude: 37.5, longitude: 127, live: false, title: "Cafe", address: "1 Main St" }, undefined],
    ]);
  });

  test("a one-to-one's lines keep the account's own numbers, and nothing of the chat with the provider's bot goes", async () => {
    const { service, deps } = readerOf({ listened: true, people: true, tells: false });
    const inChat = (chatId: number, id: number): NewMessageEvent => {
      const event = eventOf(id, false);

      return { message: event.message, chatId: bigInt(chatId) } as unknown as NewMessageEvent;
    };

    await ingest(deps, client, inChat(5_000_000_123, 801));
    await ingest(deps, client, inChat(botId, 802));

    expect(service.handed.map((one) => [one.roomId, one.messageId])).toEqual([[5_000_000_123, 801]]);
  });

  test("an outgoing message in a room the bot is in is the bot account's to read", async () => {
    const { service, deps } = readerOf({ listened: true, people: false, tells: false });

    await ingest(deps, client, eventOf(601, true));

    expect(service.handed).toEqual([]);
  });
});

describe("OwnSends", () => {
  test("a number is matched once, and not after five minutes", async () => {
    let now = 0;
    const sends = new OwnSends({ now: () => now });

    sends.note(1, [10, 11]);
    expect(await sends.isOwn(1, 10)).toBe(true);
    expect(await sends.isOwn(1, 10)).toBe(false);
    expect(await sends.isOwn(2, 11)).toBe(false);

    now = 5 * 60_000 + 1;
    expect(await sends.isOwn(1, 11)).toBe(false);
  });

  test("a room keeps its last two hundred numbers", async () => {
    const sends = new OwnSends();

    sends.note(1, Array.from({ length: 250 }, (_, at) => at));
    expect(await sends.isOwn(1, 49)).toBe(false);
    expect(await sends.isOwn(1, 50)).toBe(true);
  });

  test("a send that fails settles, so nothing waits on it", async () => {
    const sends = new OwnSends();

    await expect(sends.sending(1, async () => await Promise.reject(new Error("refused")), () => [])).rejects.toThrow("refused");
    expect(await sends.isOwn(1, 1)).toBe(false);
  });
});

describe("updateHand", () => {
  test("a message out of a channel's difference is handed over as the live reading hands it, its sender read from the difference", async () => {
    const { Api } = mtproto();
    const service = keptService();
    const deps = { peers: { me: OWNER_ID, botId }, service, sends: new OwnSends(), albums: new AlbumNames() };
    const hearing = { update: async () => {} };
    const hand = updateHand(deps, {} as TelegramClient, new SeenMessages(), hearing, { sent: () => {}, read: async () => {} });
    const bot = new Api.User({ id: bigInt(9), firstName: "Other", bot: true, accessHash: bigInt(1) } as never);
    const channel = new Api.Channel({ id: bigInt(7), title: "Room", accessHash: bigInt(2), photo: new Api.ChatPhotoEmpty(), date: 0 } as never);
    const message = new Api.Message({
      id: 31,
      peerId: new Api.PeerChannel({ channelId: bigInt(7) }),
      fromId: new Api.PeerUser({ userId: bigInt(9) }),
      message: "caught up",
      date: 1_700_000_000,
    } as never);

    await hand(messageUpdate(message), entitiesOf([bot], [channel]));

    expect(
      service.handed.map((one) => (one.kind === "message" ? [one.roomId, one.messageId, one.message.senderName, one.message.text, one.message.origin] : null)),
    ).toEqual([[-1007, 31, "Other", "caught up", "live"]]);
  });

  test("the account's own message is kept for its count only once it was handed over", async () => {
    const { Api } = mtproto();
    const service = { ...keptService(), listened: async () => ({ listened: true, people: true, tells: true }) };
    const handedBefore: number[] = [];
    const deps = { peers: { me: OWNER_ID, botId }, service, sends: new OwnSends(), albums: new AlbumNames() };
    const reads = { sent: () => void handedBefore.push(service.handed.length), read: async () => {} };
    const hand = updateHand(deps, {} as TelegramClient, new SeenMessages(), { update: async () => {} }, reads);
    const owner = new Api.User({ id: bigInt(OWNER_ID), firstName: "Owner", self: true, accessHash: bigInt(1) } as never);
    const channel = new Api.Channel({ id: bigInt(7), title: "Room", accessHash: bigInt(2), photo: new Api.ChatPhotoEmpty(), date: 0 } as never);
    const message = new Api.Message({
      id: 33,
      out: true,
      peerId: new Api.PeerChannel({ channelId: bigInt(7) }),
      fromId: new Api.PeerUser({ userId: bigInt(OWNER_ID) }),
      message: "from the phone",
      date: 1_700_000_000,
    } as never);

    await hand(messageUpdate(message), entitiesOf([owner], [channel]));

    expect(handedBefore).toEqual([1]);
  });

  test("the account's own message is kept for its count, and its chat read up to it goes to the counts alone", async () => {
    const { Api } = mtproto();
    const heard: string[] = [];
    const counted: unknown[] = [];
    const deps = { peers: { me: OWNER_ID, botId }, service: keptService(), sends: new OwnSends(), albums: new AlbumNames() };
    const reads = {
      sent: (chatId: number, id: number, stamp: unknown) => void counted.push(["sent", chatId, id, stamp]),
      read: async (chatId: number, maxId: number) => void counted.push(["read", chatId, maxId]),
    };
    const hand = updateHand(deps, {} as TelegramClient, new SeenMessages(), { update: async (update) => void heard.push(update.className) }, reads);
    const owner = new Api.User({ id: bigInt(OWNER_ID), firstName: "Owner", self: true, accessHash: bigInt(1) } as never);
    const channel = new Api.Channel({ id: bigInt(7), title: "Room", accessHash: bigInt(2), photo: new Api.ChatPhotoEmpty(), date: 0 } as never);
    const message = new Api.Message({
      id: 32,
      out: true,
      peerId: new Api.PeerChannel({ channelId: bigInt(7) }),
      fromId: new Api.PeerUser({ userId: bigInt(OWNER_ID) }),
      message: "mine",
      date: 1_700_000_000,
    } as never);

    await hand(messageUpdate(message), entitiesOf([owner], [channel]));
    await hand(new Api.UpdateReadChannelOutbox({ channelId: bigInt(7), maxId: 32 }), new Map());
    await hand(new Api.UpdateUserStatus({ userId: bigInt(55), status: new Api.UserStatusEmpty() }), new Map());

    expect(counted).toEqual([
      ["sent", -1007, 32, { senderId: OWNER_ID, sentAt: 1_700_000_000_000 }],
      ["read", -1007, 32],
    ]);
    expect(heard).toEqual(["UpdateUserStatus"]);
  });
});
