# Spell Ledger

A minimal, offline, vim-modal terminal companion for writing correct British English.
It drills the words I misspell with spaced repetition (FSRS), captures words I meet
while reading, and keeps a ledger of my mistakes. Nothing leaves the machine.

`SPEC.md` describes what it does and how it's built.

## Install (Nix)

```sh
nix profile install .      # or: nix run .
spell                      # practise: due words, then new ones
```

The package builds the dictionary data (`lex.db`) at build time and points
`SPELL_DATA_DIR` at it. Elsewhere, `spell data` lists the source files and
`spell data build <dir>` builds it.

## Everyday use

```sh
spell                                   # the daily queue
spell add serendipity -c "It was pure serendipity."   # capture a word
spell learn serendipity                 # capture it and drill it now
spell practice --new                    # today's captures
spell today                             # progress in a pane of its own
```

Inside the app, `:help` lists every command and key.

## Data, with thanks

`lex.db` is built from:

- Hunspell en_GB word lists (SCOWL) and VarCon, © Kevin Atkinson and others, under
  their own permissive licences.
- [Open English WordNet](https://en-word.net), © its contributors, CC BY 4.0: the
  definitions.
- British hyphenation patterns from LibreOffice's dictionaries, MPL-2.0.
- Example sentences from [Tatoeba](https://tatoeba.org), CC BY 2.0 FR, respelt British.
- More example sentences from the
  [Leipzig Corpora Collection](https://wortschatz.uni-leipzig.de) (English news 2024),
  CC BY-NC 4.0. **Non-commercial only**: never ship it, or a `lex.db` built with it,
  in anything sold.

The corpora are fetched at a pinned revision when the package is built; the app itself
never touches the network.
