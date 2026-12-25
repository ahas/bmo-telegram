//! Checks that span the repository (docs/checks.md): what the reader may depend on, the manifests, and that no
//! tracked file holds Hangul. Layout, names and personal data are the testbed's quick checks.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// File names that declare a package or a project to some other build tool.
const OTHER_MANIFESTS: [&str; 11] = [
  "package.json",
  "pyproject.toml",
  "setup.py",
  "go.mod",
  "deno.json",
  "bun.lock",
  "bun.lockb",
  "pnpm-workspace.yaml",
  "Gemfile",
  "pom.xml",
  "build.gradle",
];

/// The one folder another build tool's manifest may stand in: the owner's reader, a bun package.
const READER: &str = "reader";

/// The dependency tables of a package manifest.
const READER_DEPENDENCY_TABLES: [&str; 4] =
  ["dependencies", "devDependencies", "peerDependencies", "optionalDependencies"];

/// Version specifiers that reach into another checkout or workspace instead of a registry.
const LOCAL_SPECIFIERS: [&str; 4] = ["workspace:", "file:", "link:", "portal:"];

/// The one language pack that holds Hangul: the console's Korean words of this road.
const KOREAN_PACK: &str = "lang/attached/ko.toml";

/// The Hangul blocks of Unicode: Jamo, compatibility Jamo, Jamo extended A and B, syllables, and the
/// halfwidth forms.
const HANGUL: [(u32, u32); 6] = [
  (0x1100, 0x11FF),
  (0x3130, 0x318F),
  (0xA960, 0xA97F),
  (0xAC00, 0xD7AF),
  (0xD7B0, 0xD7FF),
  (0xFFA0, 0xFFDC),
];

/// Every file git tracks or would track: the committed ones and the new ones it does not ignore.
fn tracked_files() -> Vec<String> {
  let output = Command::new("git")
    .args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"])
    .current_dir(ROOT)
    .output()
    .expect("git ls-files runs");
  assert!(
    output.status.success(),
    "git ls-files failed: {}",
    String::from_utf8_lossy(&output.stderr)
  );
  let mut files: Vec<String> = String::from_utf8(output.stdout)
    .expect("tracked paths are UTF-8")
    .split('\0')
    .filter(|path| !path.is_empty())
    .map(str::to_owned)
    .collect();
  files.sort();
  files.dedup();
  files
}

/// The text of a tracked file, or nothing when it is gone from the work tree or is not UTF-8 text.
fn text_of(path: &str) -> Option<String> {
  match fs::read(Path::new(ROOT).join(path)) {
    Ok(bytes) => String::from_utf8(bytes).ok(),
    Err(error) if error.kind() == ErrorKind::NotFound => None,
    Err(error) => panic!("{path} is unreadable: {error}"),
  }
}

fn tracked_texts() -> Vec<(String, String)> {
  tracked_files()
    .into_iter()
    .filter_map(|path| text_of(&path).map(|text| (path, text)))
    .collect()
}

fn is_hangul(character: char) -> bool {
  let point = u32::from(character);
  HANGUL.iter().any(|&(first, last)| (first..=last).contains(&point))
}

#[test]
fn another_build_tools_manifest_stands_only_in_the_reader() {
  let found: Vec<String> = tracked_files()
    .into_iter()
    .filter(|path| {
      let file = Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned());
      file.is_some_and(|name| OTHER_MANIFESTS.contains(&name.as_str()))
    })
    .filter(|path| Path::new(path).parent() != Some(Path::new(READER)))
    .collect();
  assert!(found.is_empty(), "manifests of another build tool outside `{READER}/`: {found:?}");
}

#[test]
fn the_reader_depends_on_no_bmo_package_and_no_other_checkout() {
  let Some(manifest) = text_of(&format!("{READER}/package.json")) else {
    return;
  };
  let manifest: Value = serde_json::from_str(&manifest).expect("the reader's package.json is JSON");
  let mut refused = Vec::new();
  for table in READER_DEPENDENCY_TABLES {
    let Some(dependencies) = manifest.get(table).and_then(Value::as_object) else {
      continue;
    };
    for (name, specifier) in dependencies {
      let specifier = specifier.as_str().unwrap_or_default();
      if name.starts_with("@bmo/") || LOCAL_SPECIFIERS.iter().any(|local| specifier.starts_with(local)) {
        refused.push(format!("{table}: {name} {specifier}"));
      }
    }
  }
  assert!(refused.is_empty(), "the reader reaches outside itself: {refused:?}");
}

/// Whether `path` is one of the README's languages at the root, `README.md` or `README.<language>.md`, each
/// opening with the line that names every language in its own script.
fn is_readme(path: &str) -> bool {
  path == "README.md" || (path.starts_with("README.") && path.ends_with(".md") && !path.contains('/'))
}

#[test]
fn no_hangul_in_tracked_files() {
  let found: Vec<String> = tracked_texts()
    .into_iter()
    .filter(|(path, _)| !is_readme(path) && path != KOREAN_PACK)
    .filter(|(_, text)| text.chars().any(is_hangul))
    .map(|(path, _)| path)
    .collect();
  assert!(found.is_empty(), "tracked files holding Hangul: {found:?}");
}
