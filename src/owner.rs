//! A send in the person's account (docs/telegram.md, 「The account's voice」, 「The avatar」): the words in the parts
//! and the markup the bot's send would take, and files gathered into the albums Telegram takes, each sent
//! through the account's resident and noted, so the bot account's sight of it is known as its echo; the
//! typing mark, a delete, and the person's own reaction, pin and edit, the edit and the pin noted as well. The
//! person's own words go as they are, the avatar's behind its prefix. The message a reply or an act names reaches
//! the person's account under that account's own number, the bot account's numbers looked up by the line's stamp.
//! What the person's account refuses comes back as the resident said it; a send that certainly put nothing out is
//! answered `not-ready`, and one that may have gone is noted for its echo.

use std::path::Path;

use bmo_chat::{
  AlbumItem, ChatFailure, ChatMention, ChatRefusal, ChatSend, ChatSendRequest, ChatSendResult, ChatSent,
  ChatVoice, FileItem, MissedPicture, MissedPictureReason,
};
use bmo_text::js;
use telegram_dialect::ALBUM_LIMIT;

use crate::compose::{
  Part, Said, avatar_caption, avatar_text_parts, caption, mentioning, quoted_or_written, text_parts,
};
use crate::echoes::{Echoes, OwnerAct};
use crate::files::{audio_type, sound_head};
use crate::lines::Line;
use crate::pictures::Picture;
use crate::policy::{POLICY, fill};
use crate::provider::wire_name;
use crate::reader::{AsOwner, NotCarried, ReaderClient};
use crate::send::{Sent, Speaker, refused, sent};

/// What Telegram makes of a file, by its own type, or by its name where none came with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
  Photo,
  Animation,
  Video,
  Audio,
  Document,
}

/// A file's media type in lower case: its own, or its name's where none came with it, empty where neither says.
pub fn media_type(mime: &str, name: &str) -> String {
  let given = mime.trim().to_lowercase();

  if given.is_empty() {
    mime_guess::from_path(name).first_raw().unwrap_or_default().to_owned()
  } else {
    given
  }
}

/// A file's kind: a JPEG or a PNG a photo, a GIF an animation, any other image a file kept whole, a video a
/// video, a sound an audio, everything else a document.
pub fn kind_of(mime: &str, name: &str) -> Kind {
  match media_type(mime, name).as_str() {
    "image/gif" => Kind::Animation,
    "image/jpeg" | "image/jpg" | "image/png" => Kind::Photo,
    video if video.starts_with("video/") => Kind::Video,
    audio if audio.starts_with("audio/") => Kind::Audio,
    _ => Kind::Document,
  }
}

/// Which files Telegram lets stand together in one album: pictures and videos, documents, sounds. It mixes none
/// of the three and takes an animation into none of them.
pub fn album_kind(kind: Kind) -> Option<u8> {
  match kind {
    Kind::Photo | Kind::Video => Some(0),
    Kind::Document => Some(1),
    Kind::Audio => Some(2),
    Kind::Animation => None,
  }
}

/// The files of one send gathered into the albums Telegram takes, the way a phone sends several at once: each
/// kind of album holds every file of its kind up to `limit`, an animation goes alone, and the albums go in the
/// order their first file was attached.
pub fn albums<T: Clone>(files: &[T], kind: impl Fn(&T) -> Kind, limit: usize) -> Vec<Vec<T>> {
  let mut albums: Vec<Vec<T>> = vec![];
  let mut open: Vec<(u8, usize)> = vec![];

  for file in files {
    let joined = album_kind(kind(file)).and_then(|of| {
      open
        .iter()
        .find(|(open_kind, _)| *open_kind == of)
        .map(|(_, at)| *at)
        .filter(|at| albums[*at].len() < limit)
    });

    if let Some(at) = joined {
      albums[at].push(file.clone());
      continue;
    }

    albums.push(vec![file.clone()]);

    if let Some(of) = album_kind(kind(file)) {
      open.retain(|(open_kind, _)| *open_kind != of);
      open.push((of, albums.len() - 1));
    }
  }

  albums
}

/// A size as a person reads it, in megabytes: to one place below ten, whole above.
pub fn megabytes(size: u64) -> String {
  let mib = 1024.0 * 1024.0;
  let places = if size < 10 * 1024 * 1024 { 1 } else { 0 };

  fill(&POLICY.owner.megabytes, &[("megabytes", &format!("{:.*}", places, size as f64 / mib))])
}

/// Why a file is refused before anything goes: it holds nothing, or it is past the ceiling.
pub fn refusal(name: &str, size: u64) -> Option<String> {
  let owner = &POLICY.owner;

  if size == 0 {
    return Some(fill(&owner.empty_file, &[("name", name)]));
  }

  (size > owner.largest_bytes).then(|| {
    fill(
      &owner.too_large,
      &[("name", name), ("size", &megabytes(size)), ("largest", &megabytes(owner.largest_bytes))],
    )
  })
}

/// The words typed beside the files, with every line break a single line feed.
pub fn caption_of(field: Option<&str>) -> String {
  js::trim(&field.unwrap_or_default().replace("\r\n", "\n").replace('\r', "\n")).to_owned()
}

/// The message a text answers and the passage of it the text quotes, where it quotes one.
#[derive(Debug, Clone, Copy, Default)]
pub struct Answering<'a> {
  pub reply_to: Option<i64>,
  pub quote: Option<&'a str>,
}

// The names the person's account refuses a send by: while it is not connected, where it holds no line under the
// number an act names, and where the line an edit names is not its own.
const UNAVAILABLE: &str = "unavailable";
const GONE: &str = "gone";
const NOT_OWN: &str = "not-own";
// The name the account refuses a quote by: the message does not hold the passage, or Telegram turned it down.
const QUOTE_REFUSED: &str = "quote-refused";

/// The refusal of a send in a person's account that certainly put nothing out, so it may be made again as it is;
/// the refusal holds no reason, which goes to the journal.
pub(crate) fn not_ready(why: &str) -> ChatRefusal {
  eprintln!("telegram: nothing of a send in a person's account went out: {why}");

  ChatRefusal::NotReady {
    label: POLICY.telegram.label.clone(),
  }
}

// One item of the person's album as a file: one handed over as it is, one named by an address read where a
// picture of the bot's may be read from.
async fn file_of(
  speaker: &Speaker,
  root: Option<&Path>,
  item: &AlbumItem,
) -> Result<FileItem, MissedPicture> {
  let picture = Picture::of(root, item)?;

  if let AlbumItem::File(file) = item {
    return Ok(file.clone());
  }

  let (bytes, mime) = speaker.picture_bytes(&picture).await.map_err(|_| MissedPicture {
    address: picture.address.clone(),
    reason: MissedPictureReason::Unfetched,
  })?;
  let name = picture.address.rsplit('/').next().unwrap_or_default().to_owned();

  Ok(FileItem {
    name,
    mime,
    bytes: bytes.into(),
  })
}

// One file of the person's album, kept for sending or missed for why it cannot go: no bytes to read at all, or a
// size Telegram refuses. The size is asked of the file where it stands, so none is read whole to count it.
async fn refused_size(file: FileItem) -> Result<FileItem, MissedPicture> {
  let detail = match file.bytes.size().await {
    Err(why) => Some(why.to_string()),
    Ok(size) => refusal(&file.name, size),
  };

  match detail {
    Some(detail) => Err(MissedPicture {
      address: file.name,
      reason: MissedPictureReason::Platform { detail },
    }),
    None => Ok(file),
  }
}

// What a number of the room names on the person's account: the account's own number for the line, why it names
// none, or the resident's refusal of another kind.
enum Named {
  Held(i64),
  Unnamed(String),
  Refused(ChatRefusal),
}

/// The person's account as one send uses it: the bot account's sending, for where a picture is read from and the
/// record of rooms sent into; the resident the person's account is reached through; the notes of what went; the
/// voice the send was asked in; and the prefix its words go behind, none for the person's own words.
pub struct OwnerVoice<'a> {
  pub speaker: &'a Speaker,
  pub reader: &'a ReaderClient,
  /// The chat the account knows the room by: a one-to-one's own chat for its band room, a group's own number.
  pub chat: i64,
  /// Whether the numbers the account's sends answer stand in the room: false in a basic group read through another
  /// account, where the provider's numbering is that account's (docs/people.md, 「Numbers」).
  pub numbers_own: bool,
  pub echoes: &'a Echoes,
  pub voice: ChatVoice,
  pub prefix: Option<&'a str>,
  /// The send's own tag, which the echo of what it made carries where the send answers no number.
  pub tag: Option<&'a str>,
}

impl OwnerVoice<'_> {
  // What the person's account refused, as the provider refuses it: the voice not running, a message no longer
  // there, a line not the person's own, or the account's own words.
  fn refusal(&self, name: &str, error: &str) -> ChatRefusal {
    match name {
      UNAVAILABLE => POLICY.mode_down(&wire_name(&self.voice), Some(error)),
      GONE => POLICY.message_gone(error),
      NOT_OWN => POLICY.not_own_line(),
      _ => POLICY.refused(error),
    }
  }

  // What the number `message_id` of the room names on the person's account (docs/telegram.md, 「The account's
  // voice」): the number as it stands where it is the account's own, else the line the bot account's number was
  // kept with, looked for on the account by its stamp and its place among the lines of that stamp.
  async fn named(&self, chat_id: i64, message_id: i64) -> Result<Named, NotCarried> {
    let (stamp, place, of) = match self.speaker.lines.line(chat_id, message_id) {
      Line::Owners if message_id < 0 && !self.numbers_own => {
        return Ok(Named::Unnamed(POLICY.refusals.line_unknown.clone()));
      }
      Line::Owners => return Ok(Named::Held(message_id)),
      Line::Unknown => return Ok(Named::Unnamed(POLICY.refusals.line_unknown.clone())),
      Line::Bots { stamp, place, of } => (stamp, place, of),
    };

    Ok(match self.reader.owner_line(self.chat, &stamp, place, of).await? {
      AsOwner::Sent(Some(own)) => Named::Held(own),
      AsOwner::Sent(None) => Named::Unnamed(POLICY.refusals.line_unknown.clone()),
      AsOwner::Refused { name, error } if name == GONE => Named::Unnamed(error),
      AsOwner::Refused { name, error } => Named::Refused(self.refusal(&name, &error)),
    })
  }

  // The person's account's number for the message an act names, or the act refused: marked gone where the number
  // names no line there.
  async fn acted_on(
    &self,
    chat_id: i64,
    message_id: i64,
  ) -> Result<Result<i64, ChatSendResult>, NotCarried> {
    Ok(match self.named(chat_id, message_id).await? {
      Named::Held(own) => Ok(own),
      Named::Unnamed(why) => Err(refused(POLICY.message_gone(&why))),
      Named::Refused(refusal) => Err(refused(refusal)),
    })
  }

  // The person's account's number for the message a send answers, or the send refused where it names no line
  // there, rather than sent without the reference.
  async fn answering(&self, chat_id: i64, reply_to: Option<i64>) -> Result<Option<i64>, ChatSendResult> {
    let Some(reply_to) = reply_to else {
      return Ok(None);
    };
    // The lookup sends nothing, so a send it stops has put nothing out.
    let named = match self.named(chat_id, reply_to).await {
      Ok(named) => named,
      Err(why) => return Err(refused(not_ready(&why.to_string()))),
    };

    match named {
      Named::Held(own) => Ok(Some(own)),
      Named::Unnamed(why) => Err(refused(POLICY.refused(&why))),
      Named::Refused(ChatRefusal::AccountUnavailable { detail, .. }) => Err(refused(not_ready(&detail))),
      Named::Refused(refusal) => Err(refused(refusal)),
    }
  }

  // A message the send went out as, noted for its echo: the first of them with the send's tag where the room's numbers
  // are another reading's, so the number the bot account reads it by is told.
  fn note_said(&self, chat_id: i64, id: Option<i64>, words: &str, first: bool) {
    let tag = self.tag.filter(|_| first && !self.numbers_own).map(str::to_owned);

    self.echoes.noted_for(OwnerAct::Said, chat_id, id, words, tag);
  }

  // What names one part or album of the send to the resident, which puts each name out once.
  fn key(&self, place: impl std::fmt::Display) -> Option<String> {
    self.tag.map(|tag| format!("{tag}:{place}"))
  }

  // The markdown in the parts it goes out in, behind the prefix where there is one.
  fn parts(&self, markdown: &str, fold: bool) -> Vec<Part> {
    match self.prefix {
      Some(prefix) => avatar_text_parts(prefix, markdown, fold),
      None => text_parts(markdown, fold),
    }
  }

  // A caption's markdown as it goes with an album, behind the prefix where there is one.
  fn caption(&self, markdown: &str) -> Part {
    match self.prefix {
      Some(prefix) => avatar_caption(prefix, markdown),
      None => caption(markdown),
    }
  }

  /// One send in the person's account: words, a picture, a file, a sound or an album, each as the bot's send
  /// would carry it, a voice as a sound under its caption or the words it says, the typing mark, a delete, or a reaction, a pin or an edit in the person's own voice; any
  /// other verb refused.
  pub async fn send(&self, request: &ChatSendRequest) -> Sent {
    let room = request.room_id;
    let reply_to = request.reply_to_message_id;

    match &request.send {
      ChatSend::Text {
        text,
        silent,
        fold,
        mentions,
      } => {
        let answering = Answering {
          reply_to,
          quote: request.quoted_passage.as_deref(),
        };

        self.say(room, text, mentions, *silent, *fold, answering).await
      }
      ChatSend::Album { items, caption } => self.album(room, items, caption.as_deref(), reply_to).await,
      ChatSend::Photo { image_url, caption } => {
        let items = [AlbumItem::Address {
          address: image_url.clone(),
        }];

        self.album(room, &items, caption.as_deref(), reply_to).await
      }
      // A document is kept whole as a file, whatever its name says it is.
      ChatSend::Document { bytes, file_name } => {
        let items = [AlbumItem::File(FileItem {
          name: file_name.clone(),
          mime: "application/octet-stream".to_owned(),
          bytes: bytes.clone(),
        })];

        self.album(room, &items, None, reply_to).await
      }
      ChatSend::Audio { audio, file_name } => {
        let items = [AlbumItem::File(FileItem {
          name: file_name.clone(),
          mime: audio_type(&sound_head(audio).await).1.to_owned(),
          bytes: audio.clone(),
        })];

        self.album(room, &items, None, reply_to).await
      }
      ChatSend::Voice {
        audio,
        said,
        caption,
        ..
      } => {
        let (extension, mime) = audio_type(&sound_head(audio).await);
        let items = [AlbumItem::File(FileItem {
          name: format!("voice.{extension}"),
          mime: mime.to_owned(),
          bytes: audio.clone(),
        })];
        let words = caption.as_deref().filter(|caption| !caption.trim().is_empty()).unwrap_or(said);

        self.album(room, &items, Some(words), reply_to).await
      }
      ChatSend::Typing { on } => self.typing(*on).await,
      ChatSend::Delete { message_id } => self.delete(room, *message_id).await,
      ChatSend::Reaction { message_id, emoji } => match self.voice {
        ChatVoice::HumanAvatar => Ok(refused(POLICY.avatar_unmarked(&wire_name(&request.send.kind())))),
        _ => self.reaction(room, *message_id, emoji).await,
      },
      ChatSend::Pin {
        message_id,
        on,
        silent,
      } => match self.voice {
        ChatVoice::HumanAvatar => Ok(refused(POLICY.avatar_unmarked(&wire_name(&request.send.kind())))),
        _ => self.pin(room, *message_id, *on, *silent).await,
      },
      ChatSend::Edit { message_id, text } => match self.voice {
        ChatVoice::HumanAvatar => Ok(refused(POLICY.avatar_edit())),
        _ => self.edit(room, *message_id, text).await,
      },
      other => Ok(refused(POLICY.owner_verb(&wire_name(&other.kind())))),
    }
  }

  /// The markdown said in the room through the resident in the parts the dialect divides it into, each person
  /// it names a mention, behind the prefix where there is one, each in its markup and as its plain text where the account refuses the markup,
  /// the first answering the message named and quoting the passage of it named: the message the first part went
  /// out as. Where the account cannot quote the passage nothing has gone out, and the words go again as a whole
  /// reply with the passage written into them as a markdown quote. A part that does not go ends the send there:
  /// refused where nothing has gone out, and failed once a part has.
  pub async fn say(
    &self,
    chat_id: i64,
    markdown: &str,
    mentions: &[ChatMention],
    silent: bool,
    fold: bool,
    answering: Answering<'_>,
  ) -> Sent {
    let Answering { reply_to, quote } = answering;
    let reply_to = match self.answering(chat_id, reply_to).await {
      Ok(reply_to) => reply_to,
      Err(refusal) => return Ok(refusal),
    };
    let named = mentioning(markdown, mentions);
    let passage = quote.filter(|passage| !passage.is_empty() && reply_to.is_some());

    let said = quoted_or_written(&named, passage, |markdown, quote| async move {
      // The passage written into the words divides them anew, so its parts go under names of their own.
      let written = passage.is_some() && quote.is_none();

      self
        .parts_said(chat_id, &markdown, silent, fold, Answering { reply_to, quote }, written)
        .await
    })
    .await?;

    Ok(said)
  }

  // The parts said, the first with the quote where there is one; a quote the account refuses is the quote refused,
  // with nothing gone out.
  async fn parts_said(
    &self,
    chat_id: i64,
    markdown: &str,
    silent: bool,
    fold: bool,
    answering: Answering<'_>,
    written: bool,
  ) -> Result<Said, ChatFailure> {
    let parts = self.parts(markdown, fold);
    let mut first = None;

    for (at, part) in parts.iter().enumerate() {
      let pinned = if first.is_none() { answering.reply_to } else { None };
      let quoted = answering.quote.filter(|_| first.is_none());
      let key = self.key(format_args!("{}{at}", if written { "w" } else { "" }));
      let went = match self.reader.owner_say(self.chat, part, silent, pinned, quoted, key.as_deref()).await
      {
        Ok(went) => went,
        Err(why) if why.unsent && first.is_none() => {
          return Ok(Said::Went(refused(not_ready(&why.to_string()))));
        }
        Err(why) => {
          // The part may have gone: its echo is known by its words, and where no part follows it tells the whole
          // send went, so it carries the send's tag.
          if !why.unsent {
            let tag = self.tag.filter(|_| at + 1 == parts.len()).map(str::to_owned);

            self.echoes.noted_for(OwnerAct::Said, chat_id, None, &part.plain, tag);
          }

          return Err(why.into());
        }
      };

      match went {
        // The number the resident answered is the provider's own for the line where the room numbers per
        // account (docs/reader.md, 「Numbers」): the copy the sender keeps stands under it, and the echo note
        // matches such a room's lines by their words.
        AsOwner::Sent(went) => {
          self.note_said(chat_id, went.message_id, &went.words, first.is_none());
          self.speaker.spoke_in(chat_id);
          first.get_or_insert(went.message_id);
        }
        AsOwner::Refused { name, .. } if quoted.is_some() && name == QUOTE_REFUSED => {
          return Ok(Said::QuoteRefused);
        }
        AsOwner::Refused { name, error } if first.is_none() && name == UNAVAILABLE => {
          return Ok(Said::Went(refused(not_ready(&error))));
        }
        AsOwner::Refused { name, error } if first.is_none() => {
          return Ok(Said::Went(refused(self.refusal(&name, &error))));
        }
        AsOwner::Refused { name, error } => {
          return Err(
            format!("the send stopped after part of it went out: {}", self.refusal(&name, &error)).into(),
          );
        }
      }
    }

    Ok(Said::Went(ChatSendResult::Sent(ChatSent {
      message_id: first.flatten().filter(|_| self.numbers_own),
      missed: Vec::new(),
    })))
  }

  /// The files sent through the resident as the albums Telegram takes, the caption in its markup and the reply
  /// with the first, every album's caption behind the prefix where there is one. A file that holds nothing or is
  /// past the ceiling is missed before anything goes; an album the account would not take is missed by every file
  /// in it and stops none after it. The message the first file went out as.
  pub async fn album(
    &self,
    chat_id: i64,
    items: &[AlbumItem],
    caption_field: Option<&str>,
    reply_to: Option<i64>,
  ) -> Sent {
    let reply_to = match self.answering(chat_id, reply_to).await {
      Ok(reply_to) => reply_to,
      Err(refusal) => return Ok(refusal),
    };
    let speaker = self.speaker;
    let root = speaker.sending.picture_root.as_deref();
    let first_caption = self.caption(&caption_of(caption_field));
    let bare = self.caption("");
    let mut missed = Vec::new();
    let mut files = Vec::new();

    for item in items {
      let taken = match file_of(speaker, root, item).await {
        Ok(file) => refused_size(file).await,
        Err(one) => Err(one),
      };

      match taken {
        Ok(file) => files.push(file),
        Err(one) => missed.push(one),
      }
    }

    let mut first: Option<i64> = None;
    let mut went_any = false;

    for (at, album) in
      albums(&files, |file| kind_of(&file.mime, &file.name), ALBUM_LIMIT).iter().enumerate()
    {
      let (said, pinned) = if at == 0 { (&first_caption, reply_to) } else { (&bare, None) };

      let key = self.key(at);
      let went = match self.reader.owner_album(self.chat, album, said, pinned, key.as_deref()).await {
        Ok(went) => went,
        Err(why) if why.unsent && !went_any => return Ok(refused(not_ready(&why.to_string()))),
        Err(why) => return Err(why.into()),
      };

      match went {
        AsOwner::Refused { name, error } if !went_any && name == UNAVAILABLE => {
          return Ok(refused(not_ready(&error)));
        }
        AsOwner::Sent(went) => {
          went_any = true;
          self.speaker.spoke_in(chat_id);

          for (place, one) in went.iter().enumerate() {
            self.note_said(chat_id, one.message_id, &one.words, at == 0 && place == 0);
          }

          first = first.or(went.into_iter().find_map(|one| one.message_id));
        }
        AsOwner::Refused { name, error } => {
          let detail = match self.refusal(&name, &error) {
            ChatRefusal::Platform { detail, .. } | ChatRefusal::AccountUnavailable { detail, .. } => detail,
            other => other.to_string(),
          };

          missed.extend(album.iter().map(|file| MissedPicture {
            address: file.name.clone(),
            reason: MissedPictureReason::Platform {
              detail: detail.clone(),
            },
          }));
        }
      }
    }

    if !went_any && !missed.is_empty() {
      return Ok(refused(ChatRefusal::NoPictureSent {
        label: POLICY.telegram.label.clone(),
        missed,
      }));
    }

    Ok(ChatSendResult::Sent(ChatSent {
      message_id: first.filter(|_| self.numbers_own),
      missed,
    }))
  }

  /// The typing mark shown in the room as the person's account's, or taken off.
  pub async fn typing(&self, on: bool) -> Sent {
    match self.reader.owner_typing(self.chat, on).await? {
      AsOwner::Sent(()) => Ok(sent(None)),
      AsOwner::Refused { name, error } => Ok(refused(self.refusal(&name, &error))),
    }
  }

  /// The message the person's account holds under the number, deleted for everyone in the room.
  pub async fn delete(&self, chat_id: i64, message_id: i64) -> Sent {
    let own = match self.acted_on(chat_id, message_id).await? {
      Ok(own) => own,
      Err(refusal) => return Ok(refusal),
    };

    match self.reader.owner_delete(self.chat, own).await? {
      AsOwner::Sent(()) => Ok(sent(Some(message_id))),
      AsOwner::Refused { name, error } => Ok(refused(self.refusal(&name, &error))),
    }
  }

  /// The emoji put on the message the person's account holds under the number as the person's own reaction, an
  /// empty emoji taking theirs off.
  pub async fn reaction(&self, chat_id: i64, message_id: i64, emoji: &str) -> Sent {
    let own = match self.acted_on(chat_id, message_id).await? {
      Ok(own) => own,
      Err(refusal) => return Ok(refusal),
    };

    match self.reader.owner_reaction(self.chat, own, emoji).await? {
      AsOwner::Sent(()) => Ok(sent(Some(message_id))),
      AsOwner::Refused { name, error } => Ok(refused(self.refusal(&name, &error))),
    }
  }

  /// The message the person's account holds under the number pinned for everyone in the room, quietly where
  /// `silent`, or unpinned; the service message Telegram wrote for a pin is noted as its echo.
  pub async fn pin(&self, chat_id: i64, message_id: i64, on: bool, silent: bool) -> Sent {
    let own = match self.acted_on(chat_id, message_id).await? {
      Ok(own) => own,
      Err(refusal) => return Ok(refusal),
    };

    match self.reader.owner_pin(self.chat, own, on, silent).await? {
      AsOwner::Sent(service_message) => {
        if let Some(service_message) = service_message {
          self.echoes.noted(OwnerAct::Pinned, chat_id, Some(service_message), "");
        }

        Ok(sent(Some(message_id)))
      }
      AsOwner::Refused { name, error } => Ok(refused(self.refusal(&name, &error))),
    }
  }

  /// The person's own line the account holds under the number given the markdown's words, as one message in the
  /// dialect's markup, never divided and never folded, as a caption goes; an edit that changed the line is noted
  /// as its echo.
  pub async fn edit(&self, chat_id: i64, message_id: i64, markdown: &str) -> Sent {
    let own = match self.acted_on(chat_id, message_id).await? {
      Ok(own) => own,
      Err(refusal) => return Ok(refusal),
    };

    match self.reader.owner_edit(self.chat, own, &caption(markdown)).await? {
      AsOwner::Sent(line) => {
        if line.edited {
          self.echoes.noted(OwnerAct::Edited, chat_id, line.message_id, &line.words);
        }

        Ok(sent(Some(message_id)))
      }
      AsOwner::Refused { name, error } => Ok(refused(self.refusal(&name, &error))),
    }
  }
}
