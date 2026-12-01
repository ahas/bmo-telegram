# A person's own account

Every person reads and speaks on Telegram in their own account, connected from their own node. The deployment's
own account, the platform administrator's, is the reader's (`docs/reader.md`), which stands on the machine the
service runs on, his own node. Every other person's account is reached through the node their messenger account
names, by a program the service carries there for each call. This document states that road; the routes and the
configuration it stands on are `docs/boundary-api.md`.

## Which calls take it

- **The provider attaches people's accounts** (bmo-chat's `docs/contract.md`, "The account a call is for"). A call
  that carries a person's messenger account, `messengerAccount`, acts in that person's account and in no other:
  a send in their voice, a listing of their contacts, and a one-to-one or a group started for them. A call that
  carries none is the deployment's own account's, as every call was before a person set one.
- **A person's Telegram account is read through a node of theirs alone.** The provider declares `accountWays`
  `node`, so a person's messenger account names the node it connects from. A call that hands `own` instead is
  refused `platform`, saying that Telegram reads a person's account through their node, and nothing is tried.
- **A node is never stood in for.** Every call runs on the node the messenger account names, never on another
  node of the person's and never in the deployment's own account. A send or a start that cannot run there, for
  whatever reason, the road not configured, the node service refusing or the node out of reach among them, is
  refused `platform` saying why; a listing of contacts fails saying why (bmo-chat's `docs/contract.md`, "The account
  a call is for").
- **What a person's account does:** a send of words (`text`), in the person's own voice or the avatar's behind
  its prefix, with the reply it names where the room numbers its messages for that account alone; their contacts
  listed; a one-to-one with a contact started; a group with contacts made. Every other send verb is refused
  `platform` with the policy's `person_verb`. Reading a person's chats as they come is not done: the protocol
  carries a person's messenger account only on these calls.

## The program on the node

- **One program, carried by the service.** The person's side is a program of this repository's, `person` under
  `reader/`, built as one executable for each system a node runs, Windows and Linux on x64, and kept in the
  release's `person/`. It holds the MTProto client the reader holds, and reads nothing but its own folder, the
  values a run hands it and Telegram.
- **Where it stands:** a folder of its own in the node's user profile, `bmo-telegram` under the local application
  data on Windows and under `~/.local/share` on Linux, one folder for each account the node runs calls for. Its
  executable is laid there through the node service's file transfer where the node does not hold the one the
  service carries, told by its SHA-256, so a new release is carried on its first call.
- **Each call is one run** of the program through the node service's run route, for the person's account. The
  run hands it the act and the sign-in in its environment, each as JSON; it connects, does the act, keeps
  its session, disconnects, and ends with one line of JSON on its output, which it also writes to `answer.json`
  in its folder. An answer the node service cut short is read back from that file by a download.
- **One run at a time for an account,** since a Telegram session must not be used by two processes at once: the
  service holds a lock for each account while its run goes.
- **The app registration it connects through is the deployment's,** `BMO_TG_API_ID` and `BMO_TG_API_HASH`,
  handed to each run and kept nowhere on the node. A registration names the app, never the account, and every
  person's account signs in to it as to any Telegram app, so no person registers an app of their own and the
  provider declares no `registration`.
- **A flood wait is not slept through.** Where Telegram asks a run to wait longer than five seconds, the run ends
  saying how long, and the call is refused with the policy's `flood`.
- **A peer is named from what the session knows.** A send names its chat from the session's own knowledge, and
  only where it does not know the peer yet reads the contacts, for a person, or the dialogs, for a chat; a listing
  of contacts reads the dialogs once, to tell which contacts the account already has a chat with.
- **A node's folder is the person's own as the node is.** The node service runs a call only on a node whose
  owners hold the account. On a node several accounts own together, agency's 「Several accounts on one node」
  says every owner's programs read every other's files there, the session among them; the person chose that node
  for their account, and their own session is no login lent to them, so the call runs there all the same.
- **Telegram's test servers** stand in for Telegram's own where a run is handed `TG_TEST_DC`, the data centre's
  number and address as JSON, so the program can be tried with test accounts; the service never hands it.

## Signing a person in

- **A person's account signs in once, with the code Telegram sends to their app.** The provider declares `signIn`
  (bmo-chat's `docs/contract.md`): the secret `telegram-sign-in` in the person's own secret space, with the fields
  `phone`, their number with its country code, `code`, the login code, and `password`, the account's two-step
  password where it has one. The console asks them on the person's messenger account and keeps them there; the
  service reads the secret for each call from `users/<account>/telegram-sign-in` under the secret store's folder
  `BMO_TELEGRAM_PEOPLE_SECRETS` names, and hands it to the run, never writing, logging or answering a value. A
  person who keeps none is handed none; a secret that stands but does not read stops the call saying so. The
  console writes the secret a field at a time, so the code is typed alone once it comes (the web unit's
  `docs/web.md`, 「Settings」, the messengers section).
- **The first call with no session on the node asks Telegram for a code.** The run asks Telegram to send a login
  code to the phone number, keeps what the code is to be checked against in its folder, notes the code the secret
  holds then as spent, and the call is refused `platform` with the policy's `code_sent`: the person types the
  code Telegram sent into the code field of their messenger account, the one step a person does.
- **A code is asked for once a day at most.** Telegram lets a number try to sign in only a few times a day before
  it answers with a flood wait until the next, so calls made while the code is not typed yet answer `code_sent`
  again without asking Telegram, and a new code is asked for only a day after the last, or once Telegram calls the
  one typed expired, or the phone number changes.
- **The next call signs in with the code,** and the two-step password where Telegram asks for one, keeps the
  session in the node's folder and does what it was called for. A code already tried, the one noted as spent, is
  not tried again; a code Telegram calls wrong is noted as spent and refused `code_wrong`; one Telegram calls
  expired asks for a new code as the first call did. An account that asks for a two-step password the secret
  does not hold is refused `password_needed`, and one Telegram calls wrong `password_wrong`.
- **A secret that names no phone number** is refused `sign_in_missing`, naming the field, and nothing is asked of
  Telegram.
- **The session stays on the node** and nowhere else: a session Telegram no longer authorizes is dropped there,
  and the next call asks for a code again.

## Numbers

- **Groups, supergroups and channels keep Telegram's numbers.** They are one chat for everyone in them, so a
  group a person's account is in is the same room as the deployment's account's or the bot's in it.
- **A person's one-to-one is a room of its own.** Telegram numbers a private chat by the other person, the same
  number in every account, so each person's one-to-one with someone is given a room numbered in a band Telegram
  numbers no chat in, below the supervisors' bots' one-to-ones, kept in the provider's data folder as
  `person-rooms.jsonl`, one record a room, so a restart gives it the room it had. The record names the account,
  the chat as that account numbers it and the title.
- **A person's room answers as theirs:** `GET /rooms/{roomId}` answers such a one-to-one as a one-to-one of
  `privateTo` the account's contact, read-only and `human-reader` alone, as any room of the deployment's account
  the bot is not in is. A send into it with a messenger account goes to the chat it records, and only for the
  account that holds it; any other send into it is refused `platform` with the policy's `read_only`.
- **A group a person started is kept too,** under Telegram's own number for it and in the same file, so the room
  answers afterwards as a read-only group where neither the bot nor the deployment's account knows it. It is one
  chat for everyone in it: a send into it carrying a person's messenger account goes from that person's account,
  and the bot's and the deployment's account's sends go as they go in any group.
- **Message numbers:** a send into a person's one-to-one or a supergroup answers the number Telegram gave the
  message, which no other account's numbers meet there; a send into a basic group answers none, since there the
  person's account numbers its messages apart from every other account in the group, and a reply named there is
  refused with the policy's `unreachable`.
- **A contact's room** is the person's one-to-one with it, given a room the first time it is listed where the
  person's account already has a chat with it, else null; a one-to-one started is given its room then.
