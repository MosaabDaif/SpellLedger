# Spell Ledger

A minimal, offline, vim-modal terminal companion for writing correct British English.
**`SPEC.md` is the source of truth.** Read it before changing behaviour; when it and
this file disagree, the spec wins.

## How to work

- Build in the spec's milestones (M0 … M7), in order. Don't build later milestones,
  or anything in the spec's "don't build unless I ask" list, without being asked.
- After each milestone: `cargo nextest run`, `cargo clippy --all-targets -- -D warnings`,
  `nix build`; run the TUI in a real terminal and try the new flow; then stop and give a
  short reading guide (files changed, the 3–5 key types/functions, reading order, and
  anything you couldn't verify).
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
- Every user-facing list (`:help`, commands, keys, options) is generated from the live
  tables (`tui/commands.rs`, `tui/keys.rs`, `spell_core::options::OPTIONS`). Add to the
  table; don't hand-write help.

## Dependencies

- Add crates with `cargo add`, and report the version you got.
- **Ask before adding any dependency not already listed in SPEC.md.** No network crates;
  the app never touches the network.

## Data

- One SQLite file: `$XDG_DATA_HOME/spell-ledger/ledger.db` (WAL).
- Schema changes: append a new file to `crates/spell-core/src/db/migrations/` and to
  `MIGRATIONS`. Never edit a migration that has run on a real ledger.
- Times are Unix seconds (UTC). `day` columns hold `spell_core::day::key(day_of(now, tz))`:
  the local day, which turns at 04:00, written at insert time. Never compute days in SQL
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

- `nix develop` for the toolchain; `nix flake check` runs fmt, clippy (`-D warnings`)
  and nextest; `nix build` builds `spell`.
- Flakes only see files git knows about: `git add` new files before `nix build`.
- The crane source filter keeps Cargo sources plus `*.sql` and `*.snap`; extend it in
  `flake.nix` if the build starts reading another kind of file.
