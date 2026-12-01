// What a person's program does in their account once it is signed in (docs/people.md, 「Which calls take it」):
// their contacts listed, a one-to-one or a group started, and words said in a room. Every number crosses as the
// person's account gives it; the service numbers the rooms.

import { contactUsers, entryOf, makeGroup, nameOf } from "../contacts";

import type { TelegramClient } from "telegram";

/** What a run is asked to do. */
export type PersonAct =
  | { act: "contacts" }
  | { act: "start"; contactId: number }
  | { act: "start"; title: string; contactIds: number[] }
  | { act: "say"; chatId: number; text: string; markup: string | null; silent: boolean; replyTo: number | null };

/** One contact as a run answers it: whether the account already has a chat with it among the rest. */
export interface PersonContact {
  id: number;
  name: string;
  bot: boolean;
  chat: boolean;
}

/** What an act came to, the answer the run ends with. */
export type ActAnswer =
  | { ok: true; contacts: PersonContact[] }
  | { ok: true; started: { chatId: number; title: string | null } }
  | { ok: true; sent: { id: number | null; text: string } }
  | { ok: false; code: "no-contact"; contactId: number }
  | { ok: false; code: "unreachable" }
  | { ok: false; code: "refused"; why: string };

/** The account's side of the acts, as the connected client answers it. */
export interface PersonAccount {
  contacts(): Promise<{ id: number; name: string; bot: boolean }[]>;
  // The users the account has a one-to-one with, among its chats.
  chats(): Promise<Set<number>>;
  makeGroup(title: string, contactIds: number[]): Promise<{ chatId: number; title: string | null }>;
  // Whether the account holds message `messageId` in the chat.
  holds(chatId: number, messageId: number): Promise<boolean>;
  say(chatId: number, message: string, html: boolean, silent: boolean, replyTo: number | null): Promise<{ id: number | null; text: string }>;
}

/** The act done on the account. */
export async function performed(account: PersonAccount, asked: PersonAct): Promise<ActAnswer> {
  switch (asked.act) {
    case "contacts": {
      const chats = await account.chats();
      const contacts = (await account.contacts()).map((contact) => ({ ...contact, chat: chats.has(contact.id) }));

      return { ok: true, contacts };
    }
    case "start": {
      const contacts = await account.contacts();
      const named = "contactId" in asked ? [asked.contactId] : asked.contactIds;
      const missing = named.find((id) => !contacts.some((contact) => contact.id === id));

      if (missing !== undefined) return { ok: false, code: "no-contact", contactId: missing };

      if ("contactId" in asked) {
        const contact = contacts.find((one) => one.id === asked.contactId);

        return { ok: true, started: { chatId: asked.contactId, title: contact?.name ?? null } };
      }

      try {
        return { ok: true, started: await account.makeGroup(asked.title, asked.contactIds) };
      } catch (error) {
        return { ok: false, code: "refused", why: error instanceof Error ? error.message : String(error) };
      }
    }
    case "say": {
      if (asked.replyTo !== null && !(await account.holds(asked.chatId, asked.replyTo))) {
        return { ok: false, code: "unreachable" };
      }

      // The markup where there is one, and the plain words where the account refuses it.
      try {
        const sent = await account.say(asked.chatId, asked.markup ?? asked.text, asked.markup !== null, asked.silent, asked.replyTo);

        return { ok: true, sent };
      } catch (error) {
        if (asked.markup === null) throw error;

        return { ok: true, sent: await account.say(asked.chatId, asked.text, false, asked.silent, asked.replyTo) };
      }
    }
  }
}

/** The connected client as the acts use it. A peer is named from what the session already knows; a user it does not
 * know yet is found among the contacts, and a chat among the dialogs, only then. */
export function clientAccount(client: TelegramClient): PersonAccount {
  const peerOf = async (chatId: number) => {
    try {
      return await client.getInputEntity(chatId);
    } catch {
      if (chatId > 0) await contactUsers(client);
      else await client.getDialogs({});

      return client.getInputEntity(chatId);
    }
  };

  return {
    contacts: async () =>
      (await contactUsers(client))
        .map(entryOf)
        .filter((entry) => !entry.self && !entry.deleted)
        .map((entry) => ({ id: entry.id, name: nameOf(entry), bot: entry.bot })),
    chats: async () => {
      const dialogs = await client.getDialogs({});

      return new Set(dialogs.filter((dialog) => dialog.isUser).map((dialog) => Number(dialog.id?.toString())));
    },
    makeGroup: (title, contactIds) => makeGroup(client, title, contactIds),
    holds: async (chatId, messageId) => {
      const [line] = await client.getMessages(await peerOf(chatId), { ids: [messageId] });

      return line !== undefined && line.id === messageId;
    },
    say: async (chatId, message, html, silent, replyTo) => {
      const sent = await client.sendMessage(await peerOf(chatId), { message, parseMode: html ? "html" : false, silent, replyTo: replyTo ?? undefined });

      return { id: sent.id ?? null, text: sent.message ?? "" };
    },
  };
}
