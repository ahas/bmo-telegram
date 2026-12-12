# The Telegram provider's fixed API

This service is a chat provider, so its public API is the chat protocol's provider routes, fixed by bmo-chat. The service serves them through bmo-chat's provider server
and answers them itself; it adds no public route of its own. `docs/openapi.json` is the same contract in machine
form, exactly as bmo-chat-plugin generates it from the published types, and the routes below are that document's.

The Rust crate this service builds on, `bmo-chat`, and the receiving side's client, `bmo-chat-client`, are the
protocol's published pair. This repository writes no client of its own for another unit: the receiver is reached
through `bmo-chat`'s link, and no hand-written call module of an upstream route stands here.

The seam between the service and the person's program, and the service's own `/status`, `/history` and
`/messages`, are not public: the person's program is this repository's own, reached only through the node service's
runs (`docs/boundary-api.md`, 「The seam over runs」, 「This repository's own routes」).

## The provider

| Method | Path | Answer |
|---|---|---|
| `GET` | `/declaration` | the provider's declaration: its key, label, modes, capabilities, dialect, numbering and speakers |
| `GET` | `/health` | `ready`, `reason` and the service's `version` |

## Rooms

| Method | Path | Answer |
|---|---|---|
| `GET` | `/rooms` | a page of rooms, each once, in ascending order of `id`, walked by `after` (a room) and `limit`, each as `GET /rooms/{roomId}` shapes a room: with a person's account and its messenger account named, every chat of that account and the bot's rooms among them; with none, the bot's own rooms alone; refused `unsupported-capability` while `roomList` is not declared |
| `GET` | `/rooms/{roomId}` | what the provider knows of the room: `id`, `owns`, `identity` (null in a room the bot is not in that the receiver does not read), `privateTo` (null in a room the bot is not in that the receiver reads), `title` and `modes` (in a room the bot is not in, `human-reader` and `human-avatar` where the receiver reads it through an account and `human-reader` alone where it does not, which takes only the person's own words; the declaration's active voices in a room of the bot's, `human-avatar` among them while a person's account is connected); 404 `not-found` where it knows nothing of it |
| `GET` | `/people/{personId}/private-room` | `roomId`, the person's one-to-one with the bot, numbered by the person, once the person has written to the bot privately, whoever the person is; null otherwise |
| `GET` | `/rooms/{roomId}/members` | `members`, everyone an account that read the room lists in it and whoever the bot account can tell is still in it, each once, `person` their Telegram number (the sender number their messages carry), `name` and `statusMessage` (always null) (`docs/telegram.md`, 「The members of a room」); 404 `not-found` with each account's reason where neither is in the room or neither could read its members |
| `POST` | `/rooms` | 201, the room a conversation came to, started in the account the call's messenger account names: a one-to-one with `contactId`, read-only unless the bot is in it, or a group of `contactIds` under `title`; 400 `bad-request` for neither shape, 404 `not-found` for a number that is not a contact, `platform` for what Telegram refuses; refused `unsupported-capability` while `startChat` or `startGroup` is not declared |

## Contacts

| Method | Path | Answer |
|---|---|---|
| `GET` | `/contacts` | a page of the contacts of the account the call's messenger account names, in ascending order of `id`, walked by `after` and `limit`, each `id`, `name`, `kind` (`person` or `bot`) and `roomId`, the one-to-one the account has with it or null; none where the call names no messenger account; refused `unsupported-capability` while `contactList` is not declared |
| `GET` | `/attached-person` | `personId`, the number the account the call's messenger account names stands under on Telegram, its own number, as its resident or its sign-in last told it; null where neither has |

## Sends

| Method | Path | Answer |
|---|---|---|
| `POST` | `/sends` | 201, the send's `messageId` and its `missed` pictures |

A send is one `kind` and its `fields`, with an optional `mode`, `speaker`, `tag`, `prefix`,
`replyToMessageId` and `accountId`. A refused send is a non-2xx answer in the error shape.

A send, a start or a listing of contacts that carries a person's messenger account (`messengerAccount`, bmo-chat's
`docs/contract.md`, "The account a call is for") acts in that person's account, on the node it names, and in no
other (`docs/people.md`); a send in a person's voice or the avatar's that carries none is refused, and a start that
carries none is refused.

## Files

| Method | Path | Answer |
|---|---|---|
| `GET` | `/rooms/{roomId}/messages/{messageId}/files` | a page of the message files a message carried, fetched again through an account that read the room, each with `id`, `name`, `mime`, `bytes` and its `kind` where known; the query takes an optional `sentAt` |

## The dialect

| Method | Path | Answer |
|---|---|---|
| `POST` | `/dialect/readings` | the `telegram-html` dialect's reading of markdown: `markup`, `plain`, `formatted`, `parts` and `fold` |
| `POST` | `/dialect/checks` | the dialect's `fault` in markup it built, and its `visible` reading |

## Profile pictures

| Method | Path | Answer |
|---|---|---|
| `GET` | `/avatars` | a page of the pictures kept, each `kind`, `id` and `takenAt`, oldest taken first, walked by `after` and `limit` |
| `GET` | `/rooms/{roomId}/avatar` | a room's kept picture, as its bytes, typed by `Content-Type`; 404 `not-found` where none is kept |
| `GET` | `/people/{personId}/avatar` | a person's kept picture, as its bytes; 404 `not-found` where none is kept |

## The wire

- **Keys** are camelCase. **Times** are integers of epoch milliseconds. **Rooms, people and messages** are signed
  64-bit integers. A message file's id is an opaque string, the same each time the same file crosses and never
  shared by two files of one message.
- **A list is a page**, `{"items": [...], "more": boolean}`. The room list is walked by `after` (a room) and
  `limit`, the avatar list by `after` (a time) and `limit`; a page never ends between two pictures taken at the
  same moment. A message's files are one page.
- **A failure is a non-2xx status** whose body is `{"code": ..., "error": ...}`. A refusal is answered by status
  too; no 2xx carries a refusal. The codes are the protocol's: `bad-request`, `unauthorized`, `no-route`,
  `not-found`, `conflict`, `gone`, `failed`, `not-ready`, `unavailable`, `unsupported-capability`,
  `no-picture-sent`, `speaker-not-allowed`, `speaker-unnumbered`, `read-only`,
  `account-unavailable`, `unchangeable` and `platform`.
- **A profile picture** is the one answer that is not JSON: its bytes, typed by `Content-Type`. Where none is
  kept, the answer is 404 `not-found`.
- **Auth.** Every route takes `Authorization: Bearer <token>` with the service's token, or with the key of a unit
  the account service allows (`docs/boundary-api.md`, 「Who may call」), and answers 401 without either.
- **No caller is named** in a route, a body or a section. Sends and fetches answer every admitted caller the same
  way.
- **Retrying.** A caller offers a request again only when the connection was refused. A request that reached the
  service is never made twice; a caller answered `not-ready` decides itself whether to ask again after
  `Retry-After`.

The full bodies, limits and refusal sentences are bmo-chat's `docs/protocol.md` and `docs/contract.md`; this
document states what is this service's, and defers to them where the protocol speaks.
