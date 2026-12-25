**English** | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md)

# telegram

The Telegram chat provider, `bmo-telegram`. It is Telegram to the chat receiver, through the chat protocol of
the base library `bmo-chat`: it declares its read modes, what it can do and the dialect its rooms read, reads
its rooms through the bot account, sends the twelve verbs, and hands what its rooms say to the receiver. Every
person's own account is read the same way, on that person's own node by the person's program,
which the service reaches through whatever fills `agency/machines`, for what a bot cannot see or fetch and for the person's own
words.

## Layout

| Folder | Holds |
|---|---|
| `src/` | the service's own package: the provider, its Bot API connection and its routes |
| `dialect/` | `telegram-dialect`, the `telegram-html` dialect: `bmo-text`'s markdown reading with a person's address as a link, the fold of a long message and the division into messages |
| `picture/` | `telegram-picture`, a picture readied for Telegram with `bmo-app-picture`: an upload Telegram takes as a photo, and a picture kept inside its size |
| `reader/` | the person's program, a bun package compiled into one executable for each system a node runs, holding a person's account over MTProto on their node, with its tests in `reader/tests/` |
| `tools/` | the hosted tool the deployment places: one chat's recent messages through the service, for a person's own turn and the rooms the relation store lets them view |
| `policy/` | the provider's fixed numbers and English words: its limits, refusals and placeholders |
| `lang/` | the sentences a person reads of this road, by language, as the attachment states them |
| `tests/` | the checks that span the repository, and the service's tests |
| `deploy/` | the service's unit a deployment links |
| `docs/` | the canonical statements of what the provider does |

At the root stand the Cargo workspace manifest, which is also the service's package, `testbed.toml` (the testbed's declaration of how this repository is tested, checked, built and
deployed), `install.toml` (what installing it on a fresh machine needs, which `bmo install` reads), `rustfmt.toml` and
`CLAUDE.md`.

## Documents

| Document | States |
|---|---|
| `docs/api.md` | The provider's fixed public API: the chat protocol's routes, its wire and its pages, and `docs/openapi.json`, the same contract in machine form |
| `docs/boundary-api.md` | The boundary: the routes served, the calls made on the receiver and `agency/machines`, the seam over runs, the configuration |
| `docs/telegram.md` | The provider: its declaration, how it reads a room, what each send does, the account's voice, the `telegram-html` dialect |
| `docs/markup.md` | Telegram's HTML: what is valid in it and what each markdown mark becomes |
| `docs/people.md` | A person's own account: the accounts read, the calls that take it, the program on the node, signing in, numbers |
| `docs/reader.md` | The resident: what it reads and hands over, connecting, the history walk, profile pictures, and why it is TypeScript |
| `docs/tools.md` | The hosted tool: its entry, arguments, whose turn it reads for, and where the provider is reached |
| `docs/checks.md` | The repository checks: dependencies, manifests, layout, the version, Hangul, personal data and names |
| `docs/PERSONAL-DATA.md` | The repository's personal-data prohibition: what no tracked file may hold, what goes in its place, and the check that holds it |

## Version

- **The version is the set's,** read off the git tags when a build is made: the testbed hands it to the build
  as `BMO_VERSION`, and the health answers it. The version fields of the workspace's manifest and the person's
  program's `package.json` are placeholders that never move.
- **It moves only at a release the owner declares,** which tags the commit and makes none, as bmo-chat's
  `docs/conventions.md` 「Versions」 states.
  A commit, a deploy, a fix or a contract change moves none, and a deployment is told apart by its commit.

## Build and test

Cargo runs through the testbed's Cargo verb, which builds in the one shared build directory; where the
installed testbed has no Cargo verb of its own, `bmo cargo` carries the same verb:

```sh
bmo cargo check --workspace --all-targets
bmo cargo test --workspace
bmo cargo clippy --workspace --all-targets -- -D warnings
bmo cargo fmt --all --check
```

The person's program's tests run in `reader/`:

```sh
bun install
bun test
```
