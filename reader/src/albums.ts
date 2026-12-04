// The albums the account has read lately (docs/reader.md, 「What it is for」). Telegram names the messages of one
// album by a group number of its own, and the chat protocol names them by the album's first message (bmo-chat's
// `docs/contract.md`, 「Messages」), so each group is held to the first of its messages read, under the number that
// message crosses with. The messages of one album arrive together, so only the groups read last are remembered.

/** How many groups are remembered. */
export const keptAlbums = 64;

export class AlbumNames {
  private readonly firsts: { chatId: number; group: string; first: number }[] = [];

  /** The album a message of the group `group` went out in, named by the number its first message read crosses with. */
  name(chatId: number, group: string, messageId: number): number {
    const held = this.firsts.find((one) => one.chatId === chatId && one.group === group);

    if (held !== undefined) {
      return held.first;
    }

    this.firsts.push({ chatId, group, first: messageId });

    if (this.firsts.length > keptAlbums) {
      this.firsts.shift();
    }

    return messageId;
  }
}
