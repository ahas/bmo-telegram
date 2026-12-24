# The hosted tool

The provider's one hosted tool, `bmo/telegram_messages`: one chat's recent messages read through a person's
account that read it, without a room standing for it. It is placed by the deployment and registered with the tool host, the
way the receiver's rooms tools are; the manifest stands in `tools/messages/`, with the manual and the input
schema beside it.

- **The call** names `chat` (a number, or the name the reading account shows for a room it read), `max` (how many
  messages at most, fifty where absent and two hundred the most) and `since` (the earliest moment in epoch
  milliseconds, or none). The answer is newest first, each line the moment, the sender's name and number, and
  the words as they are; a picture, file, sound or other non-text line carries its kind's placeholder.
- **A name that means exactly one chat** is read at once. Where a name could mean several chats or contacts,
  the provider answers the candidates by number, name and kind, so the asker picks; the next call names the
  number.
- **One person's own turn, and their rooms alone.** The tool names the turn's agent, the turn variable
  `BMO_RUN_AGENT` or else the session record's holder, and asks the receiver's `GET /acting-account` whose
  turn it is, naming the call's room where the session record tells it, never the arguments; a turn that is
  not one person's own (`personalRound` not true) is refused before the provider is asked. The read names that
  person as `accountId`, and the provider reads only a room the account service's relation store answers they
  may view (`docs/boundary-api.md`, 「Calls made on the account service」); no account is let in otherwise, the
  platform administrator's included.
- **Nothing is sent into the chat and no room is made.** The tool reads the provider's own `GET /messages`
  route, which reads the resident's `GET /reader/messages` of a connected account that read the chat; the dialog
  list, the history walk and the record of what was seen are left as they stand.
- **Where the provider and the receiver are reached:** the tool reads `BMO_TELEGRAM_TOKEN`, `BMO_TELEGRAM_PORT`,
  `BMO_TELEGRAM_RECEIVER_URL` and `BMO_TELEGRAM_RECEIVER_TOKEN` from `env/telegram.env` under the data root the
  session record names, and calls the service on the loopback and the receiver at the root of its address; the
  port is 3220 where the file names none. A session that names no data root, an env file that does not read, or
  a port that is no number is refused saying which.
- **Under agency's key:** the tool runs in agency's turns, so both are called under
  `env/identity/agency.token` of the same data root and, where one refuses it 401 or 403, once more under the
  token above; with no key the tokens alone are used.
