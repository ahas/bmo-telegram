import { describe, expect, test } from "bun:test";

import { heldOwnerAccount, LineUnmatched, MessageGone, NotOwnLine, pinServiceMessageId, quotePlace, QuoteRefused, turnedDown, TurnedDown, wordsHash } from "../src/owner";
import { albumSendOptions, attachmentKind, attachmentName, attachmentSendOptions } from "../src/attachments";
import { providerMessageId } from "../src/numbering";
import { OwnSends } from "../src/sends";
import { BOT_ID, OWNER_ID, ROOM_ID } from "./support";

import type { TelegramClient } from "telegram";

describe("what Telegram makes of an attached file", () => {
  test("a JPEG and a PNG are photos", () => {
    expect(attachmentKind("image/jpeg", "IMG_0421.jpg")).toBe("photo");
    expect(attachmentKind("image/png", "shot.png")).toBe("photo");
    expect(attachmentKind("IMAGE/JPEG", "shot.JPG")).toBe("photo");
  });

  test("a GIF moves", () => {
    expect(attachmentKind("image/gif", "cat.gif")).toBe("animation");
  });

  test("any other image is kept whole as a file rather than recompressed into something else", () => {
    expect(attachmentKind("image/webp", "sticker.webp")).toBe("document");
    expect(attachmentKind("image/svg+xml", "chart.svg")).toBe("document");
    expect(attachmentKind("image/heic", "IMG_0001.heic")).toBe("document");
  });

  test("a video is a video and a sound is an audio", () => {
    expect(attachmentKind("video/mp4", "clip.mp4")).toBe("video");
    expect(attachmentKind("video/quicktime", "clip.mov")).toBe("video");
    expect(attachmentKind("audio/mpeg", "song.mp3")).toBe("audio");
    expect(attachmentKind("audio/ogg", "voice.ogg")).toBe("audio");
  });

  test("everything else is a file", () => {
    expect(attachmentKind("application/pdf", "report.pdf")).toBe("document");
    expect(attachmentKind("text/plain", "notes.txt")).toBe("document");
    expect(attachmentKind("application/octet-stream", "blob.bin")).toBe("document");
  });

  test("a file that arrived with no type of its own is read off its name", () => {
    expect(attachmentKind("", "IMG_0421.JPG")).toBe("photo");
    expect(attachmentKind("", "clip.mp4")).toBe("video");
    expect(attachmentKind("", "archive.tar.gz")).toBe("document");
    expect(attachmentKind("", "")).toBe("document");
  });
});

describe("the name a file travels under", () => {
  test("a photo pasted with no ending is given the one its type says", () => {
    expect(attachmentName("photo", "clipboard", "image/png")).toBe("clipboard.png");
    expect(attachmentName("photo", "clipboard", "image/jpeg")).toBe("clipboard.jpg");
    expect(attachmentName("photo", "", "image/jpeg")).toBe("attachment.jpg");
  });

  test("a photo whose type has no photo ending is refused, naming the type", () => {
    expect(() => attachmentName("photo", "clipboard", "image/webp")).toThrow('a photo of type "image/webp" has no photo ending');
    expect(() => attachmentName("photo", "", "")).toThrow('a photo of type ""');
  });

  test("a photo that already says what it is keeps its own name", () => {
    expect(attachmentName("photo", "IMG_0421.jpg", "image/jpeg")).toBe("IMG_0421.jpg");
    expect(attachmentName("photo", "shot.PNG", "image/png")).toBe("shot.PNG");
  });

  test("every other kind keeps its name exactly", () => {
    expect(attachmentName("document", "final report.pdf", "application/pdf")).toBe("final report.pdf");
    expect(attachmentName("video", "clip.mkv", "video/x-matroska")).toBe("clip.mkv");
  });
});

describe("what the account is told", () => {
  test("only a document is forced to stay one, and only a video may stream", () => {
    expect(attachmentSendOptions("photo")).toEqual({ forceDocument: false, supportsStreaming: false, animated: false });
    expect(attachmentSendOptions("video")).toEqual({ forceDocument: false, supportsStreaming: true, animated: false });
    expect(attachmentSendOptions("animation")).toEqual({ forceDocument: false, supportsStreaming: false, animated: true });
    expect(attachmentSendOptions("audio")).toEqual({ forceDocument: false, supportsStreaming: false, animated: false });
    expect(attachmentSendOptions("document")).toEqual({ forceDocument: true, supportsStreaming: false, animated: false });
  });
});

describe("the albums a send of several goes as", () => {
  test("an album of documents stays documents, and one carrying a video streams", () => {
    expect(albumSendOptions(["document", "document"])).toEqual({ forceDocument: true, supportsStreaming: false, animated: false });
    expect(albumSendOptions(["photo", "video"])).toEqual({ forceDocument: false, supportsStreaming: true, animated: false });
  });
});

// The account over a client that holds the lines given by number and answers an edit as `answer` says,
// keeping each edit it was asked for.
function accountHolding(lines: Record<number, { out: boolean; message: string }>, answer: (text: string, parseMode: unknown) => string | null) {
  const edits: { message: number; text: string; parseMode: unknown }[] = [];
  const client = {
    getEntity: async () => ({}),
    getMessages: async (_entity: unknown, { ids }: { ids: number[] }) => ids.map((id) => (lines[id] === undefined ? undefined : { id, ...lines[id] })),
    editMessage: async (_entity: unknown, asked: { message: number; text: string; parseMode: unknown }) => {
      edits.push(asked);

      const refused = answer(asked.text, asked.parseMode);

      if (refused !== null) throw { code: 400, errorMessage: refused };

      return { message: asked.text };
    },
  } as unknown as TelegramClient;

  return { account: heldOwnerAccount(() => client, { me: OWNER_ID, botId: BOT_ID }, new OwnSends(), () => {}), edits };
}

describe("the owner's own line edited", () => {
  const edit = (messageId: number, markup: string | null) => ({ chatId: ROOM_ID, messageId, text: "new words", markup });

  test("goes in its markup, and as its plain words where Telegram refuses the markup", async () => {
    const { account, edits } = accountHolding({ 900: { out: true, message: "old" } }, (_, parseMode) => (parseMode === "html" ? "ENTITY_BOUNDS_INVALID" : null));

    expect(await account.edit(edit(900, "<b>new</b> words"))).toEqual({ id: 900, text: "new words", edited: true });
    expect(edits.map((one) => [one.message, one.text, one.parseMode])).toEqual([
      [900, "<b>new</b> words", "html"],
      [900, "new words", false],
    ]);
  });

  test("words the line already says change nothing, and Telegram's refusal crosses in its own words", async () => {
    const same = accountHolding({ 900: { out: true, message: "new words" } }, () => "MESSAGE_NOT_MODIFIED");

    expect(await same.account.edit(edit(900, null))).toEqual({ id: 900, text: "new words", edited: false });

    const long = accountHolding({ 900: { out: true, message: "old" } }, () => "MESSAGE_TOO_LONG");

    await expect(long.account.edit(edit(900, "<b>new</b> words"))).rejects.toEqual(new TurnedDown("MESSAGE_TOO_LONG"));
  });

  test("is refused for a line that is not the account's own, and for a number it holds no line under", async () => {
    const { account, edits } = accountHolding({ 901: { out: false, message: "someone's" } }, () => null);

    await expect(account.edit(edit(901, null))).rejects.toBeInstanceOf(NotOwnLine);
    await expect(account.edit(edit(902, null))).rejects.toBeInstanceOf(MessageGone);
    expect(edits).toEqual([]);
  });

  test("by a provider number of a room that numbers per account, turned back to the account's own line", async () => {
    const group = -5_000_000_002;
    const provider = (own: number) => providerMessageId(group, own);
    const { account, edits } = accountHolding({ 900: { out: true, message: "old" } }, () => null);
    const held = await account.edit({ chatId: group, messageId: provider(900), text: "new words", markup: null });

    expect(held).toEqual({ id: 900, text: "new words", edited: true });
    expect(edits.map((one) => one.message)).toEqual([900]);

    const { account: empty, edits: none } = accountHolding({}, () => null);

    await expect(empty.edit({ chatId: group, messageId: provider(903), text: "new words", markup: null })).rejects.toBeInstanceOf(MessageGone);
    expect(none).toEqual([]);
  });
});

describe("a reply that quotes a passage", () => {
  const bold = (offset: number, length: number) => ({ className: "MessageEntityBold", offset, length });
  const line = { message: "first 😀 second part and more", entities: [bold(0, 5), bold(9, 6), bold(21, 3)] };

  test("is placed where the passage first stands in UTF-16 units, with the marks that touch it cut to it", () => {
    const place = quotePlace(line as never, "second part");

    expect(place?.offset).toBe(9);
    expect(place?.entities.map((entity) => [entity.offset, entity.length])).toEqual([[0, 6]]);
    expect(quotePlace(line as never, "first")?.entities.map((entity) => [entity.offset, entity.length])).toEqual([[0, 5]]);
    expect(quotePlace(line as never, "cond part and")?.entities.map((entity) => [entity.offset, entity.length])).toEqual([[0, 4], [10, 3]]);
  });

  test("has no place where the message does not hold the passage", () => {
    expect(quotePlace(line as never, "elsewhere")).toBeNull();
    expect(quotePlace({ message: undefined } as never, "first")).toBeNull();
    expect(quotePlace(line as never, "")).toBeNull();
  });

  // The account over a client that holds one line, answering a request as `answer` says and keeping each.
  function quoter(answer: (request: { message: string; replyTo?: { quoteText?: string } }) => string | null) {
    const went: [number, number, number][] = [];
    const requests: { message: string; entities: unknown; replyTo: Record<string, unknown> }[] = [];
    const plain: unknown[] = [];
    const client = {
      getEntity: async () => ({}),
      getInputEntity: async () => ({}),
      getMessages: async (_entity: unknown, { ids }: { ids: number[] }) => ids.map((id) => ({ id, ...line })),
      sendMessage: async (_entity: unknown, asked: unknown) => {
        plain.push(asked);

        return { id: 920, date: 1_700_000_001, message: "went" };
      },
      invoke: async (request: { message: string; entities: unknown; replyTo: Record<string, unknown> }) => {
        requests.push(request);

        const refused = answer(request as never);

        if (refused !== null) throw { code: 400, errorMessage: refused };

        return {};
      },
      _getResponseMessage: () => ({ id: 921, date: 1_700_000_002, message: "went quoting" }),
    } as unknown as TelegramClient;
    const account = heldOwnerAccount(() => client, { me: OWNER_ID, botId: BOT_ID }, new OwnSends(), (chatId, message) => {
      went.push([chatId, message.id, message.date]);
    });

    return { account, requests, plain, went };
  }
  const words = (quote: string | null) => ({ chatId: OWNER_ID, text: "an answer", markup: null, silent: true, replyToMessageId: 30, quote });

  test("goes as one request naming the message, the passage, its place and its marks", async () => {
    const { account, requests, plain, went } = quoter(() => null);

    expect(await account.say(words("second part"))).toEqual({ id: 921, text: "went quoting" });
    expect(went).toEqual([[OWNER_ID, 921, 1_700_000_002]]);
    expect(plain).toEqual([]);
    expect(requests.length).toBe(1);
    expect(requests[0]?.message).toBe("an answer");
    expect(requests[0]?.replyTo).toMatchObject({ replyToMsgId: 30, quoteText: "second part", quoteOffset: 9 });
    expect((requests[0]?.replyTo.quoteEntities as { offset: number; length: number }[]).map((entity) => [entity.offset, entity.length])).toEqual([[0, 6]]);
  });

  test("is an ordinary reply where it quotes nothing", async () => {
    const { account, requests, plain, went } = quoter(() => null);

    expect(await account.say(words(null))).toEqual({ id: 920, text: "went" });
    expect(went).toEqual([[OWNER_ID, 920, 1_700_000_001]]);
    expect(requests).toEqual([]);
    expect(plain.length).toBe(1);
  });

  test("is refused as a quote where the message does not hold the passage, and where Telegram turns the quote down", async () => {
    const { account, requests } = quoter(() => null);

    await expect(account.say(words("not there"))).rejects.toBeInstanceOf(QuoteRefused);
    expect(requests).toEqual([]);

    const turned = quoter(() => "QUOTE_TEXT_INVALID");

    await expect(turned.account.say(words("second part"))).rejects.toEqual(new QuoteRefused("QUOTE_TEXT_INVALID"));
    expect(turned.requests.length).toBe(1);
  });
});

describe("what Telegram answers an act", () => {
  test("a refusal for what it asked is turned down in Telegram's words, and its flood limit is not", () => {
    expect(turnedDown({ code: 400, errorMessage: "CHAT_ADMIN_REQUIRED" })).toEqual(new TurnedDown("CHAT_ADMIN_REQUIRED"));

    const flood = { code: 420, errorMessage: "FLOOD_WAIT_30" };

    expect(turnedDown(flood)).toBe(flood);
  });

  test("a pin names the service message Telegram wrote for it, and an answer with none names nothing", () => {
    const pinned = {
      updates: [
        { className: "UpdateMessageID", id: 30 },
        { className: "UpdateNewMessage", message: { className: "MessageService", id: 31, action: { className: "MessageActionPinMessage" } } },
      ],
    };

    expect(pinServiceMessageId(pinned)).toBe(31);
    expect(pinServiceMessageId({ updates: [{ className: "UpdatePinnedMessages", messages: [9] }] })).toBeNull();
  });
});

describe("a line named by its stamp", () => {
  // The room's lines of one second as the account reads them, newest first, each with who sent it.
  const second = 1_700_000_000;
  const held = (lines: { id: number; date: number; out: boolean; senderId: number; message: string }[]) => {
    const asked: unknown[] = [];
    const client = {
      getEntity: async () => ({}),
      getMessages: async (_entity: unknown, options: unknown) => {
        asked.push(options);

        return lines.map((line) => ({ ...line, senderId: BigInt(line.senderId) }));
      },
    } as unknown as TelegramClient;

    return { account: heldOwnerAccount(() => client, { me: OWNER_ID, botId: BOT_ID }, new OwnSends(), () => {}), asked };
  };
  const stamp = (senderId: number, words: string, place = 0, of = 1) => ({ chatId: OWNER_ID, senderId, sentAt: second * 1000, words: wordsHash(words), place, of });

  test("the hash of a line's words is the one the service reckons", () => {
    expect(wordsHash("héllo there")).toBe("1702af18d505d036fbde1cdf11961be738378371e39204f212dcbbc6f306ab19");
  });

  test("names the one line from that sender at that second with those words, the account's own being the owner's", async () => {
    const { account, asked } = held([
      { id: 812, date: second, out: false, senderId: BOT_ID, message: "an answer" },
      { id: 811, date: second, out: true, senderId: OWNER_ID, message: "a question" },
      { id: 810, date: second - 1, out: false, senderId: BOT_ID, message: "an answer" },
    ]);

    expect(await account.line(stamp(BOT_ID, "an answer"))).toBe(812);
    expect(await account.line(stamp(OWNER_ID, "a question"))).toBe(811);
    expect(asked[0]).toEqual({ offsetDate: second + 1, limit: 100 });
  });

  const twice = [
    { id: 1_000, date: second, out: false, senderId: BOT_ID, message: "twice" },
    { id: 999, date: second, out: false, senderId: BOT_ID, message: "twice" },
  ];

  test("names among lines alike the one at the stamp's place in number order", async () => {
    const { account } = held(twice);

    expect(await account.line(stamp(BOT_ID, "twice", 0, 2))).toBe(999);
    expect(await account.line(stamp(BOT_ID, "twice", 1, 2))).toBe(1_000);
  });

  test("names none where the account holds another number of lines alike than the service", async () => {
    const { account } = held(twice);

    await expect(account.line(stamp(BOT_ID, "twice", 0, 1))).rejects.toEqual(new LineUnmatched(2, 1));
    await expect(account.line(stamp(BOT_ID, "never said"))).rejects.toEqual(new LineUnmatched(0, 1));
    await expect(held(twice.slice(1)).account.line(stamp(BOT_ID, "twice", 0, 2))).rejects.toEqual(new LineUnmatched(1, 2));
  });
});
