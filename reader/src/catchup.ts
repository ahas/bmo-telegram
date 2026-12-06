// Catching up (docs/reader.md, 「Catching up」). The MTProto client hands over what Telegram pushes and recovers
// nothing it missed: no update sequence is kept and no difference is asked for. So the resident keeps the account's
// own sequence (its pts, its qts and the date) and each channel's pts in its store, notices a gap, a reconnect or
// Telegram saying a sequence ran too long, and asks Telegram for the difference, every update of which goes the way
// a pushed one does. What it keeps never passes a hand-over the service has not answered, so what was lost on the
// way, the resident stopping among it, is asked for again.

import { mtproto, mtprotoNetwork } from "./mtproto";
import { resolveEntity } from "./history";

import type { Api, TelegramClient } from "telegram";
import type { Entity } from "telegram/define";
import type { Clock } from "./presence";
import type { ChannelUpdates, CommonUpdates } from "./store";

/** How long a gap may wait for the updates that fill it before the difference is asked for. */
export const gapWaitMs = 500;

/** How long after a reconnect the difference is asked for, so the connection has settled. */
export const reconnectWaitMs = 1_000;

/** How long after a failed hand-over or a failed ask the same sequence is caught up again. */
export const retryMs = 60_000;

/** How often everything is caught up, though nothing said it was needed. */
export const sweepMs = 15 * 60_000;

/** How many catch-ups running a failed hand-over again come before the sequence passes it over. */
export const triesBeforePassing = 5;

/** How many messages one channel difference asks for. */
export const channelPage = 100;

/** The users and chats an update names, as the MTProto client keys them. */
export type Entities = Map<string, Entity>;

/** One channel or supergroup as the account's dialog list shows it. */
export interface ChannelDialog {
  chatId: number;
  pts: number;
  topId: number;
}

/** What Telegram is asked while catching up; a seam a test sets. */
export interface UpdateSource {
  state(): Promise<CommonUpdates>;
  difference(from: CommonUpdates): Promise<Api.updates.TypeDifference>;
  channelDifference(chatId: number, pts: number): Promise<Api.updates.TypeChannelDifference>;
  channels(): Promise<ChannelDialog[]>;
  // A channel's messages above `topId`, oldest first.
  above(chatId: number, topId: number): Promise<Api.TypeMessage[]>;
}

/** The part of the resident's store catching up keeps its sequences in. */
export interface UpdateStore {
  commonUpdates(): CommonUpdates | null;
  setCommonUpdates(state: CommonUpdates): void;
  channelUpdates(chatId: number): ChannelUpdates | null;
  setChannelPts(chatId: number, pts: number): void;
  setChannelTop(chatId: number, topId: number): void;
}

export interface CatchUpDeps {
  source: UpdateSource;
  store: UpdateStore;
  clock: Clock;
  // One update handed on, a new message to the live reading and anything else to what follows messages; it throws
  // where what it carries was not handed over.
  hand(update: Api.TypeUpdate, entities: Entities): Promise<void>;
  // Whether the service listens to a room.
  listened(chatId: number): Promise<boolean>;
  log?: (line: string) => void;
}

// One update of a sequence: where it takes the sequence, and by how much.
interface Held {
  update: Api.TypeUpdate;
  entities: Entities;
  pts: number;
  count: number;
}

// One item a batch hands on, and what follows once it went.
interface Item {
  update: Api.TypeUpdate;
  done?: () => void;
}

// One sequence: the account's own, or a channel's.
interface Box {
  chatId: number | null;
  // How far the sequence was taken, in memory.
  pts: number | null;
  // What the store holds.
  saved: number | null;
  // The highest pts heard of without its updates: a dialog's, or one Telegram said a sequence ran to.
  known: number;
  // The hand-overs not answered yet, each by the pts below it.
  going: Set<{ from: number }>;
  // The pts below the first hand-over that failed, to be run again.
  floor: number | null;
  failedRounds: number;
  // Updates that came while the sequence was being caught up or a gap waited.
  held: Held[];
  waiting: boolean;
  catching: Promise<void> | null;
  again: boolean;
}

/** The channel's number as the account numbers chats: `-100` before the channel's own. */
export function channelChat(channelId: unknown): number {
  const { Api, utils } = mtproto();

  return Number(utils.getPeerId(new Api.PeerChannel({ channelId: channelId as never })));
}

/** The sequence an update belongs to and where it takes it, or null for an update outside every sequence. */
export function sequenceOf(update: unknown): { chatId: number | null; pts: number; count: number } | null {
  const { Api } = mtproto();
  const fields = update as { pts?: unknown; ptsCount?: unknown; channelId?: unknown; message?: { peerId?: unknown } };

  if (typeof fields.pts !== "number" || typeof fields.ptsCount !== "number") return null;

  if (fields.channelId !== undefined) return { chatId: channelChat(fields.channelId), pts: fields.pts, count: fields.ptsCount };

  const peer = fields.message?.peerId;

  if (peer instanceof Api.PeerChannel) return { chatId: channelChat(peer.channelId), pts: fields.pts, count: fields.ptsCount };

  return { chatId: null, pts: fields.pts, count: fields.ptsCount };
}

/** The users and chats of a difference, keyed as the MTProto client keys them. */
export function entitiesOf(users: readonly Api.TypeUser[], chats: readonly Api.TypeChat[]): Entities {
  const { utils } = mtproto();
  const entities: Entities = new Map();

  for (const one of [...users, ...chats]) entities.set(utils.getPeerId(one), one as Entity);

  return entities;
}

/** A message out of a difference as the update it would have been pushed as. */
export function messageUpdate(message: Api.TypeMessage): Api.TypeUpdate {
  const { Api } = mtproto();

  return "peerId" in message && message.peerId instanceof Api.PeerChannel
    ? new Api.UpdateNewChannelMessage({ message, pts: 0, ptsCount: 0 })
    : new Api.UpdateNewMessage({ message, pts: 0, ptsCount: 0 });
}

function reconnected(update: unknown): boolean {
  const { UpdateConnectionState } = mtprotoNetwork();

  return update instanceof UpdateConnectionState && update.state === UpdateConnectionState.connected;
}

function unreachableChannel(error: unknown): boolean {
  const said = (error as { errorMessage?: unknown }).errorMessage;

  return said === "CHANNEL_PRIVATE" || said === "CHANNEL_INVALID" || said === "CHANNEL_PUBLIC_GROUP_NA";
}

/** The account's update sequences, kept and caught up. */
export class CatchUp {
  private readonly common: Box;
  private readonly channels = new Map<number, Box>();
  private qts = 0;
  private date = 0;
  private readonly callOffs = new Set<() => void>();
  private sweeping: Promise<void> | null = null;
  private sweepAgain = false;
  private stopped = false;
  private readonly log: (line: string) => void;

  constructor(private readonly deps: CatchUpDeps) {
    const stored = deps.store.commonUpdates();

    this.common = CatchUp.box(null, stored?.pts ?? null);
    this.qts = stored?.qts ?? 0;
    this.date = stored?.date ?? 0;
    this.log = deps.log ?? ((line) => console.log(`resident: ${line}`));
  }

  private static box(chatId: number | null, pts: number | null): Box {
    return { chatId, pts, saved: pts, known: 0, going: new Set(), floor: null, failedRounds: 0, held: [], waiting: false, catching: null, again: false };
  }

  /** Everything caught up now, and again every sweep. */
  start(): void {
    void this.catchUp();
    this.sweep();
  }

  /** Nothing more caught up: every timer called off. */
  stop(): void {
    this.stopped = true;

    for (const callOff of this.callOffs) callOff();

    this.callOffs.clear();
  }

  private later(ms: number, run: () => void): void {
    const callOff = this.deps.clock.after(ms, () => {
      this.callOffs.delete(callOff);

      if (!this.stopped) run();
    });

    this.callOffs.add(callOff);
  }

  private sweep(): void {
    this.later(sweepMs, () => {
      void this.catchUp();
      this.sweep();
    });
  }

  private channel(chatId: number): Box {
    let box = this.channels.get(chatId);

    if (box === undefined) {
      box = CatchUp.box(chatId, this.deps.store.channelUpdates(chatId)?.pts ?? null);
      this.channels.set(chatId, box);
    }

    return box;
  }

  /** One update the account was pushed: taken in its sequence's order, held while the sequence is caught up, and
   * a gap, a reconnect or a sequence run too long caught up. */
  take(update: unknown, entities: Entities): void {
    if (this.stopped) return;

    const { Api } = mtproto();

    if (reconnected(update)) {
      this.later(reconnectWaitMs, () => void this.catchUp());

      return;
    }

    if (update instanceof Api.UpdatesTooLong) {
      void this.catchUpBox(this.common);

      return;
    }

    if (update instanceof Api.UpdateChannelTooLong) {
      const box = this.channel(channelChat(update.channelId));

      box.known = Math.max(box.known, update.pts ?? 0);
      void this.catchUpBox(box);

      return;
    }

    const sequence = sequenceOf(update);

    if (sequence === null) {
      void this.batch(null, null, [{ update: update as Api.TypeUpdate }], entities);

      return;
    }

    const box = sequence.chatId === null ? this.common : this.channel(sequence.chatId);

    box.held.push({ update: update as Api.TypeUpdate, entities, pts: sequence.pts, count: sequence.count });

    if (!box.waiting && box.catching === null) this.drain(box);
  }

  // Whether the held updates follow on from where the sequence stands, with no gap among them.
  private fits(box: Box): boolean {
    let pts = box.pts;

    for (const one of [...box.held].sort((a, b) => a.pts - b.pts)) {
      if (pts !== null && one.pts <= pts) continue;
      if (pts !== null && one.pts - one.count > pts) return false;

      pts = one.pts;
    }

    return true;
  }

  // The held updates taken in order: one the sequence had is passed over, one that follows on is handed on, and at
  // the first gap the rest wait for it to be filled.
  private drain(box: Box): void {
    const held = box.held.splice(0).sort((a, b) => a.pts - b.pts);

    for (const [at, one] of held.entries()) {
      const from = one.pts - one.count;

      if (box.pts !== null && one.pts <= box.pts) continue;

      if (box.pts !== null && from > box.pts) {
        box.held.push(...held.slice(at));
        this.gap(box);

        return;
      }

      box.pts = one.pts;
      void this.batch(box, from, [{ update: one.update, done: this.topOf(box, one.update) }], one.entities);
    }
  }

  // A gap waits a moment for the updates that fill it, as they may come out of order; the sequence is caught up
  // where they did not come.
  private gap(box: Box): void {
    if (box.waiting || box.catching !== null) return;

    box.waiting = true;
    this.later(gapWaitMs, () => {
      box.waiting = false;

      if (this.fits(box)) this.drain(box);
      else void this.catchUpBox(box);
    });
  }

  // What follows once a channel's message went: the highest message number handed over in it set down.
  private topOf(box: Box | null, update: Api.TypeUpdate): (() => void) | undefined {
    const { Api } = mtproto();
    const chatId = box?.chatId ?? null;

    if (chatId === null || !(update instanceof Api.UpdateNewChannelMessage)) return undefined;

    const id = update.message.id;

    return () => this.deps.store.setChannelTop(chatId, id);
  }

  // What the store keeps of a sequence: never past a hand-over not answered or failed.
  private save(box: Box): void {
    // Once stopped the store may be closed; what is kept stays where it stood, below anything still going.
    if (this.stopped || box.pts === null) return;

    const value = Math.min(box.pts, box.floor ?? Infinity, ...[...box.going].map((one) => one.from));

    if (value === box.saved) return;

    box.saved = value;

    if (box.chatId === null) this.deps.store.setCommonUpdates({ pts: value, qts: this.qts, date: this.date });
    else this.deps.store.setChannelPts(box.chatId, value);
  }

  // Updates handed on together, in order, each begun before the next so an album's first message is named first.
  // The sequence's kept place stays below `from` until every one is answered; one that failed brings the sequence
  // back to `from` and catches it up again later.
  private async batch(box: Box | null, from: number | null, items: Item[], entities: Entities): Promise<boolean> {
    const going = { from: from ?? 0 };

    if (box !== null && from !== null) {
      box.going.add(going);
      this.save(box);
    }

    const handed = items.map(async (item) => {
      try {
        await this.deps.hand(item.update, entities);
        item.done?.();

        return true;
      } catch (error) {
        this.log(`an update was not handed over: ${error instanceof Error ? error.message : String(error)}`);

        return false;
      }
    });
    const went = (await Promise.all(handed)).every(Boolean);

    if (box === null || from === null) return went;

    box.going.delete(going);

    if (went) {
      box.failedRounds = 0;
    } else if (box.failedRounds + 1 >= triesBeforePassing) {
      box.failedRounds = 0;
      this.log(`${this.named(box)}: a hand-over failed ${triesBeforePassing} times; it is passed over`);
    } else {
      box.failedRounds += 1;
      box.floor = Math.min(box.floor ?? Infinity, from);
      this.later(retryMs, () => void this.catchUpBox(box));
    }

    this.save(box);

    return went;
  }

  private named(box: Box): string {
    return box.chatId === null ? "the account's updates" : `chat ${box.chatId}'s updates`;
  }

  /** Every sequence caught up: the account's own, and each channel whose dialog says it moved on. A channel never
   * kept starts where its dialog stands. */
  async catchUp(): Promise<void> {
    if (this.sweeping !== null) {
      this.sweepAgain = true;

      return await this.sweeping;
    }

    this.sweeping = (async () => {
      do {
        this.sweepAgain = false;

        const common = this.catchUpBox(this.common);
        let dialogs: ChannelDialog[] = [];

        try {
          dialogs = await this.deps.source.channels();
        } catch (error) {
          this.log(`the channels could not be listed to catch them up: ${error instanceof Error ? error.message : String(error)}`);
        }

        for (const dialog of dialogs) {
          if (this.stopped) break;

          const box = this.channel(dialog.chatId);

          if (box.pts === null) {
            box.pts = dialog.pts;
            this.save(box);
            this.deps.store.setChannelTop(dialog.chatId, dialog.topId);
          } else if (dialog.pts > box.pts) {
            box.known = Math.max(box.known, dialog.pts);
            await this.catchUpBox(box);
          }
        }

        await common;
      } while (this.sweepAgain && !this.stopped);
    })().finally(() => {
      this.sweeping = null;
    });

    await this.sweeping;
  }

  // One sequence caught up, once at a time; one asked for meanwhile runs once more after.
  private catchUpBox(box: Box): Promise<void> {
    if (box.catching !== null) {
      box.again = true;

      return box.catching;
    }

    box.catching = (async () => {
      do {
        box.again = false;

        try {
          if (box.chatId === null) await this.catchCommon(box);
          else await this.catchChannel(box, box.chatId);
        } catch (error) {
          if (box.chatId !== null && unreachableChannel(error)) {
            this.log(`${this.named(box)} are no longer the account's to read; they are let go`);
            this.channels.delete(box.chatId);
            box.held = [];

            return;
          }

          this.log(`${this.named(box)} were not caught up: ${error instanceof Error ? error.message : String(error)}`);
          this.later(retryMs, () => void this.catchUpBox(box));
        }
      } while (box.again && !this.stopped);
    })().finally(() => {
      box.catching = null;

      if (box.held.length > 0) this.drain(box);
    });

    return box.catching;
  }

  // The account's own sequence: its first state set down where none is kept, else every difference since.
  private async catchCommon(box: Box): Promise<void> {
    const { Api } = mtproto();

    if (box.pts === null) {
      const state = await this.deps.source.state();

      box.pts = state.pts;
      this.qts = state.qts;
      this.date = state.date;
      this.save(box);

      return;
    }

    let from = Math.min(box.pts, box.floor ?? Infinity);
    let handed = 0;

    box.floor = null;

    for (;;) {
      const difference = await this.deps.source.difference({ pts: from, qts: this.qts, date: this.date });

      if (difference instanceof Api.updates.DifferenceEmpty) {
        this.date = difference.date;
        this.save(box);
        break;
      }

      if (difference instanceof Api.updates.DifferenceTooLong) {
        this.log(`the account's updates ran too long to catch up; they go on from ${difference.pts}`);
        box.pts = Math.max(box.pts ?? 0, difference.pts);
        this.save(box);
        break;
      }

      const state = difference instanceof Api.updates.Difference ? difference.state : difference.intermediateState;
      const entities = entitiesOf(difference.users, difference.chats);
      const items: Item[] = difference.newMessages.map((message) => ({ update: messageUpdate(message) }));

      for (const other of difference.otherUpdates) {
        // A channel's update, or a channel's sequence run too long, goes into that channel's own sequence.
        if (other instanceof Api.UpdateChannelTooLong || (sequenceOf(other)?.chatId ?? null) !== null) {
          this.take(other, entities);
        } else {
          items.push({ update: other });
        }
      }

      handed += difference.newMessages.length;
      box.pts = Math.max(box.pts ?? 0, state.pts);
      this.qts = state.qts;
      this.date = state.date;
      void this.batch(box, from, items, entities);
      this.save(box);

      if (difference instanceof Api.updates.Difference) break;

      from = state.pts;
    }

    if (handed > 0) this.log(`caught up the account's updates: ${handed} messages`);
  }

  // One channel's sequence: every difference since it was kept, where the service listens to the channel; one it
  // does not listen to only goes on from the newest place heard of.
  private async catchChannel(box: Box, chatId: number): Promise<void> {
    const { Api } = mtproto();
    const newest = (): number => Math.max(box.pts ?? 0, box.known, ...box.held.map((one) => one.pts));

    if (box.pts === null || !(await this.deps.listened(chatId))) {
      const pts = newest();

      box.pts = pts > 0 ? pts : null;
      box.held = [];
      box.floor = null;
      this.save(box);

      return;
    }

    let from = Math.min(box.pts, box.floor ?? Infinity);
    let handed = 0;

    box.floor = null;

    for (;;) {
      const difference = await this.deps.source.channelDifference(chatId, from);

      if (difference instanceof Api.updates.ChannelDifferenceEmpty) {
        box.pts = Math.max(box.pts ?? 0, difference.pts);
        this.save(box);
        break;
      }

      if (difference instanceof Api.updates.ChannelDifferenceTooLong) {
        // Too much was missed to be told as updates: the channel's messages above the highest one handed over are
        // read instead, and the sequence goes on from where the dialog stands.
        const top = this.deps.store.channelUpdates(chatId)?.topId ?? 0;
        const dialog = difference.dialog as Api.Dialog;
        const messages = top > 0 ? await this.deps.source.above(chatId, top) : [];

        if (top === 0) this.log(`chat ${chatId}'s updates ran too long and no message of it was handed over before; they go on`);

        handed += messages.length;
        box.pts = Math.max(box.pts ?? 0, dialog.pts ?? 0);
        void this.batch(box, from, messages.map((message) => {
          const update = messageUpdate(message);

          return { update, done: this.topOf(box, update) };
        }), entitiesOf(difference.users, difference.chats));
        this.save(box);
        break;
      }

      const entities = entitiesOf(difference.users, difference.chats);
      const items: Item[] = difference.newMessages.map((message) => {
        const update = messageUpdate(message);

        return { update, done: this.topOf(box, update) };
      });

      handed += difference.newMessages.length;
      box.pts = Math.max(box.pts ?? 0, difference.pts);
      void this.batch(box, from, [...items, ...difference.otherUpdates.map((update) => ({ update }))], entities);
      this.save(box);

      if (difference.final === true) break;

      from = difference.pts;
    }

    if (handed > 0) this.log(`caught up chat ${chatId}'s updates: ${handed} messages`);
  }
}

/** What catching up asks of Telegram on the account's connection. */
export function telegramSource(client: TelegramClient): UpdateSource {
  const { Api, utils } = mtproto();
  // Each channel's input peer as the dialog list last gave it, so a channel is reached without a lookup.
  const inputs = new Map<number, Api.TypeInputPeer>();
  const remember = (answer: { users: Api.TypeUser[]; chats: Api.TypeChat[] }): void => {
    client._entityCache.add(answer);
  };
  const inputChannel = async (chatId: number): Promise<Api.TypeInputChannel> =>
    utils.getInputChannel(inputs.get(chatId) ?? (await resolveEntity(client, chatId)));

  return {
    state: async () => {
      const state = await client.invoke(new Api.updates.GetState());

      return { pts: state.pts, qts: state.qts, date: state.date };
    },
    difference: async (from) => {
      const answer = await client.invoke(new Api.updates.GetDifference({ pts: from.pts, qts: from.qts, date: from.date }));

      if ("users" in answer) remember(answer);

      return answer;
    },
    channelDifference: async (chatId, pts) => {
      const answer = await client.invoke(
        new Api.updates.GetChannelDifference({
          channel: await inputChannel(chatId),
          filter: new Api.ChannelMessagesFilterEmpty(),
          pts,
          limit: channelPage,
        }),
      );

      if ("users" in answer) remember(answer);

      return answer;
    },
    channels: async () => {
      const found: ChannelDialog[] = [];

      for (const dialog of await client.getDialogs({})) {
        if (!dialog.isChannel || dialog.id === undefined || dialog.dialog.pts === undefined) continue;

        const chatId = Number(dialog.id.toString());

        inputs.set(chatId, dialog.inputEntity);
        found.push({ chatId, pts: dialog.dialog.pts, topId: dialog.dialog.topMessage });
      }

      return found;
    },
    above: async (chatId, topId) => {
      const entity = await resolveEntity(client, chatId);
      const messages: Api.TypeMessage[] = [];

      for await (const message of client.iterMessages(entity, { minId: topId, reverse: true })) messages.push(message);

      return messages;
    },
  };
}
