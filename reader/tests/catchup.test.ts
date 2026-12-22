// Catching up (docs/reader.md, 「Catching up」): updates are taken in their sequence's order, a gap, a reconnect
// or a sequence run too long brings the difference, every message of it is handed over the way a pushed one is,
// and what the store keeps never passes a hand-over the service has not answered.

import { describe, expect, test } from "bun:test";
import bigInt from "big-integer";

import { CatchUp, gapWaitMs, reconnectWaitMs, retryMs } from "../src/catchup";
import { mtproto, mtprotoNetwork } from "../src/mtproto";
import { ReaderStore } from "../src/store";
import { standingClock } from "./support";
import { channelChat } from "../src/peers";

import type { Api } from "telegram";
import type { ChannelDialog, UpdateSource } from "../src/catchup";
import type { CommonUpdates } from "../src/store";

const channelId = 2_122_379;
const date = 1_700_000_000;

// Every promise the code under test has begun, run to where it waits on something not yet given.
async function settle(): Promise<void> {
  for (let round = 0; round < 20; round += 1) await new Promise<void>((resolve) => setImmediate(resolve));
}

function channelMessage(id: number, group: number | null = null): Api.Message {
  const { Api } = mtproto();

  return new Api.Message({
    id,
    peerId: new Api.PeerChannel({ channelId: bigInt(channelId) }),
    message: "",
    date,
    ...(group === null ? {} : { groupedId: bigInt(group) }),
  } as never);
}

function privateMessage(id: number): Api.Message {
  const { Api } = mtproto();

  return new Api.Message({ id, peerId: new Api.PeerUser({ userId: bigInt(55) }), message: `words ${id}`, date } as never);
}

function pushedChannel(id: number, pts: number): Api.UpdateNewChannelMessage {
  const { Api } = mtproto();

  return new Api.UpdateNewChannelMessage({ message: channelMessage(id), pts, ptsCount: 1 });
}

function pushedPrivate(id: number, pts: number): Api.UpdateNewMessage {
  const { Api } = mtproto();

  return new Api.UpdateNewMessage({ message: privateMessage(id), pts, ptsCount: 1 });
}

function channelDifference(messages: Api.Message[], pts: number): Api.updates.ChannelDifference {
  const { Api } = mtproto();

  return new Api.updates.ChannelDifference({ final: true, pts, newMessages: messages, otherUpdates: [], chats: [], users: [] });
}

function commonDifference(messages: Api.Message[], state: CommonUpdates): Api.updates.Difference {
  const { Api } = mtproto();

  return new Api.updates.Difference({
    newMessages: messages,
    newEncryptedMessages: [],
    otherUpdates: [],
    chats: [],
    users: [],
    state: new Api.updates.State({ ...state, seq: 1, unreadCount: 0 }),
  });
}

interface Asked {
  differences: CommonUpdates[];
  channelDifferences: number[];
  above: number[];
}

// A Telegram that answers from what the test gives it and notes what it was asked.
function source(answers: {
  state?: CommonUpdates;
  difference?: (from: CommonUpdates) => Api.updates.TypeDifference;
  channel?: (pts: number) => Api.updates.TypeChannelDifference;
  channels?: ChannelDialog[];
  above?: Api.Message[];
}): UpdateSource & { asked: Asked } {
  const { Api } = mtproto();
  const asked: Asked = { differences: [], channelDifferences: [], above: [] };

  return {
    asked,
    state: async () => answers.state ?? { pts: 1, qts: 0, date },
    difference: async (from) => {
      asked.differences.push(from);

      return answers.difference?.(from) ?? new Api.updates.DifferenceEmpty({ date, seq: 1 });
    },
    channelDifference: async (_chatId, pts) => {
      asked.channelDifferences.push(pts);

      return answers.channel?.(pts) ?? new Api.updates.ChannelDifferenceEmpty({ final: true, pts });
    },
    channels: async () => answers.channels ?? [],
    above: async (_chatId, topId) => {
      asked.above.push(topId);

      return answers.above ?? [];
    },
  };
}

// The catch-up on a store, a standing clock and a hand that notes every message's number, failing those it is told.
function catchUpOf(given: UpdateSource, options: { store?: ReaderStore; listened?: boolean; failing?: Set<number> } = {}) {
  const store = options.store ?? new ReaderStore(":memory:");
  const clock = standingClock(0);
  const handed: number[] = [];
  const catchUp = new CatchUp({
    source: given,
    store,
    clock,
    hand: async (update) => {
      const id = (update as { message?: { id?: number } }).message?.id;

      if (id === undefined) return;
      if (options.failing?.has(id) === true) throw new Error(`message ${id} was refused`);

      handed.push(id);
    },
    listened: async () => options.listened ?? true,
    log: () => undefined,
  });

  return { catchUp, store, clock, handed };
}

const chatId = (): number => channelChat(bigInt(channelId));

describe("CatchUp", () => {
  test("the account's first start sets down its state, and a channel never kept starts where its dialog stands", async () => {
    const given = source({ state: { pts: 40, qts: 2, date }, channels: [{ chatId: chatId(), pts: 900, topId: 120 }] });
    const { catchUp, store } = catchUpOf(given);

    await catchUp.catchUp();

    expect(store.commonUpdates()).toEqual({ pts: 40, qts: 2, date });
    expect(store.channelUpdates(chatId())).toEqual({ pts: 900, topId: 120 });
    expect(given.asked.channelDifferences).toEqual([]);
  });

  test("updates that follow on are handed over in order and the channel's place moves with them", async () => {
    const store = new ReaderStore(":memory:");

    store.setCommonUpdates({ pts: 40, qts: 0, date });
    store.setChannelPts(chatId(), 900);

    const given = source({});
    const { catchUp, handed } = catchUpOf(given, { store });

    await catchUp.catchUp();
    catchUp.take(pushedChannel(201, 901), new Map());
    catchUp.take(pushedChannel(202, 902), new Map());
    catchUp.take(pushedChannel(202, 902), new Map());
    await settle();

    expect(handed).toEqual([201, 202]);
    expect(store.channelUpdates(chatId())).toEqual({ pts: 902, topId: 202 });
    expect(given.asked.channelDifferences).toEqual([]);
  });

  test("a gap is caught up by the channel's difference: every picture of ten albums missed is handed over once", async () => {
    const store = new ReaderStore(":memory:");

    store.setCommonUpdates({ pts: 40, qts: 0, date });
    store.setChannelPts(chatId(), 900);

    const missed = Array.from({ length: 100 }, (_, at) => channelMessage(301 + at, 7_000 + Math.floor(at / 10)));
    const given = source({ channel: (pts) => channelDifference(pts === 900 ? missed : [], 1_000) });
    const { catchUp, clock, handed } = catchUpOf(given, { store });

    await catchUp.catchUp();
    // The connection dropped while the albums went out; only the last one's arrival shows the gap.
    catchUp.take(pushedChannel(400, 1_000), new Map());
    await settle();

    expect(handed).toEqual([]);

    clock.move(gapWaitMs);
    await settle();

    expect(given.asked.channelDifferences).toEqual([900]);
    expect(handed).toEqual(missed.map((message) => message.id));
    expect(store.channelUpdates(chatId())).toEqual({ pts: 1_000, topId: 400 });
  });

  test("a gap filled while it waits asks Telegram for nothing", async () => {
    const store = new ReaderStore(":memory:");

    store.setCommonUpdates({ pts: 40, qts: 0, date });
    store.setChannelPts(chatId(), 900);

    const given = source({});
    const { catchUp, clock, handed } = catchUpOf(given, { store });

    await catchUp.catchUp();
    catchUp.take(pushedChannel(202, 902), new Map());
    catchUp.take(pushedChannel(201, 901), new Map());
    clock.move(gapWaitMs);
    await settle();

    expect(handed).toEqual([201, 202]);
    expect(given.asked.channelDifferences).toEqual([]);
  });

  test("a hand-over that failed keeps the place below it, and a later catch-up hands it over again", async () => {
    const store = new ReaderStore(":memory:");

    store.setCommonUpdates({ pts: 40, qts: 0, date });
    store.setChannelPts(chatId(), 900);

    const failing = new Set([201]);
    const given = source({ channel: (pts) => channelDifference(pts === 900 ? [channelMessage(201), channelMessage(202)] : [], 902) });
    const { catchUp, clock, handed } = catchUpOf(given, { store, failing });

    await catchUp.catchUp();
    catchUp.take(pushedChannel(201, 901), new Map());
    catchUp.take(pushedChannel(202, 902), new Map());
    await settle();

    expect(handed).toEqual([202]);
    expect(store.channelUpdates(chatId())?.pts).toBe(900);

    failing.clear();
    clock.move(retryMs);
    await settle();

    expect(given.asked.channelDifferences).toEqual([900]);
    expect(handed).toEqual([202, 201, 202]);
    expect(store.channelUpdates(chatId())?.pts).toBe(902);
  });

  test("a reconnect catches up the account's own updates from where the store kept them, as a restart does", async () => {
    const store = new ReaderStore(":memory:");

    store.setCommonUpdates({ pts: 40, qts: 3, date });

    const given = source({
      difference: (from) =>
        from.pts === 40
          ? commonDifference([privateMessage(11), privateMessage(12)], { pts: 42, qts: 3, date: date + 60 })
          : new (mtproto().Api.updates.DifferenceEmpty)({ date, seq: 1 }),
    });
    const { catchUp, clock, handed } = catchUpOf(given, { store });

    await catchUp.catchUp();

    expect(given.asked.differences).toEqual([{ pts: 40, qts: 3, date }]);
    expect(handed).toEqual([11, 12]);
    expect(store.commonUpdates()).toEqual({ pts: 42, qts: 3, date: date + 60 });

    catchUp.take(new (mtprotoNetwork().UpdateConnectionState)(1), new Map());
    clock.move(reconnectWaitMs);
    await settle();

    expect(given.asked.differences.at(-1)).toEqual({ pts: 42, qts: 3, date: date + 60 });
    catchUp.take(pushedPrivate(13, 43), new Map());
    await settle();
    expect(handed).toEqual([11, 12, 13]);
  });

  test("a channel whose dialog moved on while the resident was away is caught up on its first sweep", async () => {
    const store = new ReaderStore(":memory:");

    store.setCommonUpdates({ pts: 40, qts: 0, date });
    store.setChannelPts(chatId(), 900);

    const given = source({
      channels: [{ chatId: chatId(), pts: 902, topId: 202 }],
      channel: (pts) => channelDifference(pts === 900 ? [channelMessage(201), channelMessage(202)] : [], 902),
    });
    const { catchUp, handed } = catchUpOf(given, { store });

    await catchUp.catchUp();
    await settle();

    expect(handed).toEqual([201, 202]);
    expect(store.channelUpdates(chatId())?.pts).toBe(902);
  });

  test("a channel difference run too long reads the messages above the highest one handed over", async () => {
    const { Api } = mtproto();
    const store = new ReaderStore(":memory:");

    store.setCommonUpdates({ pts: 40, qts: 0, date });
    store.setChannelPts(chatId(), 900);
    store.setChannelTop(chatId(), 200);

    const given = source({
      channel: () =>
        new Api.updates.ChannelDifferenceTooLong({
          dialog: new Api.Dialog({ peer: new Api.PeerChannel({ channelId: bigInt(channelId) }), topMessage: 203, pts: 5_000 } as never),
          messages: [],
          chats: [],
          users: [],
        }),
      above: [channelMessage(201), channelMessage(202), channelMessage(203)],
    });
    const { catchUp, handed } = catchUpOf(given, { store });

    await catchUp.catchUp();
    catchUp.take(new Api.UpdateChannelTooLong({ channelId: bigInt(channelId) }), new Map());
    await settle();

    expect(given.asked.above).toEqual([200]);
    expect(handed).toEqual([201, 202, 203]);
    expect(store.channelUpdates(chatId())).toEqual({ pts: 5_000, topId: 203 });
  });

  test("a channel the service does not listen to is not asked for; its place goes on from the newest heard of", async () => {
    const store = new ReaderStore(":memory:");

    store.setCommonUpdates({ pts: 40, qts: 0, date });
    store.setChannelPts(chatId(), 900);

    const given = source({});
    const { catchUp, clock, handed } = catchUpOf(given, { store, listened: false });

    await catchUp.catchUp();
    catchUp.take(pushedChannel(400, 1_000), new Map());
    clock.move(gapWaitMs);
    await settle();

    expect(given.asked.channelDifferences).toEqual([]);
    expect(handed).toEqual([]);
    expect(store.channelUpdates(chatId())?.pts).toBe(1_000);
  });
});
