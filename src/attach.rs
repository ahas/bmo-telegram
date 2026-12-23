//! What this provider states of itself as it serves (bmo-app-sdk's `docs/attach.md`): the conversation road it is, and the
//! sentences the console shows of it, from the packs under `lang/attached/`.

use std::collections::BTreeMap;

use bmo_app_attach::{Fill, Offer};
use serde::Deserialize;

const PACKS: [(&str, &str); 4] = [
  ("en", include_str!("../lang/attached/en.toml")),
  ("ja", include_str!("../lang/attached/ja.toml")),
  ("ko", include_str!("../lang/attached/ko.toml")),
  ("zh-CN", include_str!("../lang/attached/zh-CN.toml")),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pack {
  name: String,
  words: BTreeMap<String, String>,
}

/// The attachment, its name and each sentence by language.
pub fn offer() -> Result<Offer, String> {
  let mut name = BTreeMap::new();
  let mut words = BTreeMap::<String, BTreeMap<String, String>>::new();

  for (language, text) in PACKS {
    let pack: Pack = toml::from_str(text).map_err(|why| format!("the {language} words do not read: {why}"))?;
    name.insert(language.to_owned(), pack.name);
    for (key, sentence) in pack.words {
      words.entry(key).or_default().insert(language.to_owned(), sentence);
    }
  }

  Ok(Offer {
    name,
    icon: "i-material-symbols-send-outline".to_owned(),
    links: Vec::new(),
    fills: vec![
      Fill {
        slot: "receiver/road".to_owned(),
        settings: [("key".to_owned(), "telegram".into())].into_iter().collect(),
      },
    ],
    section: None,
    removal: None,
    words,
  })
}
