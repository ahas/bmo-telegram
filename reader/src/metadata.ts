// Telegram's own words, their formatting and links, the sticker a message is and the links of its inline
// buttons, in the bot account's reading's shape so a room draws them as it does the bot account's messages.

import { mtproto } from "./mtproto";

import type { Api } from "telegram";

export interface TelegramEntity {
  type: string;
  offset: number;
  length: number;
  url?: string;
  language?: string;
  custom_emoji_id?: string;
}

export interface TelegramButton {
  text: string;
  url: string;
}

export interface MessageMetadata {
  text: string;
  entities: TelegramEntity[];
  buttons?: TelegramButton[];
  sticker: Record<string, unknown> | null;
}

// The sticker a message is, in the bot account's reading's shape as far as the account can tell it: its emoji,
// its set's name where Telegram names one, and whether it is an animated scene or a video; null for none.
export function stickerOf(message: Api.Message): Record<string, unknown> | null {
  const { Api } = mtproto();
  const document = message.document;
  const sticker = document?.attributes.find(
    (one): one is Api.DocumentAttributeSticker => one instanceof Api.DocumentAttributeSticker,
  );

  if (document === undefined || document === null || sticker === undefined) {
    return null;
  }

  const mime = document.mimeType.toLowerCase();

  return {
    emoji: sticker.alt,
    ...(sticker.stickerset instanceof Api.InputStickerSetShortName ? { set_name: sticker.stickerset.shortName } : {}),
    is_animated: mime === "application/x-tgsticker",
    is_video: mime === "video/webm",
  };
}

// One MTProto entity in the Bot API's shape, or null for a kind the bot account's reading does not carry.
function entityOf(entity: Api.TypeMessageEntity): TelegramEntity | null {
  const { Api } = mtproto();
  const span = { offset: entity.offset, length: entity.length };

  if (entity instanceof Api.MessageEntityBold) return { type: "bold", ...span };
  if (entity instanceof Api.MessageEntityItalic) return { type: "italic", ...span };
  if (entity instanceof Api.MessageEntityUnderline) return { type: "underline", ...span };
  if (entity instanceof Api.MessageEntityStrike) return { type: "strikethrough", ...span };
  if (entity instanceof Api.MessageEntitySpoiler) return { type: "spoiler", ...span };
  if (entity instanceof Api.MessageEntityCode) return { type: "code", ...span };
  if (entity instanceof Api.MessageEntityPre) {
    return { type: "pre", ...span, ...(entity.language === "" ? {} : { language: entity.language }) };
  }
  if (entity instanceof Api.MessageEntityTextUrl) return { type: "text_link", ...span, url: entity.url };
  if (entity instanceof Api.MessageEntityUrl) return { type: "url", ...span };
  if (entity instanceof Api.MessageEntityBlockquote) {
    return { type: entity.collapsed === true ? "expandable_blockquote" : "blockquote", ...span };
  }
  if (entity instanceof Api.MessageEntityCustomEmoji) {
    return { type: "custom_emoji", ...span, custom_emoji_id: String(entity.documentId) };
  }

  return null;
}

// The URL buttons of an inline keyboard, row by row, every other button left out.
function buttonsOf(message: Api.Message): TelegramButton[] {
  const { Api } = mtproto();
  const markup = message.replyMarkup;

  if (!(markup instanceof Api.ReplyInlineMarkup)) {
    return [];
  }

  return markup.rows.flatMap((row) =>
    row.buttons.flatMap((button) => (button instanceof Api.KeyboardButtonUrl ? [{ text: button.text, url: button.url }] : [])),
  );
}

export function metadataOf(message: Api.Message, text: string): MessageMetadata {
  const buttons = buttonsOf(message);

  return {
    text,
    entities: (message.entities ?? []).flatMap((entity) => {
      const mapped = entityOf(entity);

      return mapped === null ? [] : [mapped];
    }),
    ...(buttons.length === 0 ? {} : { buttons }),
    sticker: stickerOf(message),
  };
}
