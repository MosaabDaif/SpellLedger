# Spell Ledger

A minimal, offline, vim-modal terminal companion for writing correct British English.
**`SPEC.md` is the source of truth.** Read it before changing behaviour; when it and
this file disagree, the spec wins.

## How to work

- Build in the spec's milestones (M0 … M7), in order. Don't build later milestones,
  or anything in the spec's "don't build unless I ask" list, without being asked.
- After each milestone: `cargo nextest run`, `cargo clippy --all-targets -- -D warnings`,
  `nix flake check`, `nix build`; run the TUI in a real terminal (tmux works) and try the
  new flow; review; then stop and give a short reading guide (files changed, the 3–5 key
  types/functions, reading order, and anything you couldn't verify).
- Reviews: a full multi-reviewer pass (independent lenses, then adversarial verification)
  at M2 and M4; a single review pass at the other milestones.
- `docs/spec-review.md` holds proposed defaults for every milestone. Apply them as each
  milestone comes; ask the owner first only about ones that change how the app behaves
  for them.
- When in doubt, choose the smaller thing.

## Code

- Rust edition 2024, MSRV 1.88 (`rust-version` in the workspace `Cargo.toml`).
- Two crates: `crates/spell-core` (lib: data, scheduling, alignment, classifier, text
  checking; **no terminal dependencies**, fully unit-tested) and `crates/spell` (bin: TUI
  and CLI).
- Clear code in small modules. No clever abstractions. Short comments for non-obvious
  decisions; the owner reads the code to learn how it's built.
- `unsafe_code` is forbidden workspace-wide.
- User-facing text, docs and comments are British English (colour, organise, centre).
  Identifiers may follow library spelling (ratatui's `Color`).
- Nothing that edits text may touch the system clipboard (checked emails pass through
  the editor).
- Every user-facing list (`:help`, commands, keys, options) is generated from the live
  tables (`tui/commands.rs`, `tui/keys.rs`, `editor/normal.rs`'s `NORMAL_KEYS` and
  `INSERT_KEYS`, `spell_core::options::OPTIONS`). Add to the table; don't hand-write
  help. A test feeds every editor table row through the editor.

## Dependencies

- Add crates with `cargo add`, and report the version you got.
- **Ask before adding any dependency not already listed in SPEC.md.** No network crates;
  the app never touches the network.

## Data

- `$XDG_DATA_HOME/spell-ledger/ledger.db` (WAL) holds only the owner's data. Dictionary
  data lives in a separate `lex.db`, opened read-only and rebuildable.
- `lex.db` is built by `spell_core::lex::build` (`spell data build`; the Nix `spell-data` package runs it). Change its tables in `lex/mod.rs`'s `SCHEMA` and bump `FORMAT`, so an old file asks to be rebuilt. The app opens it read-only and never writes to it; captures copy what they need into `words`.
- Schema changes: append a new file to `crates/spell-core/src/db/migrations/` and to
  `MIGRATIONS`. 001 is now final: the owner has a real ledger, so never edit a shipped
  migration.
- Times are Unix seconds (UTC). `day` columns hold `day::key(calendar.day_of(now))`: the
  local day, which turns at the `day_starts` hour (default 04:00), written at insert time. Never compute days in SQL
  (`date('now')` is UTC and turns at midnight).
- Store counts, not ratios. Derive what history can tell you (card mode, streaks, fixed).
- Migrations run with foreign keys off (so a table rebuild can't cascade) and are
  checked with `foreign_key_check` before commit. A rebuild of `words`, `cards` or
  `attempts` must drop and recreate the `error_log` view.

## Tests

- Unit tests sit next to the code. TUI screens are snapshot-tested with ratatui's
  `TestBackend` and `insta` (`crates/spell/src/tui/snapshots/`).
- To accept changed snapshots: `INSTA_UPDATE=always cargo test`, then review the diff.
- Tests must not need a tz database, `$HOME` or the network (the Nix sandbox has none).

## Nix

- `nix develop` for the toolchain (nixpkgs' own Rust; no overlay); `nix flake check` runs fmt, clippy (`-D warnings`)
  and nextest; `nix build` builds `spell`.
- Flakes only see files git knows about: `git add` new files before `nix build`.
- The crane source filter keeps Cargo sources plus `*.sql`, `*.snap`, `*.pack` and `*.dic`; extend it in
  `flake.nix` if the build starts reading another kind of file.
