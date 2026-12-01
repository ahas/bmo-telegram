import { describe, expect, test } from "bun:test";

import { performed } from "../src/person/acts";
import { signedIn } from "../src/person/signin";

import type { PersonAccount } from "../src/person/acts";
import type { Pending, PendingStore, SignInAccount } from "../src/person/signin";

// The person's program on their node: a sign-in that asks Telegram for a code once, signs in with a code not
// tried before and the two-step password where Telegram asks for one, and the acts it does once signed in.

function rpc(errorMessage: string): Error {
  return Object.assign(new Error(errorMessage), { errorMessage });
}

// An account and a store held in memory, keeping what Telegram was asked.
function account(options: { authorized?: boolean; signIn?: string[]; password?: string[] } = {}) {
  const asked: string[] = [];
  let kept: Pending | null = null;
  const signIns = [...(options.signIn ?? [])];
  const passwords = [...(options.password ?? [])];
  const telegram: SignInAccount = {
    authorized: async () => options.authorized ?? false,
    sendCode: async (phone) => {
      asked.push(`code ${phone}`);

      return `hash-${asked.length}`;
    },
    signIn: async (_phone, hash, code) => {
      asked.push(`sign in ${hash} ${code}`);
      const failure = signIns.shift();

      if (failure !== undefined) throw rpc(failure);
    },
    checkPassword: async (password) => {
      asked.push(`password ${password}`);
      const failure = passwords.shift();

      if (failure !== undefined) throw rpc(failure);
    },
  };
  const store: PendingStore = { read: () => kept, keep: (pending) => (kept = pending) };

  return { telegram, store, asked, kept: () => kept };
}

describe("signing a person in", () => {
  test("an account with a session asks Telegram nothing", async () => {
    const held = account({ authorized: true });

    expect(await signedIn(held.telegram, held.store, {})).toBeNull();
    expect(held.asked).toEqual([]);
  });

  test("no phone asks for the field and nothing of Telegram", async () => {
    const held = account();

    expect(await signedIn(held.telegram, held.store, { code: "1" })).toEqual({ code: "sign-in-missing", field: "phone" });
    expect(held.asked).toEqual([]);
  });

  test("the first call asks for a code once, and the stale code the secret holds is never tried", async () => {
    const held = account();
    const given = { phone: "+100", code: "old" };

    expect(await signedIn(held.telegram, held.store, given, 0)).toEqual({ code: "code-sent" });
    expect(await signedIn(held.telegram, held.store, given, 1_000)).toEqual({ code: "code-sent" });
    expect(held.asked).toEqual(["code +100"]);
  });

  test("a code left untyped for a day is asked for again, and not before", async () => {
    const held = account();

    await signedIn(held.telegram, held.store, { phone: "+100" }, 0);
    await signedIn(held.telegram, held.store, { phone: "+100" }, 23 * 60 * 60_000);
    await signedIn(held.telegram, held.store, { phone: "+100" }, 25 * 60 * 60_000);

    expect(held.asked).toEqual(["code +100", "code +100"]);
  });

  test("a fresh code signs in and lets the pending sign-in go", async () => {
    const held = account();

    await signedIn(held.telegram, held.store, { phone: "+100" }, 0);

    expect(await signedIn(held.telegram, held.store, { phone: "+100", code: "12345" }, 1)).toBeNull();
    expect(held.asked).toEqual(["code +100", "sign in hash-1 12345"]);
    expect(held.kept()).toBeNull();
  });

  test("a wrong code is noted spent and not tried again", async () => {
    const held = account({ signIn: ["PHONE_CODE_INVALID"] });

    await signedIn(held.telegram, held.store, { phone: "+100" }, 0);

    expect(await signedIn(held.telegram, held.store, { phone: "+100", code: "1" }, 1)).toEqual({ code: "code-wrong" });
    expect(await signedIn(held.telegram, held.store, { phone: "+100", code: "1" }, 2)).toEqual({ code: "code-sent" });
    expect(held.asked).toEqual(["code +100", "sign in hash-1 1"]);
  });

  test("an expired code asks for a new one", async () => {
    const held = account({ signIn: ["PHONE_CODE_EXPIRED"] });

    await signedIn(held.telegram, held.store, { phone: "+100" }, 0);

    expect(await signedIn(held.telegram, held.store, { phone: "+100", code: "1" }, 1)).toEqual({ code: "code-sent" });
    expect(held.asked).toEqual(["code +100", "sign in hash-1 1", "code +100"]);
  });

  test("a two-step password is asked for, a wrong one not tried twice, and a right one signs in", async () => {
    const held = account({ signIn: ["SESSION_PASSWORD_NEEDED"], password: ["PASSWORD_HASH_INVALID"] });

    await signedIn(held.telegram, held.store, { phone: "+100" }, 0);

    expect(await signedIn(held.telegram, held.store, { phone: "+100", code: "1" }, 1)).toEqual({ code: "password-needed" });
    expect(await signedIn(held.telegram, held.store, { phone: "+100", code: "1", password: "no" }, 2)).toEqual({ code: "password-wrong" });
    expect(await signedIn(held.telegram, held.store, { phone: "+100", code: "1", password: "no" }, 3)).toEqual({ code: "password-wrong" });
    expect(await signedIn(held.telegram, held.store, { phone: "+100", code: "1", password: "yes" }, 4)).toBeNull();
    expect(held.asked).toEqual(["code +100", "sign in hash-1 1", "password no", "password yes"]);
  });
});

// An account whose contacts are two people, one of them with a chat, keeping each message said.
function person(refuseMarkup = false) {
  const said: unknown[] = [];
  const telegram: PersonAccount = {
    contacts: async () => [
      { id: 501, name: "Ann", bot: false },
      { id: 502, name: "Bo", bot: true },
    ],
    chats: async () => new Set([501]),
    makeGroup: async (title) => ({ chatId: -77, title }),
    holds: async (_chatId, messageId) => messageId === 9,
    say: async (chatId, message, html, silent, replyTo) => {
      if (html && refuseMarkup) throw new Error("can't parse entities");
      said.push({ chatId, message, html, silent, replyTo });

      return { id: 10, text: message };
    },
  };

  return { telegram, said };
}

describe("a person's acts", () => {
  test("the contacts say which the account has a chat with", async () => {
    expect(await performed(person().telegram, { act: "contacts" })).toEqual({
      ok: true,
      contacts: [
        { id: 501, name: "Ann", bot: false, chat: true },
        { id: 502, name: "Bo", bot: true, chat: false },
      ],
    });
  });

  test("a one-to-one comes to the contact's chat, and a group to the one made, only of contacts", async () => {
    const { telegram } = person();

    expect(await performed(telegram, { act: "start", contactId: 501 })).toEqual({ ok: true, started: { chatId: 501, title: "Ann" } });
    expect(await performed(telegram, { act: "start", title: "Team", contactIds: [501, 502] })).toEqual({
      ok: true,
      started: { chatId: -77, title: "Team" },
    });
    expect(await performed(telegram, { act: "start", title: "Team", contactIds: [501, 9] })).toEqual({ ok: false, code: "no-contact", contactId: 9 });
  });

  test("words go in their markup, plain where it is refused, and a reply to no line held is refused", async () => {
    const plain = person(true);
    const say = { act: "say" as const, chatId: 501, text: "hi", markup: "<b>hi</b>", silent: false, replyTo: 9 };

    expect(await performed(plain.telegram, say)).toEqual({ ok: true, sent: { id: 10, text: "hi" } });
    expect(plain.said).toEqual([{ chatId: 501, message: "hi", html: false, silent: false, replyTo: 9 }]);
    expect(await performed(plain.telegram, { ...say, replyTo: 8 })).toEqual({ ok: false, code: "unreachable" });
  });
});
