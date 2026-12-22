# A person's own account

Every person reads and speaks on Telegram in their own account, and every account is read the one same way: on the node its person chose for it, through the messenger account they set in
their personal settings, with the rooms they chose to keep. No account is read another way because of whose it is.
The service holds the bot accounts alone (`docs/telegram.md`); a person's account is held by the person's program on
their node, which this document states with the road the service reaches it by. The program's own machinery, what
it reads and hands over, is `docs/reader.md`; the routes and the configuration it all stands on are
`docs/boundary-api.md`.

## The accounts read

- **The receiving side names the accounts.** The service asks the receiver's `GET /accounts?via=telegram`, every page
  of it, as it starts and again where a call names an account it does not yet read — the call is the trigger, no clock
  asks the list again (bmo-chat's `docs/protocol.md`, 「`GET /accounts`」). Each account
  listed names the person's `accountId`, the way they set it, the node it is read on, and the rooms of it the
  receiving side holds, each with whether the people's words of that room are to be read through the account.
- **An account whose way is `node` is read on the node named, and on no other.** An account listed with any other
  way is passed over, and said on the log once, again only where the way or the node it is listed with changes:
  Telegram reads a person's account through a node of theirs alone.
- **The list read whole is the one that changes anything.** The accounts and each one's rooms are kept in memory
  as the last whole list gave them. An account newly listed is started on its node; one no longer listed, or now
  naming another node, is stopped on the node it ran on, the stop asked again after a pause that doubles from two
  seconds up to a minute until it answers, for five minutes at most; and on a node it moved to it is started once
  its resident on the old node stopped, or once those five minutes have passed. An account that comes back to a
  node it is still being stopped on calls that stop off, since the resident there is the one read again. What a
  resident said of an account stands only while the account is read on that node. A list that
  fails, or whose pages do not all answer, starts nothing and stops nothing, and the next call that names an account
  it does not yet read asks again.
- **The provider's own bot is never read through a person.** The chat of a person's account with the provider's
  bot, or with a supervisor's bot, is that bot's to read (`docs/telegram.md`, 「A bot for each supervisor」): no
  line of it is handed over through an account. A file of the person's one-to-one with the provider's bot that
  the bot cannot fetch is the one thing taken through it (「Which calls take it」).

## Who reads a room

- **The relation store alone decides.** Each account that read a room is written as `owner` of
  `telegram/room:<room>` in the account service's relation store (`docs/boundary-api.md`, 「Calls made on the
  account service」), and a room's words are read for a person only where the store answers that they hold
  `viewer` on it. What an organisation or the platform reaches is the store's rule; the service keeps no rule of
  its own and treats no account apart, the platform administrator's included.

## Which calls take it

- **The provider attaches people's accounts** (bmo-chat's `docs/contract.md`, 「The account a call is for」). A call
  that carries a person's messenger account, `messengerAccount`, acts in that person's account and in no other:
  a send or an act in their voice or the avatar's, a listing of their rooms, a listing of their contacts, and a
  one-to-one or a group started for them. The receiver names the account on every send in a person's voice, the
  person's own words and an agent's words in the avatar's voice alike. A send in the voice `human-reader` or
  `human-avatar` that names no account at all is refused `account-required` by bmo-chat's base, and one that names
  an account and no messenger account of it is refused `account-unavailable` with the policy's `mode_down`: no
  person's words go out in an account nobody named, whoever's it is. A start, or a listing of rooms or
  contacts, that names an account and no messenger account of it is refused or fails the same way. A listing that
  names no account at all is the bot's own, and a start that names none is refused `account-required`
  (`docs/telegram.md`, 「Contacts and starting a conversation」).
- **A person's Telegram account is read through a node of theirs alone.** The provider declares `accountWays`
  `node`, so a person's messenger account names the node it connects from. A call that hands `own` instead is
  refused `account-unavailable`, saying that Telegram reads a person's account through their node, and nothing is tried.
- **Only an account read is acted in.** A call for an account the last whole list does not hold, or holds on another
  node, asks the list again at once — the call is the trigger — and is acted in once that list names it on the node the
  call names; an account the person has just set, or moved, is read, and acted in, by the very call that names it. A
  call for an account the list still does not hold, or while its resident on a node it left is still being stopped,
  starts no resident and signs nothing in: a send is refused `not-ready`, a start `account-unavailable` saying so,
  and a listing fails saying so.
- **A node is never stood in for.** Every call runs on the node the messenger account names, never on another
  node of the person's and never in another person's account. A send or a start that cannot run there, for
  whatever reason, the road not configured, the node service refusing or the node out of reach among them, is
  refused, a send `not-ready` and a start `account-unavailable` saying why; a listing of rooms or contacts fails saying why (bmo-chat's `docs/contract.md`,
  「The account a call is for」).
- **A read of a room, not words said in anyone's name, goes through an account that read the room:** a room's
  members, its recent messages for the supervisor's road (`docs/tools.md`), and a picture or a file fetched again.
  The service records, for each room, the accounts whose program handed a line of it over, and asks one of them
  that is connected; a basic group only through the one account it is read through, since its numbers are that
  account's (「Numbers」), and a person's one-to-one only through that person's account. A room no account read is
  answered as the bot account alone can (`docs/telegram.md`).
- **A picture or a file in a person's one-to-one with the provider's bot** that the Bot API will not hand the bot
  is fetched through that person's own account where it is read and connected, the account whose own number is the
  room's: the account sees that chat as its chat with the bot, and finds the line by the second it was sent in
  where its number does not name it. With no such account the fetch is refused as for a room no account read.
- **The account's own number** is what the account says of itself on Telegram, the number its own lines carry as
  their sender: the program reads it as it connects and hands it to the service with every exchange. It answers
  `GET /attached-person`, and it is the number the service knows the account's own words and echoes by.

## The program on the node

- **One program, carried by the service.** The person's side is a program of this repository's, `person` under
  `reader/`, built as one executable for each system a node runs, Windows and Linux on x64, and kept in the
  release's `person/`. It holds the MTProto client and reads nothing but its own folder, the values a run hands it
  and Telegram.
- **Where it stands:** a folder of its own in the node's user profile, `bmo-telegram` under the local application
  data on Windows and under `~/.local/share` on Linux, one folder for each account the node holds, named by the
  account's number. Its executable is laid there through the node service's file transfer where the node does not
  hold the one the service carries, told by its SHA-256, checked once each time the service starts reading the
  account and before each start of the resident. A resident running another program than the one carried is
  stopped first, its executable then laid, and the resident started again.
- **Two ways it runs.** A run of the program through the node service's run route does one act and ends with its
  answer (「The acts」). The same executable run as the **resident** holds the account for as long as it is read:
  its live reading, history walk, typing, presence and read counts, profile pictures and every call in the account's
  own voice
  (`docs/reader.md`).
- **One process holds a session.** A lock in the folder names the process holding the session, the resident or a
  run signing the account in, and when that process started. The lock is a folder of generations, each a file
  named by its number, the highest the lock as it stands: a process takes it by writing its file whole and linking
  it in under the next number, which one process alone can do, and one that then finds a later generation than its
  own has lost and takes its own away. Nothing is moved or removed to take a lock over, so any number of processes
  taking it at once never hold it together. The holder takes the earlier generations away, and letting go writes its
  own free and leaves it standing. A lock whose process is gone is free, and so is one whose number another process
  took since, told by when it started, or whose start can no longer be read; a lock that names no process is held
  for ten seconds after it was written, then free. A lock left by an earlier make of the program, one file in the
  folder's place, is read the same way, and cleared once its process is gone; another process clearing it at the
  same moment makes no difference. While the resident holds it every call for the account goes to the resident, never through a second
  process on the session.
- **The app registration it connects through is the deployment's,** `BMO_TG_API_ID` and `BMO_TG_API_HASH`, handed
  to each run in its environment and to the resident by the runs that reach it, kept in the resident's memory and
  written to no file on the node. A registration names the app, never the account, and every person's account
  signs in to it as to any Telegram app, so no person registers an app of their own and the provider declares no
  `registration`. The provider's bot's number reaches the resident the same way, so it knows the chat that is the
  bot's.
- **A node's folder is the person's own as the node is.** The node service runs a call only on a node whose
  owners hold the account. On a node several accounts own together, agency's 「Several accounts on one node」
  says every owner's programs read every other's files there, the session among them; the person chose that node
  for their account, and their own session is no login lent to them, so the account is read there all the same.
- **Telegram's test servers** stand in for Telegram's own where a run is handed `TG_TEST_DC`, the data centre's
  number and address as JSON, so the program can be tried with test accounts; the service hands it only where its
  own environment sets it, and the resident takes it as it takes the registration.

## The resident

- **The resident runs where the folder holds a session.** It is started by the `ensure` act, which starts it only
  where the folder holds a session and no resident answers; with no session it starts nothing and asks Telegram
  nothing, and the account waits for its sign-in (「Signing a person in」).
- **It outlives the run that started it,** being no child of that run's:
  - **On Linux and WSL** it runs as a transient unit of the user's service manager, `bmo-telegram-<account>`,
    started with `systemd-run --user`. The node's agent is itself a unit of the user's service manager with
    lingering on, and the node service's hub ends a run's tree by a signal to the run's process group, and the
    agent's own restart by its unit's control group; the transient unit is a control group and a process group of
    its own, so neither the run's end, a cancel, the hub's ceiling nor the agent's restart reaches it. It starts
    with no output to the run, so the run ends at once. On WSL it lives while the distribution runs, which the hub's
    install holds from Windows; the hub installs its agent on WSL only where systemd runs as its init.
  - **On Windows** it is created through Windows Management Instrumentation, `Win32_Process`'s `Create` with its
    window hidden. What rests on the hub's own documents is how a run ends there: the hub's agent starts a run's
    shell in a process group of its own and ends a run's tree, on a cancel, at its ceiling or when its connection
    is lost, by a forced tree kill from the run's own process. The created process is the management service's
    child, not the run's, so that tree kill does not reach it; that it also stands outside any job object the
    agent may stand in is how Windows creates such a process, which the hub's documents do not state. It lives until it stops, the person signs out or the machine restarts;
    then the next `ensure` starts it again.
- **It listens on the node's loopback alone,** on a port the system gives it, with a token of its own, both written
  with its process number to `resident.json` in its folder, readable by the user alone. Every route it serves takes
  that token. The token is `sk-bmo-` followed by random hex, made anew at each start, so it needs no rotation; a
  resident started before carries a bare one, which its runs read from the same file and which keeps working. Nothing off the node reaches it: the node service cannot call into a node, and a node cannot call
  the service.
- **It waits for the registration.** Started, it holds nothing of the app registration until a run hands it one;
  the first `ensure` or `pump` that reaches it does, and only then does it open the account.
- **It stands down on its own** after ten minutes in which no `pump` reached it: it says the account offline, lets
  the account and the lock go and ends. So an account the service stopped reading, or moved to another node,
  while the node was out of reach, or while the service itself was down, is not read on after it.

## The seam over runs

The service and the resident never reach each other directly; every exchange is a run of the program, and both
directions ride on runs (`docs/boundary-api.md`, 「The seam over runs」):

- **A call of the service's on the account** is one `relay` run: the program carries one request, a method, a
  route of the resident's and its JSON body, to the resident over the loopback, and ends with the resident's
  answer. A body too large to hand in the run's environment goes up first as a file through the node service's
  file transfer; an answer too large for the run's output is read back from its file by a download.
- **What the resident asks of the service** waits in its queue: the hand-overs and their gathering patches, the
  questions of whether a room is listened to and of the history walk's rooms, the reactions and deletions, the
  typing marks, presence and read counts, the record of what was seen, and the pictures it keeps current. A
  `pump` run takes the requests queued, waiting up to twenty seconds for one to come, and hands the resident the
  answers to the requests the last pump took.
- **The service pumps each account in a loop of its own,** dispatching every request taken to its own handlers for
  that account, then handing the answers back with the next pump. A pump that fails is tried again after a pause
  that doubles from two seconds up to a minute, and the failure is said on the log once, until a pump goes again.
  A pump that finds no resident answering asks `ensure` before the next, and pumps again after the same doubling
  pause, so a resident that answers `ensure` and not the pump is not asked back to back.
- **The hub is given a quiet moment.** The node service's hub orders its agent onto a new build only while no run
  goes on the node, which it asks at each of its pings, every fifteen seconds. So every ten minutes the loops of
  every account on one node hold off pumping together for twenty seconds, one window the node's accounts share,
  and no loop starts a pump that could still be waiting when the window opens; what the residents queue meanwhile
  waits for the next pump. A run the hub's update or a dropped connection ends is a failed pump, and the loop goes
  on as after any failure.
- **A request is answered at least once.** The resident keeps each request until an answer for it comes back, and
  every pump takes every request not answered yet, oldest first, so a request a lost run or a restarted service
  took is taken again. The service's handlers take a request repeated as they take it once.
- **The resident's state** comes with every pump: whether the account is connected, why not where it is not, and
  the account's own number. The service counts an account connected while its last pump said so and the pump
  after it has not failed.
- **Stopping** is the `stop` run: the program asks the resident to stop, which says the account offline and lets
  the account and the lock go, and ends a resident that does not within ten seconds. Only the resident is ever
  ended: a sign-in run holding the lock is left to end by itself.

## Signing a person in

- **A person's account signs in once, with the code Telegram sends to their app.** The provider declares `signIn`
  (bmo-chat's `docs/contract.md`): the secret `telegram-sign-in` in the person's own secret space, with the fields
  `phone`, their number with its country code, `code`, the login code, and `password`, the account's two-step
  password where it has one. The console asks them on the person's messenger account and keeps them there; the
  service reads the secret for each sign-in run from `users/<account>/telegram-sign-in` under the secret store's
  folder `BMO_TELEGRAM_PEOPLE_SECRETS` names, and hands it to the run, never writing, logging or answering a
  value. A person who keeps none is handed none; a secret that stands but does not read stops the call saying so.
  The console writes the secret a field at a time, so the code is typed alone once it comes (the web unit's
  `docs/web.md`, 「Settings」, the messengers section).
- **Signing in is a call's, never the loop's.** The service's loop for an account asks nothing of Telegram while
  the folder holds no session. A call for the account, a send, a listing or a start, made while no resident
  answers, is preceded by one `sign-in` run, under the folder's lock; once it answers the account signed in, the
  service starts the resident and the call goes to it.
- **The first call with no session on the node asks Telegram for a code.** The run asks Telegram to send a login
  code to the phone number, keeps what the code is to be checked against in its folder, and the session the code
  was asked on beside it, apart from the session the resident reads: a session Telegram has not authorized yet is
  read by nothing but the next sign-in run, so no resident starts on it and nothing drops it while the code is on
  its way. It notes the code the secret holds then as spent, and the call is refused `account-unavailable` with the policy's `code_sent`: the person types the
  code Telegram sent into the code field of their messenger account, the one step a person does.
- **A code is asked for once a day at most.** Telegram lets a number try to sign in only a few times a day before
  it answers with a flood wait until the next, so calls made while the code is not typed yet answer `code_sent`
  again without asking Telegram, and a new code is asked for only a day after the last, or once Telegram calls the
  one typed expired, or the phone number changes.
- **The next call signs in with the code,** and the two-step password where Telegram asks for one, and keeps the
  session in the node's folder. A code already tried, the one noted as spent, is not tried again; a code Telegram
  calls wrong is noted as spent and refused `code_wrong`; one Telegram calls expired asks for a new code as the
  first call did. An account that asks for a two-step password the secret does not hold is refused
  `password_needed`, and one Telegram calls wrong `password_wrong`.
- **A secret that names no phone number** is refused `sign_in_missing`, naming the field, and nothing is asked of
  Telegram.
- **A flood wait is not slept through by a run.** Where Telegram asks a sign-in run to wait longer than five
  seconds, the run ends saying how long, and the call is refused with the policy's `flood`.
- **The session stays on the node** and nowhere else: a session Telegram no longer authorizes is dropped there by
  whichever process meets it, the resident then standing down, and the next call asks for a code again.

## Numbers

- **Groups, supergroups and channels keep Telegram's numbers.** They are one chat for everyone in them, so a
  group a person's account is in is the same room as another account's or the bot's in it.
- **Every person's one-to-one is a room of its own,** whoever the person. Telegram numbers a private chat by the
  other person, the same number in every account, so each account's one-to-one with someone is given a room
  numbered in a band Telegram numbers no chat in, below the supervisors' bots' one-to-ones, kept in the provider's
  data folder as `person-rooms.jsonl`, one record a room, so a restart gives it the room it had. The record names
  the account, the chat as that account numbers it and the title. Every one-to-one read through a person's account
  stands in its band room, its past carried in by the history walk; a room under the other person's own Telegram
  number is that person's private chat with the bot.
- **A one-to-one kept under the other person's number** is told to the receiving side as a room moved (bmo-chat's
  `docs/contract.md`, 「A room given another number」): from the other person's number to the band room, the
  numbers below zero of its lines reading a billion higher, which is how far below the account's own they stood.
  Every one-to-one of the record is told as the service starts, one given its room later as it is, and one the
  receiving side did not take again a minute on; a room it holds nothing under is nothing to it. Passed over are a
  person who wrote to the bot, whose number is their private chat with it, a person two accounts have a one-to-one
  with, since which of them was read under that number is not known, an account's own number and the bots'.
- **An account's own number is its person's chat with the bot** wherever the account's resident names it, in a
  listing, a contact or a picture (`docs/reader.md`), so it is given no band room. One given it before is let go, and
  told to the receiving side as a room moved to the account's own number, with no line's number shared.
- **Its past is carried into it from Telegram.** On an account's first reading, every one-to-one among its dialogs
  is walked back to its start by the history walk and handed over as `history` into its band room, which the
  receiving side keeps as a one-to-one of a set account, by the person's keeping choice; the walk's progress is
  kept in the node's folder, so it is done once (`docs/reader.md`, 「The history walk」).
- **A person's room answers as a one-to-one of theirs,** as `GET /rooms/{roomId}` and every hand-over shape it
  (`docs/telegram.md`, 「The rooms」). Until the receiving side reads it, listing it among the account's rooms with
  `read` true, which it does once the room is added through that account, it is read-only: `privateTo` the
  account's contact, by which the receiving side names a one-to-one, no `identity`, and `human-reader` alone. Once
  it reads it, it can be answered in the avatar: `identity` the account's own number, the sender number the
  account's own words carry there, `human-reader` and `human-avatar`, and no `privateTo`, since the person in it
  speaks with the account's person and not with the agent. A send into it goes to the chat it records, and only
  for the account that holds it; any other send into it is refused `read-only` with the policy's `read_only`.
- **A basic group is read through one account alone.** Telegram numbers a basic group's messages for each account
  apart, so the lines of one cross under the provider's own numbering for that account (`docs/reader.md`,
  「Numbers」), and the first account whose program handed a line of it over is the one it is read through: the
  service records it in the data folder, and what another account's program hands over of that group is passed
  over, so two accounts' numbers never meet in one room. Only a hand-over records it: a send claims no group. Another
  account's sends still go into it, and so does a send into a group no account is recorded as reading yet, but
  neither answers a number, and a reply or an act it names there is pointed at the line by its stamp where the service's ledger holds
  one, and refused `unreachable` or marked `gone` where it does not: a number of the provider's numbering is the
  reading account's, and turned back in another account it would name another line.
- **A group a person started is kept too,** under Telegram's own number for it and in the same file, so the room
  answers afterwards as a group where neither the bot nor an account's dialog list knows it yet.
- **Message numbers:** a line of a person's one-to-one crosses under the number the account gave it, which no other
  account's numbers meet in its band room; a supergroup's or a channel's under Telegram's; a basic group's under the
  provider's numbering for the account that reads it, and a send of any other account there, or of any account
  before one reads it, answers none.
- **A contact's room** is the account's one-to-one with it, its band room, given the first time it is listed where
  the account already has a chat with it, else null; a one-to-one started is given its room then.
