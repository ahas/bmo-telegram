import { describe, expect, test } from "bun:test";

import { providerMessageId } from "../src/numbering";
import { keepSent } from "../src/reader";
import { keptPerChat, ReadCounts, readUpTo } from "../src/reads";
import { ReaderStore } from "../src/store";
import { OWNER_ID } from "./support";

import type { Listed, ReadsHeard } from "../src/reads";

// How many have read the account's own messages (docs/reader.md, 「Read counts」).

const PERSON = 55;
const GROUP = -1001234567890;
const BASIC = -5_000_000_001;
const SENT_AT = 1_700_000_000_000;

const stamp = (id: number) => ({ senderId: OWNER_ID, sentAt: SENT_AT + id * 1000 });

/** Counts over a service that keeps what it is told, rooms telling where `tells` says, and readers as `listed`
 * lists them, each asking noted. */
function counts(options: { tells?: boolean; listed?: (chatId: number, messageId: number) => Listed; store?: ReaderStore } = {}) {
  const told: ReadsHeard[] = [];
  const asked: number[] = [];
  const reads = new ReadCounts({
    store: options.store,
    tells: async () => options.tells ?? true,
    listed: async (chatId, messageId) => {
      asked.push(messageId);

      return options.listed?.(chatId, messageId) ?? "message";
    },
    tell: async (heard) => {
      told.push(heard);
    },
  });

  return { reads, told, asked };
}

function sentInto(reads: ReadCounts, chatId: number, ids: number[]): void {
  for (const id of ids) reads.sent(chatId, id, stamp(id));
}

describe("a read update", () => {
  test("names a one-to-one by its person, a basic group and a channel as the account numbers them", () => {
    expect(readUpTo({ className: "UpdateReadHistoryOutbox", peer: { className: "PeerUser", userId: PERSON }, maxId: 9 })).toEqual({ chatId: PERSON, maxId: 9 });
    expect(readUpTo({ className: "UpdateReadHistoryOutbox", peer: { className: "PeerChat", chatId: 5_000_000_001n }, maxId: 9 })).toEqual({ chatId: BASIC, maxId: 9 });
    expect(readUpTo({ className: "UpdateReadChannelOutbox", channelId: 1234567890n, maxId: 9 })).toEqual({ chatId: GROUP, maxId: 9 });
  });

  test("is none for a read of the account's inbox", () => {
    expect(readUpTo({ className: "UpdateReadHistoryInbox", peer: { className: "PeerUser", userId: PERSON }, maxId: 9 })).toBeNull();
  });
});

describe("the account's own messages read", () => {
  test("in a one-to-one are read by one each, up to the number read and once", async () => {
    const { reads, told, asked } = counts();

    sentInto(reads, PERSON, [10, 11, 12]);
    await reads.read(PERSON, 11);
    await reads.read(PERSON, 12);
    await reads.read(PERSON, 12);

    expect(told).toEqual([
      { roomId: PERSON, reads: [{ messageId: 10, readers: 1 }, { messageId: 11, readers: 1 }] },
      { roomId: PERSON, reads: [{ messageId: 12, readers: 1 }] },
    ]);
    expect(asked).toEqual([]);
  });

  test("heard after its chat was read up to it is counted as it comes", async () => {
    const { reads, told } = counts();

    await reads.read(PERSON, 80);
    reads.sent(PERSON, 80, stamp(80));
    await reads.read(PERSON, 80);

    expect(told).toEqual([{ roomId: PERSON, reads: [{ messageId: 80, readers: 1 }] }]);
  });

  test("in a group count the readers Telegram lists for the newest, at least one, and one for the older", async () => {
    const listed = new Map<number, Listed>([[16, 2], [17, 0], [18, "message"]]);
    const { reads, told, asked } = counts({ listed: (_chat, id) => listed.get(id) ?? 3 });

    sentInto(reads, GROUP, [12, 13, 14, 15, 16, 17, 18]);
    await reads.read(GROUP, 18);

    expect(asked).toEqual([14, 15, 16, 17, 18]);
    expect(told).toEqual([
      {
        roomId: GROUP,
        reads: [
          { messageId: 12, readers: 1 },
          { messageId: 13, readers: 1 },
          { messageId: 14, readers: 3 },
          { messageId: 15, readers: 3 },
          { messageId: 16, readers: 2 },
          { messageId: 17, readers: 1 },
          { messageId: 18, readers: 1 },
        ],
      },
    ]);
  });

  test("in a group are asked again as it is read further, and only a changed count is told", async () => {
    let readers: Listed = 1;
    const { reads, told, asked } = counts({ listed: () => readers });

    sentInto(reads, GROUP, [20, 21]);
    await reads.read(GROUP, 20);
    readers = 2;
    await reads.read(GROUP, 21);
    readers = "message";
    reads.sent(GROUP, 22, stamp(22));
    await reads.read(GROUP, 22);

    expect(asked).toEqual([20, 20, 21, 20, 21, 22]);
    expect(told).toEqual([
      { roomId: GROUP, reads: [{ messageId: 20, readers: 1 }] },
      { roomId: GROUP, reads: [{ messageId: 20, readers: 2 }, { messageId: 21, readers: 2 }] },
      { roomId: GROUP, reads: [{ messageId: 22, readers: 1 }] },
    ]);
  });

  test("in a group Telegram lists no readers for are read by one, and it is not asked again", async () => {
    const { reads, told, asked } = counts({ listed: () => "chat" });

    sentInto(reads, GROUP, [30, 31]);
    await reads.read(GROUP, 30);
    await reads.read(GROUP, 31);

    expect(asked).toEqual([30]);
    expect(told.flatMap((heard) => heard.reads)).toEqual([{ messageId: 30, readers: 1 }, { messageId: 31, readers: 1 }]);
  });

  test("in a basic group are named by their stamps", async () => {
    const { reads, told } = counts({ listed: () => 2 });

    sentInto(reads, BASIC, [40]);
    await reads.read(BASIC, 40);

    expect(told).toEqual([{ roomId: BASIC, reads: [{ stamp: stamp(40), readers: 2 }] }]);
  });

  test("in a room whose people are not the account's to tell of are let go untold", async () => {
    const { reads, told } = counts({ tells: false });

    sentInto(reads, PERSON, [50]);
    await reads.read(PERSON, 50);

    expect(told).toEqual([]);
  });

  test("are told again on the next read where the service did not take them", async () => {
    const told: ReadsHeard[] = [];
    const logged: string[] = [];
    let refuse = true;
    const reads = new ReadCounts({
      tells: async () => true,
      listed: async () => "message",
      tell: async (heard) => {
        if (refuse) throw new Error("the receiver is down");

        told.push(heard);
      },
      log: (line) => logged.push(line),
    });

    reads.sent(PERSON, 60, stamp(60));
    await reads.read(PERSON, 60);
    refuse = false;
    await reads.read(PERSON, 60);

    expect(logged).toEqual([`resident reads of chat ${PERSON} were not told: the receiver is down`]);
    expect(told).toEqual([{ roomId: PERSON, reads: [{ messageId: 60, readers: 1 }] }]);
  });

  test("of a chat are kept up to the bound, the oldest let go", async () => {
    const { reads, told } = counts();

    sentInto(reads, PERSON, Array.from({ length: keptPerChat + 1 }, (_, at) => at + 1));
    await reads.read(PERSON, keptPerChat + 1);

    expect(told[0]?.reads.length).toBe(keptPerChat);
    expect(told[0]?.reads[0]).toEqual({ messageId: 2, readers: 1 });
  });

  test("read again while a count of the chat runs are counted right after it", async () => {
    let release = () => {};
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const told: ReadsHeard[] = [];
    const reads = new ReadCounts({
      tells: async () => true,
      listed: async () => "message",
      tell: async (heard) => {
        told.push(heard);
        await held;
      },
    });

    sentInto(reads, PERSON, [70, 71]);

    const first = reads.read(PERSON, 70);
    const second = reads.read(PERSON, 71);

    release();
    await Promise.all([first, second]);

    expect(told.map((heard) => heard.reads.map((one) => one.messageId))).toEqual([[70], [71]]);
  });

  test("kept while a count of the chat runs, under a number read already, are counted and not let go", async () => {
    let release = () => {};
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const told: ReadsHeard[] = [];
    const reads = new ReadCounts({
      tells: async () => true,
      listed: async () => "message",
      tell: async (heard) => {
        told.push(heard);
        await held;
      },
    });

    sentInto(reads, PERSON, [91]);

    const first = reads.read(PERSON, 92);

    await Bun.sleep(0);
    reads.sent(PERSON, 92, stamp(92));
    release();
    await first;

    expect(told.map((heard) => heard.reads.map((one) => one.messageId))).toEqual([[91], [92]]);
  });

  test("heard of twice are kept and counted once, one heard late taking its number's place", async () => {
    const { reads, told, asked } = counts({ listed: () => 3 });

    sentInto(reads, GROUP, [101, 102, 103, 104, 105, 106]);
    sentInto(reads, GROUP, [100]);
    await reads.read(GROUP, 106);
    sentInto(reads, GROUP, [100, 106]);
    await reads.read(GROUP, 106);

    expect(asked).toEqual([102, 103, 104, 105, 106, 102, 103, 104, 105, 106]);
    expect(told.map((heard) => heard.reads.map((one) => [one.messageId, one.readers]))).toEqual([
      [[100, 1], [101, 1], [102, 3], [103, 3], [104, 3], [105, 3], [106, 3]],
    ]);
  });

  test("after the resident restarted are counted from its store, one read but not told as it starts", async () => {
    const store = new ReaderStore(":memory:");
    const before = counts({ store }).reads;

    sentInto(before, PERSON, [110, 111]);
    before.stop();

    const after = counts({ store });

    await after.reads.read(PERSON, 110);
    await after.reads.read(PERSON, 111);

    expect(after.told.flatMap((heard) => heard.reads.map((one) => one.messageId))).toEqual([110, 111]);

    const refused = new ReadCounts({
      store,
      tells: async () => true,
      listed: async () => "message",
      tell: async () => {
        throw new Error("the receiver is down");
      },
      log: () => {},
    });

    refused.sent(PERSON, 112, stamp(112));
    await refused.read(PERSON, 112);
    refused.stop();

    const again = counts({ store });

    await again.reads.read(PERSON, 112);

    expect(again.told).toEqual([{ roomId: PERSON, reads: [{ messageId: 112, readers: 1 }] }]);
    store.close();
  });

  test("sent by the resident are kept as the send answers, but in the bot's chat and the account's own", async () => {
    const { reads, told } = counts();
    const peers = { me: OWNER_ID, botId: 77 };
    const chats = [PERSON, BASIC, 77, OWNER_ID];

    for (const chatId of chats) keepSent(reads, peers, chatId, { id: 120, date: SENT_AT / 1000 });
    for (const chatId of chats) await reads.read(chatId, 120);

    expect(told).toEqual([
      { roomId: PERSON, reads: [{ messageId: 120, readers: 1 }] },
      { roomId: BASIC, reads: [{ messageId: providerMessageId(BASIC, 120), readers: 1 }] },
    ]);
  });
});
