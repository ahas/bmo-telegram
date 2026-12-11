// The passage a reply quotes (docs/reader.md, 「Reading a room」): handed over only where the sender chose it and
// the reply answers a message of the room it stands in. A quote the platform added by itself comes without the
// `quote` flag, and a reply to a message of another chat names that chat's peer.

import type { Api } from "telegram";

export function quotedPassageOf(header: Api.TypeMessageReplyHeader | undefined): string | null {
  if (header === undefined || header.className !== "MessageReplyHeader") {
    return null;
  }

  const { quote, quoteText, replyToMsgId, replyToPeerId } = header;

  if (quote !== true || replyToMsgId === undefined || replyToPeerId !== undefined) {
    return null;
  }

  return quoteText === undefined || quoteText === "" ? null : quoteText;
}
