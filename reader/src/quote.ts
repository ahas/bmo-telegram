// The passage a reply quotes (docs/reader.md, 「Reading a room」): handed over only where the sender chose it and
// the reply answers a message of the room it stands in. A quote the platform added by itself comes without the
// `quote` flag, and a reply to a message of another chat names that chat's peer.

import type { Api } from "telegram";

// An optional field Telegram leaves out is read off the wire as null, the header itself among them.
export function quotedPassageOf(header: Api.TypeMessageReplyHeader | null | undefined): string | null {
  if (header?.className !== "MessageReplyHeader") {
    return null;
  }

  const { quote, quoteText, replyToMsgId, replyToPeerId } = header;

  if (quote !== true || replyToMsgId == null || replyToPeerId != null) {
    return null;
  }

  return quoteText || null;
}
