# The resident: an account read on its node

The resident is the person's program, built from the bun package in `reader/` (its source in `src/person/` and the
reading machinery beside it), running on a person's node for as long as their account is read: it holds that one
Telegram account over MTProto. Where it runs, how it is started and stopped, and how the service reaches it are
`docs/people.md`; its routes and the requests it queues for the service are `docs/boundary-api.md`, 「The seam over
runs」. It reaches nothing but the loopback of its node, its own folder and Telegram.

Throughout, **the account** is the one Telegram account the resident holds, and **the account's own number** is
the number Telegram gives it, read from Telegram as the account connects: the number the account's own lines carry
as their sender, wherever they are read.

## What it is for

- **The account's one-to-ones, whole.** Every line of a one-to-one of the account's, the person's and the other
  side's, is handed over, into the one-to-one's band room (`docs/people.md`, 「Numbers」), but for the chat with the
  provider's own bot and with a supervisor's bot, which are those bots' to read.
- **A person's words in another room the bot is not in,** where the service says they are the account's to hand
  over: the receiving side lists the room among the account's with `read` true (`docs/people.md`, 「The accounts
  read」). A person's words anywhere else are the bot account's to read, or nobody's.
- **The account's own words in such a room,** whatever device they were typed on, are handed over as anyone's
  are, under the account's own number. Only the messages the resident's own sends went out as are not, since the
  sender holds them already: each is noted in memory, by its room and the number the account gave it, for five
  minutes and at most two hundred to a room, and a message of the account's own that comes while a send into its
  room is still going waits for that send to end, gone out or failed, before it is matched. In a room the bot is
  in, the account's words are the bot account's to read, and the resident hands none of them over.
- **The other bots' words.** The Bot API never shows a bot what another bot says. The resident reads every new
  message another bot writes in a room the receiving side listens to and hands it to the service, which hands it
  to the receiver as read in the `human-reader` mode. A message with no room, and one the provider's own bot
  wrote, are not read in.
- **What the Bot API will not fetch.** A picture or a file past the Bot API's ceiling for a bot, and a picture
  fetched after the fact for a turn that answers it, are fetched through the resident of an account that read the
  room and answered as bytes. In a person's one-to-one with the provider's bot it is fetched through that person's
  own account, which the service names by the room, the account's own number, and the resident asks the chat with
  the bot for it, by the number and, where the number names another line, by the second it was sent in.
- **The account's own words, and the avatar's.** A send in the person's voice, or in the avatar's behind its
  prefix, goes out in the account, never by the bot: the words and the files the bot's send would carry, its markup
  sent as HTML, the words sent plain where the account refuses the markup. The typing mark is shown, a message the
  account holds deleted for everyone, the account's own reaction put on it, a message pinned or unpinned for
  everyone and the account's own line edited, the same way. A reply the send names is found on the account by the
  message's number; one it has no line that the number names is refused `unreachable`. A line the service names by
  its stamp, the sender, the second and the hash of its words, is looked for among the room's lines of that
  second, for the account's own number for the one at its place in number order, where as many answer as the
  service names. Each send answers the numbers its
  messages went out as under the provider's numbering (「Numbers」) and the words Telegram holds for each, an edit
  the words its line now holds and a pin the number of the service message Telegram wrote for it, by which the
  service knows the bot account's sight of them as their echo.
- **The rooms of the account.** Every chat the account is in is listed, for the person to choose a room among
  them (「The rooms of the account」).
- **Contacts and conversations started.** The account's contacts are listed, and a one-to-one or a group with
  them is started in the account, which the bot cannot do (「Contacts and starting a conversation」).
- **History.** The past of the account's one-to-ones and of the rooms the receiving side names for the account is
  walked back and handed over as history (「The history walk」).
- **Who is writing and who is reachable.** People's typing and their status, which the Bot API never shows a
  bot, are heard on the account and handed to the service (「Typing and presence」).
- **How many read the account's own messages.** How far Telegram says the account's messages of a chat were read,
  which the Bot API never tells a bot, is counted per message and handed to the service (「Read counts」).
- **One chat's recent messages.** A dialog is read by its number for the supervisor's road, newest first,
  without a room standing for it and without touching the history walk or the record.
- **A room's members.** Everyone the account lists in a chat, which the Bot API never lists a bot
  (「A room's members」).
- **Profile pictures.** The pictures of every room and every sender the provider has seen that the account can
  see are kept current, and each changed one is handed to the service (「Profile pictures」).

## What it hands over

Every hand-over names the chat as the account numbers it; the service turns a one-to-one into its band room and
hands the line on under the account's `accountId` (`docs/boundary-api.md`, 「The seam over runs」).

- **A message with words only** goes as a live message.
- **A picture,** or an image sent as an uncompressed file, goes as a live message carrying its bytes, as words
  do; where the bytes could not be had, without them.
- **A message of an album** names the album by the number the first of its messages read crosses with, so
  every picture of one album is kept as one send's. The name is kept in `reader.db` for a day, so an album whose
  messages are read again after the resident restarted among them keeps it.
- **Any other file** — a document, a sound, a video, a sticker — goes at once as a live message saying
  `gathering`, its bytes following as a `gathered` patch, kept with the file's kind or not kept with the
  policy's reason.
- **A sender is named** by their first name, and where they have none, by their handle, and where they have none,
  by their number.
- **A wordless message** is handed over under the placeholder of its kind, from `policy/telegram.toml`, the
  same words the bot account's reading uses; the words a message carried go as `spokenText`. A location, a live
  one or a venue read live also goes as the context's `place`.
- **A passage a reply quotes** goes as the context's `quotedPassage` in a live message and in a line of the
  history walk, beside the answered message's number, where the reply header carries the `quote` flag, which
  Telegram sets only for a passage the sender chose, with its `quoteText`, and names no other chat's peer. A
  quote Telegram added by itself, and a reply to a message of another chat, stay a reply to the whole message.
- **Telegram's own words, their formatting, links, inline URL buttons and the sticker a message is** go as the
  context's `metadata`: `text`; `entities` in the Bot API's shape (`bold`, `italic`, `underline`, `strikethrough`,
  `spoiler`, `code`, `pre` with its language, `text_link` with its URL, `url`, `blockquote` or
  `expandable_blockquote`, and `custom_emoji`); `buttons` as `{text, url}` in row order for the inline keyboard's
  URL buttons alone, omitted where there are none; and the sticker in the bot account's reading's shape as far as
  the account can tell it: its emoji, its set's name where Telegram names it, and whether it is animated or a
  video; `null` where the message is none.
- **What happens to a message afterwards** is handed over too, as the protocol's reaction changes and deletions:
  a message deleted, and a message's reactions as the account sees them, every person it lists with the emoji
  they have on it. A supergroup or a channel numbers its messages for everyone, and a one-to-one's band room holds
  the account's numbers alone, so a message of either is named by its number; in a basic group the account
  numbers messages apart from the bot account, so a message is named by its stamp, who sent it and when, from
  what the resident saw of it while it ran. A message the resident never saw while running is named by nothing and
  is passed over.
- **Every time goes in epoch milliseconds,** as the protocol states it: Telegram's own `date` counts seconds,
  and the resident multiplies it once.
- **A message's files are listed in the message itself** where they are already gathered, and a message whose
  file is still on its way says `gathering`, its patch following.
- **Every file it hands over or fetches carries its id,** Telegram's own number for it: `photo-` and the
  photo's number, or `document-` and the document's, so the same file crosses under the same id each time.
- **A file with no name of its own** is named for what it is: a sticker by its document, a video, a round note
  or a GIF by which it was, a sound by whether it was a spoken note, each with the extension its type implies.

## Numbers

- **A supergroup or a channel numbers its messages once for everyone,** so a number of such a room crosses as it
  stands in every direction: a hand-over carries it, a send answers it, a reply or an act names it, and a fetch
  looks the line up by it.
- **A one-to-one's lines cross under the account's own numbers.** Its band room holds no other account's lines
  and no bot's, so no number there can meet another line's.
- **A basic group numbers messages per account,** and the bot account's numbers already stand on the receiving
  side for the lines it read and sent there, so a raw number of the account's could meet a different line under
  it. Every number the account gave of such a room therefore crosses as the provider's own for the line: its
  account number offset far below every number the Bot API hands out, rising with it so older lines still sort
  first, negative where the account's own is positive. The live reading's hand-overs and their gathering patches,
  the history walk and the numbers the account's sends answer all go this way; a reaction or a deletion of such a
  room is named by its stamp, as ever, and by nothing the resident never saw.
- **Such a number is turned back wherever it comes home:** before a reply's or an act's number names a line to
  the account, and before a fetch looks one up. The account's own numbers for such a room cross nowhere else.
- **Numbers the receiving side took under another numbering** still resolve, as the service's ledger says each
  one's: one recorded with the bot account's stamp is looked for by that stamp, one recorded as an account's
  stands as it is, and one it cannot tell names no line (`docs/telegram.md`, 「The account's voice」).

## Connecting

- **One connection on the account.** A session must not be used from two places at once, so the live reading, the
  history walk, the profile pictures and the account's sends share one client, and the folder's lock, naming the
  process that holds it, keeps the session to one process (`docs/people.md`, 「The program on the node」). A
  resident that finds the lock another live process's ends at once.
- **It opens the account once a run has handed it the registration** and the lock is its own.
- **The connection is kept, and a flood wait is slept through.** A connection Telegram drops is tried again as
  often as it takes, and the client's own pings tell a Telegram that has gone. An account that does not open, for
  any reason but a session Telegram no longer authorizes, is opened again after a pause that doubles from two
  seconds up to a minute, as often as it takes; a connection made before the opening failed is let go first, so no
  second client stands on the session. A
  request Telegram answers with a flood wait sleeps the wait it names, however long, and is asked again as often
  as Telegram names one.
- **The session is the folder's,** written by the sign-in run (`docs/people.md`, 「Signing a person in」) and kept
  current by the resident. A session Telegram no longer authorizes is dropped from the folder, the resident says
  so in its state and stands down.
- **Its state** says whether the account is connected, why not where it is not, and the account's own number; it
  goes to the service with every pump.
- **What came while it was not connected** is caught up once it is (「Catching up」).

## Catching up

The MTProto client hands over only what Telegram pushes while the connection stands and recovers nothing it
missed, so the resident keeps the account's update sequences itself and asks Telegram for what it missed.

- **The sequences are kept in `reader.db`:** the account's own (its pts, qts and date), which carries its
  one-to-ones and basic groups, and each channel's or supergroup's pts with the highest message number handed over
  in it. The account's own is set down from Telegram's state on its first start, and a channel never kept starts
  where its dialog stands.
- **Every pushed update goes through its sequence in order.** One the sequence already had is passed over; one
  that follows on is handed on; one beyond a gap waits half a second for the updates that fill it, and the
  sequence is caught up where they do not come.
- **Catching up asks Telegram for the difference** (`updates.getDifference`, or `updates.getChannelDifference` a
  hundred messages at a time) and hands every message and update of it on exactly as a pushed one, through the
  live reading: pictures with their bytes, albums named by their first message, files gathered.
- **It is caught up** when the account opens, a second after the connection comes back, when Telegram says a
  sequence ran too long, at a gap, and every fifteen minutes. Each channel whose dialog moved past its kept pts is
  caught up then too, so what came while the resident was not running is handed over when it starts.
- **A channel the service does not listen to** is not asked for; its sequence goes on from the newest place heard.
  One the account can no longer read is let go.
- **A channel difference run too long** is read instead as the channel's messages above the highest one handed
  over, and the sequence goes on from where the dialog stands. The account's own sequence run too long goes on
  from where Telegram says, and the log says so.
- **The kept place never passes a hand-over the service has not answered.** A hand-over that failed brings the
  sequence back below it, and the sequence is caught up again a minute later; one failing five times running is
  passed over and logged. What crosses twice this way crosses under the same number and is kept once.
- **The account's own sends** come back to it as a gap in its sequence, since their updates answer the send and
  are not pushed; the difference hands them to the live reading, which passes over the messages the resident's
  own sends went out as.

## The rooms of the account

- **Every chat in the account's dialog list** is listed on `GET /reader/dialogs`, the whole list in every folder,
  archived ones included, each under the number the account gives it and with the title the account shows for it:
  a group's or a channel's name, a person's name for a one-to-one. That is every one-to-one, with a person or a
  bot, every group and supergroup, and every channel the account may post in, whether or not the bot is in it and
  whether or not the receiving side has ever seen it. The service gives each one-to-one its band room.
- **Two dialogs are no room to speak in and are left out:** a basic group that became a supergroup, which is
  listed as the supergroup it became, and a channel the account can only read, being neither its creator nor an
  administrator who may post. The list is asked of Telegram whole and these two are left out by the resident
  itself, by what each dialog's chat says of it, not by the MTProto client's own filters.
- **The account's one-to-one with the provider's bot** is the bot's room, the bot's one-to-one with the person,
  and is listed under the account's own number, as the service numbers that room. The account's own saved
  messages are no room of the provider's and are not listed.
- **The list is read again at most every thirty seconds;** a page asked within that time is answered from the
  list last read, so walking the pages does not walk the account's dialogs each time.
- **While the account is not connected** the route answers 503 `not-ready` with the reason its state gives.

## Contacts and starting a conversation

- **The contacts are the account's contact list,** read by MTProto's `contacts.getContacts` and listed on
  `GET /reader/contacts`: each contact's number, the name the account shows for it (first and last name,
  where absent the handle with `@`, and where absent the number), whether it is a bot, and the number of the one-to-one the account has with it
  where its dialog list holds one, the chat with the provider's bot under the account's own number as in the
  rooms. The account itself and a deleted account are not listed. The list is read again at most every thirty
  seconds, as the rooms are.
- **A one-to-one is started** on `POST /reader/start` with `contactId`: a contact of the account comes to its
  chat's number and its name, and nothing is sent, since Telegram makes the chat stand at its first message. A
  number that is not a contact is answered `no-contact`.
- **A group is started** on the same route with `title` and `contactIds`, by MTProto's `messages.createChat`
  with those contacts as its members; it comes to the new group's number and the title. Every number must be a
  contact, else the first that is not is answered `no-contact` and nothing is made; what Telegram refuses is
  answered `refused` with Telegram's own words. The list of rooms is read again on the next page asked, so the
  new group is listed at once.
- **While the account is not connected** both routes answer 503 `not-ready` with the reason its state gives.

## The history walk

- **The rooms walked** are every one-to-one among the account's dialogs, on the account's first reading, and the
  rooms the service names for the account (`GET /reader/rooms`), each with the oldest message the receiving side
  holds of it. Where the service does not name them, the named rooms wait and say why; the one-to-ones are walked
  all the same. A room whose peer the account cannot resolve hands nothing over rather than every chat's history.
- **It starts a minute after the account connects,** one room at a time, each to its top before the next; a
  room whose walk reached its top is not walked again.
- **A one-to-one is walked back to its start,** from its newest line down, each line under the account's own
  number for it, so a line the live reading also handed over crosses under the same number and is kept once.
- **Another room** that numbers its messages for everyone keeps them, and its walk starts below the oldest
  message the receiving side holds. A basic group's lines cross under the provider's numbering (「Numbers」), older
  first, and only what was said before the receiving side's first message is handed over, so a message read back
  never takes a number a live message has.
- **A line's sender is named** as a live line's is (「What it hands over」), and one that is a chat or a channel by its
  title. The name of a sender whose number the line does not carry, where absent, is `unknown`, and the name of one
  whose name cannot be read is their number.
- **Progress is kept per room** in the resident's own store, `reader.db` in its folder: the lowest number reached
  and whether the top of the room's history was reached, and whether the account's one-to-ones were gathered for
  their first walk. A walk resumes where it left off, and pauses between pages of a hundred.
- **By hand,** the service's own `POST /history` (`docs/boundary-api.md`, 「This repository's own routes」), or its
  command `bmo-telegram history`, names an account and a room, and the account's resident walks that room's
  history at once on the connection it holds (`POST /history/walk`), as far as `max` messages where one is named,
  its progress kept as the walk's own. One walk by hand goes at a time on an account; a room the service does not
  name for the account is refused before the account is asked anything.
- **A room's recent past is filled by hand** the same way with `days` (`POST /history/fill`): every line said in
  those last days, newest first, is handed over as history under the number the live reading gives it, so the
  receiving side keeps the lines it lacks and leaves the ones it holds, the copies of what it sent into the room
  among them. Only a room the account numbers as the live reading does is filled: a supergroup or a channel, a
  one-to-one, or a basic group whose people are the account's to hand over; any other is refused before its past
  is read, and so is a room the service does not name. The span reaches no further back than the room's live
  reading: what the walk handed over below the receiving side's first message stands under the walk's numbers,
  and a fill reaching it would hand it over again. The walk's progress is left as it stands.
- **What a line out of the history says.** A picture says so, whether or not it was captioned; a message that
  is only words is handed over exactly as it was said. Every line with words or a picture is handed over,
  whoever said it, the account's own under the account's own number. A line's `metadata` carries Telegram's own
  words, their formatting, links and inline URL buttons as a live message's does (「What it hands over」). A fill
  also hands over a file or a sticker sent without words, under the mark the live reading gives it and without
  its bytes.

## Typing and presence

What the service tells the receiving side of them is `docs/telegram.md`, 「Typing and presence」; this is how the
resident hears them.

- **The account stands online while the resident holds it.** Telegram pushes a person's typing and a change of
  status only to a session that stands online, and a session's online status lapses unless it is renewed. So
  once the account connects the resident says it online, and again as often as Telegram's configuration asks a
  client to renew its status (its online update period, a minute where the configuration cannot be read); a
  renewal that fails is logged and the next one comes on time. Stopping, it says the account offline, waiting
  for Telegram five seconds at most. Meanwhile the account shows online to everyone its privacy settings let see
  its status. `BMO_TELEGRAM_ACCOUNTS_ONLINE` set to `false`, which reaches the resident with the registration,
  leaves every account's status to its person's own devices, and the resident then hears typing and status
  changes only while one of them keeps the account online (`docs/boundary-api.md`, 「Configuration」).
- **Which rooms tell.** The service says of each room whether its people's typing and presence are the account's
  to tell (`tells` on `POST /reader/listened`): a listened room the bot is in, the account's one-to-ones, and
  another room the bot is not in only where the receiving side lists it for the account with `read` true. The
  resident keeps each answer for thirty seconds, so a person typing on does not ask it again each time.
- **A typing action** is Telegram's update of a user typing in a private chat, a group, or a supergroup or
  channel, each naming its chat as the account numbers it. An action of writing a message (typing, recording or
  uploading a voice note, a round note, a video, a photo or a file, choosing a sticker, a contact or a place) is a
  mark `on`; a cancel action is the mark off; any other action, such as an emoji's animation or speaking in a
  call, is no mark. One whose sender is not a user, the account's own and the provider's bot's are passed over.
- **The people told of** are gathered from the rooms the service names for the account (`GET /reader/rooms`) and
  the account's one-to-ones, those whose people the service says tell: the person of a one-to-one, and a group's
  or a channel's members, as many as the account is shown, up to five hundred a room, as the profile pictures read
  them. The account itself and the provider's bot are left out.
- **A whole list** of their statuses, as each member came with it, is handed over fifteen seconds after the
  account connects and again every ten minutes, each time with the people gathered again. A person Telegram gives
  no status for, as for a bot, is left out and so stands unknown. Where the service does not name the rooms, no
  list is handed over that time.
- **A status update** of a person told of is handed over at once, one person not making a whole list; one of
  anyone else is passed over.
- **Online lapses by itself.** A status online until a moment is handed over online, and, unless another
  status comes first, offline at that moment with that moment as last seen.

## Read counts

What the service tells the receiving side of them is `docs/telegram.md`, 「Read counts」; this is how the resident
counts them.

- **Only the account's own messages are counted.** Telegram tells an account how far its outgoing messages of a
  chat were read, a private chat's and a basic group's by one update and a supergroup's or a channel's by another,
  and nothing of anyone else's messages, which are left with no count.
- **The account's own messages are kept in the resident's store,** each once, whatever device sent them, but in the
  chat with the provider's bot: the last hundred of a chat, for the last five hundred chats sent into or read. The
  resident's own sends are kept as Telegram answers them, since it pushes the sending session nothing of them;
  another device's once the resident has handed them over. A message the resident neither sent nor saw is never
  counted; one kept after its chat was read past it is counted at once, and one read but not told before the
  resident restarted as it starts.
- **A chat read up to a number counts each kept message up to it.** In a one-to-one each is read by one, told once.
  In a group the newest five read are asked of Telegram for their readers, the account left out, and each counted
  as many, at least one since somebody read it; any older one is read by one. Each time the group is read further
  those five are asked again, so a count grows as more people read; a group Telegram will not list readers for (a
  large group or a channel) is not asked again, and a message it lists none for (too old) keeps the count told
  before, or one.
- **Only a changed count is told,** in the chat's numbering as reactions are (「What it hands over」): by number,
  or by stamp in a basic group, where one the resident sent is named by the number its send answered. A chat whose
  people are not the account's to tell of, as for typing (「Typing and presence」), tells nothing, and its messages
  read are let go.
- **The counting runs apart from the update sequence,** one count at a time to a chat, a read heard meanwhile
  counted right after, so a wait Telegram sets on asking for readers holds no update back. A count the service did
  not take is told again on the chat's next read.

## One chat's recent messages

- **A route on the live account:** `GET /reader/messages?chat=<id>&max=<n>&since=<epoch ms>` answers one
  dialog's recent messages, newest first, from the connection the resident already holds; no second MTProto
  connection is opened.
- **Each line** carries the number the account gives the message, as this route reads the account's own view and
  not the receiving side's record, the sender's number and the name the account shows, the moment in epoch
  milliseconds, and the words. A message that is not words alone carries the placeholder its kind stands under in
  `policy/telegram.toml`: a picture, a file, a sound, a voice note or any other non-text.
- **`max`** is how many lines at most, fifty where none is named and two hundred the most; **`since`** is the
  earliest moment in epoch milliseconds, and no line older than it is answered.
- **A chat number the account cannot resolve is refused** `not-found` with the reason, rather than read as a
  search over every chat the account is in.
- **While the account is not connected** the route answers 503 `not-ready` with the reason its state gives.
- **No room is made and nothing is sent.** The route reads and answers; the dialog list, the history walk and
  the record of what was seen are left as they stand.

## A room's members

- **A route on the live account:** `GET /reader/members?chat=<id>` answers everyone the account lists in one
  chat, from the connection the resident already holds, each with their number and the name the account shows for
  them: first and last name, where absent the handle with `@`, and where absent the number.
- **What Telegram shows the account is what is answered:** every member of a group; every member of a supergroup
  or a channel, page after page, where the account may see them, and its administrators alone where it hides
  its members from the account. A one-to-one is its person, and the account's one-to-one with the provider's bot
  is the bot.
- **The account itself stands under its own number,** as its words do, and is added to a one-to-one, which
  Telegram answers with its person alone. A deleted account is left out.
- **A chat number the account cannot resolve is refused** `not-found` with the reason, and **while the account is
  not connected** the route answers 503 `not-ready` with the reason its state gives.
- **Nothing is kept or sent.** The route reads and answers, each time it is asked.

## Profile pictures

- **Whose picture is kept:** every room and every person the provider has seen that the account can see, the bot
  account among them, each once, as the service's record of what was seen answers for the account
  (`GET /reader/seen`). The account's one-to-one with the provider's bot, the bot's one-to-one with the person,
  stands there under the account's own number where the bot has seen it, and wears the bot's picture.
- **Which picture Telegram shows** is the number of the account's photo, for a person and a room alike, and
  nothing at all where the account shows none. Someone the account knows only as a member of a room is found
  among that room's members.
- **A picture is taken again** only when nobody has taken it yet or when the picture behind it changed. A subject
  that shows none is said to be gone.
- **One pass over everyone** starts a minute after the account connects and runs again every six hours. It takes
  what it can, counts the rest, and keeps a room and a person of one number apart. The record in the resident's
  store carries which picture each subject showed and when it was taken in epoch milliseconds. Each picture taken
  goes to the service as its bytes, and each subject that shows none any more as gone (`POST /reader/avatars`);
  the service keeps the files and serves them through the protocol's avatar routes, and tells the receiving side
  of the rooms and people whose picture changed.

## Why it is TypeScript

The resident stays on the TypeScript MTProto client, `telegram` (gramjs), because no maintained Rust library
covers what it needs: a user account's login, history reading, file download and profile pictures.

- `grammers`, the one pure-Rust MTProto client covering a user account, is archived.
- The maintained Rust options for a user account, `rust-tdlib` and `tdlib-rs`, are wrappers over TDLib, a C++
  library the service would have to build and ship, with releases far apart.
- `teloxide`, the maintained Rust Telegram library, covers the Bot API only, which the service already speaks
  itself.
