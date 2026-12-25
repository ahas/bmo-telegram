//! What this provider states of itself as it serves (bmo-app-sdk's `docs/attach.md`): the conversation road it is, and the
//! sentences the console shows of it, from the packs under `lang/attached/`.

use bmo_app_attach::{Fill, Offer, Packs, read_packs};

const PACKS: [(&str, &str); 4] = [
  ("en", include_str!("../lang/attached/en.toml")),
  ("ja", include_str!("../lang/attached/ja.toml")),
  ("ko", include_str!("../lang/attached/ko.toml")),
  ("zh-CN", include_str!("../lang/attached/zh-CN.toml")),
];

/// The attachment, its name and each sentence by language.
pub fn offer() -> Result<Offer, String> {
  let Packs { name, words } = read_packs(&PACKS)?;

  Ok(Offer {
    name,
    icon: "i-material-symbols-send-outline".to_owned(),
    links: Vec::new(),
    fills: vec![Fill {
      slot: "receiver/road".to_owned(),
      settings: [("key".to_owned(), "telegram".into())].into_iter().collect(),
    }],
    section: None,
    removal: None,
    words,
  })
}
