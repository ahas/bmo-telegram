// Who a chat, a peer and a sender are: the account's view of a room's number, the peer behind it, and the name a
// line's sender goes by.

import { mtproto } from "./mtproto";

import type { Api, TelegramClient } from "telegram";
import type { Entity } from "telegram/define";

// Who is asked about a room: the account sees the account's chat with the provider's bot from its own side,
// as the chat with the bot, which the service numbers by the account's own number; every other room is its own
// peer. `me` is the account's own number, read from Telegram as it connects.
export interface Peers {
  me: number;
  botId: number | null;
}

export function peerOf(chatId: number, peers: Peers): number {
  return chatId === peers.me && peers.botId !== null ? peers.botId : chatId;
}

// A peer the account cannot name even after loading its dialogs. The MTProto library reads a missing
// peer as no peer at all, and a history asked of no peer is a search over every chat the account is in,
// so an unresolved peer is an error and never an empty answer.
export class PeerUnresolved extends Error {
  constructor(peer: number) {
    super(`the account cannot resolve peer ${peer}`);
  }
}

// A peer the account has not met in this session cannot be resolved from its number alone; loading the
// dialog list once fills the cache with everyone the account talks to, the bot included.
export async function resolveEntity(client: TelegramClient, peer: number): Promise<Entity> {
  let entity: Entity | undefined;

  try {
    entity = await client.getEntity(peer);
  } catch {
    entity = undefined;
  }

  if (entity === undefined || entity === null) {
    await client.getDialogs({ limit: 200 });
    entity = await client.getEntity(peer);
  }

  if (entity === undefined || entity === null) {
    throw new PeerUnresolved(peer);
  }

  return entity;
}

/** The channel's number as the account numbers chats: `-100` before the channel's own. */
export function channelChat(channelId: unknown): number {
  const { Api, utils } = mtproto();

  return Number(utils.getPeerId(new Api.PeerChannel({ channelId: channelId as never })));
}

/** A room's number as the bot account knows it, from the peer the account names it by. */
export function chatIdOfPeer(peer: { className: string; channelId?: unknown; chatId?: unknown; userId?: unknown }): number | null {
  switch (peer.className) {
    case "PeerChannel":
      return channelChat(peer.channelId);
    case "PeerChat":
      return -Number(String(peer.chatId));
    case "PeerUser":
      return Number(String(peer.userId));
    default:
      return null;
  }
}

export function senderNameOf(sender: unknown, fallback: string): string {
  if (sender instanceof mtproto().Api.User) {
    return sender.firstName ?? sender.username ?? fallback;
  }

  if (sender instanceof mtproto().Api.Chat || sender instanceof mtproto().Api.Channel) {
    return sender.title;
  }

  return fallback;
}

// The number of the one who said a line: the account's own number for its own lines, and the sender's own number
// for anyone else's.
export function senderIdOf(message: Api.Message, peers: Peers): number | null {
  if (message.out === true) {
    return peers.me;
  }

  return message.senderId === undefined || message.senderId === null ? null : Number(message.senderId.toString());
}

/** The name a line's sender goes by, looked up once and remembered in `names`; "unknown" for a line of nobody's. */
export async function rememberedName(names: Map<number, string>, senderId: number | null, message: Pick<Api.Message, "getSender">): Promise<string> {
  if (senderId === null) return "unknown";

  let name = names.get(senderId);

  if (name === undefined) {
    try {
      name = senderNameOf(await message.getSender(), String(senderId));
    } catch {
      name = String(senderId);
    }

    names.set(senderId, name);
  }

  return name;
}
