> **Status after M0 (2026-10-13).** This is the review of SPEC.md made before M0. Decisions
> taken since are written into SPEC.md, which wins wherever the two disagree.
>
> - **Applied in M0:** B1, B2, B4 (the hour is the `day_starts` option), B6, B7 (the column
>   is `context`), B8 (counts in `daily` and `writings`), B9, B10, B11 (segment dropping;
>   the `due 20+` cap is still open), B12, B13, M1.9.
> - **Decided, not yet built:** B3 (nixpkgs Rust; no separate MSRV check), B5 (one graded
>   FSRS review per card per day; Study is always followed by a graded Recall re-show),
>   M1.2–M1.4 (an in-house single-line editor in M1; edtui vs in-house for the writing
>   editor decided at M4), M1.6 (fixed abbreviations, `:draft`, `:wq`, `:x`, `:e <file>`),
>   M2.2 (`:` opens the command line in answer and retype boxes), M2.5 (three-level
>   `:check`), M3.1 (separate read-only `lex.db`), M3.2 (Hunspell en_GB word lists instead
>   of the SCOWL lists), M3.5 (hyphenation patterns for captured words' syllables).
> - **Everything else:** proposed defaults, applied as each milestone comes. Only those
>   that change how the app behaves for the user are raised before building.

# SPEC.md review: synthesis

Three reviewers (consistency, feasibility, learning-data) raised 81 raw issues. After merging duplicates, 53 remain. Four whole issues were dropped, and 12 sub-claims or alternative fixes were replaced; both are listed under "Dropped". `Lnn` means a line in SPEC.md. I re-checked every crate and Nix claim in the registry sources and in nixpkgs, except where it says *(reviewer-reported)*.


## Blockers / decide before M0 ends

**B1. crane's source filter drops `.sql` migrations and `.snap` snapshots** · Nix L52-53, Testing L313, Packs L268
`cleanCargoSource` keeps only `*.rs`, `*.toml`, `Cargo.lock` and `.cargo/config`. So `include_str!("migrations/001_initial.sql")` fails inside `nix build`, and insta treats the missing snapshots as new, which fails the test check. A flake also sees only git-tracked files.
*Default:* `src = lib.fileset.toSource { root = ./.; fileset = unions [ (craneLib.fileset.commonCargoSources ./.) (fileFilter (f: f.hasExt "sql" || f.hasExt "snap") ./crates) ]; }`. Pass the same `src` to buildDepsOnly, the package and all checks. Keep pack data as `.toml`. Run `git add` on new data files before `nix build`.

**B2. `nixpkgs#piper` is a mouse-configuration GUI, not text-to-speech** · Nix L51, L56; Config L134; L251
`piper-0.8` is "GTK frontend for ratbagd mouse config daemon". The speech engine is `piper-tts-1.8.0` (its program is `piper`), and it cannot speak without a separately downloaded `.onnx` voice, which nixpkgs does not package. `nix search nixpkgs piper`, the check L56 prescribes, matches the mouse tool.
*Default:* the devShell gets `espeak-ng`, with `# pkgs.piper-tts` commented out. Check attribute names with `nix eval --raw nixpkgs#<attr>.name`, not `nix search`. At M7, add one option, `s.opt.piper_voice` (a path), and use Piper only when it is set.

**B3. No Rust overlay is needed, and nothing checks the MSRV or matches the clippy flags** · L36, L51, L53, L297
nixpkgs already ships rustc, cargo, clippy and rustfmt 1.98.1. An overlay adds a flake input and lock churn, and still doesn't test 1.88. crane's clippy check defaults to `--all-targets --locked`, but the local command in L297 lints less, so lints in test code pass locally and then fail `nix flake check`.
*Default:* use the nixpkgs toolchain, with no fenix or rust-overlay. Set `rust-version = "1.88"` in the workspace: resolver 3 then picks MSRV-compatible versions, and clippy's `incompatible_msrv` lint becomes an error under `-D warnings`. Locally run `cargo clippy --all-targets --locked -- -D warnings`; in the flake set `cargoClippyExtraArgs = "--all-targets -- -D warnings"`.

**B4. No day boundary is defined, yet most figures count days** · L71/76, L130, L148, L150, L175, L200, L222, L228-229, L238, L245, L250, L261
fsrs `next_states(…, days_elapsed: u32)` takes whole days. The 5/7d figure, ✗ today, new_per_day, due tomorrow, repeat errors and plan day N all need a day too. Answers at 23:50 and 00:10 split one session across two days. Recomputing days from timestamps rewrites past days after travel or a DST change. The Nix sandbox runs in UTC.
*Default:* the day rolls over at 04:00 local time, as a constant (Anki's default). Store times as INTEGER unix ms UTC, plus a `day TEXT 'YYYY-MM-DD'` written at insert on attempts, reviews and writings. `days_elapsed` is the difference in days, cards fall due by day, and weeks are ISO weeks. Every core function takes `now` and the time zone as parameters, and tests fix both.

**B5. Learning steps, the 3–7-card re-show and "first attempt per session" are three answers to one question** · L170, L174-175, L163, L150, L153
A session lasts 5–10 minutes, so the 1-minute and 10-minute steps fire inside it. If they count for FSRS they break L170; if they don't, the re-show already does their job. Relaunching, pressing `Enter` after the summary, or running `:test new` all cut "sessions", so the number of FSRS reviews a card gets per day follows UI accidents. Study answers are copies of a word just shown. Rated Good, they start every new word at difficulty ≈2.1 (the floor is 1), and they give a word just failed twice about 7× its stability *(reviewer-reported fsrs maths)*.
*Default:* this departs from L175, so it needs your yes.
- **(a)** A card gets at most one FSRS review per day: its first graded answer (see B7).
- **(b)** Drop the clock-based learning and relearning steps. The in-session re-show is the only short step, and `due_day = review_day + max(1, round(interval))`.
- **(c)** Study presentations are never reviews. A Study card is re-shown as Recall 3–7 cards later, and that answer is its review.
- **(d)** Stability rises only when a due card is reviewed. A graded miss anywhere is an Again review, still at most once per day.

Schema: `cards(word_id UNIQUE, stability, difficulty, last_review_day, due_day, lapses, suspended)`, where a new card has no stability. `reviews(id, card_id, attempt_id, at, day, rating, elapsed_days, stability/difficulty/due before, stability/difficulty/due after)`. Storing the before-state makes a 1–4 override a recompute rather than a replay of the history.

**B6. `cards.mode` contradicts its own rules** · L161, L163, L165, L258
L161 moves a word down after one miss, but L163 needs two misses in a row. No success count is given for moving up. Listen depends on whether a TTS engine is available right now, which changes over SSH. A stored mode becomes a second source of truth that can disagree with the rules.
*Default:* drop `cards.mode` and derive it:
- Study if the card has no graded attempt yet, or its last 2 graded attempts were wrong.
- Listen if stability ≥ `listen_after_days` and a TTS engine is available now.
- Otherwise Recall.

"One mode easier" applies only to the in-session re-show.

**B7. Which attempts count is undefined, and `where` is a reserved word** · L260; L163, L170, L228, L233, L245, L292
Retypes (always right), re-shows, Study copies and the seed all land in `attempts`. If retypes count, "last 3 right" is reached within one session. If Study copies count, a typo while copying puts a new word in the error log. The spec has three "twice" rules (L163, L170, L233), each reading different rows. `CREATE TABLE a(where TEXT)` is a syntax error in SQLite.
*Default:* `attempts(id, word_id, typed, target, correct, graded, via, mode, hints, labels, at, day)`.
- `via` replaces `where`: practice, try, write, check, listen, test, seed.
- `graded=1` only for: the first Recall or Listen answer per card per day, try answers (✓, or ✗ logged with 1–3), zw logs, test answers, and the seed.
- The error log, the fixed rule, repeat errors, top labels, the Study rule and the covered retype all read `graded=1` rows only.
- "Missed twice" means the last 2 graded attempts were wrong. The mnemonic prompt fires once, when lifetime graded misses reach 2.
- `labels` holds stable keys (`"unstressed_vowel"`), not display names. Drop `ops`; it can be recomputed from typed and target.
- The seed row (`via='seed'`) is left out of ✗ today, the 7- and 30-day labels, the trend and repeat errors.

**B8. `daily` stores ratios that can't be added up** · L261; L222, L228, L245, L250
Averaging daily errors-per-100 into a week weights a 20-word message the same as a 900-word essay. Dictation stores only the zw-logged words, so accuracy can't be recomputed. Repeat errors can already be derived from attempts.
*Default:* drop `daily` and store counts instead: `writings(id, kind, at, day, words, errors, seconds, text NULL)` and `dictations(id, at, day, words_total, words_correct)`. Weekly = `SUM(errors)*100.0/SUM(words)`. Daily figures and repeat errors become views.

**B9. The Lua sandbox has to be built by hand** · L139-140
In mlua 0.12.2, `Lua::sandbox` exists only with the `luau` feature, and the base library is always opened. So `dofile`, `loadfile`, `load` (which accepts binary chunks, *reviewer-reported*) and `print` survive any `StdLib` choice. `print` corrupts the alternate screen, `while true do end` in init.lua hangs start-up, and `:source` on the old state keeps mappings that were removed from the file.
*Default:*
- Load the standard libraries with `new_with(STRING|TABLE|MATH|UTF8)`.
- Set `dofile`, `loadfile` and `string.dump` to nil, and replace `load` with a text-only wrapper.
- Send `print` to the command-line message.
- Define a global `require` that returns only `spell`.
- Add an instruction hook of about 10M instructions and `set_memory_limit(16 MB)`.
- `:source` builds a fresh Lua state from the defaults.

**B10. Terminal setup: no bracketed paste, no cursor reset, and a "replace" cursor with no replace mode** · L79, L99, L101
ratatui 0.30.2's `init` and `restore` only handle raw mode and the alternate screen. Without `EnableBracketedPaste`, a paste arrives as typed keys and can't be dropped, and after an exit or a panic the shell keeps the bar cursor. "Underline in replace" (L79) names a mode that exists neither in the spec (there is no `R`) nor in edtui (`Normal|Insert|Visual|Search`).
*Default:* write a small `terminal.rs`:
- init: raw mode, alternate screen, `EnableBracketedPaste`.
- restore: `DisableBracketedPaste`, `SetCursorStyle::DefaultUserShape`, show the cursor, leave the alternate screen, disable raw mode.
- A panic hook that calls restore and then chains the previous hook.

Cursor shapes: bar in INSERT, COMMAND and SEARCH; block in NORMAL and VISUAL; underline only while `r` waits for its character. In views with no text field, hide the cursor and mark the selected row with `›`.

**B11. The full statusline is wider than the 60-column minimum** · L71, L76, L80, L206, L13
` INSERT │ practice 13/20 │ due 120 · new 15 │ ✗ 12 │ 5/7d │ day 14/14` is 69 columns (measured), before adding showcmd and the writing timer and word target. The spec gives no truncation order. After a two-week break, "due 340" is the overdue wall that L13 rules out, shown as a number.
*Default:* as the width shrinks, drop segments from the right: plan day, then 5/7d, then ✗, then new. The mode, position and showcmd are always shown. Show due as `min(n, session_size)` with a `+` (`due 20+`).

**B12. The database has no busy timeout, and WAL keeps recent data outside the "one file"** · L255, L197, L153
`spell add` run while the TUI is writing gets `SQLITE_BUSY`. Until a checkpoint, recent answers live in `ledger.db-wal`, so copying only `ledger.db` misses them.
*Default:* set `PRAGMA busy_timeout=2000`, keep write transactions short, and run `wal_checkpoint(TRUNCATE)` on a clean exit. `:help` says to use `sqlite3 .backup` (or `spell backup`, M6.3) while the app is running.

**B13. M0's `:help` must come from a keymap that only arrives in M1, and several features have no milestone** · L302-309; L107-110, L114, L119-120, L198
The `:words` list, which M3's `o` needs, is in no milestone. Neither are the practice keys K, `<leader>h`, 1–4, dd/u and gm. `:practice <pack>` appears only under the plan.
*Default:*
- M0: help generated from the command table, with a stub keymap section.
- M1: the full key table, including practice keys that are not active yet.
- M2: masked K, hint, 1–4, dd/u, gm and `:practice <pack>`.
- M3: the `:words` list and a word view.
- M5: the mnemonic prompt.

## Decide at the milestone

### M1

**M1.1 Passing crossterm keys to edtui panics on F1, Insert and Shift-Tab** · L40, L79
edtui 0.11.7's `From<crossterm::event::KeyCode>` ends in `_ => unimplemented!()`. F(n), BackTab, Insert, Null, CapsLock, Media and others crash the app mid-session.
*Default:* the wrapper never passes raw crossterm events to edtui (see M1.2). Add a unit test that feeds every crossterm `KeyCode` variant through the wrapper.

**M1.2 edtui's vim handler can't be the key parser, and the L40 spike wouldn't notice** · L40, L94, L99-101, L76, L120-121, L135
- edtui's vim map lacks `^ ; , r s ~ C`, INSERT Ctrl-w and counts (`3x` deletes one character).
- It adds keys that don't belong in a one-word box: `v V / n N o O J p P`.
- In INSERT it inserts every plain character, and Tab as `'\t'`, before any lookup, so `jk` can't be mapped.
- Its pending keys (`lookup`, `pending_char`) are private and never time out, so showcmd and timeoutlen can't see them.
- Its bindings are private, so `:help` can't list them.
- `/` opens edtui's own Search prompt instead of the app's.

All three L40 spike criteria still pass.
*Default:* our keymap parses every key: counts, leader, timeoutlen, showcmd, and INSERT mappings (insert `j` at once, and delete it if `k` arrives in time). It calls edtui actions through the public `EditorState::execute`: `MoveToFirst`, `ReplaceChar`, `RemoveChar(n)`, `DeleteToEndOfLine`, `DeleteWordBackward(n)`, `FindForward`. We implement `;`, `,` and `.` ourselves, because edtui's `last_change` is `pub(crate)`. edtui keeps the buffer, undo, actions and rendering, and `/` goes to the app's SEARCH line. Add "every key in L99-100 works, one test each" to the spike. If the wrapper grows past about 200 lines, take L40's fallback and write a small in-house editor for the answer box.

**M1.3 edtui's default features copy deletions to the system clipboard, and `p` pastes the answer** · L11, L15, L17, L101, L311
The defaults are `arboard`, `mouse-support` and `syntax-highlighting`. Every `x`, `dw` or `ciw` overwrites the desktop clipboard, and `p` pastes whatever was copied from a browser, which bypasses the paste ban. They also pull in syntect, onig and X11 code. On the other hand, dropping paste everywhere would break `:add word | <pasted sentence>` (L198).
*Default:* declare `edtui = { version = "0.11.7", default-features = false }`. Remove `p` and `P` from answer boxes. Drop `Event::Paste` only in the answer, retype and listen boxes, and accept it in the command line and the writing editor.

**M1.4 edtui draws its own truecolour theme, a second status line and a fake cursor** · L76, L78-79
The default `EditorTheme` uses `Color::Rgb` on a black background and draws its own status line. The cursor is a styled cell and the terminal cursor never moves, so cursor shapes don't show, and NO_COLOR is ignored.
*Default:* the wrapper always uses `EditorTheme::default().base(Style::default()).selection_style(REVERSED).hide_status_line().hide_cursor()`, calling `hide_cursor` after `base`. It then calls `frame.set_cursor_position(state.cursor_screen_position())` and sets `SetCursorStyle` from the mode.

**M1.5 `s.keymap.set` has no defined grammar** · L135-136, L106, L110, L114
The right-hand side is a key in L135 (`<Esc>`) but an action in L136 (`hint`, which is also the key sequence h-i-n-t). The same left-hand side means different things in different views (`dd` deletes a line, suspends a word, or works in lists). The spec doesn't say when `<leader>` is expanded.
*Default:* the right-hand side is always an action name from a fixed table, and `<Esc>` is the name of the "go to NORMAL" action. There are no key-to-key remaps. A mapping applies in every view where its action makes sense. `<leader>` is expanded at lookup, so `:set leader` takes effect at once. An unknown action prints `E: unknown action: x` and the mapping is skipped, as L139 does for options.

**M1.6 Unique-prefix matching and `:write` vs `:w` break vim habits** · L118-119, L206-207
- `:e` runs export, `:i` runs import, and `:s` is ambiguous, so `:s/color/colour/` fails.
- `:p` and `:t` change meaning when later milestones add `plan` and `try`.
- `:wr` and `:write` open a new editor instead of saving.
- `:wq` and `:x` match nothing.

*Default:*
- Register every command in M1; commands not built yet answer `E: :plan arrives in M6`.
- An exact match wins. Otherwise use declared vim-style minimum abbreviations: `pr[actice] pl[an] a[dd] te[st] tr[y] wo[rds] sl[ips] c[heck] li[sten] exp[ort] imp[ort] se[t] so[urce] h[elp] q[uit]`, with `w` exact only.
- Ambiguous input prints `E: ambiguous: s (set, slips, source)`.
- Rename free writing to `:draft [15m] [200w]`, so `:w`, `:wr` and `:write` always save.
- Add `:wq` and `:x`.

**M1.7 `:q`, `Ctrl-c` and getting into and out of the editor are undefined** · L153, L119-120, L206-207, L84-86
L153 says Ctrl-c quits at any moment, but writing buffers can have unsaved changes, and vim users press Ctrl-c to leave INSERT. `:q!` implies that `:q` can refuse. It is undefined whether `:q` closes the current view or the whole app. A draft has no file for `:w` to write to. Non-vim users are never taught the editor's keys.
*Default:*
- `Ctrl-c` means `:q` everywhere and is not an Esc alias.
- `:q` closes the current view. On a root view (practice, or the editor opened by `spell check`) it exits the app.
- `:q` refuses with `E37: No write since last change (add ! to override)` while a file buffer is unsaved.
- In a draft, `:w` saves to `writings.text`. Drafts open in INSERT.
- `spell check` opens in NORMAL on the first flag, with the hint `]s next · z= suggest · :w save · :q quit`.
- `?` stays help, so there is no backward search.

**M1.8 Tab completion would spell the word for me** · L16, L101, L118, L208
If `:try sep<Tab>` completes from the word list, it answers the very question `try` asks. The same goes for `:add`.
*Default:* Tab completes only command names, option names, pack slugs and paths, never the word argument of `:add` or `:try`.

**M1.9 Over SSH, Esc followed by a key can arrive as Alt+key** · L80, L94
crossterm 0.29 parses ESC plus the next byte in the same read as an ALT key. edtui binds no Alt keys, so on a laggy link `Esc x` silently does nothing and leaves me in INSERT.
*Default:* the key layer treats an unbound `Alt+<char>` as `Esc` followed by `<char>`. `:help` documents tmux `escape-time 10`.

### M2

**M2.1 Result-screen keys collide with the retype box** · L110, L170, L99, L233
After a miss, the screen is a retype box, which is in NORMAL after Esc. There, digits are counts, `dd` deletes, `u` undoes and `n` is search-next. So the L110 keys either act on the box or skip the required retype, and `gm` is unreachable exactly when L233 asks for it. The answer is already saved (L153), so an override has to undo a stored review.
*Default:* use two phases.
- Retype: the box owns every key. Enter checks the retype, and a wrong retype clears the box and stays.
- Then, or straight after a correct answer, a NORMAL result screen with no editable box: Enter or n goes on; 1–4 set the rating and advance; gm writes a mnemonic; dd suspends and stays on the screen (`suspended · u undo`); u undoes; K shows the entry. No counts here.

An override recomputes the card from the review's stored before-state (B5). Attempts, labels and the re-show stay unchanged. On an ungraded re-show it prints `E: only the first answer is rated`.

**M2.2 `:help` typed in INSERT is graded as a spelling, and so is an empty Enter** · L84, L98, L144, L169
Practice opens in INSERT and the hint says `:help for everything`, but `:` is just text in INSERT. A non-vim user's first card logs `:help` as a miss, with nonsense labels. Pressing Enter on the correct-answer screen and then Enter again submits an empty attempt on the next card.
*Default:* in answer boxes, typing `:` in INSERT opens the command line (no answer contains `:`). Only letters, space, `'` and `-` are inserted. Enter on an empty box shows `type your best guess`. The L84 hint stays as written.

**M2.3 Three paths show the word before I attempt it** · L15, L107, L233, L199-200
K works in NORMAL before submit and shows a dictionary entry whose headword, glosses and examples contain the word. L233 shows mnemonics such as `Wed-nes-day` on the card front. The cloze built from a captured sentence misses inflected or capitalised forms (`Accommodated`), or gaps only part of one (`____d`).
*Default:* before submit, K shows only the masked Recall definition, with the headword and its inflections replaced by `___`; after submit it shows the full entry. Mnemonics appear only on the result screen and in Study. The cloze gaps the whole token that matches the headword or a regular inflection, ignoring case. If nothing matches, the card shows no sentence, and `spell add` warns `word not found in sentence`.

**M2.4 Letter count, gap and comparison are undefined for "a lot", "it's" and "Wednesday"** · L64-67, L164, L185-186, L284, L286, L288
A gap like `_ ___` gives away whether the answer is one word or two. Typing `wednesday` is labelled "wrong consonant". A captured `it’s` never matches a typed `it's`. There is no label for a missing apostrophe (`theyre`).
*Default:* "N letters" counts only a–z, and the gap is N underscores, so a lot/alot and its/it's look the same. Apply NFC and map `’‘` to `'` on both sides, and compare case-insensitively. A miss only in capitals is graded correct, with `capital W` shown on the result screen and no penalty. Add a mechanical label `apostrophe`, linked to the homophones pack.

**M2.5 Exact-match grading and a naive VarCon map reject correct British spellings** · L277, L186, L132, L215-216, L257
`learned`, `spelled`, `program`, `check`, `tire`, `curb`, `story` and `license` are all in `wbritish.60`. Because `learnt` is a pack target, typing `learned` is marked wrong and labelled an Americanism. VarCon contains `A: program / B: programme`, so a naive US→GB map would flag "program" in every technical email. With `spelling="oxford"`, `wbritish_z.60` lacks organise, realise, recognise, apologise, criticise, emphasise, summarise and learnt, which are all pack targets.
*Default:*
- Pack words carry an optional `accepted` list (`learnt: [learned]`). An accepted form is graded correct, with a one-line note.
- Under "oxford", the -ize form of an -ise target is accepted, and the word list is `wbritish_s.60 ∪ wbritish_z.60`.
- A VarCon US form that is itself in the active British list is never flagged as an Americanism.
- practice/practise and licence/license become confirm traps through the homophone table (M2.10).

**M2.6 "Session" is undefined, and the weakest-words fallback is "offered"** · L28, L144, L146-152, L71, L170, L239-240
A miss on card 19 never comes back if the summary cuts off at 20. "Offer my weakest words" is a prompt, which L144 forbids. Explicit selections (`:practice <pack>`, drilling a label, the plan's pattern block) have no rule for cards that aren't due or for new_per_day. During a plan, the day's pack is introduced twice: once in the pattern block and again in practice.
*Default:*
- A session is `session_size` first presentations, built at launch or when `Enter` is pressed after the summary. Order: due error-log words that aren't fixed, then other due cards, then new words, with lowest R first within each tier.
- Re-shows are appended and not counted in `3/20`. The summary appears when the queue is empty, and quitting ends the session.
- When nothing is due, start the weakest words automatically (not due, lowest R) with the message `Nothing due · practising your weakest words`. Answers on cards that aren't due follow B5(d).
- Explicit selections may go past new_per_day. The default queue adds `max(0, new_per_day − cards first reviewed today)`.
- The pattern block counts as the introduction of its pack's words.

**M2.7 Ordering by R in SQL needs `pow()`, which the bundled SQLite lacks** · L146-147, L151, L228
libsqlite3-sys 0.38.2 doesn't define `SQLITE_ENABLE_MATH_FUNCTIONS`, but the devShell's sqlite 3.53.3 CLI has `pow()`. So a query that works in the shell fails in the app with `no such function: pow`. Fixed words would also sit in tier 1.
*Default:* `ORDER BY (today − last_review_day) / stability DESC`; with a fixed decay, R falls steadily as t/S grows, so this is the same order. Cards with no review sort first, and fixed words move to tier 2. Use `current_retrievability(state, t, FSRS6_DEFAULT_DECAY)` only for display, and keep our own copy of the parameters, since `FSRS::parameters()` is `pub(crate)`.

**M2.8 Any number of hints still rates the answer Hard** · L109, L174, L15
"Next letter" doesn't say next after what, or whether the letter goes into the box. Hinting the whole word is still rated Hard, which is a pass: stability grows, and the answer counts towards "fixed".
*Default:* a hint shows `hint: outl` above the box: the first k+1 letters, where k is the longest correct prefix I've typed. It never edits the box. Any hint makes the rating Hard. Hints covering half the letters or more make it Again, with no labels, and the answer doesn't count as right; this is also the give-up path. Store `attempts.hints`. Hints are off in the retype, in Study and in `:test`.

**M2.9 First run: the seeded "outline" card, and Study vs "opens in INSERT"** · L144, L155, L163, L175, L292, L62-73
If the seed is stored as an Again review, its relearn step means it isn't due at first launch. If it is stored as a new card, L163 puts it in Study, not the Recall card shown in the mock. L144 opens practice in INSERT, but a Study card shows the word first, and a live box next to a visible word lets me copy it.
*Default:* the seed is one graded attempt (`via='seed'`, label word boundary) plus a card with no reviews. An error-log card with no review is due now, so outline is the first card, in Recall (B6). Read L144 as "answer boxes open in INSERT". Study's show phase is NORMAL with no box, and `Enter` covers the word and opens the box in INSERT.

**M2.10 Homophone and trap sets have nowhere to live** · L186, L217, L284
The homophone label needs "the target's homophone set", and `:check` needs trap lists. No table holds them, and WordNet has no homophone relation.
*Default:* a constant table in spell-core (`[lose, loose]`, `[its, it's]`, `[a lot, alot]`, `[every day, everyday]`, `[practice, practise]`, …), shared by the labels, `:check` and `spell try`. Users can't edit it in v1.

**M2.11 `:practice [pack|label]` has no typeable names** · L119, L186, L273-290, L231
`-our/-re` is both a label and a pack, and its leading `-` reads like a flag. `y→i` can't be typed. "Double consonants and silent letters" and "Double and silent letters" share a prefix. Label names differ from pack names (`L-doubling` vs "Double L / single L").
*Default:* give each pack an ASCII slug: `our-re ise-yse double-l noun-verb british-oneoffs suffix ie-ei-y-i unstressed double-consonants homophones everyday double-silent work-study`. `:practice` takes slugs only, and drilling a label stays on `Enter` in `:slips`.

**M2.12 `dd` deletes history, and a suspended word can never be unsuspended** · L114, L110, L176, L258
The bundled SQLite turns foreign keys on by default, so deleting a word either fails or cascades away its reviews and attempts, rewriting the trend and test history. Once I leave the result screen, nothing unsuspends a word. `dd`, `o` and `Enter` mean nothing on the label rows of `:slips`.
*Default:* no hard delete in v1. `dd` toggles suspend on the result screen and in the words list, suspended rows show `⊘`, and `u` undoes. In `:slips`: Enter on a label drills it, Enter on a word opens a read-only word view (where gm edits the mnemonic and dd toggles suspend), and Tab cycles 7d/30d/all. In lists, Esc first clears an active search.

**M2.13 Fixes to built-in packs never reach an existing database** · L155, L268-270, L266
Packs are seeded only once. Seeding again would bring back suspended words or overwrite `:import csv` edits.
*Default:* store a `meta.builtin_version`. When it changes, update built-in words by headword, content columns only, never mnemonic, captured_* or suspended. `:import csv` on an existing headword fills only empty fields.

**M2.14 One-line prompts (gm, zw, `o`) have no cancel key** · L94, L110, L114, L219
If these prompts are vim boxes, Esc only switches to NORMAL, so nothing abandons the prompt.
*Default:* all three are command-line prompts (`mnemonic: `, `correct form: `, `:add `). Enter confirms and Esc cancels.

### M3

**M3.1 `spell add` can't stay under 100 ms if it triggers the first-run import, and dictionary data swells the "one file"** · L197, L255, L262, L264, L17
Importing WordNet takes about 0.4 s, while a normal `spell add` takes 16–22 ms *(reviewer-reported)*. The lex tables add 22 MB or more of rebuildable data to every backup, and they tie `user_version` migrations to data releases. Nothing notices when `SPELL_DATA_DIR` changes.
*Default:* keep the lex tables in a separate `lex.db` next to `ledger.db`, attached read-only. Only TUI start-up (with a one-line message) or `spell data build` imports. Store the imported `SPELL_DATA_DIR` in `meta` and re-import when it changes. The CLI never imports: without a lexicon, `spell add` saves the word with no definition, part of speech or variant, and the TUI fills them in later. Captured words copy the definition, part of speech and us_form when saved.

**M3.2 The SCOWL lists are Latin-1, and VarCon is only in `scowl.src`** · L54, L215-216, L132
`pkgs.scowl` is 95 MB. Its `wbritish_s.60` (identical to `wbritish.60`) and `wbritish_z.60` are ISO-8859-1, with 303 lines like `Asunci\xF3n`, so `read_to_string` errors and lossy decoding corrupts those words. `varcon.txt` is at `${pkgs.scowl.src}/varcon/varcon.txt`, not in the package output. The newer upstream release has no plain word lists *(reviewer-reported)*.
*Default:* `spell-data` copies only those two lists and `varcon.txt`, with no fetchurl for SCOWL. Decode the lists as Latin-1 (each byte is one character), with a golden test on "Asunción". Which list to use follows M2.5.

**M3.3 A naive quick-xml importer truncates 2,159 definitions** · L44, L264
quick-xml 0.42 reports entity references such as `&quot;` as separate `Event::GeneralRef` events, so a definition's text arrives in pieces. Reading one Text event per `<Definition>` silently cuts the definition at its first entity.
*Default:* collect Text and GeneralRef events until `End(Definition)`, resolving the 5 predefined entities and numeric references. Add a golden test on a definition that contains one.

**M3.4 Open English WordNet is gzipped, points to a remote DTD, and its definitions use American spelling** · L54, L262-265, L14, L199
The 2025 release is an 11.4 MB `.xml.gz` that unpacks to 89 MB, and no gzip crate is approved. 1,190 definitions contain color, center, organize or behavior forms, against 18 with the British forms, and these definitions appear on cards and in `spell try`.
*Default:*
- Fetch it in Nix and unpack it at build time: `fetchurl { url = "https://github.com/globalwordnet/english-wordnet/releases/download/2025-edition/english-wordnet-2025.xml.gz"; hash = "sha256-nKbR3Ldfgi/dZmF/fZ2kgUKs443VRNatXi/soWdK0/4="; }`, then `gunzip -c` to `oewn.xml`.
- `spell data build` expects the plain `.xml` and prints the gunzip command.
- Never resolve the DTD.
- At import, rewrite definition and example words with VarCon's US→GB map, skipping forms that are themselves in the British list, so "computer program" stays.
- Show the CC-BY 4.0 attribution in `:help about`.

**M3.5 No data source gives syllables for captured words** · L163, L169, L199, L257, L311
WordNet has lemmas, IPA, definitions and examples, but no syllable data. IPA and Wiktionary import are out of scope.
*Default:* captured words store `syllables = NULL` and screens show the plain word. The say-it-as-spelt split I write with `gm` (L233) serves instead. No hyphenation algorithm.

**M3.6 Capture edge cases: prompts, unknown words, duplicates and `:test new`** · L197-200, L257, L152
`spell add` can't prompt: in batch mode stdin carries the data, and any prompt breaks the 100 ms budget. A mistyped capture becomes a card that drills a misspelling. Capturing a word that already exists (for example the built-in "separate") records no date, so "today's captures" can't be found. An empty `:test new` breaks "never show an empty screen", and the name reads as "start a new test".
*Default:*
- The CLI never prompts. It saves the British headword and prints `saved colour (you typed the US form color)`. In the TUI, `:add` asks y/n on the command line.
- An unknown word is still saved, with the message `not in the British word list: check the spelling`.
- Capturing an existing word replaces its sentence and source and sets `words.captured_at`.
- Rename `:test new` to `:practice new` and `spell practice --new`, selecting words with `captured_at` today. With none, show `No captures today · :add <word>` and stay on the current view.

### M4

**M4.1 Misses logged outside practice have no effect on FSRS** · L209, L212, L219, L249, L174, L228
Take a word with stability 60 days, misspelt in an email on day 40 and caught by `:check`. If that miss isn't a review, the word isn't due for weeks, and my next practice answer, typed after seeing the proof view, is Good and gives stability ≈132 days. The core promise (L7) fails for real-world errors.
*Default:* apply B5(d). A miss logged from try, check, a draft or listen is an Again review (if the card has had none today) and makes the card due today. A word with no card gets one, due today, in the error-log tier and outside new_per_day. Correct tries and all test answers are stored as attempts only (M6.2).

**M4.2 "Errors per 100 words" is undefined** · L222, L228, L243, L214-219
`:check` can run many times on one text, homophone traps are only "for me to confirm", names count unless I `zg` them, and `zw` is optional. Counting the last pass gives about 0, counting only zw rewards not logging, and reopening a file counts its words again.
*Default:* write one row per editor session when it closes. Words = prose tokens (code excluded) at the first pass. Errors = distinct words flagged in any pass, minus `zg` dismissals, with homophone and one-word/two-word traps counted only when confirmed with `zw`. `spell check` stores counts and a 64-bit hash of the text, never the text itself, and skips the row if that hash was already measured.

**M4.3 `:check` flags go stale, show while I type, and can't be dismissed for one text** · L16, L214-219
edtui highlights are fixed (row, col) ranges that no edit adjusts, so underlines land on the wrong letters after an edit. Flags stay visible in INSERT, which L16 forbids. A homophone trap can only be cleared with `zg`, which adds "loose" to the dictionary everywhere. Picking a `z=` suggestion and replacing on `zw` are undefined, and the correction typed for zw isn't checked, so logging `seperate` with the correction `seperete` creates a card for a misspelling.
*Default:*
- Hide flags in INSERT. On leaving INSERT, drop the flags on changed lines; `:check` recomputes them.
- `zg` on a trap or boundary flag dismisses it for this text only, with no dictionary write.
- `z=` shows a numbered list; picking a number replaces the word (undoable) without logging.
- `zw` prompts `correct form: `. The answer must be in the word list or my personal dictionary, otherwise `E: not in the British word list`. It logs the error and replaces the word (undoable).

**M4.4 `spell try`: where the attempt comes from, non-TTY use, and three different logging rules** · L208-212, L219
It is unclear whether the argument is the attempt or there is a second prompt. ✗ logs with 1–3, an Americanism logs automatically, and the homophone branch has no logging at all. "Any other key exits" needs raw mode, and nothing covers running it without a TTY.
*Default:* the argument is the attempt; with no argument, prompt once. Print inline, without an alternate screen. The ✗ and homophone branches both show a numbered list, where 1–3 logs the attempt (B5(d)) and creates a card, and any other key exits. An Americanism logs automatically, as written. Without a TTY, print the result and exit 1 on ✗, without logging.

**M4.5 `spell check -` reads stdin that the TUI also uses** · L207
crossterm falls back to `/dev/tty` for key input, so keys still work. But starting the TUI before stdin reaches EOF cuts the text short, and `… | spell check - | other` draws the TUI into the pipe.
*Default:* read stdin to EOF, then start the terminal. If stdout isn't a TTY, exit with `spell check - needs a terminal on stdout`.

### M5

**M5.1 "Words fixed this month" needs to know when a word became fixed** · L228, L263
A view over the current state can say whether a word is fixed (last 3 graded attempts right and stability ≥ 30 days), but not when it became fixed.
*Default:* add `cards.fixed_at`. Set it in the transaction that makes the rule true, clear it on a graded miss, and recompute it on an override. The error_log view's `fixed` is `fixed_at IS NOT NULL`.

### M6

**M6.1 The plan counts days two ways, and day 13, the rule card and block progress are undefined** · L238-241, L272, L279, L130
"Day N counts from the start" contradicts "missing a day doesn't skip content". Days 2–6 and 8–12 have packs and days 1, 7 and 14 have tests, but day 13 has nothing. A "rule card" isn't one of the card modes. ○/◐/● and "minutes spent" have no measure. "Rises to 15" would lower a new_per_day I had set to 20.
*Default:*
- Day N is the Nth distinct day with any activity since `:plan start`, so a missed day pauses the plan.
- Day 13 drills my top error label.
- A rule card is a Study-style screen showing the label's tip and two pack examples; Enter continues.
- Minutes are active time in the block's view, ignoring idle gaps over 60 s, stored in `plan_time(day, block, seconds)`. A block shows ◐ above 0 minutes and ● at its lower bound.
- On test days, the test replaces the pattern block.
- While a plan runs, `new_per_day = max(option, 15)`.

**M6.2 `:test`: a stored seed doesn't keep the list stable, and what test answers do is undefined** · L243, L313, L44, L46
Re-picking from a seed changes the list whenever later versions edit the packs, and a seeded random generator needs `rand`, which isn't approved. There is no run id, no category for words with several tags, and no handling for partial runs (Ctrl-c) or runs with and without audio. Proof marks, retypes and hints would teach in the middle of the benchmark. Making answers FSRS reviews would add up to 100 new cards on day 1, skipping Study and new_per_day.
*Default:*
- Pick the list once and store it in `test_items(position, word_id, category)`, using a stable sort by an in-house hash, with no new dependency.
- Store runs in `test_runs(id, started_at, finished_at NULL, day, audio, plan_day)`, and add `test_run_id` to attempts and writings.
- Answers are graded attempts with `via='test'`: no FSRS review, no hint, no K, no proof view, no retype. Each card shows a one-line ✓ or ✗; the details are in the report.
- The report shows finished runs only, and `:test` resumes an unfinished run.

**M6.3 `spell backup` writes JSON that can't be restored** · L266
A JSON format must keep up with every migration, yet the spec gives no way to restore it.
*Default (needs your yes):* `spell backup <path>` uses `VACUUM INTO`, a consistent single-file copy that is restored by copying it back. If JSON stays, write it in one read transaction and document it as export-only.

### M7

**M7.1 In `:listen`, Space (replay) is also `<leader>`** · L106, L249, L121
A lone Space has to wait for timeoutlen (1 s) before it can replay; otherwise `<leader>l`, `<leader>s` and `<leader>h` stop working in this view. L249 also doesn't say how `zw` picks a word or which key moves to the next sentence.
*Default:* replay is `<leader>s`, the same as in practice, and bare Space does nothing. On the result, `]s` and `[s` move between missed words, `zw` logs the word under the cursor, and Enter moves to the next sentence. The `-`/`+` speed lasts for the session.

**M7.2 The TTS cache has no location and would hold audio of private files** · L251, L17
`:listen <file>` would cache audio of every sentence of a private file, with no size limit.
*Default:* cache in `$XDG_CACHE_HOME/spell-ledger/tts/<hash(engine|voice|rate|text)>.wav`, for words and pack or captured sentences only. Sentences from `:listen <file>` go to a temp file that is deleted after playing. Pass text on stdin (`espeak-ng --stdin`).

## Verified facts

**Crates** (sources in `~/.cargo/registry`)

- **edtui 0.11.7**
  - Depends on ratatui-core 0.1 and ratatui-widgets 0.3, which match ratatui 0.30.2.
  - `EditorMode` has only Normal, Insert, Visual and Search.
  - The crossterm `KeyCode` conversion ends in `_ => unimplemented!()`.
  - Default features are `arboard`, `mouse-support` and `syntax-highlighting`.
  - In Insert mode, plain and Shift characters and Tab (`'\t'`) are inserted before any lookup.
  - The vim map has no `^ ; , r s ~ C`, no Ctrl-w and no counts.
  - These actions are public: `ReplaceChar(char)`, `RemoveChar(usize)`, `DeleteWordBackward(usize)`, `DeleteToEndOfLine`, `MoveToFirst()`, `FindForward(Option<char>)`.
  - `EditorState::execute` is public; `last_change` is `pub(crate)`.
  - The handler's `lookup`, `pending_char` and `register` are private.
  - Deletions call `state.clip.set_text`.
  - The default theme uses `Color::Rgb`.
  - `hide_cursor()`, `hide_status_line()` and `cursor_screen_position()` exist.
  - No edit action adjusts highlights.
- **fsrs 6.6.2**
  - `next_states(Option<MemoryState>, f32, days_elapsed: u32)`.
  - `current_retrievability(MemoryState, days_elapsed: f32, decay: f32)`.
  - `FSRS6_DEFAULT_DECAY = 0.1542`.
  - `FSRS::parameters()` is `pub(crate)`.
  - Same-day reviews (`delta_t == 0`) use a short-term stability formula.
  - It declares no rust-version. Dependencies include rand 0.10.1, ndarray 0.17.2, rayon 1.12 and priority-queue =2.7.0.
- **rusqlite 0.40.2 / libsqlite3-sys 0.38.2**: bundled SQLite 3.53.2, built with `-DSQLITE_DEFAULT_FOREIGN_KEYS=1` and JSON1, without `SQLITE_ENABLE_MATH_FUNCTIONS`.
- **mlua 0.12.2** (rust-version 1.88): `sandbox()` exists only with `luau`; the base library is always opened; `set_hook` and `set_memory_limit` are available.
- **quick-xml 0.42.0** (rust-version 1.86): has `Event::GeneralRef`.
- **ratatui 0.30.2** (rust-version 1.88.0): `init` and `restore` handle only raw mode and the alternate screen.
- **crossterm 0.29.0**: ESC plus a byte in the same read is parsed as ALT; input falls back to `/dev/tty` when stdin isn't a TTY.
- **crane** (rev in the local store): `filterCargoSources` keeps `*.rs`, `*.toml`, `Cargo.lock` and `.cargo/config`; `cargoClippy` defaults to `--all-targets` and `--locked`; `fileset.commonCargoSources` exists.

**nixpkgs** (registry, 2026-10-13)

- Toolchain: rustc, cargo, clippy and rustfmt 1.98.1; rust-analyzer-2026-09-21; cargo-nextest-0.9.144.
- Other tools: sqlite-3.53.3; espeak-ng-1.52.0.1-unstable-2025-09-09; scowl-2020.12.07.
- `piper` is piper-0.8, the ratbagd mouse GUI. `piper-tts` is piper-tts-1.8.0, with program `piper`.

**SCOWL** (`pkgs.scowl`)

- `wbritish.60` is identical to `wbritish_s.60` (123,382 lines); `wbritish_z.60` has 123,346 lines.
- The lists are Latin-1, with 303 lines containing high bytes.
- `varcon.txt` (846 KB) is only in `scowl.src`. Its lines are sense-tagged, for example `A B 1: program | computer program` and `A B. Z: learned / B Zv: learnt`.
- `wbritish_z.60` lacks organise, realise, recognise, apologise, criticise, emphasise, summarise and learnt.
- Neither list has `alot`.
- learned, spelled, program, check, tire, curb, story and license are all in `wbritish.60`.

**Open English WordNet 2025**

- The URL and hash are as in M3.4; I confirmed the hash with `nix store prefetch-file`.
- The DOCTYPE points to a remote DTD, and the licence is CC-BY 4.0.
- 2,159 `<Definition>` lines contain entity references.
- 1,190 definitions contain color, center, organize or behavior forms, against 18 with the British forms.

**Measured**

- The full statusline is 69 columns.

**Reviewer-reported, not re-run**

- The full dependency set builds on Rust 1.88.0.
- edtui without default features has 146 unique dependencies, against 184 with defaults.
- The WordNet import takes about 405 ms, and a normal `spell add` 16–22 ms.
- With FSRS-6 defaults, a new card rated Again gets stability 0.212 and one rated Good gets stability 2.3065 and difficulty ≈2.12.
- `load(string.dump(f))` runs under `new_with`.
- piper-tts packages no voice.
- SCOWL rel-2026.02.25 has no plain word lists.

## Dropped

- "The flake sees only git-tracked files": generic Nix behaviour, and the directory is now a git repo with a .gitignore. Kept as one clause in B1.
- "fsrs pulls in 44 crates": no action needed, since the spec chose fsrs on purpose. The `pub(crate) parameters()` fact moved to M2.7.
- "Tests in the Nix sandbox have no HOME, time zone or TTY": generic. Covered by B4's rule that every function takes `now` and the time zone.
- "Privacy: email text, argv, DefaultHasher": speculative, since the spec never stores checked text. The concrete parts are in M4.2 and M7.2.
- "VarCon must be fetched separately" (learning-data): wrong. It is in `pkgs.scowl.src`.
- "`spelling="oxford"` uses `wbritish_z.60`" (feasibility): wrong as a fix, because that list lacks organise, realise, learnt and other pack targets. Replaced by the union in M2.5.
- "quick-xml compares element names as `&str`": unverified and irrelevant to the issue.
- "The day starts at local midnight" (learning-data): replaced by the 04:00 rollover in B4, which two of three reviewers proposed and Anki uses.
- "Keep the clock steps as `cards.step` and `due`" (learning-data): replaced by the smaller B5(b).
- "Test misses become FSRS Again reviews" (learning-data): replaced by attempts-only answers in M6.2, which keep the benchmark clean and avoid a flood of new cards on day 1.
- "Change the first-run hint to 'Esc then :help'": no longer needed once `:` in INSERT opens the command line (M2.2).
- "Soft delete with `words.deleted_at`": replaced by dd toggling suspend, which needs no new column (M2.12).
- "Build `lex.db` inside the Nix derivation": more than needed. Importing into `lex.db` from the TUI is enough (M3.1).
- "`cards.introduced_day`": can be derived from the first review day.
- "Listen also requires the last graded attempt to be right": an extra condition, dropped for the smaller rule in B6.
- "`spell add` and zw require a second Enter and add to the personal dictionary": the CLI warns instead of prompting (M3.6), and zw rejects unknown words (M4.3).
