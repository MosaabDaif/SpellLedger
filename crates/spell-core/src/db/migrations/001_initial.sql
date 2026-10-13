-- Spell Ledger schema, version 1.
--
-- Conventions
--   * Instants are INTEGER Unix seconds (UTC). Read them with datetime(at, 'unixepoch', 'localtime').
--   * `day` columns hold the local day a row happened on, 'YYYY-MM-DD', written at insert
--     time. A day starts at 04:00 local time (see spell_core::day). Storing it means
--     travel or a clock change never moves past days, and weeks are a plain GROUP BY.
--   * JSON columns hold arrays written by serde_json; SQLite's json_each() can read them.
--   * TEXT columns that act as enums have a CHECK listing every allowed value.
--   * Store counts (numerators and denominators), never ratios, so weeks and months
--     can be summed honestly. Ratios such as errors per 100 words are computed on read.
--   * Anything that can be derived from history is derived, not stored: a card's
--     mode (Study, Recall, Listen), its streaks, whether a word is fixed.

-- Every word the app knows: built-in pack words, words captured while reading,
-- and words added because I misspelt them in `try` or `check`.
-- A word in several packs is stored once; its packs are in `tags`.
CREATE TABLE words (
    id                INTEGER PRIMARY KEY,
    headword          TEXT    NOT NULL UNIQUE,      -- as written in prose: 'Wednesday', 'a lot', 'it''s'
    syllables         TEXT,                          -- 'ac·com·mo·date' (U+00B7 between syllables)
    pos               TEXT,                          -- part of speech: 'noun', 'verb', 'adjective', ...
    definition        TEXT,                          -- one line, plain learner English
    example           TEXT,                          -- an original British sentence containing the headword
    tip               TEXT,                          -- the built-in memory tip
    mnemonic          TEXT,                          -- my own mnemonic or say-it-as-spelt split (`gm`)
    tags              TEXT    NOT NULL DEFAULT '[]', -- JSON: pack ids and features, e.g. ["our-re", "unstressed"]
    us_form           TEXT,                          -- the American spelling when it differs: colour -> 'color'
    origin            TEXT    NOT NULL CHECK (origin IN ('builtin', 'builtin-extended', 'capture', 'log', 'import')),
    captured_sentence TEXT,                          -- the latest capture replaces these three
    captured_source   TEXT,
    captured_at       INTEGER,                       -- finds today's captures, including re-captured old words
    created_at        INTEGER NOT NULL,
    deleted_at        INTEGER                        -- `dd` in the words list; `u` clears it. History stays.
);

-- One scheduling card per word: its FSRS memory state. Intervals are whole days (at
-- least one), so a card is due on a day, not at an instant, and there are no
-- minute-long learning steps: the re-show later in the same session does that job.
-- A card is new until its first graded review gives it a stability.
CREATE TABLE cards (
    word_id         INTEGER PRIMARY KEY REFERENCES words(id) ON DELETE CASCADE,
    stability       REAL,                        -- FSRS stability in days; NULL while new
    difficulty      REAL,                        -- FSRS difficulty, 1 to 10; NULL while new
    due_day         TEXT,                        -- NULL while new (or set to put a word in the queue)
    last_review_day TEXT,
    reps            INTEGER NOT NULL DEFAULT 0,
    lapses          INTEGER NOT NULL DEFAULT 0,
    suspended       INTEGER NOT NULL DEFAULT 0 CHECK (suspended IN (0, 1)),
    introduced_day  TEXT                         -- first shown; counts against new_per_day that day
);
CREATE INDEX cards_due ON cards(due_day) WHERE suspended = 0;

-- A sitting: a practice session, a drill, `:test new`, a `:test` run or a dictation.
-- `:test` runs live here (kind = 'test') rather than in a table of their own.
CREATE TABLE sessions (
    id         INTEGER PRIMARY KEY,
    kind       TEXT    NOT NULL CHECK (kind IN ('practice', 'drill', 'new', 'test', 'listen')),
    started_at INTEGER NOT NULL,
    ended_at   INTEGER,                          -- NULL: abandoned or still running
    pack       TEXT,                             -- `:practice <pack>` or the label being drilled
    plan_day   INTEGER                           -- 1 to 14 when run as part of the plan
);

-- A piece of writing that went through the check pass: free writing (`:write`),
-- a checked file or stdin (`spell check`), or the writing task in `:test`.
CREATE TABLE writings (
    id           INTEGER PRIMARY KEY,
    kind         TEXT    NOT NULL CHECK (kind IN ('write', 'check', 'test')),
    path         TEXT,                           -- the file for `spell check <file>`
    body         TEXT,                           -- kept for `:write` and `:test` only: checked
                                                 -- files (other people's emails) are never stored
    words        INTEGER NOT NULL DEFAULT 0,     -- denominator of errors per 100 words
    errors       INTEGER NOT NULL DEFAULT 0,     -- numerator of errors per 100 words
    target_words INTEGER,                        -- `:write 200w`
    target_secs  INTEGER,                        -- `:write 15m`
    session_id   INTEGER REFERENCES sessions(id) ON DELETE SET NULL,
    started_at   INTEGER NOT NULL,
    ended_at     INTEGER,
    day          TEXT    NOT NULL
);

-- Every time I spelt something and the app judged it. The error log is a view over this.
-- `context` is the spec's "where" (a reserved word in SQL).
--
-- `graded` marks the attempts that count for the error log, the fixed rule, labels,
-- repeat errors and "missed twice". Graded: the first Recall or Listen answer to a word
-- on a day (which is also its FSRS review); logged misses from try, check, write and
-- listen; correct tries; test answers; the seeded 'outline'. Not graded: Study copies,
-- retypes after a miss, and re-shows after a miss. Ungraded attempts are still stored.
CREATE TABLE attempts (
    id         INTEGER PRIMARY KEY,
    word_id    INTEGER REFERENCES words(id) ON DELETE SET NULL,  -- NULL: a correct `try` of a word not in practice
    target     TEXT    NOT NULL,                 -- the correct spelling
    typed      TEXT    NOT NULL,                 -- what I submitted (fixes before Enter are free)
    correct    INTEGER NOT NULL CHECK (correct IN (0, 1)),
    graded     INTEGER NOT NULL CHECK (graded IN (0, 1)),
    context    TEXT    NOT NULL
                       CHECK (context IN ('practice', 'try', 'write', 'check', 'listen', 'test', 'seed')),
    ops        TEXT    NOT NULL DEFAULT '[]',    -- JSON: alignment ops (Match, Sub, Extra, Missing, Swap)
    labels     TEXT    NOT NULL DEFAULT '[]',    -- JSON: stable label keys, e.g. ["unstressed_vowel"]
    session_id INTEGER REFERENCES sessions(id) ON DELETE SET NULL,
    writing_id INTEGER REFERENCES writings(id) ON DELETE SET NULL,
    at         INTEGER NOT NULL,
    day        TEXT    NOT NULL
);
CREATE INDEX attempts_word ON attempts(word_id, at);
CREATE INDEX attempts_day ON attempts(day);

-- Graded FSRS reviews: at most one per card per day (the unique index), so how often
-- I relaunch or press Enter can't change scheduling. Every attempt, including
-- same-day ones, stays in `attempts` for an optimiser to use later.
-- Both memory states are stored: the one before lets a 1-4 override on the result
-- screen recompute the review without replaying the card's history; the one after
-- is the stability history that "fixed this month" is worked out from.
CREATE TABLE reviews (
    id                INTEGER PRIMARY KEY,
    word_id           INTEGER NOT NULL REFERENCES words(id) ON DELETE CASCADE,
    attempt_id        INTEGER REFERENCES attempts(id) ON DELETE SET NULL,
    at                INTEGER NOT NULL,
    day               TEXT    NOT NULL,
    rating            INTEGER NOT NULL CHECK (rating BETWEEN 1 AND 4),  -- 1 Again, 2 Hard, 3 Good, 4 Easy
    mode              TEXT    NOT NULL CHECK (mode IN ('recall', 'listen')),  -- Study is never graded
    elapsed_days      INTEGER NOT NULL,          -- whole days since the previous review; 0 for the first
    stability_before  REAL,                      -- NULL for a new card
    difficulty_before REAL,
    stability         REAL    NOT NULL,          -- after this review
    difficulty        REAL    NOT NULL,
    due_day           TEXT    NOT NULL
);
CREATE UNIQUE INDEX reviews_one_per_day ON reviews(word_id, day);
CREATE INDEX reviews_day ON reviews(day);

-- Per-day numbers that no other table can give: dictation accuracy and time per plan block.
-- Days practised, misses and repeat errors are derived from `reviews` and `attempts`.
CREATE TABLE daily (
    day               TEXT    PRIMARY KEY,
    dictation_words   INTEGER NOT NULL DEFAULT 0,
    dictation_correct INTEGER NOT NULL DEFAULT 0,
    secs_reviews      INTEGER NOT NULL DEFAULT 0,
    secs_pattern      INTEGER NOT NULL DEFAULT 0,
    secs_listening    INTEGER NOT NULL DEFAULT 0,
    secs_writing      INTEGER NOT NULL DEFAULT 0,
    secs_log          INTEGER NOT NULL DEFAULT 0
) WITHOUT ROWID;

-- The optional 14-day programme. A plan is running while stopped_at and finished_at are both NULL.
CREATE TABLE plans (
    id          INTEGER PRIMARY KEY,
    started_at  INTEGER NOT NULL,
    stopped_at  INTEGER,                         -- `:plan stop`
    finished_at INTEGER                          -- after day 14's report
);

-- Which plan day was done on which local day. Missing a day doesn't skip content:
-- today's plan day is one more than the last day recorded here.
CREATE TABLE plan_days (
    plan_id INTEGER NOT NULL REFERENCES plans(id) ON DELETE CASCADE,
    n       INTEGER NOT NULL CHECK (n BETWEEN 1 AND 14),
    day     TEXT    NOT NULL,
    PRIMARY KEY (plan_id, n)
) WITHOUT ROWID;

-- The fixed `:test` list: 100 words picked once and then stored, so later changes to
-- the built-in packs can't change "the same 100 words".
CREATE TABLE test_words (
    position INTEGER PRIMARY KEY CHECK (position BETWEEN 1 AND 100),
    word_id  INTEGER NOT NULL REFERENCES words(id),
    category TEXT    NOT NULL                    -- for per-category scores in the report
);

-- Words I've told the checker are fine (`zg`).
CREATE TABLE user_dict (
    word     TEXT    PRIMARY KEY,
    added_at INTEGER NOT NULL
) WITHOUT ROWID;

-- Small facts: dictionary import versions and dates, the built-in pack version.
CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;

-- The dictionary tables (word list, variants, definitions) live in a separate lex.db that
-- the app opens read-only (M3). It can be rebuilt any time, so this file holds only my
-- own data; captured words copy what they need (definition, part of speech, syllables).

-- Every word I've misspelt at least once (in a graded attempt), with whether it's fixed.
-- Fixed: the last 3 graded attempts were right and FSRS stability is at least 30 days.
-- Fixed words stay in practice; the slips screen just stops putting them at the top.
CREATE VIEW error_log AS
WITH ranked AS (
    SELECT id, word_id, typed, correct, at,
           ROW_NUMBER() OVER (PARTITION BY word_id ORDER BY at DESC, id DESC) AS recency
    FROM attempts
    WHERE word_id IS NOT NULL AND graded = 1
)
SELECT w.id                                       AS word_id,
       w.headword                                 AS headword,
       SUM(r.correct = 0)                         AS misses,
       COUNT(*)                                   AS attempts,
       MIN(CASE WHEN r.correct = 0 THEN r.at END) AS first_miss_at,
       MAX(CASE WHEN r.correct = 0 THEN r.at END) AS last_miss_at,
       (SELECT x.typed FROM ranked x
         WHERE x.word_id = w.id AND x.correct = 0
         ORDER BY x.recency LIMIT 1)              AS last_wrong,
       w.mnemonic IS NOT NULL                     AS has_mnemonic,
       c.stability                                AS stability,
       (SUM(CASE WHEN r.recency <= 3 THEN r.correct ELSE 0 END) = 3
        AND COALESCE(c.stability, 0) >= 30)       AS fixed
FROM ranked r
JOIN words w ON w.id = r.word_id AND w.deleted_at IS NULL
LEFT JOIN cards c ON c.word_id = w.id
GROUP BY w.id
HAVING SUM(r.correct = 0) > 0;
