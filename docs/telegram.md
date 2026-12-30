# The Telegram provider

What this provider is to the receiver: what it declares, how it reads a room, what each send does, and the
dialect its rooms read. Its routes and configuration are `docs/boundary-api.md`; every person's own account,
read on their own node, is `docs/people.md`, and the resident that holds it there is `docs/reader.md`.

## The declaration

| Member | Value |
|---|---|
| `key` | `telegram` |
| `label` | `Telegram` |
| `configured` | null where the bot token is set, else `BMO_BOT_TOKEN not set` |
| `modes` | `bot-account`, `human-reader` and `human-avatar`, below |
| `can` | the capabilities below |
| `dialect` | `telegram-html`, below |
| `shows` | null |
| `numbering` | `native` for rooms, people and messages: Telegram's own numbers, used as they are |
| `speakers` | true where a supervisor has a bot of its own (「A bot for each supervisor」), false otherwise: a send naming no speaker goes out as the bot account, or in the person's account it names, in the person's voice or the avatar's |
| `accountWays` | `node`: a person's account is read through a node of theirs alone (`docs/people.md`) |
| `signIn` | the secret `telegram-sign-in` with the fields `phone`, `code` and `password` (`docs/people.md`, 「Signing a person in」) |
| `registration` | left out: a person's account signs in through the deployment's app registration (「The app registration」) |

The provider attaches people's accounts: a call that carries a person's messenger account acts in that account,
on the node it names, and every account the receiving side lists is read on its node (`docs/people.md`).

### Modes

| Voice | Reach | Standing | `canReplyTo` |
|---|---|---|---|
| `bot-account` | `all-messages` | `active` | true |
| `human-reader` | `all-messages` | `active` while at least one account's resident is connected; `inactive` otherwise, saying why: the road to people's nodes not configured, with the variables it lacks, no account listed, or each account's reason | true |
| `human-avatar` | `all-messages` | as `human-reader`: `active` while at least one account's resident is connected, `inactive` otherwise with the same reason | true |

- **The bot account reads every message of every room it is in,** and is what the provider runs on with
  nothing else configured.
- **A person's account reads what the bot account cannot,** its one-to-ones, the rooms the receiving side asks
  to be read through it, the other bots' words, which the Bot API never shows a bot, and the bytes behind a
  picture or a file past the Bot API's ceiling, **and speaks the person's own words**: a send in its voice goes
  out in the account the send names, never by the bot (「The account's voice」). Such a send can be pinned to a
  message, since the account finds the line by the message's number.
- **A room can be answered as a person, in the avatar.** The `human-avatar` mode is a person's account speaking
  the agent's words, each behind the avatar prefix, so a reader of the room tells them from the person's own
  (「The avatar」). It stands on the people's accounts, so it is active exactly while `human-reader` is. The
  receiver names it for an agent whose own bot is not in the room, in the account of the person whose supervisor
  speaks, so no agent's words go out through another agent's bot.
- **The bot answers as itself** in every room of the bot's: a send that names no voice, or `bot-account`, goes
  by the bot.

### Capabilities

All twelve send verbs, and `replyTo`, `quote`, `fetchMedia`, `avatars`, `history`, `roomList`, `contactList`,
`memberList`, `startChat`, `startGroup`, `peopleTyping`, `presence` and `readCounts`. `memberList` and `roomList`
are declared always, since the bot account tells a room's members and lists its own rooms on its own (「The members
of a room」, 「The rooms」). `contactList`, `startChat` and `startGroup` are a person's account's, and are declared
while the road to people's nodes stands configured (`docs/people.md`), so the first call of a person not yet signed
in walks their sign-in. `fetchMedia`, `history`, `avatars`, `peopleTyping`, `presence` and `readCounts` are heard
through the people's accounts: each is declared while `human-reader` is active, and `history` and `avatars` only
while their part stands (`GET /status`). The contacts, the rooms of an account and the conversations started are
the account's the call is for (「Contacts and starting a conversation」); who is writing, who is reachable and how
many read a message are heard by the people's accounts alone (「Typing and presence」, 「Read counts」).

### The rooms

- **A room is the bot's where the bot account is in it:** a one-to-one whose person has written to the bot, whoever
  the person is, and any group or channel Telegram says the bot is a member of.
- **A one-to-one is the bot's only once its person has written to the bot** in their private chat with it, as the
  bot account read the message; the provider keeps a record of who has, and Telegram is not asked. Telegram lets
  a bot speak to a person only after the person has spoken to it, and it knows a person the bot merely shares a
  group with as well as one who wrote to it, so that knowing is no sign of a chat. A person's account's one-to-one
  with anyone else is that account's, in its band room (`docs/people.md`, 「Numbers」).
- **A room's name, where Telegram gives it no title,** is `chat` and its number, in the candidates a name search
  lists.
- **For a group or a channel** Telegram is asked once and its answer stands for ten minutes; a message the bot
  account reads in a room lets go of the answer kept for it, so a room the bot has just joined is asked again.
  Telegram telling the bot its own membership changed replaces the answer at once, and administrators refused it or
  a send refused `read-only` let go of it.
  Where Telegram cannot be asked, a room the provider has seen stands as the bot's.
- **What Telegram says of a room is kept, so asking of a room again asks Telegram nothing.** A room's title as
  Telegram tells the bot stands for ten minutes, and the list of an account's chats for one minute. Where Telegram
  did not answer, that stands for half a minute too, so a Telegram that is slow or out of reach is asked once in
  that span however many rooms are asked of. One asker at a time asks Telegram for a title, and one for each
  account's list: the others wait for that answer and take it. A person's account is their own, and a list read
  for every room every time a console shows its rooms is what gets an account limited.
- **A room the bot is not in is read through people's accounts.** A person's account hands over its one-to-ones
  whole, and in another room the bot is not in its own words, and the people's words only where the receiving
  side lists the room for that account with `read` true (bmo-chat's `docs/contract.md`, 「The account a call is
  for」); each line names the account's `accountId`. Other bots' words are read wherever the room is listened to.
  A room the bot is in is the bot's to read: its people's words are never handed over through an account, so none
  is handed over twice.
- **A room the bot is not in is answered as a room of the provider's own,** so it can be added. A send into it in
  a person's own voice goes through the account the send names (「The account's voice」); one in the avatar's voice
  only where the receiving side reads the room through that account, listing it among the account's rooms with
  `read` true, as it does for a room added through the account (「The avatar」). A send in any other voice, or naming none, is refused `read-only` with the
  policy's `read_only`, whatever its verb, so the bot never answers in such a room, and so is an avatar send into
  a room the account it names does not read.
- **A room's `modes`** are the voices the declaration has active in a room of the bot's, `human-avatar` among
  them while `human-reader` is active; in a room the bot is not in, `human-reader` and `human-avatar` where the
  receiving side reads it through an account, and `human-reader` alone, read-only, where it does not.
- **A room's `identity`** is the sender number the provider's own words carry in the room (bmo-chat's
  `docs/contract.md`, 「A room as a provider knows it」): the bot's number in a room of the bot's; in a room the bot
  is not in that the receiving side reads through an account, that account's own number, the number the avatar's
  words stand under there (「The avatar」); and null in a room the bot is not in that the receiving side does not
  read, since no words of the provider's own stand there. A hand-over's room facts carry the same identity as the
  room's answer, for the account that handed it over.
- **A room's `privateTo`** is the person of a one-to-one, the bot's or a person's account's (its band room,
  `docs/people.md`, 「Numbers」), by which the receiving side names a one-to-one; but a room the bot is not in
  that the receiving side reads carries none, one-to-one or not: it may be answered in the avatar voice, where the
  person in it speaks with the account's person and not with the agent.
- **A person's private room** is their one-to-one with the bot, numbered by the person, wherever the bot is in it
  as above; a person who has not written to the bot privately has none the bot can speak into, so none is
  answered. A supervisor's bot or a person's own account is not this provider's account, and neither's
  one-to-one is answered.
- **The list** with no account named holds the bot's rooms, every one-to-one whose person has written to the bot and
  every room seen that the bot is in, each titled as Telegram tells the bot. With an account named it holds every chat of that account
  (`docs/reader.md`, 「The rooms of the account」), each once: a one-to-one under its band room, the account's chat
  with the provider's bot under the account's own number, as the bot's room once the person has written to the bot, and a chat the bot is also in as the
  bot's, under the account's title for it. Each is shaped as `GET /rooms/{roomId}` answers it, the `privateTo` and
  `identity` above. Whether the bot is in each room is asked of Telegram eight rooms at a time, each answer kept
  as above, so walking the pages of a long list asks Telegram about each room once.

### The members of a room

A room's members are everyone the bot account or an account that read the room can tell is in it, each once,
named by their Telegram number, the sender number their messages carry, since the provider numbers people as
Telegram does.

- **An account that read the room lists everyone in it:** every member of a group, and every member of a
  supergroup or channel as Telegram shows them to the account, which for one that hides its members from all but
  its administrators is its administrators alone. A one-to-one is its person and the account. The account itself
  stands under its own number. It is asked where the service records the account as having read the room and its
  resident is connected, the first such account (`docs/reader.md`, 「A room's members」).
- **The bot account tells who it can in a room it is in.** The Bot API lists no group's members, so the bot gives
  the room's administrators and every sender the provider has seen in the room, each asked of Telegram one by one
  and kept only where Telegram says they are still a member: a person who left, was removed or is no longer known
  to the room is left out. The provider keeps each room's senders in the record of what it has seen: the sender
  of every live message and every line of history it hands over, and, each time the members are asked where an
  account read the room, the senders of the room's last two hundred lines as the account reads them. So a member
  Telegram leaves out of the account's list is still found once they have spoken. A one-to-one of the bot's is its
  person and the bot.
- **In a group or a channel each of the provider's bots, its own and every supervisor's, is asked of itself,** with
  its own token: one that is there is listed whether or not it ever spoke, and one that left, was removed or is
  refused the question is taken out, whatever another list says. A bot's answer missing fails the whole listing,
  since a list without it would read as the bot having left; a bot whose token Telegram takes no more is passed
  over.
- **The account's list comes first, in Telegram's order, then whoever the bot told that it did not.** A person
  is named by their first and last name; where they have none, by `@` and their handle; where they have no handle,
  by their number, and by nothing where Telegram gives the bot no number either. No status line is given.
- **A sender the bot account reads is named** by their first and last name, and where they have none, by their
  handle, and where they have none, by their number.
- **A room none of the provider's bots nor a connected account is in, or whose members none could read,** is
  answered `not-found` with the reason of each that tried, so the receiving side says the provider holds none of
  them.

### Contacts and starting a conversation

- **A listing or a start is the account's that the call's messenger account names,** through its resident on its
  node (`docs/people.md`); the first call of an account not yet signed in walks its sign-in. A listing that names
  no account answers no contacts and the bot's own rooms, since the bot accounts have no contacts; one that names an
  account and no messenger account of it fails, since no other account answers for it. A start that names no
  account is refused `account-required` with the policy's `start_unnamed`, and one that names an account and no
  messenger account `account-unavailable` with `account_unnamed`: no person's account is acted in that nobody
  named, whoever's it is.
- **The contacts are the account's,** its Telegram contact list as its resident reads it (`docs/reader.md`,
  「Contacts and starting a conversation」): each under the person's own number, with the name the account shows,
  `bot` for a bot account and `person` for any other, and as `roomId` the one-to-one the account already has with
  the contact, its band room, or null.
- **The bot account cannot start a one-to-one.** Telegram lets a bot speak to a person only once the person has
  spoken to it, so every conversation is started by a person's account.
- **A one-to-one started is the account's,** in its band room (`docs/people.md`, 「Numbers」). Starting it sends
  nothing: Telegram makes a one-to-one stand only once a message is in it, so the room answered is the one the
  first message will make, titled with the contact's name. A one-to-one the account already has comes to that
  room.
- **A group started is a Telegram group the account makes,** under the title asked, with the contacts asked as
  its members; its people see it made. It is a room of the bot's where a contact brought in is the bot.
- **A start naming a number that is not a contact** of the account is answered `not-found`, and one Telegram
  refuses is refused `platform` with Telegram's own description.
- **A room of a contact is known before its first message:** `GET /rooms/{roomId}` answers the one-to-one with a
  contact of the account, where neither the bot nor the account's dialog list has it yet.


## The app registration

- **Every account reads through the deployment's app registered with Telegram.** MTProto takes an application's id
  and hash, `BMO_TG_API_ID` and `BMO_TG_API_HASH` (`docs/boundary-api.md`, 「Configuration」), made once at
  https://my.telegram.org. Every person's account connects through it on their node (`docs/people.md`, 「The
  program on the node」), so the provider declares no `registration` and no person registers an app of their own.

## Reading a room

- **The bot account long-polls the Bot API.** It first asks who it is, asking again until Telegram answers,
  so a message of its own is known by its number; until then the number is read off its token. Updates are
  read one at a time, in order; one that fails is said and the next is read.
- **A call to the Bot API waits for its answer.** The long poll is held for Telegram's own thirty seconds and
  asked again as soon as it returns; a call ends on its answer or on a connection that breaks, and TCP
  keep-alive on every connection tells a Telegram that has gone from one still answering. A picture fetched
  from a web address waits the same way.
- **A reaction on a message is handed over as the message's reactions changed** (bmo-chat's `docs/contract.md`,
  「The receiving side, as a provider sees it」): the bot account asks for reaction updates beside messages, and
  each names the message by the bot account's own number and the person by theirs, with every emoji they have on
  it now, a custom emoji left out. Telegram tells a bot of reactions only in a room where it is an administrator.
- **The bot account asks for its own membership updates too** (`my_chat_member`), and takes a group's or a
  channel's new status as whether it is in that room.
- **The rooms the bot account listens to** are every room whose number the chat protocol carries whole, within the integers JavaScript counts exactly. A message from any other room has its
  words handed over and nothing else: no file, no picture and no expression is gathered.
- **What a message carries beyond words** is handed over as a placeholder in the text, the platform's English
  name of the kind with its particulars (a photo, a location, a poll, a sticker with its emoji and set, a
  forwarded message's origin, a member joining or leaving, a pin, a call), with the words typed under it as
  the context's `spokenText`. A location, a live one or a venue also goes as the context's `place`. The
  placeholders are this repository's policy (`policy/telegram.toml`).
- **A passage a reply quotes** is handed over as the context's `quotedPassage`, beside the number of the message
  it answers, where the sender chose the passage (the Bot API's `quote` with `is_manual`) and the reply answers a
  message of the room it stands in (`reply_to_message` is there). A quote Telegram added by itself, and a reply
  to a message of another room (`external_reply`), stay a reply to the whole message. A new message and an edit
  pass the same reading.
- **People joining and a person leaving are handed over as lines** (bmo-chat's `docs/contract.md`, 「Lines」),
  the placeholder staying the message's text for a reader that does not render a line. Telegram's members joining
  cross as `people-joined`, each member with their number and the name they go by; a member leaving crosses as
  `person-left`, that member alone. The one Telegram names as the message's sender is the line's `by` only where
  they are not among the people who came or the person who went, so a person who joins by a link or leaves of
  their own accord carries no `by`, and one added or removed by someone else does. A joining or a leaving
  Telegram says was done on behalf of a chat, by an anonymous administrator, carries no `by` either: its
  sender is a stand-in Telegram writes for the chat, and nobody the room knows.
- **Telegram's own payload** for a message of a listened room crosses as `metadata`: its words, their
  formatting, its sticker, the file it carries and the URL buttons of its inline keyboard, each as Telegram
  wrote it and in that order. The buttons go as `buttons` of `{text, url}` in row order, only the keyboard's
  URL buttons, and the field is left out where the message has none.
- **Every time crosses in epoch milliseconds, as the protocol states times.** Telegram's own `date` counts
  seconds, so the reading multiplies it once, and nothing further down divides it. Every file a message carried
  crosses with its kind as far as Telegram says it: a picture, a video, a round video, an animation, an audio
  file, a voice note, a sticker or a document.
- **A picture goes as a `message` carrying its bytes,** fetched before the message is handed over, as words do;
  where the bytes could not be had, without them. Telegram's largest size is taken, and a picture sent as a
  file is still a picture; an SVG is a file. A picture past the keeping threshold, or one with transparency,
  is brought inside the keeping dimension, laid on white and written as JPEG.
- **Any other file goes as an `attachment` saying `gathering`,** at once, its bytes following as `gathered`
  under the file's own name, or `not-kept` with the policy's reason. A file with no name of its own is named
  for what it is: a spoken note, a sound, a video, a round note or a GIF.
- **A sticker and the custom emoji among a message's words** are gathered as the message's files: the message
  says `gathering`, and the assets follow as `gathered`. Each asset is the file Telegram keeps for it, so a room
  can draw it as the platform does: a still one as WebP, a video one as WebM and an animated one as its TGS
  scene. The placeholder stays the message's words for whatever cannot draw the sticker.
- **A file past the Bot API's ceiling for a bot's download,** 20,000,000 bytes, picture or other, is fetched
  through a connected account that read the room, a basic group's through the one account it is read through;
  in a person's one-to-one with the bot, through that person's own account where it is read and connected, which
  sees the chat as its chat with the bot (`docs/people.md`, 「Which calls take it」). With none, a picture goes
  without its bytes and another file is not kept.
  This ceiling is the provider's own concern in reading a room, and no declaration carries it: the dialect's
  file limit is the larger one a bot may send.
- **A file gathered past that ceiling is written into the provider's spool folder** and handed on as a file kept
  there (`docs/boundary-api.md`, 「Configuration」), so it crosses as a part of the body it is gathered into and
  the receiving side writes it to its own disk as it arrives rather than holding it whole in its memory. The
  provider removes the file once the receiving side took that body. A picture is redrawn for keeping and goes as
  its bytes wherever it was fetched from, since keeping reads the whole picture, and the refetch of a message's
  files answers them inline as the protocol states.
- **Every file a message carried crosses with its id,** the same each time the same file crosses. The bot
  account names a file by Telegram's `file_unique_id` for it (a picture's by its largest size's), and where a
  file comes with none, by its place in the message: `picture`, `file`, `sticker`, or `emoji-` and the custom
  emoji's number. A person's account names a file by Telegram's own number for it, `photo-` or `document-`
  and the photo's or the document's number. A picture or a file the bot account handed over is fetched again
  under the id it crossed with, which the provider keeps in its data folder; one it never handed over is
  fetched through an account that read the room, under that account's id. A message that holds no picture, where
  its second is named, is fetched through that account as a file.
- **A send of several messages,** an album, is named by the first of its messages the provider read, in its
  own room, and every message of it carries that number as `album`.
- **An edit** is handed over as `edited` with the words, their formatting and the files it carries that were
  not gathered lately as the same files; a file that changed under its name is gathered again.
- **A group the bot leaves** is handed over as the service message Telegram sends for it, a `person-left` line
  naming the bot and, where someone took it out, them as `by`; a group moving to a
  supergroup's number is no message, and the reading goes on.
- **The bot's own messages** are not read back in: a file it sent is the sender's to keep, and a pin it made
  is nobody's word.
- **A message a send in a person's account went out as,** in the person's voice or the avatar's, is not read
  back in either, nor an edit or a pin such a send made: the sender holds it already, so the bot account's sight
  of it is that send's echo (「The account's voice」).

## Typing and presence

Who is writing in a room now and who is reachable now, told to the receiving side as bmo-chat's
`docs/contract.md` states them (「Typing and presence」). Neither is a message.

- **People's accounts hear both; the bot account hears neither.** The Bot API hands a bot no person's typing
  and no person's status, so `peopleTyping` and `presence` are declared exactly while `human-reader` is active,
  and the residents are what hear them (`docs/reader.md`, 「Typing and presence」). Telegram tells them only to a
  session that stands online, so a resident keeps its account online while it holds it, unless the deployment
  switches that off.
- **Only rooms the receiving side listens to are told of,** each by the account that reads it: in a room the bot
  is not in, only a one-to-one of the account's or a room the receiving side lists for the account with `read`
  true (「The rooms」).
- **Never told of:** the account the resident holds, and the provider's own bot, whose typing is the answerer's.
- **A typing mark** is a person's typing action in a private chat, a group or a channel, `on`, its life the six
  seconds of the policy's `[typing] lasts_ms`. Telegram tells the action again every few seconds while the
  person goes on, and each is told as it comes; a cancel action is told off.
- **A person's presence** is told for the people who stand in such a room: the person of a one-to-one, and the
  members of a group or a channel as far as the account may list them. Telegram's status maps as below, each under
  the person's own privacy setting:

| Telegram's status | `state` | `lastSeenAt` |
|---|---|---|
| online, until a moment it lapses | `online` until that moment, then `offline` | null while online; the moment it lapsed once offline |
| offline, with the moment last seen | `offline` | that moment |
| recently, within a week, within a month, or a long time ago | `offline` | null |

- **A whole list** of everyone told of is told once the account has connected and again every ten minutes, so a
  receiving side that restarted, or a room added since, stands on the present; between them each change is told
  as Telegram tells it.

## Read counts

How many people other than the sender have read a message, told to the receiving side as bmo-chat's
`docs/contract.md` states it (「Read counts」).

- **People's accounts tell it; the bot account tells nothing.** The Bot API tells a bot nothing of reading, so
  `readCounts` is declared exactly while `human-reader` is active, and the residents count (`docs/reader.md`,
  「Read counts」).
- **Only the account's own messages get a count.** Telegram tells an account how far its own messages were read
  and nothing of anyone else's, so every other message is left with no count, never nought.
- **A one-to-one's message read is read by one.** A group's is read by as many as Telegram lists as its readers,
  at least one, where Telegram lists them, a small group's recent messages; by one where it does not.
- **Only rooms the receiving side listens to are told of,** each by the account that reads it, the same rooms as
  typing (「Typing and presence」); a one-to-one's in its band room, by number, and a basic group's by stamp.

## A bot for each supervisor

- **A supervisor may speak through a bot of its own,** and which supervisor has one is what agency's registration
  of that supervisor's accounts on chat services says (agency's `docs/supervisors.md`, 「Its accounts on chat
  services」). Agency answers every supervisor it reaches with the accounts it holds there, each an account's
  `service`, its `number` on that service and the `secret` its sign-in is kept in; the entry whose `service` is
  this provider's key is that supervisor's bot. The secret is an address, never a value, under the folder
  `BMO_TELEGRAM_SECRETS` names: a plain name is a file of the platform's space, and `users/<account>/<name>` a file
  of that person's own space, where the console keeps a member's bot token; such a secret is read only for a
  supervisor the account service's relation store answers that account owns (`agency/supervisor:<name>`,
  `docs/boundary-api.md`, 「Calls made on the account service」), asked again over about a minute while the store does not answer, since the service may start before it,
  and read for none where it still does not. The file's content, blank space at its ends left out, is the
  bot's token. Where any supervisor has a bot, the declaration's `speakers` is true, so the receiver names the
  supervisor a send speaks as.
- **The registration is read once, as the service starts.** A supervisor's bot added, changed or removed on the
  console or through agency's verbs waits for the next start, as a deployment's environment does. Where agency is
  named but does not answer, every supervisor is without a bot of its own for that start and the service says so;
  where the road to agency is not configured at all, nothing is asked and nothing is said.
- **A row that is no bot of another supervisor's is left out,** and the reason is said: a secret naming another
  place or another account's space, a secret that does not read, or holds no token (a number, `:`, then the
  token's letters), and a row that names the service's own bot, which is the default answerer's account and is
  never stood up as a supervisor's bot of its own.
- **A send naming a supervisor goes out through that supervisor's bot** in the bot's voice, and every message it
  went out as, each picture of an album among them, is noted as that send's: a people's account reads the bot as
  another bot and hands its messages over, and each one noted comes back as nothing. A message read from that bot
  while a send of it into the room is still going waits for the send to end, so a read that comes before the
  send answers is known all the same. It waits two minutes at the longest: a send that never answers holds the
  room's reads no longer, and a message read past the bound before its send noted it is handed over as that bot's.
  A message read once the send has ended is known by its note for as long as the note is kept. Whatever it sends,
  words or an act in the
  supervisor's own name, is that bot's alone: where the bot cannot — the supervisor has none here, it is not in the
  room, or Telegram turns it down — the refusal is the answer, and nothing goes out in another account. The
  service's own bot is the default answerer's and never speaks for another supervisor; the receiver sends refused
  words again in the account of the person whose supervisor speaks, in the avatar's voice behind the
  supervisor's name tag, and keeps that voice.
- **A speaker that names no supervisor is refused** `speaker-not-allowed`, as another account's words are, so the
  receiver sends them in the service's own voice with the speaker's name before them. A send in a person's
  account names no speaker.
- **A supervisor's bot reads its one-to-ones alone.** The rooms' words, every bot's among them, are the service's
  own bot's and the people's accounts' to read, so a supervisor's bot reads nothing of a group. Each supervisor's bot is
  long-polled for the messages and edits of its private chats, and each such one-to-one is a room of its own:
  Telegram numbers a person's private chat with every bot by that person, so a person's one-to-one with the
  service's bot and with a supervisor's bot would share one number. The provider gives each one-to-one with a
  supervisor's bot its own room, numbered down from -8100000000000, below every number Telegram gives a chat,
  and keeps which supervisor and person each stands for in `supervisor-dms.jsonl` in its data folder, so a
  restart gives it the room it had. Such a room is told to the receiver as a one-to-one with that person whose
  bot is that supervisor's, its members the person and the bot, so the supervisor answers it as its own; every
  send to it goes out through that bot to the person's private chat, whatever voice or speaker it names, and a
  file in it is fetched with that bot's token.

## Sends

Every send is one verb, answered with the message it went out as or acted on. A send Telegram turns down for
what it asked — any answer of its in the 400s but its flood limit — is refused with the platform's own English
reason; a send about a message Telegram no longer has, or will never let change again, is refused and marked
`gone`. A send Telegram could not answer at all — no answer, a connection that broke, its flood limit where
the verb does not wait it out, or its own fault — is the send's failure, in the protocol's error shape, and is
never offered again. A message Telegram refuses for the account itself, not for what it carries — any 403, or a
400 saying there is no such room or no right to write there (`unwritable_descriptions`) — is refused `read-only`;
the typing mark and the acts on a message standing are not.

| Verb | What goes out |
|---|---|
| `text` | the markdown in the dialect's markup, in as many messages as it takes, the first answering `replyTo` and quoting the send's `quotedPassage` (「Quotes」); folded where the send asks for a fold and the text is long enough for one (「The fold」); without a notification where `silent`; plain text where Telegram refuses the markup. A part that does not go ends the send there |
| `photo` | a picture by web address, or by a file path under the picture root, tried by address first and uploaded where Telegram would not fetch it, redrawn for upload where Telegram would not take it as it is; the caption in the dialect's markup, and plain where Telegram refuses the markup. A picture that does not go is refused as `no-picture-sent` with why, and nothing is sent in its place |
| `album` | pictures by address or handed over as files, up to ten to an album, a longer list split evenly so that no album holds one; the caption and `replyTo` with the first album; one picture left goes as a `photo`. Each picture that did not go is a `missed` picture with why, and nothing is sent in its place; where none of them went at all, the send is refused as `no-picture-sent`. A file that is no image, or is handed over as `application/octet-stream` whatever its name, follows the pictures as the file itself, one by `sendAudio`, `sendVideo` or `sendDocument` and several of a kind as a media group, the caption and `replyTo` with whatever goes out first |
| `document` | a file with its name. A file named as a picture that goes alone by `sendDocument`, here or out of an `album`, goes with Telegram's content type detection off, so it stays a file |
| `audio` | a sound file with its name, under the type its first bytes read as |
| `voice` | a voice note with its own caption, the reading following as quiet replies unless it says the same words; with no caption, the first part of the reading is the caption as an expandable quote and the rest are the replies, and where Telegram refuses that caption the voice goes again bare and the reading follows under it. A reading that did not all go is the send's failure, naming the voice that went |
| `sticker` | for an emoji, a sticker of the configured set that carries it, picked at random among them, refused where the set carries none; for an item, the sticker whose Telegram file id is the item's `id`, which asks for no set |
| `reaction` | the emoji on the message; an empty emoji takes the reaction off |
| `pin` | the message pinned, quietly where `silent`, or unpinned |
| `typing` | the bot's chat action, a mark of about five seconds the Bot API cannot take off, so taking it off asks Telegram nothing; for the answerer alone (below) |
| `edit` | the message's words; an edit to the words the message already says is no failure |
| `delete` | the message |

- **A file goes up in the Bot API's own multipart form,** the part carrying its bytes. Bytes handed over in
  memory go as they are; a file that arrived as a part of a multipart send and stands on the provider's disk is
  streamed off that disk as it goes up, so a large file is never held whole. The size Telegram is told for such a
  part is the file's own. A sound's type is read off its first bytes wherever those stand. A send naming a file
  without its bytes is refused with the reason the bytes were named for.
- **The configured sticker set is the deployment's emotion set.** It holds one sticker for each emotion,
  entered with the emoji that stands for that emotion, so a sticker send's emoji asks for that emotion's
  sticker; a set may hold more than one for a feeling, and one of them is picked. A changed emotion list
  wants a new set, named in `BMO_TELEGRAM_STICKER_SET` (`docs/boundary-api.md`, 「Configuration」).
- **A file or a picture answering `replyTo`** still goes where Telegram no longer has the message it answers;
  so does a text, unpinned.
- **Flood limits** are waited out as Telegram asks: an album and each part of a voice's reading are asked
  again after the wait Telegram names, however long, as often as it names one, until they go.
- **A picture named by anything but a web address or a file under the picture root** is not sent: it is
  missed as `not-an-address`, `outside-data-root` or `missing-file`. With no picture root configured, no file
  path is sent. The file and the root are both resolved to where they really stand before either is read, so a
  symbolic link inside the root that reaches a file outside it is `outside-data-root`.
- **A person's typing goes only in their own voice.** A `typing` send in the bot's voice is the answerer's,
  shown as the bot's; one in a person's voice is their own, shown in their account (「The account's voice」). A
  `typing` send in the bot's voice that names an account (`accountId`) is that account's own typing, which the
  bot cannot show, so it is refused `platform` with the policy's `typing_account` rather than shown as the bot
  writing.
- **What went is not kept here.** Keeping a copy of a send is the sender's, under the number the result gives.
  The provider notes only, for a few minutes, the messages, edits and pins a send in a person's account made, to
  know their echo (「The account's voice」).

### Quotes

A text that answers a message may quote a passage of it, the send's `quotedPassage`, which `quote` declares.
Telegram takes one quote to a message, so a send names one passage, and a second passage stands in the words as
a markdown quote, which the dialect sends as a block quote.

- **The bot account** sends the first part with `reply_parameters.quote`. Telegram takes the quote only as an
  exact part of the message's words, marks included, and the bot cannot read the message it answers, so a passage
  it turns down is not an error: nothing has gone out, and the whole text goes again as a whole reply with the
  passage written before it as a markdown quote. A refusal for another reason, and a flood limit, are the send's.
- **A person's account** reads the message it answers, finds the passage in its words and sends the first part
  with the quote's text, its place and the marks of the message that fall in it. A passage the message does not
  hold, or one Telegram turns down, is refused as `quote-refused` by the resident, and the send then goes again
  as the bot's does.
- A file, a picture or an album answering a message ignores the passage.

### Refusals

Every refusal is one of bmo-chat's refusal codes under the label `Telegram`. The provider's own reasons are
English lines of `policy/telegram.toml`, each the detail of a refusal by the code that says what is so:

| When | Code | Detail |
|---|---|---|
| an act on a message Telegram no longer has, or will never let change again | `platform`, marked `gone` | `message_gone`, with Telegram's own description |
| an act in a person's account on a number that names no line there (「The account's voice」) | `platform`, marked `gone` | `message_gone`, with the policy's `line_unknown` or the resident's words |
| a sticker the configured set does not carry | `platform` | `sticker_missing` |
| a sticker where no set is configured | `platform` | `sticker_unset` |
| a send asked to be spoken in a mode that is not running, a person's voice or the avatar's that names no messenger account, among them, or one the provider does not read by | `account-unavailable` | `mode_down`, with the mode's reason, the account's or `mode_missing` |
| a send in a person's account that certainly put nothing out: its resident cannot be made to answer or has the account not connected, the message it answers cannot be looked up, or `agency/machines` was not reached | `not-ready` | none; the reason is written to the journal |
| a start that names no account | `account-required` | `start_unnamed` |
| a start that names an account and no messenger account of it | `account-unavailable` | `account_unnamed` |
| a send in a person's account, in the person's voice or the avatar's, of a verb other than `text`, `photo`, `album`, `document`, `audio`, `voice`, `typing`, `delete`, `reaction`, `pin` and `edit` | `platform` | `owner_verb` |
| a `reaction` or a `pin` in the avatar's voice | `platform` | `avatar_unmarked` |
| an `edit` in the avatar's voice | `unchangeable` | `avatar_edit` |
| words or a file in the avatar's voice whose send names no prefix or a blank one | `platform` | `avatar_unprefixed` |
| an `edit` in a person's voice of a line that is not their own | `unchangeable` | `not_own_line` |
| a send in any voice but a person's own into a room the bot is not in, the avatar's but where the account it names reads the room (「The rooms」), and a send into a person's one-to-one for another account | `read-only` | `read_only` |
| a `typing` send in the bot's voice, or naming none, that names an account | `platform` | `typing_account` |
| a message Telegram refuses a bot for the account itself (above), nothing of the send having gone | `read-only` | Telegram's own description |
| any other refusal Telegram gives | `platform` | Telegram's own description |
| every picture of a send missed | `no-picture-sent` | each picture with its reason, below |

A picture that did not go is missed with one of bmo-chat's reasons: `not-an-address`, `outside-data-root`,
`missing-file` and `unfetched` carry the base's own sentences; a picture Telegram refused, one whose last try
failed and one left out of an album that went are `platform`, with the policy's `refused`, `failed` or
`left_out`. A provider that is not configured is answered `not-ready` by the base before it is asked.

### The account's voice

A send is a person's own words when it names the voice `human-reader`, as the chat protocol names a send in a
person's own words, and the agent's words in a person's account when it names `human-avatar` (「The avatar」); a
send carries no sender of its own. Either goes out in the account the send's messenger account names, through
that account's resident (`docs/people.md`, 「Which calls take it」), so the room reads it as the person's, never as
the bot's. A send that names no voice, or `bot-account`, goes as the bot's.

- **The same message the bot's send makes.** The account sends what the bot account would have sent for the same
  send, in the person's name, the avatar's words behind the prefix:
  - **`text`**: the markdown in the parts the dialect divides it into, each in the dialect's markup, folded
    where the send asks for a fold and the text is long enough for one, and as its plain text where Telegram
    refuses the markup; without a notification where `silent`. The first part answers `replyTo`. A part that
    does not go ends the send there. Each person the text's `mentions` name is written as a link to their own
    address, `tg://user?id=` and their number, before the text is divided, so Telegram shows the name as a
    mention; in plain text only the name stands. The bot's send carries no mention and keeps the words. A refusal
    or an error once a part has gone fails the send, since part of it stands in the room.
  - **A quote** is the first part's `quotedPassage` of the message it answers, sent as a reply with the quote's
    text, its place in the message and its marks (「Quotes」).
  - **`photo`**, **`document`** and **`audio`**: the one file, a document kept whole as a file whatever its
    name, a sound under the type its first bytes read as, the photo's caption in the dialect's markup.
  - **`voice`**: the sound as one audio file, its words the caption, or what it says where it has none.
  - **`album`**: files go as the albums Telegram takes: pictures and videos together, documents together,
    sounds together, a GIF alone, each album up to Telegram's ceiling, in the order their first file came. An
    item named by an address is read as a picture of the bot's is. The caption goes with the first album in
    the dialect's markup, its line breaks each a single line feed and its ends trimmed. A file that holds
    nothing, or one past the `[owner]` ceiling, is missed with the policy's `empty_file` or `too_large`; an
    album the account refuses is missed by every file in it, and stops none after it. The first album answers
    `replyTo`.
  - **`typing`**: the typing mark shown in the room as the account's, or taken off.
  - **`delete`**: the message the account holds under the number, deleted for everyone in the room. A number the
    account holds no line under is refused marked `gone`, with the policy's `message_gone`.
  - **`reaction`**, in the person's own voice alone: the emoji put on the message the account holds under the
    number as the person's own reaction, an empty emoji taking theirs off, so the room reads it as theirs and
    never as the bot's. A reaction the message already carries from them is no failure. A number the account
    holds no line under is refused marked `gone`, with the policy's `message_gone`. In the avatar's voice it is
    refused with the policy's `avatar_unmarked` (「The avatar」).
  - **`pin`**, in the person's own voice alone: the message the account holds under the number pinned for
    everyone in the room, quietly where `silent`, or unpinned, so the room reads the pin as theirs and never as
    the bot's. A number the account holds no line under is refused marked `gone`, with the policy's
    `message_gone`. In the avatar's voice it is refused with the policy's `avatar_unmarked` (「The avatar」).
  - **`edit`**, in the person's own voice alone: the account's own line it holds under the number given the
    send's words, as one message in the dialect's markup, never divided and never folded, and as its plain text
    where Telegram refuses the markup. An edit to the words the line already says is no failure. A number the
    account holds no line under is refused marked `gone`, with the policy's `message_gone`; a line that is not
    the account's own is refused with the policy's `not_own_line`. In the avatar's voice it is refused with the
    policy's `avatar_edit` (「The avatar」).
  - A `pin` or an `edit` Telegram turns down, for want of a right in the room or a message too long among
    others, is refused with Telegram's own words.
  - Any other verb is refused with the policy's `owner_verb`.
- **A reply** is named by the send's `replyToMessageId`, the message's number as the protocol carries it. The
  resident finds that number's line on the account and answers it; where the account has no line that the number
  names, the send is refused `unreachable` rather than sent without the reference the caller asked for.
- **One numbering of the provider's own.** Each account numbers the messages of a basic group its own way, and the
  bot account's numbers stand on the receiving side for every line it read or sent there; a number of a person's
  account crossing as it stands could meet one of those lines' under another line. So in a basic group the
  receiving side holds an account's lines under the provider's own number for them: the account's number offset
  far below every number the Bot API hands out, rising with it so older lines still sort first, negative where
  the account's own is positive. What a send in the account's voice answers there, what the resident's
  hand-overs and their gathering patches carry and what the history walk gave are all this numbering
  (`docs/reader.md`, 「Numbers」); the resident turns such a number back into the account's own wherever a reply,
  an act or a fetch names it, and no ledger record is needed to understand it. A one-to-one's band room holds one
  account's numbers alone, and a supergroup's or a channel's are everyone's.
- **Which line a number names.** The number a reply, a `delete`, a `reaction`, a `pin` or an `edit` names is the
  one the receiving side holds the line under:
  - The account's number for a line, where the line is not the account's own in the ledger, is the line the account
    holds under the line's stamp.
  - In a supergroup, a channel or a one-to-one's band room the number stands as it is, and so does a number below
    zero of any room, which is the provider's numbering and turns back by its own arithmetic.
  - A positive number of a basic group the bot account reads is its own for the line the receiving side names,
    and the line was kept in a ledger in the provider's data folder (`docs/boundary-api.md`, 「Configuration」)
    with its stamp (its sender, the second it was sent in and the SHA-256 of its words, the words as an edit last
    left them) so a restart forgets none; such a number is looked for on the account by that stamp, among the
    room's lines of that second. Lines alike by stamp, as the captionless photos of one album are, are told apart
    by their order: the number names the account's line at the same place, in number order, as it holds among
    the ledger's lines of that stamp.
  - A number the ledger holds as both the bot's and an account's, a number it does not hold in a room it holds a
    line of the bot account's for, and a stamp the account holds another number of lines for than the ledger does,
    name no line:
    an act on it is refused marked `gone`, with the policy's `message_gone` and the policy's `line_unknown` or the
    resident's words, and a reply to it is refused `unreachable`. In a room the ledger holds no line of the bot
    account's for, as one the bot account does not read, every number names a line of the account and resolves
    as it reads: by itself where it is positive, by turning back where it is not.
- **While the account's resident is not connected** and cannot be started or signed in, a send of words or files is
  refused `not-ready`, so it may be made again as it is; a sign-in that needs the person, as for a code, is refused with its
  own reason, and a send that names no messenger account is refused `account-unavailable` with the policy's
  `mode_down`, naming the voice the send asked for. It is never sent by the bot instead, nor in another account.
- **A send made again goes out once.** A send that carries a `tag` names each of its parts and albums to the
  resident by the tag and its place, and the resident answers a name it already answered within a day without
  sending again.
- **The number a send answers** is the provider's number for the first message it went out as: the number
  everyone knows the line by where the room numbers for everyone, the account's own in a one-to-one's band room,
  and the account's number under the provider's numbering in a basic group the account is recorded as reading, so
  the copy the sender keeps stands under a number that cannot meet a line the bot account read. A send into a
  basic group read through another account, or through none yet, answers no number (`docs/people.md`,
  「Numbers」); where the bot account reads that group, the line's echo tells the number the bot account knows it by
  (below), and the person's edit, deletion, pin or reaction of it names that number. An act answers the number it was asked about.
- **Its echo is no message.** The bot account sees in its rooms what a person's account does there, all of it
  from the account's own number: a message it sends as a new message, an edit as an edited message, and a pin as
  the service message Telegram writes for it. Each of these a send in a person's account made is noted, in memory
  and for five minutes, by what it is (a message, an edit or a pin), its room, the account's own number, the
  number the send answered it under and the words Telegram holds for it, a pin's service message holding none.
  What the bot account reads from that number that answers a note of its own kind is that send's echo: the note
  is let go and nothing new is handed over, since the sender holds it already. In a supergroup or a channel the
  number answers the note; in any other room the words do, the oldest note first, since there the bot account
  knows the line by a number of its own. Where the send answered no number, its first message's echo is handed over
  under that number with the send's `tag`, by which the receiving side knows the message it holds, and stands in the
  ledger as any line the bot account read, so an act on it finds the account's own line. An unpin, a pin Telegram
  wrote no service message for (the message was pinned already) and an edit to the words the line already said
  show the bot account nothing, and are not noted. A part of a text that may have gone though its send failed is
  noted by its words with no number, so its echo is no new message either, and where it is the text's last part the
  echo is handed over with the send's `tag`. Anything from the account that comes while a send in it into
  its room is still going waits for that send to end, gone out or failed, before it is matched, two minutes at the
  longest, as a supervisor's bot's send is waited on (「A bot for each supervisor」).

### The avatar

A send in the `human-avatar` voice is the agent speaking in a person's account, so every word of it is marked as
the agent's by the avatar prefix, and the person's own words, in `human-reader`, never are.

- **The prefix** is the send's own `prefix`, the speaking agent's name tag the receiver hands every send, and
  nothing else: no setting of the deployment's or the policy's stands in for it. A send in the avatar's voice
  whose prefix is missing or blank is refused with the policy's `avatar_unprefixed`, so a person's account never
  says an agent's words unmarked. The mode needs nothing beyond the account's resident to stand.
- **Every message the send goes out as carries it.** Each part of a divided text begins with it, the text divided
  short enough that the part and the prefix fit one message; each album's caption begins with it, the prefix
  alone where the send has no caption, so a file sent bare is still marked. Words that already begin with the
  prefix, read without the space after it, go out as they are, never doubled.
- **The prefix reads as written**: it is put before the plain words as it stands and before the markup escaped,
  so nothing in it is read as a mark.
- **`typing` and `delete` carry no words** and so no prefix.
- **A reaction or a pin is never the avatar's.** Neither carries words, so nothing on it could mark it as the
  agent's, and it would read as the person's own: in the avatar's voice either is refused with the policy's
  `avatar_unmarked`.
- **An edit is never the avatar's.** The account cannot tell a line the avatar sent from one the person typed, so
  an edit in the avatar's voice could put the agent's words into a line read as theirs: it is refused with the
  policy's `avatar_edit`.
- **A room the bot is not in takes an avatar send only where the receiving side reads it through the account the
  send names**, listing it among the account's rooms with `read` true; elsewhere it is refused with the policy's
  `read_only` (「The rooms」).
- **A line the avatar sent is the agent's own wherever it is read back.** A message from an account's own number,
  in a room with an `identity` (a room of the bot's, or one the receiving side reads through that account), whose
  words begin with the prefix is handed over as the agent's: under the room's `identity`, in the `human-avatar`
  mode, its words as they stand, the tag on. The receiving side takes the tag off and names the agent by it,
  comparing it with every agent's name tag (bmo-receiver's `docs/messages.md`, 「The archive」), so no tag stands
  in the words a reader of the record sees. It holds on every road an account's lines come back by: the bot
  account's reading of a new message or an edit, once the echo note has gone or after a restart, and the
  resident's live reading and history walk. A line an echo note still answers is not handed over at all.
- **The prefixes read back are those the sends named,** each learnt as a send carrying it goes and kept in the
  provider's data folder, `avatar-prefixes.txt`, one a line, so a tag is recognised after a restart too. A line
  is read against the words typed under a file where it carries one, else its words, compared as written, emoji
  included; one beginning with several is read against the longest.
- **A prefixed line in a room with no `identity` is the person's own.** No avatar send goes there, so such a
  line is one the person typed, and it is handed over as theirs.
- **An unprefixed line from an account's own number is the person's own words** wherever it is read.

## The dialect: `telegram-html`

The agent's markdown becomes Telegram's HTML, read by `bmo-text` with a person's own address,
`tg://user?id=` and their number, taken as a link; what is valid there and what each mark becomes is
`docs/markup.md`. The dialect has:

| Member | Value |
|---|---|
| `limits` | text 4096, caption 1024 (both counted in UTF-16 units), album 10 pictures, file 50,000,000 bytes, the largest file the Bot API takes from a bot to send |
| `writing` | "This room shows formatting. Write markdown as the answer-shape rulebook describes: the send path turns it into this platform's own markup and escapes what has to be escaped, so never write a tag yourself. An answer folds into an expandable quote only where its send asks for a fold." |
| `foldable` | true: an answer whose send asks for a fold folds into an expandable quote where it is long enough for one, its lead and a short closing line left open |
| `convert` | markdown in, the HTML markup, the same words plain, and whether the markup says more than the plain text |
| `parts` | the markdown divided at block boundaries into pieces each of which fits one message |
| `fault` | an English reason where the markup is not sound HTML Telegram reads: a character left unescaped, a tag Telegram does not take, a tag left open, one closed that was never opened, two crossed, one nested where it may not be |
| `fold` | the folded markup, or null where the text is too short for a fold |
| `visible` | what a reader sees of the markup |

Whether a reply may fold is the sender's decision, carried to the provider as the send's `fold`, as the fixed
protocol states it. The provider applies the dialect's fold where the send asks for one and asks no output gate
of its own.

## The fold

A fold hides the body of a long message behind an expandable quote, its lead and a short closing line left
open, so a room reads the gist and opens the rest. It is for long text only: a text past 600 UTF-16 units or
more than eight lines folds where its send asks for a fold; a shorter text goes open however it was asked, since
a quote that hides three sentences, or the whole message, helps nobody. A text that asked for no fold never
folds. The dialect's own fold (the `fold` reading) answers null for a text too short.
