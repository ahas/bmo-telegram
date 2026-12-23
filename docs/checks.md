# The repository checks

`tests/repository.rs` holds the checks that span the repository and runs with the root package's tests. The
personal-data check is the testbed's, enabled in the declaration, and runs with the quick checks.

- **Dependencies.** No package of the workspace depends on a `bmo-*` package but the base libraries,
  `bmo-app-attach`, `bmo-app-transport`, `bmo-chain`, `bmo-chat`, `bmo-chat-client` and `bmo-ui`, and the receiver's published
  client `receiver-client`. The testbed's `dependencies` check holds it. What this provider uses of a shared
  crate of the single repository this one was separated from lives in a crate of this repository under a name
  of its own.
- **The person's program's dependencies.** `reader/package.json` names no `@bmo/` package and no workspace or
  file dependency: the person's program stands on its own.
- **Manifests.** The one manifest of another build tool in the repository is the person's program's, in
  `reader/`; none stands anywhere else, so only Cargo manifests stand at the root.
- **Layout.** No tracked path holds a directory named after the directory it stands in.
- **Another script's letters.** No code file holds one, written as itself or by its escape, but for the lines the
  ledger `korean-ledger.json` counts: the marks a web address ends before and the address the test reads. The testbed's
  language check reads it as a change closes.
- **Hangul.** No tracked file holds a Hangul character: every word this provider writes or matches on is
  English. The exceptions are the Korean pack `lang/attached/ko.toml`, the console's sentences of this road, and
  the README: it stands at the root in English, Korean, Japanese and Chinese
  (`README.md` and `README.<language>.md`), each opening with a line naming every language in its own script.
- **Personal data.** No tracked file holds a mail address outside the reserved example domains, a home path
  outside the neutral role names, a telephone number, a token, or a private network address. A loopback
  address passes. `docs/PERSONAL-DATA.md` states the rule, and the testbed's `personal-data` check reads every tracked
  file and reports the file, the line and the kind, never the value.
- **Names.** No tracked file holds an agent's, a person's or a machine's name. No repository keeps the list of
  those names, so the check reads it from the file the variable `BMO_NAMES_LIST` names, outside the checkout:
  a TOML file with `words` (matched as whole words, ignoring case), `exact_words` (whole words, case kept),
  `anywhere` (matched anywhere) and `allowed` (terms of another unit's protocol that hold a name, set aside
  first). Where the variable names no file, the names are not checked and the run says so.
