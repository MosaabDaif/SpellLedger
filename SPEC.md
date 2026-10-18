# Spell Ledger: build spec

Read this whole file before writing any code. It includes the decisions made after the first review; `docs/spec-review.md` has the reasoning behind them and proposed defaults for later milestones. Where the two disagree, this file wins.

## What we're building

A minimal terminal companion for writing correct British English, every day. It learns which words I misspell, drills them until they stick, and checks my writing once I've committed to a spelling. I'm preparing for IELTS right now, but this is not an exam tool: it must stay useful for years after the exam. Vim-style modal editing is the heart of the interface. I run `spell` and I'm typing.

Principles. When in doubt, choose the smaller thing.

1. **Minimal.** One pane, a vim statusline, a `:` command line. No sidebar, no mouse, no splash screen, no animation.
2. **Vim first, but approachable.** The basic loop needs no vim knowledge: type the word, press Enter. Everything beyond that is vim: modes, motions, operators and `:` commands.
3. **Everyday, not a course.** A useful session takes 5 to 10 minutes. Missing days is fine: no guilt screens, no wall of overdue cards. The 14-day plan is an optional programme, and the app is just as useful after it ends.
4. **British English writing.** en-GB is the only target. An American spelling in prose is a slip. Code is left alone.
5. **Produce, don't recognise.** Never show a word before I've typed an attempt, except in Study mode, on purpose.
6. **No checking while I type.** No autocorrect, completion, suggestions or underlines while I write. Checking happens only after I commit: `Enter`, `:check` or `spell try`.
7. **Offline and private.** The app never touches the network. No telemetry, no auto-update. All my data lives in one SQLite file. Dictionary data lives in a second, rebuildable file that the app only reads.

## About me

- I'm an experienced Rust, C, Zig and Lua programmer on NixOS with flakes. I'm reading the code as you write it to learn how it's built. Write clear code in small modules, avoid clever abstractions, and explain non-obvious decisions in short comments.
- English is my second language. I write British English and want it to become automatic. IELTS accepts British or American spelling but not a mix, so I'm committing to British everywhere in prose. Programming shows me American spellings all day (color, center, initialize); keep them out of my prose without touching code.
- I meet many new words while reading. Capturing a word with the sentence I found it in, then testing myself on it, is a core flow.
- I use Anki with FSRS at 90% desired retention for Spanish. Use the same here.

## Everyday use (design for this)

- **Daily:** run `spell`, do one session of 20 cards (5–10 minutes), quit.
- **While reading:** `spell add <word> -c "the sentence"` from any shell.
- **While writing anything that matters** (an email, a report, a message): write without autocorrect, then run `spell check draft.md`, or `spell try <word>` for a single word I'm unsure of.
- **Weekly:** open `:slips` to see what I keep getting wrong and what I've fixed.
- **Intensive periods** (such as the weeks before an exam): `:plan start` runs the 14-day programme.

## Stack

- **Rust**, edition 2024, MSRV 1.88 (declared as `rust-version` in Cargo.toml; no separate MSRV check). One cargo workspace with two crates:
  - `spell-core` (lib): data, scheduling, alignment, classifier, text checking. No terminal dependencies. Fully unit-tested.
  - `spell` (bin): the TUI and the CLI.
- `ratatui` 0.30 + `crossterm` 0.29.
- Vim editing is in-house, in our own `Editor` type: the single-line answer and retype boxes (M1), grown at M4 into the multi-line writing editor (not edtui). The writing editor adds `j k gg G { } Ctrl-d Ctrl-u o O J`, linewise operators (`dd`, `dj`, `yG`), and VISUAL (`v`, `V`). Lines wrap at word boundaries on screen; `j` and `k` move by real lines, as in vim.
  - Nothing that edits text may touch the system clipboard: checked emails pass through the editor.
  - Yank, put and VISUAL work in every editor. `y`, `d`, `c` and `x` fill one internal register, which `p` and `P` put; never the system clipboard. A terminal paste (bracketed) is typed into the writing editor in INSERT; answer boxes still drop it.
- `fsrs` (open-spaced-repetition/fsrs-rs, FSRS-6) for scheduling. Not `rs-fsrs`.
- `rusqlite` (bundled) with `PRAGMA user_version` migrations.
- `mlua` 0.12 (`lua54`, `vendored`) for config only: an `init.lua`, like Neovim.
- `clap` (derive), `serde`/`serde_json`, `directories` (XDG paths), `anyhow`/`thiserror`, `jiff` for time, `quick-xml` for importing WordNet.
- Dev-dependencies: `proptest` and `insta`.
- Use `cargo add` for each and tell me the versions you got. **Ask before adding any other dependency.** No network crates.

## Nix

`flake.nix` with:
- `devShells.default`: nixpkgs' own Rust (rustc, cargo, clippy, rustfmt, rust-analyzer; no fenix or rust-overlay), cargo-nextest, sqlite and espeak-ng. Piper stays out until M7: its package is `piper-tts` (`piper` is a mouse tool), and its closure is 3.6 GiB.
- `packages.default`: built with crane.
- `checks`: fmt, clippy with `--all-targets -D warnings`, tests.
- From M3 on, `packages.spell-data`, built at build time into `lex.db` (see Data):
  - the British word list: `hunspellDicts.en_GB-ise`, and `en_GB-ize` for `spelling = "oxford"` (SCOWL size 60, UTF-8), expanded into plain word lists with hunspell's `unmunch`, plus its REP table for ranking suggestions;
  - spelling variants: VarCon, from `pkgs.scowl.src`;
  - Open English WordNet, fetched with a pinned hash;
  - British hyphenation patterns, `hyphenDicts.en_GB`, for the syllables of captured words.
  - example sentences: Tatoeba's `sentences.csv` and the Leipzig English news 2024 (1M) parquet file, both from Hugging Face at a pinned revision and hash; `duckdb` reads the parquet file at build time only.

  Wrap the default package so `SPELL_DATA_DIR` points at `spell-data`, so that on NixOS everything works with no setup. Nix fetches data at build time; the app itself never downloads anything.

Verify every attribute name with `nix eval --raw nixpkgs#<attr>.name` (`nix search` also matches look-alikes) and comment out any that don't exist. `nix flake check` must pass. No Home Manager module yet.

## The vim interface (the most important section)

### Screen

```
                                                                 
   noun · 7 letters                                              
   a general plan that gives the main points of something        
                                                                 
   She sketched an _______ of the essay before she started.      
                                                                 
   ▏outl▏                                                        
                                                                 
 INSERT │ practice 3/20 │ due 12 · new 5 │ ✗ 2 │ 5/7d            
:                                                                
```

- One main pane: a centred column, at most about 72 characters wide.
- **Statusline** (one row): the mode, the view and position, due and new counts, today's misses, and days practised in the last week (`5/7d`, a gentler measure than a streak). While a plan runs it also shows `day 4/14`. On the right: pending keys (like vim's `showcmd`). When the row is too narrow, segments drop from the right in this order: plan day, `5/7d`, misses, new. The mode, position, due count and pending keys always stay.
- **Command line** (one row) below it, exactly like vim: `:` commands, `/` search, messages and errors (`E: unknown command: foo`).
- Colours: the default theme uses only the terminal's 16 ANSI colours, so it matches my terminal. One optional theme (catppuccin mocha). Respect `NO_COLOR`. Never use colour alone to carry meaning; pair it with a glyph, strike-through or underline.
- Cursor shape follows the mode: block in NORMAL, bar in INSERT, COMMAND and SEARCH, underline in REPLACE. Restore the terminal's cursor on exit and on panic. Debug builds have a hidden `:panic` command to test that by hand.
- Must work over SSH and inside tmux or Herdr panes. Minimum size 60×16.

### Getting started without vim

- On first run, the command line shows: `Type the word and press Enter · Esc for vim keys · :help for everything`.
- `:help` opens on a short "Start here" section with the handful of keys needed for daily use, then the full reference.
- The practice loop works with only letters, Backspace and Enter.

### Modes

- **NORMAL**: navigation and commands. The default for lists and result screens.
- **INSERT**: typing. Answer boxes open straight in INSERT so I can type at once.
- **REPLACE**: after `R`, typing over letters.
- **VISUAL**: in the writing editor.
- **COMMAND** after `:`, **SEARCH** after `/`.
- `Esc` and `Ctrl-[` always return to NORMAL. An insert-mode escape mapping such as `jk` can be set in config.

### Answer box (single line)

- Opens in INSERT. `Enter` submits from INSERT or NORMAL.
- `Esc` switches to NORMAL so I can fix letters the vim way: `h l w b e W B E 0 ^ $ f t ; ,`, `x r s ~`, `cw ciw dw D C`, `u Ctrl-r .`, `i a I A R`. Counts work (`3x`).
- INSERT keys: Backspace (and `Ctrl-h`), `Ctrl-w` (delete word), `Ctrl-u` (delete to start). Only letters, spaces, apostrophes and hyphens can be typed.
- `:` opens the command line even in INSERT, because an answer never contains `:` (the first-run hint says `:help`). This holds in the single-line answer and retype boxes only, never in the writing editor.
- Paste is ignored here (drop bracketed paste); it still works on the command line. No completion of any kind.
- Fixing an attempt before pressing `Enter` is not penalised. It is still recall.

### Normal-mode keys in practice

- `<leader>` is Space by default (configurable).
- `K`: definition popup (vim's lookup key).
- `<leader>l` says the word aloud; `<leader>s` says the sentence.
- `<leader>h` hint: shows `hint: outl` above the box, one letter more than the right start I've typed. It never edits the box, and works on Recall cards only. Any hint makes the rating Hard; hints covering half the letters or more make it Again (giving up), with no labels.
- On the result screen (NORMAL, no box): `Enter` or `n` goes to the next card. `1` to `4` override the FSRS rating (Again / Hard / Good / Easy) and move on; an unrated answer says why. `gm` writes or edits a mnemonic for the word (a command-line prompt: Enter saves, Esc cancels). `dd` suspends the word (a second `dd` brings it back), and `u` undoes that; its re-show in the session is kept. `K` before answering shows the entry with the word hidden.
- `gx` (on the card, before or after answering) hides the sentence on screen for good and shows the word's next one. Hidden sentences are kept in `ledger.db`, so rebuilding `lex.db` can't bring them back.

### Lists (words, slips)

`j k gg G Ctrl-d Ctrl-u`, `/` search with `n N`, `Enter` to open, `K` for the definition, `o` to add a word (opens a `:add` prompt), `dd` to suspend or bring back a word (`u` undoes the last `dd`; nothing is deleted, so its history stays; suspended words show `⊘`), `Esc` or `q` to go back.

### Command line

- Commands, with Tab completion and history with Up/Down. Command history is kept between sessions, like vim's: the last 200 commands in `$XDG_STATE_HOME/spell-ledger/history`. Commands only, never answers: `:try` lines aren't kept, because their word is my attempt.
  `:practice [pack|new]` `:add <word> [| sentence [| source]]` `:learn <word> [| sentence [| source]]` `:try <word>` `:words` `:today` `:slips` `:draft [15m] [200w]` `:e <file>` `:w [path]` `:wq` `:x` `:check` `:plan [start|stop]` `:test` `:listen [file]` `:export csv <path>` `:import csv <path>` `:set <option>=<value>` `:source` `:help` `:q` `:q!`
- Abbreviations are fixed, vim-style, and declared in the command table (`h[elp]`, `se[t]`, `pr[actice]`, `dr[aft]`, …), so they never change meaning when a milestone adds a command. An exact name always wins, and `:w`, `:wr` and `:write` always save. Commands not built yet say which milestone brings them.
- Tab completes command names, option names, pack names and file paths. It never completes the word in `:add` or `:try`: that would spell it for me.
- `:help` (and `?` in NORMAL) opens a scrollable overlay generated from the live keymap and command table, so it never goes out of date.
- Multi-key sequences use `timeoutlen` (default 1000 ms) and show pending keys in the statusline.

### Config: `$XDG_CONFIG_HOME/spell-ledger/init.lua` (optional)

```lua
local s = require("spell")
s.opt.theme = "terminal"          -- or "catppuccin"
s.opt.leader = " "
s.opt.session_size = 20
s.opt.new_per_day = 20            -- at least 15 while a plan runs
s.opt.retention = 0.90
s.opt.spelling = "ise"            -- or "oxford": accepts -ize, still requires -yse
s.opt.listen_after_days = 21
s.opt.tts = { "piper", "espeak-ng" }
s.opt.piper_voice = "~/voices/en_GB-northern_english_male-medium.onnx"  -- Piper, when installed; "" for espeak-ng
s.opt.day_starts = 4              -- the hour a new day starts (a late session counts for the evening)
s.keymap.set("i", "jk", "<Esc>")
s.keymap.set("n", "<leader>h", "hint")
```

- The app runs with no config. An invalid option falls back to its default and shows a message in the command line. `:source` reloads the config.
- The Lua runtime is sandboxed: no `os.execute`, no `io`, and no `require` except the `spell` module.

## Start-up and daily practice

`spell` with no arguments opens straight into practice, in INSERT mode, on the first card (or back where I left off: see **Resume** below). No menu, no setup, no questions. The queue builds itself in this order:

1. Due words from my error log, lowest recall probability (FSRS retrievability) first.
2. Other due reviews, lowest recall probability first.
3. New words, up to `new_per_day`: words I captured from reading, then the plan's pack if a plan is running, then the built-in packs in order.

- A batch is `session_size` words (first presentations; re-shows don't count in `3/20`). When the batch and its re-shows are done, show a short summary: right first time (the first Recall answer), words to watch, and how many are due tomorrow. `Enter` builds the next batch; `:q` stops.
- After a break, never dump the whole backlog. Each session still has `session_size` cards, picked by lowest recall probability, so overdue words spread over the next few days.
- If nothing is due and the new-word limit is used up (coming back later the same day), start more new words automatically, beyond the limit (`Nothing due · 20 more new words, beyond today's 20`): FSRS has nothing to review before tomorrow, and repeating the words just done would look like forgetting them. Only when no new words are left at all, start my weakest words (`Nothing due · practising your weakest words`), unseen ones first. Never show an empty screen.
- Save every answer immediately, so `:q` or `Ctrl-c` can quit at any moment without losing anything.

**Resume.** However `spell` closed (`:q`, `Ctrl-c`, a closed terminal, a dropped SSH session), `spell` with no arguments comes back exactly where I was, and the command line says so (`resumed: practice 7/20 · draft`):

- **Practice:** the same batch, card, order and pending re-shows, in the same screen (Study, Recall, the retype, the result) with what I'd typed in the box and its mode. Answers are saved when given, so resuming never grades one twice. A resumed sitting is a `sessions` row of its own. If the day has turned (`day_starts`) since, the old batch is dropped and today's queue built.
- **`:draft`:** all its text, unsaved changes included, with the cursor, mode and timer (it goes on from where it was). Quitting saves and measures it as before; resuming reopens the same `writings` row, so it's measured once.
- **A file** (`:e`, `spell check <file>`): reopened at the same cursor. Only its path, cursor and a hash of its text as last opened or saved are kept, never the text; a file that changed on disk since is opened fresh, and one that's gone isn't. Unsaved edits stop `:q` and `Ctrl-c` (E37). A file closed with `:q` stays closed. Text checked from stdin can't come back.
- **The learning list and the progress view:** the same view, span, panel and cursor; the list with its text, cursor and mode.
- Saved after every answer, view change and Esc, and every 3 seconds while I type, so a killed terminal loses at most those seconds. It's versioned JSON in `meta` (`resume`). A part that can't be used (a word deleted or edited, a file gone, a place saved by another version or damaged) is dropped with one line saying so, and the app starts as usual.
- `spell --fresh` and `:practice` start a new practice session (the draft, file or view still come back). `spell practice …` and `spell learn <word>` choose their practice, closing a draft first (saved and measured). `spell check`, `spell try` and `spell learn` with no word carry on the practice I left underneath. `spell today` and the other commands never write it.

**First run:** create the database, seed the built-in packs, put "outline" in the error log as entry #1 (I wrote it as "out line"), show the start hint, and go straight to practice.

## Practice

### Three card modes

A word moves up a mode after consecutive successes and down after a miss. The mode is worked out from the word's history each time, not stored: Study if it has no graded attempt yet or its last two graded answers were wrong (so the seeded "outline", with one graded miss, opens in Recall and first run starts with typing); Listen if its stability passes `listen_after_days` and a TTS engine is available now; otherwise Recall.

1. **Study** (look, cover, write, check): for new words and any word missed twice in a row. Shows the word in syllables, the memory tip and the example sentence. `Enter` covers it, then I type it from memory. Study is never graded: it is always followed by a Recall re-show later in the same session, and that Recall answer is the day's graded review. So nothing loops in ungraded Study.
2. **Recall** (the default): the front shows the part of speech, letter count, definition, and the example sentence with the word gapped. I type the word.
3. **Listen**: text-to-speech says the word, then the sentence. The front shows only the gapped sentence. I type the word. Used once a card's stability passes `listen_after_days`, and only when a TTS engine is available; otherwise stay in Recall.

### After I submit

- **Correct:** a short confirmation, the word in syllables, and the tip. `Enter` for the next card.
- **Wrong:** the proof-marks view (below), the error labels each with a one-line fix tip, then a retype box in INSERT. I must type the correct spelling once to continue (a wrong retype clears the box), then the result screen. For words I've missed twice, show the proof first, then hide it during the retype (look, cover, write). Retypes are saved as ungraded attempts. The word comes back 3 to 7 cards later in the same session, one mode easier. That re-show is ungraded: only the first graded answer per word per day counts.

### FSRS

- Ratings: wrong → Again; correct with a hint → Hard; correct → Good; Easy only by manual override (`4`).
- Use the `fsrs` crate's next-state calculation with desired retention 0.90 (configurable).
- A card gets at most one graded FSRS review per day: its first Recall or Listen answer that day. Study and re-shows after a miss are ungraded.
- No clock-based learning or relearning steps: the re-show later in the session does that job. Intervals are at least one day, a miss (Again) is always due again the next day, and cards are due on a day.
- A day starts at `day_starts` (default 04:00 local time), for FSRS and for every "today" in the app.
- Store every review, and every attempt graded or not, so an optimiser can be added later and could use same-day data. Don't build the optimiser now.

## Diff and error analysis

This is the heart of the app. Implement it yourself (no crate) and test it thoroughly. I want to read it.

- Optimal-string-alignment Damerau–Levenshtein with backtrace, producing ops: Match, Sub, Extra (typed but not in the target), Missing, Swap.
- **Proof-marks view:** my attempt aligned above the correct spelling. Wrong and extra letters struck through, missing letters marked `^`, swaps marked `<>`. It must still read correctly with no colour.
- **Labels.** Each miss gets one or more:
  - Mechanical: wrong vowel, missing vowel, missing consonant, missing double letter, extra double letter, extra letter, wrong consonant, swapped letters, word boundary (one word vs two: "out line" → "outline", "alot" → "a lot").
  - Rule (each linked to a pattern pack): Americanism (check this first: my attempt is the US form of the target), -our/-re, -ise/-yse, L-doubling, practice/practise, suffix rule, ie/ei, y→i, unstressed vowel, double consonant, silent letter, homophone (my attempt is a real word in the target's homophone set).
  - Derive rule labels from the word's tags plus where the edit happened. For example, a vowel substitution in a word tagged `unstressed` is labelled "unstressed vowel".
- Every label has a fix tip and a pattern pack, kept in one table in `spell-core`. Examples:
  - unstressed vowel → "Find the word family: definite ← finite, relevant ← relate."
  - missing double letter → "Count the consonants syllable by syllable: ac-com-mo-date."
  - Americanism → "Prose is British: colour, centre, organise. Leave code American."
- **Suggestions** (for `:check`, `z=` and `spell try`): candidates come from the British word list: Hunspell's REP table of common misspellings, every word within two edits by our alignment distance (one for a word of three letters or fewer), and two words run together (`infact`) when both halves are common words (at least a thousandth as frequent as the commonest), with two letters or more (or `a`, `I`) and not names,, so `wensday` never offers "wens day". They rank by edits (a REP hit counts as one, so `fone` gives `phone`), then sounding the same by a phonetic key (Metaphone's English rules, the core Double Metaphone keeps; a swapped pair such as `teh` counts as sounding the same), then a REP hit, then how common the word is in the sentence corpora (`lex.db` stores each word's count): `wierd` is one edit from weird, wired and wield, and weird is commonest. Of two spellings that differ only in capitals (friend, Friend) the one with fewer capitals wins, and `london` is offered `London`. All in-house.
- Golden tests, at minimum: seperate, definately, recieve, beleive, wierd, accomodate, embarass, occurence, untill, goverment, enviroment, rythm, tommorrow, wensday, febuary, color, realize, analyze, traveled, "out line", alot, and loose (for lose, in a cloze). Add a `proptest` property: applying the ops to the attempt reproduces the target.

## Capture from reading

- CLI, which works without the TUI running: `spell add <word> [-c "the sentence I saw it in"] [-s "source"]`. It must finish in under 100 ms. Batch mode: `spell add -` reads `word<TAB>sentence<TAB>source` lines from stdin.
- In the TUI: `:add word | sentence | source`, or `o` in the words list.
- **Example sentences.** A card shows its sentences in turn, one per review, so I meet the word in different contexts: my own sentences always first (the one I captured it with, then up to two more), then a built-in word's example, then up to 3 chosen from Tatoeba (preferred) and the Leipzig news corpus (a fallback) when `lex.db` is built; WordNet's example only when there's nothing else. Each must contain the word where the card can gap it; a word in a sentence twice is gapped both times. Building scores the corpus sentences: 8–20 words (best near 12), the word not first, small penalties for a name Tatoeba builds sentences around (Tom, Sami, Yanni …), for quoting someone and for digits; no quotation marks or brackets. They are respelt British with VarCon, as WordNet's definitions are. Definitions stay WordNet's.
- On save, look up offline the definition, the part of speech, the syllables and the British/American variant (see Data), and copy them into the word's row, so the ledger stands on its own if `lex.db` is missing or rebuilt. Syllables come from the British hyphenation patterns, with the patterns' own minimum of 2 letters before a break and 3 after: a 1-letter minimum gave s·erendip·ity and rhyth·m and still not def·i·nite·ly (the patterns give def·in·itely). Built-in words keep their hand-written syllables. If I captured an American spelling, say so in the command line and offer to save the British form instead.
- `:practice new` in the TUI, or `spell practice --new` in a shell, runs a short session on today's captures: Study first, then Recall with my own captured sentence as the cloze. With none it says `No captures today · :add <word>`. Captures also join the next practice queue automatically, ahead of other new words.
- `spell learn <word> [-c …] [-s …]` and `:learn` capture the word as `add` does, then drill it at once (Study, then its graded Recall, which is the word's first review), ignoring `new_per_day`; then the daily queue carries on. It counts as a capture.
- **My sentences.** Capturing a word I already have (`spell add`, `:add`, `spell learn`, the learning list) adds my new sentence to its sentences instead of replacing one: up to 3 of mine, the first captured one first. A fourth is not added, and the line says so (`it already has 3 of my sentences`). They live in `my_sentences` (migration 007).
- **The learning list** (`:learning`, or `:learn` / `spell learn` with no word): many words at once. On the left an editor (the writing editor), one word per line as `:add` takes it (`word | my sentence | source`, or TAB-separated as for `spell add -`); blank and `#` lines are skipped; paste works. `spell learn -` adds stdin's lines to the list before opening it. On the right (below, under 90 columns) each word as its card will be: ✓ with its definition and the sentence it will show first (mine if I gave one, else the best Tatoeba or Leipzig one); an American spelling shown as the British one (`colour (you typed color)`) and learnt as that; ✗ for a word in neither the British list nor my dictionary, with suggestions; and warnings that don't block: no definition, no sentence yet, my sentence doesn't contain the word, twice in the list, and `already yours: sentence added` (or `sentences full`).
  - It's checked when I leave INSERT (Esc) and on `:check`, never while I type. Its text is kept in the ledger (`meta`) at every check, on closing and after learning, so a killed terminal loses nothing.
  - Keys: `]s` / `[s` to the next or previous line with something to see to; `z=` numbered suggestions for the word on the line: a number puts it in, and on a misspelt word that's my slip, logged as `spell check` logs one (context `try`: an Again review, due today); `zg` the word is fine (a name, jargon): into my dictionary.
  - `:learn` saves every ready word as a capture and drills the first `learn_now` (an option, default 10) at once, beyond `new_per_day`; the rest wait as captures, first among new words in the coming days. Misspelt lines stay in the list for next time: `learning 10 now · 14 saved for the coming days · 1 to fix in :learning`. `:q` closes the list and keeps it; `:q!` empties it.
- `spell add` never asks: it saves the British form of an American spelling and says so (`saved colour · you typed the US form color`). `:add` asks y/n. A word not in the British list is saved anyway, with a warning to check the spelling.

## Writing and checking

This is the everyday British-writing part of the app: three ways in, one check pass.

1. **`:draft [15m] [200w]`**: a full-screen vim editor for free writing. The timer and word target are optional, show only in the statusline, and never stop me. `:w` saves the draft in the ledger.
2. **`spell check <file>`** or **`spell check -`** (stdin), or **`:e <file>`** from inside the app: opens text I wrote elsewhere (an email draft, a note, a message) in the same editor with the check pass already run. `:w` writes back to the file like vim, keeping its line endings and final newline; `:wq` and `:x` save and close. For stdin, `:w <path>` saves it, or I can log errors and quit.
3. **`spell try <word>`** (and `:try <word>`): a deliberate "is this right?" for one word I'm unsure of while writing elsewhere. The argument is my attempt. `spell try` opens the app full-screen on the answer and quits when I close it, printing the outcome; `:try` shows the same box over whatever is open.
   - ✗: show up to three British suggestions with one-line definitions. Pressing `1` to `3` logs my attempt against that word, with proof marks and labels, and adds it to practice. Any other key exits without logging.
   - An American spelling: show the British form and log it as an Americanism.
   - A real word that's a known homophone trap (such as "loose"): say so and show the alternatives with definitions. A number logs my attempt against that alternative; any other key means I meant the word I typed, recorded as a right try.
   - A logged miss here, or from `zw`, is a miss for the schedule: an Again review if the card has had none today, and due today either way. A word not in the ledger is added with a card, outside `new_per_day`.
   - Correct tries are recorded but don't change scheduling.

The check pass (`:check`; it also runs when `spell check` opens) has three levels for spelling, plus traps:
- **Not a word:** not in the British word list (Hunspell en_GB, SCOWL size 60, -ise or -ize following the `spelling` option) or my personal dictionary. An error.
- **Americanism:** an American form where British has a clear preference (color, center, aging, judgment, -ize under `spelling = "ise"`). Flagged with the British form; I can confirm it's intended with `zg`.
- **Accepted British variant:** both forms are British (learned/learnt, spelled/spelt, dreamed/dreamt, burned/burnt). Not flagged. This level comes from VarCon's British markings (preferred, equal, or a common British variant such as focussed; a word is an Americanism only if American English writes it) plus a small hand-kept list in `spell-core`.
- **Traps:** the trap words in `homophones::CHECK_TRAPS` (loose, affect/effect, practice/practise, licence/license, principal/principle, stationary/stationery, complement/compliment, everyday, allot), for me to confirm. Not every homophone set: their, its, to and than would be flagged in every sentence. `alot` isn't a word, so it's an error with `a lot` suggested.

Flags are computed only when the pass runs, never live while I type; `:check` re-runs it after edits. They're underlined (red for not a word, yellow for an Americanism, blue for a trap; the command line says which), hidden in INSERT, and a flag whose word I've edited is dropped. Keys follow vim's spell commands: `]s` and `[s` move between flags (wrapping round), and on the flag or word under the cursor:
- `z=`: a numbered list of suggestions with definitions; a number puts that word in (no typing) and logs the miss just as `zw` does. `u` takes the text back; the log stays.
- `zg`: the word is fine, into my personal dictionary. On a trap it passes for this text only. Only `zg` means "not a mistake".
- `zw`: logs the word as my mistake. The command line asks `correct form:` and I type it (production, not recognition); it must be in the word list or my dictionary. It's logged (see `spell try` above) and replaces the word, undoably. `zw` works on any word, flagged or not, so a real-word slip can be logged too.

Saving and closing: `:w` saves a draft in the ledger, or writes a file back with its line endings and final newline as they were; `:w <path>` saves stdin, or a copy, but won't overwrite another file that exists (E13; `:w!` does). A file counts as CRLF only when every line ends in CRLF; a mixed file is written back exactly as it was. `:q` refuses a file with unsaved changes (E37; `:q!` drops them), and so does Ctrl-c; a draft is saved first instead. `:e` of a file that doesn't exist starts it empty, and it's written with a final newline. `zw` without dictionary data only accepts a correction that is already one of my words. `spell try` with no dictionary data prints why and quits. A draft opens in INSERT, a file in NORMAL. `:draft` with a timer redraws every second so the statusline's minutes move.

- **Code vs prose:** never flag text in backticks or fenced code, identifier-shaped tokens (camelCase, snake_case, kebab-case, dotted paths), URLs, email addresses or file paths. Also skipped: ALL-CAPS (ASAP) and anything with a digit (2nd). Kebab-case means three or more lower-case parts, so `up-to-date` is skipped too; a two-part word such as `well-recieved` is prose, checked part by part.
- Save errors per 100 words for each writing session and each checked text. Over months, this is the honest measure of progress. One `writings` row per editor session, filled in when it closes:
  - A checked text is measured only at its first check, before I fix anything: its prose words and its flags then. A draft, or a text that started empty, is measured as it ends: its final words and the flags of every check.
  - errors: distinct flagged words (not a word, and traps) less those I passed with `zg`; americanisms: distinct Americanisms flagged, less those passed, a separate count in the same row, so real errors and register slips can be seen apart.
  - A checked text keeps only its counts and two 64-bit hashes (FNV-1a), never its text: of the text as it came and as I last saved it. A text matching either hash of a finished session isn't measured again, so checking, fixing, saving and checking again measures it once. `spell check` prints the counts as it quits. A draft keeps its text.

## Progress (`:today`, `spell today`)

One view of my practice, in the app (`:today`) or on its own in a pane beside it (`spell today`, which opens the ledger read-only and redraws when the ledger changes or the day turns). `Tab` switches between today and this week (today and the 6 days before). Wide screens get two columns, a narrow pane stacks the boxes:

- **practice:** meters with the number beside each: reviews done of those due, new words started of `new_per_day`, right first time, misses.
- **words:** every word answered, ✓ or ✗ with what I typed and its first label. `j`/`k` scroll.
- **slips:** the span's error labels as bars, most frequent first.
- **week:** bars for the last 7 days (reviews, right %) and for cards due on each of the next 7.

Red is only for misspellings (misses, ✗, the slips bars). Meters towards a target (reviews, new words) are green or neutral, never red, even on a day I haven't started. `spell_core::progress` is the one data layer for overviews; M5 extends it rather than adding another screen.

## Slips: where I make mistakes and how to fix them (M5, part of the progress view)

M5 grows the progress view rather than adding a screen. `:slips` is an alias that opens it on the slips panel. It adds:

- **Spans:** 30 days and all time, after today and this week (`Tab` cycles them).

And these panels:

1. **Trend:** errors per 100 words by week (a text sparkline over the last 12 weeks), the size of my error log, and words fixed this month. A logged word counts as **fixed** once its last 3 attempts were right and its FSRS stability is at least 30 days. Fixed words drop out of the top of the log but stay in practice.
2. **Top error labels** for the span, with counts (the slips panel, extended).
3. **Repeat offenders:** the words I miss most, my last wrong attempt beside the correct form, and whether a mnemonic exists.
4. For the label under the cursor: its fix tip, the pattern pack that teaches it, and `Enter` to drill it now, using matching words from my error log and the packs.

- When a word reaches 2 misses, prompt me in the command line (without blocking) to write a mnemonic or a say-it-as-spelt split (Wed-nes-day, bus-i-ness) with `gm`. After later misses, show the mnemonic on the card.
- The error log is a SQL view over `attempts`: every word I've misspelt at least once.

As built (M5):
- `Tab` cycles today → this week → 30 days → all time (from my first answer). `:slips` opens the view on the last 30 days with the cursor on the slips. The statusline names the span.
- `h` / `l` move between the panels that have a cursor (words, slips, repeat offenders; the one with the cursor has a bright border), `j` / `k` move within one. `Enter` on a slip drills it now: the words in my error log with that label (not fixed first, most missed first), then the label's pack, as `:practice <pack>` chooses them, beyond `new_per_day`. `Enter` on a repeat offender opens its word (`gm` writes a mnemonic there); `q` comes back to the view. Under the slips, the label under the cursor shows its fix tip and pack.
- **Trend:** a 12-cell sparkline, one cell per week of the last 12, of errors per 100 words from finished `writings` rows (`·` for a week with nothing measured), with the latest week's figure; then the error log's size, how many are fixed, and how many became fixed since the first of this month.
- **Repeat offenders:** words missed twice or more in the span and not fixed, most misses first (up to 10), with my last wrong spelling and ✎ when I have a mnemonic.
- **Fixed** is stored as `cards.fixed_day`, the local day the rule became true (migration 008; M5.1 of the review, kept as a day key like every other day column). Every save of a graded attempt, and a 1–4 override, re-checks the rule; a graded miss clears it. The error log's `fixed` reads it.
- The mnemonic nudge comes on a word's second graded miss when it has no mnemonic yet. A mnemonic shows on Study, on the result screen, and on the retype screen after a miss while the word is in view (never while it's covered: a split would spell it out).
- `spell today` has the same spans and panels; it's read-only, so `Enter` does nothing there.

## The 14-day plan (optional)

- `:plan start` begins the programme and `:plan stop` ends it early. Day N counts from the start; missing a day doesn't skip content. The statusline shows the day only while the plan runs.
- `:plan` shows today's five blocks with ○ / ◐ / ● and the minutes spent: reviews 15–20, pattern of the day 20 (rule card, then look-cover-write-check on that day's pack), listening 20–25 (skipped while listening isn't built or no TTS engine is available), writing 15, log errors 5–10.
- While a plan runs, the day's pack feeds practice and `new_per_day` is at least 15.
- After day 14, show the comparison report and return to everyday mode. The pattern packs stay available with `:practice <pack>`.

**`:test`:** the same 100 words every time (picked once with a stored seed, spread across categories), shown as Recall cards, plus a 300-word writing task. The plan runs it on days 1, 7 and 14; afterwards I can retake it any time, for example monthly. The report compares every run: score per category, words fixed or regressed, errors per 100 words, and repeat errors.

Repeat errors for a day = distinct words already in my error log before that day that I misspelt again that day.

**As built (M6).**

- **Plan days count days I practised.** `:plan start` makes today day 1; day N moves on the first time I answer a card or a test word on a new day. Missing days skips nothing, and a test day (1, 7, 14) stays until its test is done, so the tests come after 1, 7 and 14 practised days. `:plan stop` ends it early.
- **Each day's pattern:** days 2–6 drill the British-forms packs (01–05), days 8–12 the spelling-rules packs (06–10), day 13 my most frequent slip, and days 1, 7 and 14 the test, which replaces the pattern block.
- **`:plan`** lists the five blocks with ○ / ◐ / ● and minutes: ◐ from one minute, ● at the block's lower bound. `j`/`k` move and Enter starts one: reviews (the daily queue), the pattern (a rule card with the pack's rule, or the slip's tip, and two words with examples; Enter drills them), writing (`:draft 15m`), log errors (says how), listening (`:listen`, or skipped without speech: see M7).
- **Minutes** are active time: each gap of up to a minute between keys counts for the block on screen (practice of a pack or slip and the test count as the pattern; the daily queue as reviews; a draft as writing; a checked file or `:try` as logging errors), added to `daily` every 15 seconds, on a change of block and on quitting. Counted whether or not a plan runs.
- While a plan runs, `new_per_day` is at least 15, the day's pack comes right after my captures among new words, practice sessions record the plan day, and the statusline shows `plan day N`. Day 14's finished test shows the report and ends the plan.
- **`:test`** picks its 100 words once into `test_words`: the packs in order, each pack's words sorted by a fixed hash (FNV-1a) of the headword, taken in turn from every pack. A run is a `sessions` row of kind `test`, finished only when its writing task is done; `:test` carries on an unfinished run at its next word, and `:q` pauses it.
- **Measure only, the same conditions every run:** each card shows the definition and the built-in example with the word gapped; no hints, no `K`, no proof marks, no retype, no audio. Enter saves a graded `test` attempt (no review: the schedule doesn't change, a new word stays new, and a card's mode ignores test answers) and shows only ✓ or ✗. A miss joins my error log at once.
- **The writing task** (300 words, the same prompt every run) opens after the 100th word; its text is kept, as a draft's is. Only `:q`, `:wq` or `:x` end it (and the run); anything else that would close it is refused, and quitting the app keeps it for next time.
- **The report** (after a run, and `:test report`) puts every finished run side by side: score, score per pack, errors per 100 words in the writing task, repeat errors on its day, and words fixed or regressed since the run before (named for the latest). Then the run's misses with their proof marks and labels.

## Listening (optional, last milestone)

- `:listen`: text-to-speech reads a sentence from pack sentences, my captured sentences, or a plain-text file (`:listen <file>`). I type it and press `Enter`, then see word-by-word proof marks. `zw` logs a missed word. In NORMAL, Space replays and `-`/`+` change the speed.
- Save dictation accuracy (percentage of words correct) for the day.
- TTS: espeak-ng `-v en-gb`, or Piper with an en_GB voice when installed. Call both as subprocesses, cache WAV files by hash, and play them with `pw-play` or `aplay`. If no engine is found, `:listen` explains how to install one. Nothing else in the app depends on audio.

**As built (M7).**

- **Engines**, called as programs, text on stdin: Piper (`--model <voice> --length_scale`) when `piper` is on PATH and `s.opt.piper_voice` names an `.onnx` voice that exists, else espeak-ng `-v en-gb` (the Nix package puts it at the end of PATH; Piper isn't packaged, as it pulls in torch). The `tts` option sets the order. Players: `pw-play`, else `aplay -q`. Changing `tts` or `piper_voice` looks again.
- **Cache:** `$XDG_CACHE_HOME/spell-ledger/tts/<hash>.wav`, FNV-1a of engine, voice, speed and text, written under another name first. Sentences from `:listen <file>` are said from a file deleted after playing, so a private text is never kept.
- **In the background:** a thread per utterance synthesises and plays; typing never waits, and a new utterance stops the one playing.
- **No speech** (no engine, or no player): the first try says why in one line and nothing else changes: Listen cards stay Recall, `:listen` explains, the plan skips its listening block. Over SSH (`SSH_CONNECTION` set) the first sound says once that audio plays on the machine running spell. A failure in the background shows at the next key.
- **Speak keys:** `<leader>l` says the word, `<leader>s` the sentence with the word in its gap (NORMAL, on practice cards). Not in `:test`.
- **Listen cards:** a card is Listen when speech works, its stability passes `listen_after_days`, its last graded answer was right and it has a sentence; otherwise Recall. The front shows only the gapped sentence; the word, then the sentence, are said as it comes up. Graded as Recall (the review's mode is `listen`); a miss drops it back to Recall. `:test` answers never count towards a card's mode.
- **`:listen`:** my sentences first (captured, then the others of mine), then the built-in examples, going on where the last `:listen` stopped (`meta`), or `:listen <file>` split into sentences (at `.`, `!`, `?` and blank lines; its place isn't kept). The box takes any text; Enter scores it word by word, ignoring case and punctuation: an edit distance over words, where a word that looks like a misspelling (at most half its letters differ) is wrong rather than missing. The result shows each word right, wrong (with proof marks) or left out, and words not in the sentence. `]s`/`[s` move between wrong words, `zw` logs one as my slip (context `listen`, as `spell check`'s), Enter goes on. In NORMAL, Space replays and `-`/`+` change the speed (50–200%, this session). Words and words right add up per day in `daily`; the progress view shows the span's percentage (`listen`). The text itself is never stored.
- The plan's listening block starts `:listen` when speech works, else it's skipped; time in `:listen` counts for it.

## Data

- `$XDG_DATA_HOME/spell-ledger/ledger.db`, WAL mode. One file holding only my own data, so I can back it up with my own tools.
- Tables (the schema is in `crates/spell-core/src/db/migrations/`):
  - `words`: headword, syllables, part of speech, definition, example, tip, mnemonic, tags (JSON), us_form, origin, captured sentence, source and time, created_at, deleted_at (deleting keeps the history, so `u` can undo it). A word that belongs to several packs is stored once with several tags.
  - `cards`: FSRS stability and difficulty, due day, last review day, reps, lapses, suspended, the day it was introduced. The card mode is derived, not stored.
  - `reviews`: at most one graded review per card per day, with the memory state before and after (the before-state lets a 1–4 override recompute it).
  - `attempts`: target, typed, correct, graded, context (practice / try / write / check / listen / test / seed; the "where", renamed because `where` is a reserved word in SQL), ops (JSON), labels (JSON, stable keys), time.
  - `sessions` (`:test` runs are sessions), `writings` (word and error counts; the text only for drafts and the test, never for checked files; a checked text's hash, so it's measured once), `daily` (dictation counts and seconds per plan block; store counts, not ratios), `plans` and `plan_days`, `test_words` (the 100-word list, picked once and stored), `user_dict`, `meta`.
  - `hidden_sentences`: the sentences I hid with `gx`, per word.
  - `error_log` is a view, including whether each word is fixed.
  - Every row with a date also stores its local day ('YYYY-MM-DD'), which turns at `day_starts`.
- `lex.db` holds the dictionary data (word lists with each word's count in the sentence corpora, variants, definitions, hyphenation patterns, example sentences). The app opens it read-only and it can be rebuilt at any time; `user_dict` stays in `ledger.db`.
- **Dictionary data:** the Nix package builds `lex.db` at build time and `SPELL_DATA_DIR` points at it. Otherwise `spell data build <dir>` builds `$XDG_DATA_HOME/spell-ledger/lex.db` from files I downloaded myself and prints the URLs and licences (Open English WordNet is CC-BY 4.0; SCOWL/VarCon and the Hunspell en_GB dictionaries have their own permissive licences; the hyphenation patterns are MPL-2.0; Tatoeba's sentences are CC BY 2.0 FR; the Leipzig Corpora Collection is CC BY-NC 4.0, non-commercial only, so never ship it, or a `lex.db` built with it, in anything sold). The corpora are fetched at a pinned revision at build time only. Nothing imports implicitly, so `spell add` stays fast. Show the attributions in `:help about`.
- WordNet's definitions are rewritten into British spelling when `lex.db` is built (VarCon's American → British forms, except spellings the British list also has, so "computer program" stays). With `spelling = "oxford"`, practice accepts VarCon's -ize form of any word, not only pack words.
- The built-in packs work without this data. `:check`, `spell try` and definitions for captured words need it, and the app says so plainly when it's missing.
- `:export csv <path>` and `:import csv <path>` (word, definition, sentence, tip; RFC 4180, parsed in-house). Export writes the words I added myself, with my first sentence, and never overwrites a file. Import adds new words as captures (first among new words); a word already mine keeps what it has, gaining only a missing definition or tip and the sentence (up to 3 of mine). With dictionary data, an American spelling becomes British and a word not in the British list is skipped and named.
- **Backups** are copies made with `VACUUM INTO` (consistent while the app runs; restore by copying one back over `ledger.db`). The app makes one the first time it opens each day, in `$XDG_DATA_HOME/spell-ledger/backups/ledger-YYYY-MM-DD.db`, keeping the last 7; `spell backup <path>` makes one by hand. `lex.db` is never backed up: it can be rebuilt.

## Built-in packs (ship as data in `spell-core`)

Every word needs syllables, a part of speech, a one-line definition in plain learner English, an original British example sentence (don't copy from dictionaries), a memory tip and tags. Aim for 15–20 words per pattern pack. Mark any word you add beyond my lists with `origin = "builtin-extended"`.

**British forms** (the plan's days 2–6)
- -our/-re: colour, behaviour, centre, metre; contrast humorous, glamorous. Extend: honour, favour, neighbour, labour, rumour, flavour, theatre, fibre, litre, sombre.
- -ise/-yse: organise, realise, analyse; contrast size, prize, capsize. Extend: recognise, apologise, criticise, emphasise, summarise, paralyse, advertise, exercise, surprise, compromise.
- Double L / single L: travelled, cancelled, jewellery; but enrol, fulfil, skilful. Extend: modelling, labelled, counsellor, fuelled, marvellous, traveller, instil, enrolment, fulfilment.
- Noun/verb and -ence: practice/practise, licence/license, defence, offence. Extend: advice/advise, device/devise, pretence.
- One-off British words: programme, cheque, tyre, grey, kerb, manoeuvre, aluminium, learnt, judgement. Extend: plough, mould, pyjamas, storey, sceptical, cosy, catalogue, ageing.

**Spelling rules** (the plan's days 8–12)
- Suffix rules: stopped, beginning, opening, making, noticeable. Extend: preferred, occurred, hoping, hopping, writing, written, manageable, argument, truly, changeable.
- ie/ei and y→i: receive, believe, weird, seize, business, happily. Extend: ceiling, deceive, achieve, foreign, height, either, neither, beautiful, easily.
- Unstressed vowels and -able/-ible: separate, definitely, necessary, relevant, independent. Extend: desperate, category, grammar, existence, dependent, irresistible, responsible, accessible, available, comfortable. Each needs a word-family hint (definite ← finite, relevant ← relate).
- Double consonants and silent letters: accommodate, embarrass, occurrence, committee, receipt, rhythm, queue.
- Homophones and one word vs two: affect/effect, lose/loose, its/it's, a lot, every day/everyday, maybe/may be. Extend: their/there/they're, principal/principle, stationary/stationery, complement/compliment, whose/who's, than/then. Always test these inside a cloze sentence, never bare.

**Everyday traps:** definitely, separate, receive, believe, necessary, occurrence, accommodate, accommodation, embarrass, government, environment, February, Wednesday, Thursday, library, recommend, disappear, address, appointment, beginning, calendar, friend, interesting, language, restaurant, receipt, souvenir, vegetable, tomorrow, weird, until, successful, truly, significantly, immediately, probably, different, experience, especially, knowledge.

**Double and silent letters:** committee, occasion, unnecessary, success, possession, millennium, parallel, colleague, Wednesday, island, listen, castle, honest, doubt, debt, answer, autumn, psychology, foreign, rhythm, mischievous.

**Work, study and formal writing:** achievement, analysis, approximately, argument, available, business, category, competitive, consequence, development, efficient, equipment, explanation, guarantee, independent, maintenance, opportunity, permanent, privilege, professional, questionnaire, schedule, temperature, thorough, responsibility, advertisement, conference, convenient, department, laboratory, consequently, furthermore, therefore, beneficial, disadvantage, individual, society, unemployment, technology, pollution.

**Error log seed:** outline (attempt: "out line", label: word boundary).

## How to work

Build in milestones, in order. After each one:
1. Run `cargo nextest run`, `cargo clippy --all-targets -- -D warnings`, `nix flake check` and `nix build`.
2. Run the TUI in a real terminal and try the new flow yourself.
3. Review: a full multi-reviewer pass at M2 and M4, a single review pass for the other milestones.
4. Stop and give me a short reading guide: files added or changed, the 3 to 5 key types and functions, the order to read them in, and anything you couldn't verify.

Apply the proposed defaults in `docs/spec-review.md` as each milestone comes. Ask me first only about the ones that change how the app behaves for me.

Milestones:
- **M0 Skeleton:** workspace, flake, migrations, config loading, statusline, command line, `:help`, `:q`, cursor shapes, themes. Write a short `CLAUDE.md` holding the conventions from this file and a pointer to `SPEC.md`.
- **M1 Vim input:** the in-house single-line editor (buffer and motions ready to grow to multi-line), the `Editor` wrapper, the answer box, the keymap (leader, timeout, showcmd, counts, mappings from `init.lua`), and the command line with fixed abbreviations, completion and history, with every command registered. Tests for keymap parsing and for every answer-box key.
- **M2 Practice (MVP):** built-in packs, FSRS, the three card modes, alignment with proof marks, labels and retype, sessions with the summary and backlog cap, the error log seeded with "outline", and the zero-input start with the first-run hint. Listen mode and the speak keys wait for M7; until then the speak keys say "No text-to-speech set up yet". After M2 I should be able to use it every day.
- **M3 Capture:** `spell add`, `:add`, `:practice new`, the `:words` list and word view, the `spell-data` Nix package and `lex.db`, `spell data build`, definitions, variants and syllables.
- **M3.5 Progress:** `:today` and `spell today` (a live pane): today and this week, with practice meters, the words answered, slips and the week's bars.
- **M4 Writing and checking:** the writing editor (grown from the M1 editor or edtui, decided here), `:draft`, `:e`, `:check` with its three levels, `spell check`, `spell try`, suggestions, code-vs-prose detection, errors per 100 words.
- **M5 Slips:** extends the progress view (not a separate screen): 30-day and all-time spans, trend, repeat offenders, fixed words, `Enter` to drill a label, mnemonic prompts; `:slips` opens the view on its slips panel.
- **M6 Plan and tests:** the optional 14-day plan, `:test` and its report, CSV import/export, backup.
- **M7 Listening** (optional): the TTS module, Listen card mode, the speak keys and `:listen`. `:test` stays silent: earlier runs had no audio, so runs stay comparable.

Don't build these unless I ask: an FSRS optimiser, Anki .apkg export, Wiktionary/IPA import (measured for example sentences: Tatoeba and Leipzig were usable for 29 and 30 of 30 reading words, Wiktionary for 14, WordNet for 17), Kokoro TTS, user-supplied audio files, a Home Manager module, Lua word packs, mouse support, an exam mode (IELTS Task 1/2 timers, letter-by-letter listening), a Neovim plugin, sync between machines.

Testing: unit-test the alignment, labels, suggestion ranking, FSRS rating mapping, scheduling round-trips, session building (backlog cap and ordering), the tokeniser and code detection, the errors-per-100 maths, the fixed-word rule, and test-list determinism. Snapshot-test the key screens with ratatui's `TestBackend` and `insta`.

Start with M0.
