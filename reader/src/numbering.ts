// The numbering that crosses to the service (docs/reader.md, 「Numbers」, docs/telegram.md, 「The account's
// voice」): a supergroup or a channel numbers its messages once for everyone, and a one-to-one's band room holds
// this account's lines alone, so their numbers cross as they stand; a basic group numbers them per account, where
// the bot account's numbers already stand on the receiving side, so a number the account gave crosses as the
// provider's own for the line — offset far below every number the Bot API hands out, rising with the account's
// numbers so older still sorts first — and is turned back wherever a reply, an act or a fetch names one.

// Where the account's numbers of a basic group cross from: far below any number the Bot API hands out.
const providerNumberBase = -1_000_000_000;

/** Whether a room numbers its messages for everyone: a supergroup or a channel. */
export function numbersForEveryone(chatId: number): boolean {
  return String(chatId).startsWith("-100");
}

/** Whether a room is a basic group, whose messages each account numbers its own way. */
export function basicGroup(chatId: number): boolean {
  return chatId < 0 && !numbersForEveryone(chatId);
}

/** The provider's number for a line of `chatId` the account gave `ownId`: offset below every bot number in a basic
 * group, as it stands everywhere else. */
export function providerMessageId(chatId: number, ownId: number): number {
  return basicGroup(chatId) ? providerNumberBase + ownId : ownId;
}

/** The account's own number for the number `messageId` names the line by: turned back where a basic group is named
 * by a provider number, as it stands everywhere else. */
export function accountMessageId(chatId: number, messageId: number): number {
  return basicGroup(chatId) && messageId < 0 ? messageId - providerNumberBase : messageId;
}
