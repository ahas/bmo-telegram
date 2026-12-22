// The account's connection as catching up asks it (docs/reader.md, 「Catching up」).

import { channelPage } from "./catchup";
import { mtproto } from "./mtproto";
import { resolveEntity } from "./peers";

import type { Api, TelegramClient } from "telegram";
import type { ChannelDialog, UpdateSource } from "./catchup";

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
