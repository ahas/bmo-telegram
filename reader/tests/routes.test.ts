import { afterAll, describe, expect, test } from "bun:test";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { providerMessageId } from "../src/numbering";
import { BOT_ID, OWNER_ID, noHistory, servedRoutes } from "./support";

import { LineUnmatched, MessageGone, NotOwnLine, onceByKey, QuoteRefused, TurnedDown } from "../src/owner";
import { ReaderStore } from "../src/store";

import type { OwnerAccount } from "../src/owner";

// The resident's account routes, served in this process over an account that keeps what it is asked, and asked
// as the service's relays ask them.

const token = "seam-token";
const ownerAsked: unknown[] = [];

const owner: OwnerAccount = {
  say: async (words) => {
    ownerAsked.push(words);

    if (words.quote === "not in the message") throw new QuoteRefused("the message does not hold the passage the reply quotes");

    return { id: 900, text: words.text };
  },
  album: async (album) => {
    ownerAsked.push({ ...album, files: album.files.map((file) => file.name) });

    return album.files.map((_, at) => (at === 0 ? { id: 901, text: album.caption } : { id: null, text: "" }));
  },
  typing: async (chatId, on) => {
    ownerAsked.push({ chatId, on });
  },
  delete: async (chatId, messageId) => {
    ownerAsked.push({ chatId, messageId });

    if (messageId !== 900) throw new MessageGone("delete");
  },
  react: async (chatId, messageId, emoji) => {
    ownerAsked.push({ chatId, messageId, emoji });

    if (messageId !== 900) throw new MessageGone("react to");
  },
  // The account holds 900, its own line, and 901, someone else's; a pin of 902 Telegram turns down.
  pin: async (chatId, messageId, on, silent) => {
    ownerAsked.push({ chatId, messageId, on, silent });

    if (messageId === 902) throw new TurnedDown("CHAT_ADMIN_REQUIRED");
    if (messageId !== 900 && messageId !== 901) throw new MessageGone(on ? "pin" : "unpin");

    return on ? 77 : null;
  },
  edit: async (edit) => {
    ownerAsked.push(edit);

    if (edit.messageId === 901) throw new NotOwnLine();
    if (edit.messageId !== 900) throw new MessageGone("edit");

    return { id: 900, text: edit.text, edited: true };
  },
  // The account holds one line from 55 at any second, and none from anyone else.
  line: async (stamp) => {
    ownerAsked.push(stamp);

    if (stamp.senderId !== 55) throw new LineUnmatched(0, stamp.of);

    return 900;
  },
};

const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: servedRoutes({
    token,
    peers: { me: OWNER_ID, botId: BOT_ID },
    owner,
    client: () => null,
    rooms: async () => [],
    contacts: async () => [],
    start: async () => ({ outcome: "refused", reason: "never asked" }),
      history: noHistory,
    messages: async () => [],
    members: async () => [],
    missing: () => "the account's values are not set",
  }),
});

afterAll(() => {
  void server.stop(true);
});

async function call(path: string, body: unknown, bearer = token): Promise<[number, Record<string, unknown>]> {
  const response = await fetch(`http://127.0.0.1:${server.port}${path}`, {
    method: "POST",
    headers: { authorization: `Bearer ${bearer}`, "content-type": "application/json" },
    body: JSON.stringify(body),
  });

  return [response.status, (await response.json()) as Record<string, unknown>];
}

describe("the account's routes", () => {
  test("takes the resident's token alone, and carries words and an album in the account's voice", async () => {
    expect((await call("/account/say", { chatId: 1, text: "a", replyToMessageId: null }, "other"))[0]).toBe(401);

    expect((await call("/elsewhere", {}))[0]).toBe(404);
    expect((await call("/account/say", { text: "no room" }))[0]).toBe(400);
    expect((await call("/account/say", { chatId: 5, text: "words", markup: 7, replyToMessageId: null }))[0]).toBe(400);
    // A one-to-one and a channel are answered the account's own number for the line; a basic group the provider's.
    expect(await call("/account/say", { chatId: 5, text: "words", replyToMessageId: null })).toEqual([200, { messageId: 900, text: "words" }]);
    expect(await call("/account/say", { chatId: 5, text: "bold", markup: "<b>bold</b>", silent: true, replyToMessageId: 3 })).toEqual([
      200,
      { messageId: 900, text: "bold" },
    ]);
    expect(await call("/account/say", { chatId: -1_000_000_000_003, text: "words", replyToMessageId: null })).toEqual([
      200,
      { messageId: 900, text: "words" },
    ]);
    expect(await call("/account/say", { chatId: -5_000_123, text: "words", replyToMessageId: null })).toEqual([
      200,
      { messageId: providerMessageId(-5_000_123, 900), text: "words" },
    ]);
    expect(
      await call("/account/album", {
        chatId: 5,
        files: [
          { name: "a.jpg", mime: "image/jpeg", bytes: "AQI=" },
          { name: "b.jpg", mime: "image/jpeg", bytes: "AQI=" },
        ],
        caption: "seen",
        captionMarkup: "<i>seen</i>",
        replyToMessageId: null,
      }),
    ).toEqual([200, { ids: [901, null], texts: ["seen", ""] }]);
    expect(ownerAsked).toEqual([
      { chatId: 5, text: "words", markup: null, silent: false, replyToMessageId: null, quote: null },
      { chatId: 5, text: "bold", markup: "<b>bold</b>", silent: true, replyToMessageId: 3, quote: null },
      { chatId: -1_000_000_000_003, text: "words", markup: null, silent: false, replyToMessageId: null, quote: null },
      { chatId: -5_000_123, text: "words", markup: null, silent: false, replyToMessageId: null, quote: null },
      { chatId: 5, files: ["a.jpg", "b.jpg"], caption: "seen", captionMarkup: "<i>seen</i>", replyToMessageId: null },
    ]);
  });

  test("carries the passage a reply quotes, and refuses one that answers no message or is empty", async () => {
    const before = ownerAsked.length;

    expect((await call("/account/say", { chatId: 5, text: "words", replyToMessageId: null, quote: "a part" }))[0]).toBe(400);
    expect((await call("/account/say", { chatId: 5, text: "words", replyToMessageId: 3, quote: "" }))[0]).toBe(400);
    expect((await call("/account/say", { chatId: 5, text: "words", replyToMessageId: 3, quote: 4 }))[0]).toBe(400);
    expect(await call("/account/say", { chatId: 5, text: "words", replyToMessageId: 3, quote: "a part" })).toEqual([
      200,
      { messageId: 900, text: "words" },
    ]);
    expect(ownerAsked.slice(before)).toEqual([
      { chatId: 5, text: "words", markup: null, silent: false, replyToMessageId: 3, quote: "a part" },
    ]);
  });

  test("names a quote the account could not make refused, for the service to send the words another way", async () => {
    const answer = await call("/account/say", { chatId: 5, text: "words", replyToMessageId: 3, quote: "not in the message" });

    expect(answer).toEqual([200, { refused: "quote-refused", error: "the message does not hold the passage the reply quotes" }]);
  });

  test("carries the typing mark and a delete, and names a delete of a line the account does not hold gone", async () => {
    const before = ownerAsked.length;

    expect((await call("/account/typing", { chatId: 5, on: "yes" }))[0]).toBe(400);
    expect((await call("/account/delete", { chatId: 5 }))[0]).toBe(400);
    expect(await call("/account/typing", { chatId: 5, on: true })).toEqual([200, {}]);
    expect(await call("/account/delete", { chatId: 5, messageId: 900 })).toEqual([200, {}]);
    expect(await call("/account/delete", { chatId: 5, messageId: 7 })).toEqual([
      200,
      { refused: "gone", error: "Telegram has no message here for the account to delete" },
    ]);
    expect(ownerAsked.slice(before)).toEqual([
      { chatId: 5, on: true },
      { chatId: 5, messageId: 900 },
      { chatId: 5, messageId: 7 },
    ]);
  });

  test("carries the account's reaction and its taking off, and names one on a line the account does not hold gone", async () => {
    const before = ownerAsked.length;

    expect((await call("/account/reaction", { chatId: 5, messageId: 900 }))[0]).toBe(400);
    expect(await call("/account/reaction", { chatId: 5, messageId: 900, emoji: "👍" })).toEqual([200, {}]);
    expect(await call("/account/reaction", { chatId: 5, messageId: 900, emoji: "" })).toEqual([200, {}]);
    expect(await call("/account/reaction", { chatId: 5, messageId: 7, emoji: "👍" })).toEqual([
      200,
      { refused: "gone", error: "Telegram has no message here for the account to react to" },
    ]);
    expect(ownerAsked.slice(before)).toEqual([
      { chatId: 5, messageId: 900, emoji: "👍" },
      { chatId: 5, messageId: 900, emoji: "" },
      { chatId: 5, messageId: 7, emoji: "👍" },
    ]);
  });

  test("carries the account's pin with the number of its service message, and names each refusal of the account", async () => {
    const before = ownerAsked.length;

    expect((await call("/account/pin", { chatId: 5, messageId: 900, on: true }))[0]).toBe(400);
    expect(await call("/account/pin", { chatId: 5, messageId: 900, on: true, silent: true })).toEqual([200, { messageId: 77 }]);
    expect(await call("/account/pin", { chatId: 5, messageId: 901, on: false, silent: false })).toEqual([200, { messageId: null }]);
    expect(await call("/account/pin", { chatId: 5, messageId: 7, on: false, silent: false })).toEqual([
      200,
      { refused: "gone", error: "Telegram has no message here for the account to unpin" },
    ]);
    expect(await call("/account/pin", { chatId: 5, messageId: 902, on: true, silent: false })).toEqual([200, { refused: "turned-down", error: "CHAT_ADMIN_REQUIRED" }]);
    expect(ownerAsked.slice(before)).toEqual([
      { chatId: 5, messageId: 900, on: true, silent: true },
      { chatId: 5, messageId: 901, on: false, silent: false },
      { chatId: 5, messageId: 7, on: false, silent: false },
      { chatId: 5, messageId: 902, on: true, silent: false },
    ]);
  });

  test("answers the account's own number for a line named by its stamp, and names one it does not hold once gone", async () => {
    const before = ownerAsked.length;
    const stamp = { chatId: 5, sentAt: 1_700_000_000_000, words: "ab12", place: 1, of: 2 };

    for (const missing of ["words", "place", "of"]) {
      expect((await call("/account/line", { ...stamp, senderId: 55, [missing]: undefined }))[0]).toBe(400);
    }
    expect(await call("/account/line", { ...stamp, senderId: 55 })).toEqual([200, { messageId: 900 }]);
    expect(await call("/account/line", { ...stamp, senderId: 56 })).toEqual([
      200,
      { refused: "gone", error: "the account holds 0 lines from that sender at that second with those words, and the service 2" },
    ]);
    expect(ownerAsked.slice(before)).toEqual([
      { ...stamp, senderId: 55 },
      { ...stamp, senderId: 56 },
    ]);
  });

  test("carries the account's edit with the words its line now holds, and refuses one of a line not its own", async () => {
    const before = ownerAsked.length;

    expect((await call("/account/edit", { chatId: 5, messageId: 900, text: "new", markup: 3 }))[0]).toBe(400);
    expect(await call("/account/edit", { chatId: 5, messageId: 900, text: "new", markup: "<b>new</b>" })).toEqual([
      200,
      { messageId: 900, text: "new", edited: true },
    ]);
    expect(await call("/account/edit", { chatId: 5, messageId: 901, text: "new" })).toEqual([
      200,
      { refused: "not-own", error: "the message is not the account's own, so it cannot edit it" },
    ]);
    expect(ownerAsked.slice(before)).toEqual([
      { chatId: 5, messageId: 900, text: "new", markup: "<b>new</b>" },
      { chatId: 5, messageId: 901, text: "new", markup: null },
    ]);
  });
});

describe("the account behind the routes", () => {
  test("answers that the account is not connected where it is not", async () => {
    expect(await call("/reader/picture", { chatId: 5, messageId: 6, sentAt: 1 })).toEqual([
      200,
      { outcome: "not-connected", reason: "the account is not connected" },
    ]);
    expect(await call("/reader/file", { chatId: 5, messageId: 6, sentAt: 1 })).toEqual([
      200,
      { outcome: "not-connected", reason: "the account is not connected" },
    ]);
  });
});

describe("a send named by a key", () => {
  test("goes out in the account once, also after the store is opened again, and a failed one is made again", async () => {
    const path = join(mkdtempSync(join(tmpdir(), "sent-")), "store.sqlite");
    let sends = 0;
    let failing = true;
    const counting: OwnerAccount = {
      ...owner,
      say: async (words) => {
        if (failing) throw new Error("the connection broke");

        sends += 1;

        return { id: 900 + sends, text: words.text };
      },
    };
    const words = { chatId: 5, text: "words", markup: null, silent: false, replyToMessageId: null, quote: null, key: "41:0" };
    const first = new ReaderStore(path);
    const account = onceByKey(counting, first);

    await expect(account.say(words)).rejects.toThrow("broke");
    failing = false;

    const [one, meanwhile] = await Promise.all([account.say(words), account.say(words)]);

    expect([one, meanwhile, await account.say(words)]).toEqual(Array(3).fill({ id: 901, text: "words" }));
    first.close();

    const again = new ReaderStore(path);

    expect(await onceByKey(counting, again).say(words)).toEqual({ id: 901, text: "words" });
    expect(sends).toBe(1);
    again.close();
  });

  test("crosses the route with a say and an album", async () => {
    const before = ownerAsked.length;

    await call("/account/say", { chatId: 5, text: "words", replyToMessageId: null, key: "42:0" });
    await call("/account/album", { chatId: 5, files: [], replyToMessageId: null, key: "43:0" });

    expect(ownerAsked.slice(before)).toMatchObject([{ key: "42:0" }, { key: "43:0" }]);
  });
});
