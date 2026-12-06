// The albums the account has read lately (docs/reader.md, 「What it is for」). Telegram names the messages of one
// album by a group number of its own, and the chat protocol names them by the album's first message (bmo-chat's
// `docs/contract.md`, 「Messages」), so each group is held to the first of its messages read, under the number that
// message crosses with. The messages of one album arrive together, so only the groups read last are remembered in
// memory; the store keeps each a day, so an album whose messages are read again after a restart keeps its name.

/** How many groups are remembered. */
export const keptAlbums = 64;

/** Where the groups' first messages are also kept, so an album whose messages are read again after the resident
 * restarted among them is still named by its first. */
export interface AlbumStore {
  albumFirst(chatId: number, group: string): number | null;
  setAlbumFirst(chatId: number, group: string, first: number): void;
}

export class AlbumNames {
  private readonly firsts: { chatId: number; group: string; first: number }[] = [];

  constructor(private readonly store: AlbumStore | null = null) {}

  /** The album a message of the group `group` went out in, named by the number its first message read crosses with. */
  name(chatId: number, group: string, messageId: number): number {
    const held = this.firsts.find((one) => one.chatId === chatId && one.group === group);

    if (held !== undefined) {
      return held.first;
    }

    const first = this.store?.albumFirst(chatId, group) ?? messageId;

    this.firsts.push({ chatId, group, first });
    if (first === messageId) this.store?.setAlbumFirst(chatId, group, first);

    if (this.firsts.length > keptAlbums) {
      this.firsts.shift();
    }

    return first;
  }
}
