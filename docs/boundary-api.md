# The Telegram provider's boundary

This document is the boundary of `bmo-telegram`: every route it serves, every call it makes on another unit,
the seam between the service and the people's accounts it reads, and the configuration it reads. A unit reaches
this provider only across it, and the provider reaches another unit only by the calls below.

The provider is two programs of one repository:

- **the service**, the Rust package at the root. It is the chat provider bmo-chat's contract describes: it
  holds the bot accounts' connections to the Telegram Bot API, declares the provider, performs the send verbs,
  runs the dialect and hands what its rooms say to the receiver. It is the only process another unit talks to.
- **the person's program**, built from the bun package in `reader/`, which runs on a person's node for each
  account the receiver asks the provider to read: one run of it does one act, and the same executable run as the
  resident holds the account over MTProto for as long as it is read (`docs/people.md`, `docs/reader.md`). The
  service reaches it only through the node service's runs and file transfer.

```mermaid
flowchart LR
  Rx[the receiver] -->|provider routes| S[service]
  S -->|messages, gathered files, room questions, accounts| Rx
  S -->|Bot API| TG[Telegram]
  S -->|runs and file transfer| N[node service]
  S -->|supervisors' accounts| A[agency]
  N -->|hub| P[the program on a person's node]
  P -->|loopback| R[the resident]
  R -->|MTProto| TG
```

## Who may call

A call on any route below carries the service's token, or the key of a unit as its bearer. A key's call is made
where the account service answers that the unit holds the relation the route asks: `viewer` for a read, `editor`
for any other method, on `telegram/chat:provider` for the provider routes and `/status`, and on
`telegram/message:all` for `/messages` and `/history`. A call that names a person, in `Acting-Account` or in the
`accountId` of `/messages`, is made only where the unit also holds `act_for` on `telegram/user:<account>`. The
unit's relation is what is asked, never the person's own on the route. A key the service does not know, or one
without the relation, is refused 403; where the account service does not answer, the repository's own routes
answer 503 and the provider routes 403, the one refusal bmo-chat's admission knows. Where no account service is
named, the token alone is taken.

The relations the unit's design holds are the lines of `relations.toml`, which the service declares to the
account service under its own key as it starts, asking again while the service does not answer.

## Routes served

### The chat protocol's provider routes

Every provider route of bmo-chat's `docs/protocol.md`, served by bmo-chat's provider server exactly as the
protocol and its `docs/openapi/provider.json` state them, admitted as 「Who may call」 says. `docs/api.md` states the
fixed contract and `docs/openapi.json` carries it.

| Route | What it answers |
|---|---|
| `GET /declaration` | the provider's declaration (`docs/telegram.md`, 「The declaration」) |
| `GET /health` | `ready` once the bot account's connection is open; the reason while it is not |
| `POST /sends` | one send, any of the twelve verbs (`docs/telegram.md`, 「Sends」) |
| `GET /rooms` | a page of rooms: with an account and its messenger account named, that account's rooms, asked of its resident; with no account named, the bot's own rooms alone; an account named without its messenger account fails (`docs/telegram.md`, 「The rooms」); refused `unsupported-capability` while `roomList` is not declared |
| `POST /rooms` | a conversation started by the account the call's messenger account names, a one-to-one with a contact or a group of contacts, answered with its room (`docs/telegram.md`, 「Contacts and starting a conversation」); refused `account-required` where the call names no account; refused `unsupported-capability` while `startChat` or `startGroup` is not declared |
| `GET /contacts` | a page of the contacts of the account the call's messenger account names, asked of its resident, each with the one-to-one the account has with it; none where the call names no account, since the bot accounts have no contacts; an account named without its messenger account fails; refused `unsupported-capability` while `contactList` is not declared |
| `GET /attached-person` | the number the named account stands under, its own Telegram number, as its resident or its sign-in last told it; null where neither has |
| `GET /rooms/{roomId}` | what the provider knows of the room: whose it is, the identity its words stand under, its person and its title |
| `GET /people/{personId}/private-room` | the person's one-to-one with the bot, numbered by the person, where the bot is in it (`docs/telegram.md`, 「The rooms」); null otherwise |
| `GET /rooms/{roomId}/members` | the room's members, through an account that read the room and through the bot account (`docs/telegram.md`, 「The members of a room」) |
| `GET /rooms/{roomId}/messages/{messageId}/files` | the pictures and files a message carried, fetched again under the ids they crossed with, by the bot that handed them over or through an account that read the room |
| `POST /dialect/readings` | the `telegram-html` dialect reading markdown |
| `POST /dialect/checks` | the `telegram-html` dialect checking markup it built |
| `GET /avatars` | a page of the profile pictures the service keeps, each with when it was taken |
| `GET /rooms/{roomId}/avatar` | a room's kept profile picture, as `image/jpeg` bytes |
| `GET /people/{personId}/avatar` | a person's kept profile picture, as `image/jpeg` bytes |

Wire conventions, auth, the error shape and the retry rule are the protocol's.

### This repository's own routes

Beside the protocol, admitted the same way and under the protocol's conventions and error shape:

| Route | Answer |
|---|---|
| `GET /status` | what stands of each part, each a `standing` (`active` or `inactive`) and a `reason` (an English sentence, or null): `bot`, `accounts` (active while every account listed is connected; the reason names each that is not, by its account number, and why), `history` (inactive while no whole list of accounts has been read, or the last list failed, saying why), `avatars` (inactive while word of changed pictures does not go) |
| `POST /history` | `accountId`, `roomId`, and `max` (a number of messages, or absent) or `days` (a number above zero): one room's history walked by hand through that account's resident, or with `days` its recent past filled (`docs/reader.md`, 「The history walk」); `started` true once the resident has begun, which goes on there and says on its log how it ended; 404 `not-found` where the account is not read or the room is not the account's, 409 `conflict` where a walk by hand already goes on the account, 503 `not-ready` while its resident is not connected, and the resident's refusal of the room with its reason |
| `GET /messages` | query `accountId` (the person the chat is read for), `chat` (a number, or a name or a handle), `max` (1 to 200, 50 where absent), `since` (epoch milliseconds, or absent): one chat's recent messages, read through a connected account that read the room, newest first, where the account service answers that the person holds `viewer` on the room (「Calls made on the account service」); a name is looked for only among the rooms the service records an account as having read and the person may view, by the title that account gives each, so no account's other chats or contacts are shown, and one that means exactly one room reads it, while one that could mean several answers `candidates`, each `chatId`, `name` and `kind` (`room`), for the asker to pick among; 400 `bad-request` without `accountId`; 404 `not-found` with the reason where no account resolves the chat or the person may not view it; 503 `not-ready` with the reason while no account that read it is connected or the account service does not answer |

The service's command `bmo-telegram history --account <account> --room <room> [--max <messages> | --days <days>]`
asks `POST /history` of the running service over the loopback, with the token and port its environment gives, and
says what it answered.

The status and history routes are for the provider's own operators; no other unit reads it, and it is not part of the fixed
API (`docs/api.md`). The read route is the backend of the hosted tool `bmo/telegram_messages`
(`docs/tools.md`): one chat's recent messages for the person whose own turn calls it, read-only and with nothing sent into
the chat. A chat number is the room's as the service numbers it, a one-to-one's band room among them, and is
turned into the account's own chat for the account asked. The tool reaches the route over the loopback on the
port from `env/telegram.env` under the data root, under agency's key and, where that is refused, the token the
same file names.

## The unit's key

Every call on another unit goes under this unit's key, `env/identity/telegram.token` under the data root
(`BMO_DATA_DIR`, else `~/.local/share/bmo/data`), which the deployment makes. A unit that refuses it 401 or 403
is asked once more as each section below states for a call without a key, and that answer stands; the service
says so once for each unit, naming no credential. Where no key is held, the call is made that way alone. The
declaration of `relations.toml` needs the key and is not repeated without it.

## Calls made on the receiver

### The chat protocol's receiver routes

The provider reaches the receiver only through bmo-chat's `ChatReceiverLink`, at the receiver's base address,
under the unit's key and, where that is refused, over a second link with the receiver's token. It holds no client
of its own for the receiver.

| Route | What it carries |
|---|---|
| `GET /accounts?via=telegram` | every page of the people's accounts the receiver asks the provider to read, each with its way, its node and its rooms (`docs/people.md`, 「The accounts read」), asked as the service starts and again where a call names an account it does not yet read |
| `GET /rooms/{roomId}?via=telegram` | whether the receiver listens to a room, whether it asked for the room's people's words to be read through a person's account (`read`), and its oldest message; 404 `not-found` reads as a room it does not listen to and did not ask to be read. Which account reads a room is the account's own `rooms` entry in the list of accounts, which a resident's question answers from first |
| `PUT /rooms/{roomId}/messages/{messageId}` | a message, whatever its origin: `live`, `edit` or `history`, with its files where they are already gathered, or `gathering` where they follow; one read through a person's account names its `accountId` |
| `PATCH /rooms/{roomId}/messages/{messageId}` | the files a message's gathering promised, or why they were not kept |
| `POST /avatar-changes` | the rooms and people whose kept profile picture changed |
| `POST /typing-marks` | a person writing in a room now, or no longer, with the policy's six-second life (`docs/telegram.md`, 「Typing and presence」); the link drops it unsent while `peopleTyping` is not declared |
| `POST /presence-changes` | whether people are reachable now, one person as their status changes or every person told of as a whole list; the link drops it unsent while `presence` is not declared |
| `POST /read-changes` | how many people other than the sender read messages of one room now, each by number or stamp (`docs/telegram.md`, 「Read counts」); the link drops it unsent while `readCounts` is not declared |

What the provider hands over:

- **Telegram's own payload** for a message of a listened room, as Telegram wrote it, crosses as the context's
  `metadata`.
- **A file crosses as bytes.** Where it is kept is the receiver's. The provider keeps no copy of a file it
  hands over.
- **A file a message carried crosses as a message file,** with its id, the same each time the same file
  crosses, a fetch through `GET /rooms/{roomId}/messages/{messageId}/files` included, and with the kind of file
  it is as far as Telegram says (`docs/telegram.md`, 「Reading a room」).
- **The room's title** crosses as the context's `roomTitle`, the room facts (`identity`, `privateTo`)
  with every hand-over, and the message's time in epoch milliseconds. A hand-over read through an account
  carries the facts the room's own answer gives (`docs/telegram.md`, 「The rooms」).

Where the receiver does not answer, the provider's fallback is the boundary's: a room it says nothing of counts
as listened, a room it answers 404 for is not listened to, and a list of accounts that fails changes nothing
(`docs/people.md`, 「The accounts read」). Word of changed pictures that does not go stands that part down, which
`GET /status` says under `avatars`, while the pictures stay current.

## Calls made on the node service

Every exchange with a person's account runs on the node the account is read on, or the node a call's messenger
account names, through the node service at `BMO_TELEGRAM_NODE_URL`, under the unit's key and, where that is
refused, as a caller of its own with the token `BMO_TELEGRAM_NODE_TOKEN_FILE` holds, each for the person's
account written out as `account` (the node service's `docs/api.md`, 「Runs」 and 「File transfer」).

| Route | What it carries |
|---|---|
| `POST /nodes/{nodeName}/runs` | one command for the person's account: once for a node, one that tells the shell the node's host takes a command in; once each time the service starts reading the account and before each start of its resident, one in that shell that makes the program's folder with its `acts/` and `answers/` and tells the folder and the SHA-256 of the program there; and each act of the program (「The seam over runs」), the act and what it needs in its environment |
| `POST /nodes/{nodeName}/file` | the program's executable laid into its folder, where the node holds none or another than the one the release carries; an act too large for a run's environment, laid in the folder's `acts/` |
| `GET /nodes/{nodeName}/file` | an act's answer from the folder's `answers/`, read back where it is too large for a run's output or the run's output was cut short |

A refusal of the node service, `forbidden` for a node that does not name this provider among its callers or is not
the person's, `not-a-hub-node` and `upstream-failed`, fails the exchange with the node service's own error.

## Calls made on agency

Which supervisor speaks through a bot of its own is agency's registration of each supervisor's accounts on chat
services (`docs/telegram.md`, 「A bot for each supervisor」; agency's `docs/supervisors.md`, 「Its accounts on chat
services」). It is asked once, as the service starts, of the agency at `BMO_TELEGRAM_AGENCY_URL` under the unit's
key and, where that is refused, the token `BMO_TELEGRAM_AGENCY_TOKEN_FILE` holds: the deployment's own call,
naming no person, which reaches every supervisor.

| Route | What it carries |
|---|---|
| `GET /supervisors` | every supervisor, of which the service reads `name` and, among that supervisor's `accounts`, the entry whose `service` is `telegram`: its `number`, which sets aside a row naming the service's own bot, and its `secret`, the address under `BMO_TELEGRAM_SECRETS` of the file holding the bot's token: a plain name in the platform's space, or `users/<account>/<name>` in a person's space, read only where the account service answers that the account holds `owner` on `agency/supervisor:<name>` |

An agency that is not named, does not answer within ten seconds, or answers a failure leaves every supervisor
without a bot of its own for that start, which the service says on its log; no supervisor's words are refused for
it, since the receiver sends them in the account of the person whose supervisor speaks.

## Calls made on the account service

Who may reach a room, and whose space a supervisor's secret may stand in, is the account service's relation store
alone (`docs/people.md`, 「Who reads a room」): the service keeps no permission rule and treats no account apart.
It calls the store at `WEB_ADDRESS` under the token `WEB_TOKEN` or the file `WEB_TOKEN_FILE` holds, naming the
unit's key in `Caller-Key`, and where that is refused without the header. Each subject is `user:<account>`; a room
is `telegram/room:<room>`, numbered as the service numbers it.

| Route | What it carries |
|---|---|
| `PUT /relations` | `subject`, `relation` and `object`: each account that read a room written as `owner` of the room, once for each pair the service records; a failure is said on the log and asked again on the next write |
| `POST /relations/check` | `subject`, `relation` and `object`, answered `allowed`: `viewer` on a room before `GET /messages` reads it for a person; `owner` on `agency/supervisor:<name>` before a supervisor's bot token is read from a person's space |
| `PUT /relations/designed` | the lines of `relations.toml`, under the unit's key, as the service starts |
| `POST /callers/check` | `key`, `relation` and `object`, answered `caller` and `holds`: a call that carries a unit's key (「Who may call」) |

A store that is not named, does not answer or answers a failure allows nothing: the read answers 503, and the
owner check of a supervisor is asked again after pauses of one to thirty-two seconds, about a minute in all for
the whole start, before that supervisor is left without a bot of its own for that start.

## The seam over runs

The service and an account's resident never reach each other directly (`docs/people.md`, 「The seam over runs」).
Every exchange is a run of the program on the account's node; the program reaches the resident over the node's
loopback.

### A run of the program

- **The command** is the program's path in its folder, quoted for the node's shell, and nothing else: no value
  the run is handed stands in the command's text, which the node service's hub records.
- **Its environment** carries what the run is handed:

| Variable | Carried on | Meaning |
|---|---|---|
| `TG_PERSON_FOLDER` | every act | the program's folder on the node |
| `TG_ACT` | every act | the act, as JSON: `id`, the service's own id for the run (letters, digits and hyphens), `act`, and what the act takes (below); or `id` and `file`, the act's path under the folder, `acts/<id>.json`, where its JSON is longer than 24 KiB and went up as a file first, which the program reads and removes |
| `TG_API_ID`, `TG_API_HASH` | `sign-in`, `ensure`, `pump` | the deployment's app registration |
| `TG_SIGN_IN` | `sign-in` | the person's sign-in secret as JSON, each field present among `phone`, `code` and `password` |
| `TG_BOT_ID` | `ensure`, `pump` | the provider's bot's number, the chat that is the bot's; not handed where `BMO_BOT_TOKEN` names no bot, and a value that is no number stops the resident |
| `TG_ONLINE` | `ensure`, `pump` | `true` or `false`: whether the account is kept online (`BMO_TELEGRAM_ACCOUNTS_ONLINE`); a run without it, or with another value, stops saying so |
| `TG_TEST_DC` | `sign-in`, `ensure`, `pump`, where configured | Telegram's test data centre, `id` and `address`, as JSON |

- **Its answer** is one JSON object, written to `answers/<id>.json` in the folder and printed as the run's last line
  where it is 32 KiB or shorter; a longer one is printed as `{"ok":true,"file":"answers/<id>.json"}`, and the
  service reads it back by a download, as it does where the node service cut the run's output short. An answer
  says `ok`; one that is not carries `code` and, for a failure, `why`. Each run removes the answers and acts in
  the folder older than an hour, and each pump the answers of every earlier pump, whose requests the service took
  already.
- **No run outlasts the hub's ceiling on a run's time.** A run waits for the resident four minutes at most and
  then answers `code` `timeout`; what the resident was asked goes on there, its answer lost, as a flood wait it
  sleeps through may make it. A `relay` that answers `timeout`, or whose run fails, fails the call it carried.

### The acts

| `act` | Takes | Answers |
|---|---|---|
| `sign-in` | | `ok` and `me`, the account's own number, once the folder holds a session Telegram authorizes; or `code` `code-sent`, `code-wrong`, `password-needed`, `password-wrong`, `sign-in-missing` with `field`, `signed-out` with `why`, `flood` with `seconds`, `held` where another process holds the folder's lock (a resident runs), or `failed` with `why` (`docs/people.md`, 「Signing a person in」) |
| `ensure` | | `ok` and `resident`: `running` where a resident answers, `started` where one was started and answers, `no-session` where the folder holds no session and nothing was started; with `state` where a resident answers. It starts the resident where the folder holds a session and none answers, hands it the registration and waits up to twenty seconds for it to answer; one that does not is `failed` with `why` |
| `relay` | `method`, `path`, a route of the resident's, and `body`, JSON or null | `ok`, `status` and `body`, the resident's answer; or `code` `absent` where no resident answers, or `timeout` |
| `pump` | `answers`, each `id`, `status` and `body`, the answers to the requests the last pump took; `waitMs`, how long the resident may wait for a request, twenty seconds | `ok`, `requests`, each `id`, `method`, `path` and `body`, every request not answered yet, oldest first, up to 8 MiB of bodies (one larger alone), and `state`; or `code` `absent` where no resident answers |
| `stop` | | `ok` and `stopped`, whether a resident was running and has ended |

A resident's `state` is `connected` (boolean), `reason` (string or null, why the account is not connected) and
`me` (the account's own number, or null before it is known).

### The resident's routes

The resident listens on `127.0.0.1`, on the port `resident.json` in the folder names with its `token` and `pid`.
Every route takes that token as its bearer and answers 401 without it. Bodies are JSON in camelCase; times are
integers of epoch milliseconds; ids are signed 64-bit integers; bytes are base64. A failure is answered with the
protocol's error shape. Every chat number is the account's own (`docs/reader.md`, 「Numbers」); the service turns a
band room into the account's chat before it relays, and back where an answer names one.

| Route | Body | Answer |
|---|---|---|
| `GET /health` | | the resident's `state` |
| `POST /registration` | `apiId`, `apiHash`, `botId`, `online` (boolean) and `testDc` (or null) | `{}` once kept in memory; the account opens once one is kept and the lock is the resident's |
| `POST /pump` | `answers`, `waitMs` and `registration`, as the `pump` act and the route above take them | `requests` and `state`, as the `pump` act answers them |
| `POST /stop` | | `{}`; the resident says the account offline, lets the account and the lock go and ends |
| `GET /reader/dialogs` | | `rooms`, each `chatId` and `title` (string or null): every chat the account is in; 503 `not-ready` with the reason while the account is not connected |
| `GET /reader/contacts` | | `contacts`, each `id`, `name`, `bot` (boolean) and `chatId` (number or null, the one-to-one the account has with it): the account's contact list; 503 `not-ready` with the reason while the account is not connected |
| `POST /reader/start` | `contactId`, or `title` and `contactIds` | `outcome`: `started` with `chatId` and `title`; `no-contact` with `contactId`; `refused` with `reason`, Telegram's own words; 503 `not-ready` with the reason while the account is not connected |
| `GET /reader/messages` | query `chat` (a number), `max` (1 to 200, 50 where absent), `since` (epoch milliseconds, or absent) | `messages`, each `messageId`, `senderId` (number or null), `senderName`, `sentAt` (epoch milliseconds) and `text`, newest first, a non-text line carrying its kind's placeholder; 404 `not-found` with the reason where the account cannot resolve the chat; 503 `not-ready` with the reason while the account is not connected |
| `GET /reader/members` | query `chat` (a number) | `members`, each `id` (the person's number, the sender number their messages carry) and `name`: everyone the account lists in the chat, the account itself under its own number; 404 `not-found` with the reason where the account cannot resolve the chat; 503 `not-ready` with the reason while the account is not connected |
| `POST /reader/picture` | `chatId`, `messageId`, `sentAt` (number or null): the message by the number the receiving side holds it under, which the resident turns back into the account's own where the room numbers per account | `outcome`: `fetched` with `id`, `name`, `mime`, `bytes`, a message file under the account's id for it; `unavailable` with `reason`; `not-connected` with `reason` |
| `POST /reader/file` | `chatId`, `messageId`, `sentAt` | the same outcomes |
| `POST /history/walk` | `chatId`, `max` (number or null) | `started` true once a walk of the room by hand has begun; or `refused` (`busy` where one already goes, `unnamed` where the service does not name the room for the account, or `unresolved` where the account cannot resolve it) with `error` |
| `POST /history/fill` | `chatId`, `days` | `started` true once a fill of the room's recent past has begun; or `refused` (`busy`, `unnamed`, `unresolved`, or `unnumbered` where the room is not one the live reading numbers as it hands over) with `error` |
| `POST /account/say` | `chatId`, `text` (the plain words), `markup` (the dialect's HTML, or null), `silent` (boolean), `replyToMessageId` (number or null), `quote` (the passage of that message the reply quotes, or null; only with a `replyToMessageId`) | `messageId`, the number the receiving side will hold the line under (`docs/reader.md`, 「Numbers」), and `text`, the words as Telegram holds them; or `refused` (`unavailable`, `unreachable` or `quote-refused`, the last where the message does not hold the passage or Telegram turned the quote down) with `error` |
| `POST /account/album` | `chatId`, `files` (each `name`, `mime`, `bytes`), `caption` (the plain words), `captionMarkup` (the dialect's HTML, or null), `replyToMessageId` | `ids`, the numbers the receiving side will hold the files' messages under, in the order the files went, and `texts`, the words each holds as Telegram holds them; or `refused` with `error` |
| `POST /account/typing` | `chatId`, `on` (boolean) | an empty object once the typing mark is shown or taken off; or `refused` (`unavailable`) with `error` |
| `POST /account/delete` | `chatId`, `messageId` | an empty object once the message is deleted for everyone; or `refused` (`unavailable`, or `gone` where the account holds no line for the number named, once it is turned back where the room numbers per account) with `error` |
| `POST /account/reaction` | `chatId`, `messageId`, `emoji` (an empty one takes the account's reaction off) | an empty object once the reaction stands as the account's, or is taken off; or `refused` (`unavailable`, or `gone` where the account holds no line for the number named) with `error` |
| `POST /account/pin` | `chatId`, `messageId`, `on` (boolean), `silent` (boolean) | `messageId`, the account's own number of the service message Telegram wrote for the pin, or null where it wrote none; or `refused` (`unavailable`, `gone` where the account holds no line for the number named, or `turned-down` with Telegram's own words) with `error` |
| `POST /account/edit` | `chatId`, `messageId`, `text` (the plain words), `markup` (the dialect's HTML, or null) | `messageId`, the account's own number for the line, `text`, the words as Telegram now holds them, and `edited` (false where the line already said them); or `refused` (`unavailable`, `gone` where the account holds no line for the number named, `not-own` where the line is not the account's own, or `turned-down` with Telegram's own words) with `error` |
| `POST /account/line` | `chatId`, `senderId`, `sentAt` (epoch milliseconds, whole seconds), `words` (the SHA-256 of the line's words, lowercase hex), `of` (how many lines of the room the service holds so), `place` (the line's place among them from zero, in number order) | `messageId`, the account's own number for the line at `place`, in number order, of those it holds from that sender at that second with those words; or `refused` (`unavailable`, or `gone` where it holds another number of them than `of`) with `error` |

A body the resident takes may be as large as an album's files inline, up to 48 MiB.

### The requests the resident queues

What the resident asks of the service waits in its queue and goes by `pump`; the service answers each with the
status and the body its handler gives for that account. Every chat number in a request is the account's own, and
the service turns a one-to-one into its band room.

| Request | Body | Answer |
|---|---|---|
| `POST /reader/inbound` | `kind` `message` with `roomId`, `messageId` (the line's number as the resident numbers it, `docs/reader.md` 「Numbers」) and a handed message as the protocol states it, or `kind` `gathered` with the same `roomId` and `messageId` and a `patch` (`files`, or `gatherFailure`) | `{}` once the service has handed it on under the account's `accountId`, or passed it over (a basic group another account reads, the chat with a bot of the provider's), and for a message whose origin is `history` `kept`; the receiver's failure in the error shape |
| `POST /reader/listened` | `chatId` | `listened` (boolean): the account's `rooms` entry for the room where the last whole list holds one, true for a one-to-one of the account's it does not list yet, and otherwise the receiver's `GET /rooms/{roomId}` answer or its fallback; `people` (boolean), whether a person's words in the room are the account's to hand over: the bot is not in the room and either it is a one-to-one of the account's or the account's `rooms` list it with `read` true; `tells` (boolean), whether its people's typing and presence are the account's to tell: the room is listened to and either the bot is in it or `people` holds |
| `GET /reader/rooms` | | `rooms`, each `chatId`, `oldestMessageId` and `oldestSentAt`: the rooms the receiver lists for the account, as the last whole list of accounts gave them; 503 `not-ready` with the reason while no whole list has been read |
| `POST /reader/reactions` | `roomId`, `messageId` or `stamp` (`senderId`, `sentAt`), `reactions` (each `personId` and `emojis`) and `whole` | `{}` once the service has handed it on as a reaction change; the receiver's failure in the error shape |
| `POST /reader/deleted` | `roomId`, `messageIds` and `stamps` (each `senderId` and `sentAt`) | `{}` once the service has handed it on as a deletion; the receiver's failure in the error shape |
| `POST /reader/typing` | `roomId`, `personId`, `on` (boolean) | `{}` once the service has handed it on as a typing mark under the policy's life; the receiver's failure in the error shape |
| `POST /reader/presence` | `people` (each `personId`, `state` and `lastSeenAt`, a number or null) and `whole` | `{}` once the service has handed it on as a presence change; the receiver's failure in the error shape |
| `POST /reader/reads` | `roomId` and `reads`, each `messageId` or `stamp` (`senderId`, `sentAt`) and `readers` | `{}` once the service has handed it on as a read change, or passed it over (no reads, the chat with a bot of the provider's); the receiver's failure in the error shape |
| `GET /reader/seen` | | `rooms` and `people`: every room the provider has handed a message of over or sent into that the account is in, as the account numbers it, the bot's one-to-one with the account's person under the account's own number, and every sender seen in them |
| `POST /reader/avatars` | `pictures` (each `kind`, `room` or `person`, `id`, `takenAt` and `bytes`, a JPEG) and `gone` (each `kind` and `id`), a room as `/reader/seen` named it | `{}` once the service keeps them and word of the changed pictures has gone to the receiver, or stood down |

A live message carries the room and the sender, and the sender as one of that room's, into the record of what the
provider has seen; an edit adds neither, and a line out of a room's history adds its sender as one of the room's
alone. The service records, for each room, every account whose resident handed a line of it over, and for a basic
group the first, which reads it (`docs/people.md`, 「Numbers」). A message handed over from the account's own
number, in a room the bot is in, whose words begin with the avatar prefix goes on as the agent's own
(`docs/telegram.md`, 「The avatar」).

### What the service sends through a resident

The service answers `GET /rooms` for an account from `/reader/dialogs` and the rooms the bot is in
(`docs/telegram.md`, 「The rooms」): each chat once, a one-to-one under its band room, the bot's one-to-one with the
person under the account's own number as the bot's room, the account's title for each. Where the bot is in a room,
the identity is the bot's number, the person of a one-to-one is `privateTo`, and `modes` are the declaration's
active voices; any other room is answered as `GET /rooms/{roomId}` answers it. The account's chat with a
supervisor's bot is listed under that supervisor's one-to-one room with the person where the provider holds one,
and is left out where it holds none. bmo-chat's provider server orders
and pages the list; a resident that does not answer fails the route. Whether the bot is in a group or a channel is
asked of the Bot API, `getChatMember` with the bot's own number; a one-to-one is the bot's where its person has
written to the bot privately, by the service's own record, and no Bot API call answers it.

The service answers `GET /rooms/{roomId}/members` from `/reader/members` of a connected account that read the room,
and from the Bot API where the bot is in it: `getChatAdministrators` for a group or a channel, and `getChatMember`
for each sender the service's record holds of the room, eight at a time, the senders of the room's last two
hundred lines as `/reader/messages` answers them added to that record first where an account read the room; a
one-to-one of the bot's is its person, named by `getChat`, and the bot, named by `getMe` (`docs/telegram.md`, 「The
members of a room」).

A picture or a file past the Bot API's ceiling is fetched by `/reader/picture` or `/reader/file` of a connected
account that read the room, a basic group's of the account it is read through alone; in a person's one-to-one with
the provider's bot, of that person's own account, the chat named by the account's own number as the resident
numbers its chat with the bot. A send in a person's account, one naming the voice `human-reader` or `human-avatar`
with a messenger account, goes by `/account/say` and `/account/album` of that account's resident (whose files
cross inline as base64, so a file the service holds on its own disk is read whole for that one call, and a body
past 24 KiB goes up as the act's file), divided by the service first into the parts, markup and albums the bot's
send would take, the avatar's prefix already put before its words (`docs/telegram.md`, 「The account's voice」,
「The avatar」); its typing mark goes by `/account/typing` and a delete by `/account/delete`; a reaction, a pin and
an edit in the account's own voice go by `/account/reaction`, `/account/pin` and `/account/edit`. The resident
sends the markup as HTML where one is given, and `/account/say` and `/account/edit` the plain words where the
account refuses it. Every number a reply or an act names reaches the resident as the receiving side holds it; the
resident points at the account's own line for it once the number is the account's own: a provider number of a
basic group it turns back by its own arithmetic (`docs/reader.md`, 「Numbers」). A number of the bot account's
never comes this way raw: where the receiving side names one, the service first asks `/account/line` for the
account's number by the line's stamp and its place among the lines of that stamp out of its ledger
(`docs/telegram.md`, 「The account's voice」), and a reply
whose line cannot be pointed to is refused `unreachable` rather than sent without the reference the caller asked
for. The service notes each message the send went out as, each edit and each pin's service message, under the
account, the number and the words the resident answered, so that the bot account's sight of it is not handed to
the receiver a second time.

## Configuration

The service reads the environment the deployment's env file supplies. Kept as the platform's credentials have
always been named:

| Variable | Meaning |
|---|---|
| `BMO_BOT_TOKEN` | the bot account's token; the provider is not configured without it. Its number, the part before the colon, is handed to every resident |
| `BMO_TELEGRAM_API` | the Bot API's base address; `https://api.telegram.org` where unset |
| `BMO_TG_API_ID` | the deployment's application id for MTProto, which every person's account connects through (`docs/telegram.md`, 「The app registration」) |
| `BMO_TG_API_HASH` | the deployment's application hash for MTProto, as the id |

This provider's own:

| Variable | Meaning |
|---|---|
| `BMO_TELEGRAM_PORT` | the loopback port the service listens on; 3220 where unset, and a value that is no port number refuses to start |
| `BMO_TELEGRAM_TOKEN` | the service's own bearer, which every route takes; required |
| `BMO_TELEGRAM_RECEIVER_URL` | the receiver's base address; required |
| `BMO_TELEGRAM_RECEIVER_TOKEN` | the token the receiver's routes take; required |
| `BMO_TELEGRAM_ACCOUNTS_ONLINE` | `true` or `false`: whether every resident keeps its account online while it holds it, which Telegram's typing and status updates need (`docs/reader.md`, 「Typing and presence」); `true` where unset, and any other value refuses to start |
| `BMO_TELEGRAM_TEST_DC` | Telegram's test data centre as JSON, `id` and `address`, handed to every run as `TG_TEST_DC`; unset in a deployment, which reads Telegram's own |
| `BMO_TELEGRAM_DATA` | the provider's own data folder, inside no checkout; required. It holds the profile pictures and their record, the rooms and senders seen, each room's own senders and the accounts that read it, the people who wrote to the bot privately, the band rooms of people's one-to-ones (`person-rooms.jsonl`), the id each picture and file the bot account handed over crossed with, the ledger of whose numbering each line of a basic group stands under (`docs/telegram.md`, 「The account's voice」), and the `spool/` folder each file of a multipart send stands in as it arrives and each file gathered past the Bot API's ceiling stands in until the receiving side took it |
| `BMO_TELEGRAM_PICTURE_ROOT` | the folder a picture or an album item named by a file path may be read from; where unset, only a web address or an inline file is sent |
| `BMO_TELEGRAM_STICKER_SET` | the Telegram sticker set a `sticker` send picks from by its emoji; where unset, a sticker send naming an emoji is refused saying no set is configured |
| `BMO_TELEGRAM_NODE_URL` | the node service's base address, where every person's account is read (`docs/people.md`); the road to people's nodes stands down while it, `BMO_TELEGRAM_NODE_TOKEN_FILE`, `BMO_TELEGRAM_PEOPLE_SECRETS` or the application id and hash is unset, so no account is read and a call for a person's account fails saying which |
| `BMO_TELEGRAM_NODE_TOKEN_FILE` | the file holding the caller token the node service's configuration keeps for this provider, read for each call; the nodes people's accounts are read on name this provider among their callers |
| `BMO_TELEGRAM_PEOPLE_SECRETS` | the secret store's folder, the data root's `env/`, under which every person's own secret space stands as `users/<account>/`, where a person's `telegram-sign-in` is read for each sign-in run (`docs/people.md`, 「Signing a person in」) |
| `BMO_TELEGRAM_AGENCY_URL` | agency's base address, which holds each supervisor's bot account (`docs/telegram.md`, 「A bot for each supervisor」); the road stands down while it, `BMO_TELEGRAM_AGENCY_TOKEN_FILE` or `BMO_TELEGRAM_SECRETS` is unset, so no supervisor has a bot of its own |
| `BMO_TELEGRAM_AGENCY_TOKEN_FILE` | the file holding the token agency's control routes take, read for the one call the service starts on |
| `BMO_TELEGRAM_SECRETS` | the deployment's saved-secret folder, the data root's `env/`, where a secret of a name stands as one file of that name and a person's own as `users/<account>/<name>`: each supervisor's bot token is read from the file its registration names |
| `WEB_ADDRESS` | the account service's base address, whose relation store decides who reaches what (「Calls made on the account service」); where unset, nothing is allowed |
| `WEB_TOKEN` | the bearer the account service's routes take |
| `WEB_TOKEN_FILE` | a file holding that bearer, read for each call where `WEB_TOKEN` is unset |
| `BMO_DATA_DIR` | the data root the unit's key is read under; `~/.local/share/bmo/data` where unset |
| `BMO_TELEGRAM_PERSON_PROGRAMS` | the folder the person's program is kept in, one executable for each system; the release's `person/` where unset |

The two tokens the installer makes for this provider, `telegram.route` (`env/telegram-route.token`, the value of
`BMO_TELEGRAM_TOKEN` and of the receiver's road) and `telegram.node-caller` (`env/telegram-node.token`, the file
`BMO_TELEGRAM_NODE_TOKEN_FILE` names), are `sk-bmo-` followed by random hex; one made before as bare hex keeps
working, since every reader compares the whole value. Each is rotated to the new form by `bmo install --rotate
telegram.route` or `bmo install --rotate telegram.node-caller`, which makes it anew, carries it into the settings
files holding the old value and restarts the services reading it.

## Statements about siblings

- **The gate** still says this provider folds a reply's parts by its own code and is to ask `POST
  /formats/decided`. bmo-chat's fixed protocol makes the fold decision the sender's and carries it to the
  provider as the send's `fold`; the provider applies its dialect and asks no gate.
- **The receiver** states every route under 「The chat protocol's receiver routes」, so no call here waits on a
  route it does not serve, and names the person's account on every send in a person's voice
  (`docs/people.md`, 「Which calls take it」).

A reply in an account's own voice is named by the message's number, as the protocol carries it. The account must
be able to point at one line under that number, once it is turned back where the room numbers per account or
looked for by its stamp where it is the bot account's own; where it cannot, the send is refused `unreachable`
rather than sent without the reference the caller asked for.
