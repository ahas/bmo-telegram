# Reading one chat's recent messages

Use `telegram_messages` when the owner asks what one chat or person said recently and that chat is not a room
of the provider's. Name the chat by its number, or by the name or handle the owner's account shows it by.

Where a name could mean several chats or contacts, the answer lists the candidates with their numbers, names
and kinds. Ask the owner which one is meant, then call again with that number.

Arguments:

- `chat` (required): the chat's number, or the name or handle the owner's account shows it by.
- `max` (optional): how many messages at most, newest first. Fifty where absent, two hundred the most.
- `since` (optional): only messages sent at or after this moment, in epoch milliseconds.

The answer is newest first. Each line carries the moment in epoch milliseconds, the sender's name and number,
and the words as they are; a picture, file, sound or other non-text line carries its kind's placeholder. A chat
the owner's account cannot resolve is refused with the reason.

The call is read-only and stands on the owner's word alone. It sends nothing into any chat and makes no room. A
call outside the owner's turn is refused.

## Setting Telegram up

- **Telegram needs two accounts in the service's settings.** The bot token speaks the answers under the bot's
  name. A reading user account, its API id and hash from my.telegram.org and a session from the service's
  sign-in, reads and lists the rooms. Without the reading account the room list stays empty.
- **A bot in a group that sees only commands, mentions and replies has its privacy mode on.** Turn it off in
  BotFather (`/setprivacy`, then Disable), then remove the bot from the group and invite it again so it takes
  effect.
- **A group room needs no new room mode to be answered.** Name the group's supervisors on the room (the
  console's room settings, or the receiver's `PUT /rooms/{roomId}/supervisors`), or let the owner's allow command
  put it on the listen list. Avatar mode answers as the owner's own account, not the bot. In a group a message
  wakes the supervisor only by its name, a reply to its message, or the open window.
