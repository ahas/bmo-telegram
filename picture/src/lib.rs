//! A picture readied for Telegram (docs/telegram.md, 「Reading a room」 and 「Sends」) with `bmo-app-picture`'s
//! reading and redrawing: an upload Telegram takes as a photo, upright and laid on white, and a picture kept
//! for the receiver, brought inside a size.

use bmo_app_picture::{NotAPicture, decode, inside, is_transparent, jpeg, on_white};
use image::imageops::FilterType;

/// Whether bytes are a JPEG, read off their first bytes: the one picture never decoded to ask about.
pub fn is_jpeg(bytes: &[u8]) -> bool {
  bytes.starts_with(&[0xff, 0xd8, 0xff])
}

/// A picture's bytes as Telegram takes a photo, with their type: a JPEG, or a PNG with no transparency, as it
/// came under the type it was served as; anything else upright on white as JPEG. None where they are no
/// picture.
pub fn for_upload(bytes: Vec<u8>, served: &str, quality: u8) -> Option<(Vec<u8>, String)> {
  if served == "image/jpeg" {
    return Some((bytes, served.to_owned()));
  }

  if served == "image/png" && !is_transparent(&bytes).ok()? {
    return Some((bytes, served.to_owned()));
  }

  decode(&bytes, true)
    .and_then(|picture| jpeg(&on_white(&picture), quality))
    .ok()
    .map(|redrawn| (redrawn, "image/jpeg".to_owned()))
}

/// How a picture is kept: past how many bytes it is brought down, inside how many pixels, at what quality.
#[derive(Clone, Copy, Debug)]
pub struct Keeping {
  pub threshold_bytes: usize,
  pub max_dimension: u32,
  pub quality: u8,
}

/// A picture as it is kept for its message: a JPEG under the threshold, or any picture under it with no
/// transparency, as it came; any other laid on white, brought inside the largest side and written as JPEG.
/// A picture that cannot be redrawn is kept as it came.
pub fn kept(bytes: Vec<u8>, keeping: Keeping) -> Vec<u8> {
  let large = bytes.len() > keeping.threshold_bytes;

  if !large && is_jpeg(&bytes) {
    return bytes;
  }

  let redrawn = (|| -> Result<Option<Vec<u8>>, NotAPicture> {
    if !large && !is_transparent(&bytes)? {
      return Ok(None);
    }

    // Laid on white before it is brought down, which is the same picture as bringing its premultiplied
    // pixels down and laying them on white after, and keeps a transparent pixel's colour out of the edge.
    let laid = on_white(&decode(&bytes, false)?);
    let (width, height) = inside(laid.width(), laid.height(), keeping.max_dimension);
    let brought = if (width, height) == laid.dimensions() {
      laid
    } else {
      image::imageops::resize(&laid, width, height, FilterType::Lanczos3)
    };

    jpeg(&brought, keeping.quality).map(Some)
  })();

  match redrawn {
    Ok(Some(redrawn)) => redrawn,
    Ok(None) => bytes,
    Err(why) => {
      eprintln!("image redraw failed, keeping the original: {why}");
      bytes
    }
  }
}
