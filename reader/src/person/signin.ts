// Signing a person's account in on their node (docs/people.md, 「Signing a person in」): the first call with no
// session asks Telegram to send a login code and keeps what the code is checked against; a later call signs in
// with the code the person typed, and the two-step password where Telegram asks for one. A code or a password
// already tried is never tried again, so a secret that still holds an old one asks Telegram nothing.

/** What the person's secret holds, each field absent where they gave none. */
export interface SignIn {
  phone?: string;
  code?: string;
  password?: string;
}

/** A sign-in on its way, kept in the program's folder between runs. */
export interface Pending {
  phone: string;
  phoneCodeHash: string;
  // When Telegram was asked for the code, in epoch milliseconds.
  askedAt: number;
  // The code the secret held when the code was asked for, or the last one Telegram called wrong.
  spentCode: string;
  // Whether Telegram took the code and waits on the two-step password.
  awaitingPassword: boolean;
  // The last password Telegram called wrong.
  spentPassword: string;
}

/** The account's side of a sign-in, as the connected client answers it. */
export interface SignInAccount {
  authorized(): Promise<boolean>;
  sendCode(phone: string): Promise<string>;
  signIn(phone: string, phoneCodeHash: string, code: string): Promise<void>;
  checkPassword(password: string): Promise<void>;
}

/** Where the sign-in on its way is kept. */
export interface PendingStore {
  read(): Pending | null;
  keep(pending: Pending | null): void;
}

/** Why the account is not signed in, as the service refuses the call. */
export type NotSignedIn =
  | { code: "sign-in-missing"; field: string }
  | { code: "code-sent" }
  | { code: "code-wrong" }
  | { code: "password-needed" }
  | { code: "password-wrong" };

// How long a code asked for is waited on before a call asks Telegram for another: a day, so calls made for a person
// who has not typed the code yet never send them code after code, which Telegram also answers with a flood wait.
const codeLivesMs = 24 * 60 * 60_000;

/** The name Telegram gave an error, such as `PHONE_CODE_INVALID`, or its message. */
export function errorName(error: unknown): string {
  if (typeof error === "object" && error !== null && "errorMessage" in error) {
    return String((error as { errorMessage: unknown }).errorMessage);
  }

  return error instanceof Error ? error.message : String(error);
}

// The two-step password tried where it is one not tried before.
async function withPassword(
  account: SignInAccount,
  store: PendingStore,
  pending: Pending,
  password: string,
): Promise<NotSignedIn | null> {
  if (password === "" || password === pending.spentPassword) {
    store.keep({ ...pending, awaitingPassword: true });

    return { code: password === "" ? "password-needed" : "password-wrong" };
  }

  try {
    await account.checkPassword(password);
  } catch (error) {
    if (errorName(error) !== "PASSWORD_HASH_INVALID") throw error;

    store.keep({ ...pending, awaitingPassword: true, spentPassword: password });

    return { code: "password-wrong" };
  }

  store.keep(null);

  return null;
}

// Telegram asked for a code to the phone, the code the secret holds now noted as spent.
async function askCode(account: SignInAccount, store: PendingStore, phone: string, code: string, now: number): Promise<NotSignedIn> {
  const phoneCodeHash = await account.sendCode(phone);

  store.keep({ phone, phoneCodeHash, askedAt: now, spentCode: code, awaitingPassword: false, spentPassword: "" });

  return { code: "code-sent" };
}

/** The account signed in with what the secret holds, or why it is not: null once it is. */
export async function signedIn(
  account: SignInAccount,
  store: PendingStore,
  given: SignIn,
  now: number = Date.now(),
): Promise<NotSignedIn | null> {
  if (await account.authorized()) return null;

  const phone = given.phone?.trim() ?? "";
  const code = given.code?.trim() ?? "";
  const password = given.password ?? "";

  if (phone === "") return { code: "sign-in-missing", field: "phone" };

  const pending = store.read();

  if (pending === null || pending.phone !== phone) return askCode(account, store, phone, code, now);

  if (pending.awaitingPassword) return withPassword(account, store, pending, password);

  if (code === "" || code === pending.spentCode) {
    return now - pending.askedAt < codeLivesMs ? { code: "code-sent" } : askCode(account, store, phone, code, now);
  }

  try {
    await account.signIn(phone, pending.phoneCodeHash, code);
  } catch (error) {
    switch (errorName(error)) {
      case "SESSION_PASSWORD_NEEDED":
        return withPassword(account, store, { ...pending, spentCode: code }, password);
      case "PHONE_CODE_INVALID":
        store.keep({ ...pending, spentCode: code });

        return { code: "code-wrong" };
      case "PHONE_CODE_EXPIRED":
        return askCode(account, store, phone, code, now);
      default:
        throw error;
    }
  }

  store.keep(null);

  return null;
}
