-- Spell Ledger schema, version 1.
--
-- Conventions
--   * Times are INTEGER Unix seconds (UTC). Read them with datetime(at, 'unixepoch', 'localtime').
--   * `day` columns hold a local calendar date as 'YYYY-MM-DD'.
--   * JSON columns hold arrays written by serde_json; SQLite's json_each() can read them.
--   * TEXT columns that act as enums have a CHECK listing every allowed value.
--   * Store counts (numerators and denominators), never ratios, so weeks and months
--     can be summed honestly. Ratios such as errors per 100 words are computed on read.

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
    captured_sentence TEXT,
    captured_source   TEXT,
    created_at        INTEGER NOT NULL
);

-- One scheduling card per word: the FSRS memory state, our own learning steps,
-- and the card mode (Study, Recall, Listen).
CREATE TABLE cards (
    word_id      INTEGER PRIMARY KEY REFERENCES words(id) ON DELETE CASCADE,
    state        TEXT    NOT NULL DEFAULT 'new'
                         CHECK (state IN ('new', 'learning', 'review', 'relearning')),
    step         INTEGER NOT NULL DEFAULT 0,     -- index into the learning or relearning steps
    due          INTEGER,                        -- NULL while new
    stability    REAL,                           -- FSRS stability in days; NULL while new
    difficulty   REAL,                           -- FSRS difficulty, 1 to 10; NULL while new
    last_review  INTEGER,
    reps         INTEGER NOT NULL DEFAULT 0,
    lapses       INTEGER NOT NULL DEFAULT 0,
    mode         TEXT    NOT NULL DEFAULT 'study' CHECK (mode IN ('study', 'recall', 'listen')),
    streak       INTEGER NOT NULL DEFAULT 0,     -- consecutive successes; moves the card up a mode
    miss_streak  INTEGER NOT NULL DEFAULT 0,     -- consecutive misses; two in a row means Study
    suspended    INTEGER NOT NULL DEFAULT 0 CHECK (suspended IN (0, 1)),
    introduced_at INTEGER                        -- first shown; counts against new_per_day that day
);
CREATE INDEX cards_due ON cards(due) WHERE suspended = 0;

-- A sitting: a practice session, a drill, `:test new`, a `:test` run or a dictation.
-- Only the first attempt per word in a session counts for FSRS.
-- `:test` runs live here (kind = 'test') rather than in a table of their own.
CREATE TABLE sessions (
    id         INTEGER PRIMARY KEY,
    kind       TEXT    NOT NULL CHECK (kind IN ('practice', 'drill', 'new', 'test', 'listen')),
    started_at INTEGER NOT NULL,
    ended_at   INTEGER,
    pack       TEXT,                             -- `:practice <pack>` or the label being drilled
    plan_day   INTEGER                           -- 1 to 14 when run as part of the plan
);

-- A piece of writing that went through the check pass: free writing (`:write`),
-- a checked file or stdin (`spell check`), or the writing task in `:test`.
CREATE TABLE writings (
    id           INTEGER PRIMARY KEY,
    kind         TEXT    NOT NULL CHECK (kind IN ('write', 'check', 'test')),
    path         TEXT,                           -- the file for `spell check <file>`
    body         TEXT,                           -- kept for `:write` and `:test`; NULL for files checked in place
    words        INTEGER NOT NULL DEFAULT 0,     -- denominator of errors per 100 words
    errors       INTEGER NOT NULL DEFAULT 0,     -- numerator of errors per 100 words
    target_words INTEGER,                        -- `:write 200w`
    target_secs  INTEGER,                        -- `:write 15m`
    session_id   INTEGER REFERENCES sessions(id) ON DELETE SET NULL,
    started_at   INTEGER NOT NULL,
    ended_at     INTEGER
);

-- Every time I spelt something and the app judged it. The error log is a view over this.
-- `context` is the spec's "where" (a reserved word in SQL).
CREATE TABLE attempts (
    id         INTEGER PRIMARY KEY,
    word_id    INTEGER REFERENCES words(id) ON DELETE SET NULL,  -- NULL: a correct `try` of a word not in practice
    target     TEXT    NOT NULL,                 -- the correct spelling
    typed      TEXT    NOT NULL,                 -- what I submitted (fixes before Enter are free)
    correct    INTEGER NOT NULL CHECK (correct IN (0, 1)),
    context    TEXT    NOT NULL
                       CHECK (context IN ('practice', 'try', 'write', 'check', 'listen', 'test', 'seed')),
    ops        TEXT    NOT NULL DEFAULT '[]',    -- JSON: alignment ops (Match, Sub, Extra, Missing, Swap)
    labels     TEXT    NOT NULL DEFAULT '[]',    -- JSON: error labels
    counted    INTEGER NOT NULL DEFAULT 1 CHECK (counted IN (0, 1)),  -- 0: a repeat within the same session
    session_id INTEGER REFERENCES sessions(id) ON DELETE SET NULL,
    writing_id INTEGER REFERENCES writings(id) ON DELETE SET NULL,
    at         INTEGER NOT NULL
);
CREATE INDEX attempts_word ON attempts(word_id, at);
CREATE INDEX attempts_at ON attempts(at);

-- Every FSRS review, kept so an optimiser can be fitted later.
-- The memory state stored is the state after the review. A 1-4 override on the
-- result screen rewrites this row before moving on.
CREATE TABLE reviews (
    id           INTEGER PRIMARY KEY,
    word_id      INTEGER NOT NULL REFERENCES words(id) ON DELETE CASCADE,
    attempt_id   INTEGER REFERENCES attempts(id) ON DELETE SET NULL,
    at           INTEGER NOT NULL,
    rating       INTEGER NOT NULL CHECK (rating BETWEEN 1 AND 4),  -- 1 Again, 2 Hard, 3 Good, 4 Easy
    state_before TEXT    NOT NULL CHECK (state_before IN ('new', 'learning', 'review', 'relearning')),
    stability    REAL    NOT NULL,
    difficulty   REAL    NOT NULL,
    due          INTEGER NOT NULL,
    mode         TEXT    NOT NULL CHECK (mode IN ('study', 'recall', 'listen'))
);
CREATE INDEX reviews_word ON reviews(word_id, at);
CREATE INDEX reviews_at ON reviews(at);

-- Per-day numbers that no other table can give: dictation accuracy and time per plan block.
-- Days practised, misses and repeat errors are derived from `reviews` and `attempts`.
CREATE TABLE daily (
    day               TEXT    PRIMARY KEY,       -- local 'YYYY-MM-DD'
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

-- Which plan day was done on which local date. Missing a calendar day doesn't skip
-- content: today's plan day is one more than the last day recorded here.
CREATE TABLE plan_days (
    plan_id INTEGER NOT NULL REFERENCES plans(id) ON DELETE CASCADE,
    n       INTEGER NOT NULL CHECK (n BETWEEN 1 AND 14),
    day     TEXT    NOT NULL,
    PRIMARY KEY (plan_id, n)
) WITHOUT ROWID;

-- The fixed `:test` list: 100 words picked once (seed in meta 'test_seed') and then
-- stored, so later changes to the built-in packs can't change "the same 100 words".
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

-- Small facts: 'test_seed', dictionary import versions and dates.
CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;

-- Imported dictionary data (`spell data build` or SPELL_DATA_DIR). Rebuildable; the app
-- never edits these by hand. Words keep their case: 'Wednesday', 'London'.

-- SCOWL size 60: `ise` from the British list, `oxford` from the British -ize list.
CREATE TABLE lex_wordlist (
    word   TEXT    PRIMARY KEY,
    ise    INTEGER NOT NULL DEFAULT 0 CHECK (ise IN (0, 1)),
    oxford INTEGER NOT NULL DEFAULT 0 CHECK (oxford IN (0, 1))
) WITHOUT ROWID;

-- VarCon: an American spelling and its British form.
CREATE TABLE lex_variants (
    us TEXT NOT NULL,
    gb TEXT NOT NULL,
    PRIMARY KEY (us, gb)
) WITHOUT ROWID;
CREATE INDEX lex_variants_gb ON lex_variants(gb);

-- Open English WordNet senses, most common first within (word, pos).
CREATE TABLE lex_defs (
    id         INTEGER PRIMARY KEY,
    word       TEXT    NOT NULL,
    pos        TEXT    NOT NULL,
    definition TEXT    NOT NULL,
    example    TEXT,
    rank       INTEGER NOT NULL
);
CREATE INDEX lex_defs_word ON lex_defs(word, rank);

-- Every word I've misspelt at least once, with whether it's fixed.
-- Only counted attempts are used, so repeats within one session don't inflate anything.
-- Fixed: the last 3 counted attempts were right and FSRS stability is at least 30 days.
-- Fixed words stay in practice; the slips screen just stops putting them at the top.
CREATE VIEW error_log AS
WITH ranked AS (
    SELECT id, word_id, typed, correct, at,
           ROW_NUMBER() OVER (PARTITION BY word_id ORDER BY at DESC, id DESC) AS recency
    FROM attempts
    WHERE word_id IS NOT NULL AND counted = 1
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
JOIN words w ON w.id = r.word_id
LEFT JOIN cards c ON c.word_id = w.id
GROUP BY w.id
HAVING SUM(r.correct = 0) > 0;
