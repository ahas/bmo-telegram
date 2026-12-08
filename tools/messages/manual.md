# bmo/telegram_messages

Reads one chat's recent messages through a person's account that read it. It sends nothing into the chat and makes no room.
It reads for the person whose own words the turn answers, and only a chat that person may read.

## Arguments

- `chat` (required): the chat's number, or the name the reading account shows it by.
- `max`: how many messages at most, 1 to 200; default: 50.
- `since`: only messages sent at or after this moment, in epoch milliseconds; default: no bound.

```
bmo use bmo/telegram_messages --json '{"chat": "<name or number>"}'
bmo use bmo/telegram_messages --json '{"chat": "<number>", "max": 20, "since": <epoch ms>}'
```

## Answer

Text. A read opens with `<n> messages, newest first:`, then one line per message:
`<sentAt epoch ms> <sender name> (<sender number>): <words>`. A picture, file, sound or other non-text message
shows its kind's placeholder in place of words.

When the name could mean several chats or contacts, the answer is
`no chat is read from that name alone; pick one by its number:` and one line per candidate,
`<number> <name> (<kind>)`. Ask the person which one, then call again with that number as `chat`.

When the name matches no chat or contact, the answer is `no chat or contact is named`. Ask the person for the
chat's number or the exact name the account shows, then call again.

## Refusals

An answer with `isError: true` is a refusal; its text says why.

| Refusal | What to do |
|---|---|
| `A chat is read only for the person whose own words the turn answers: ...` | A turn holding several people's words reads no chat; tell them you cannot. |
| `the receiver did not say whose turn this is ...` / `the session names no agent ...` | Whose turn it is cannot be read; tell the person and stop. |
| `chat is required` / `the arguments of telegram_messages do not read` | Pass `chat`, and `max` 1 to 200. |
| `the provider refused the read (<status>): <why>` | Act on the why: a chat the person may not read, or one no account resolves, needs another name or number. |
| `the provider's token is not named ...` / `could not be called` / `did not answer` / `the provider's address does not read: ...` | The Telegram service is down or not deployed; tell the person and stop. |
| `the provider answered unreadably: ...` / `the provider answered no messages` / `the provider answered no candidates` | The service answered in a shape this tool does not read. Call once more; if it fails again, tell the person and stop. |

## Setting Telegram up

- The service needs two accounts in its settings: the bot token, which speaks under the bot's name, and a reading
  user account (API id and hash from my.telegram.org, and a session from the service's sign-in), which reads and
  lists the rooms. Without the reading account the room list is empty.
- A bot in a group that sees only commands, mentions and replies has privacy mode on: in BotFather send
  `/setprivacy`, choose Disable, then remove the bot from the group and invite it again.
- A group room needs no new room mode: name its supervisors on the room (the console's room settings, or the
  receiver's `PUT /rooms/{roomId}/supervisors`), or let the allow command add it to the listen list.
  Avatar mode answers as a person's own account, not the bot. In a group a message wakes the supervisor only by
  its name, a reply to its message, or the open window.
