-- When a word became fixed, so "words fixed this month" can be counted: the local day
-- (a day key, as everywhere) on which its last 3 graded attempts were right with FSRS
-- stability at least 30 days. Set by the transaction that makes the rule true, cleared
-- by a graded miss (see spell_core::practice::record::refresh_fixed).
ALTER TABLE cards ADD COLUMN fixed_day TEXT;

-- Words fixed already: fixed on the day of their last graded attempt.
UPDATE cards SET fixed_day = (
    SELECT max(a.day) FROM attempts a WHERE a.word_id = cards.word_id AND a.graded = 1
)
WHERE word_id IN (SELECT word_id FROM error_log WHERE fixed);

-- The error log reads `fixed` from fixed_day now; otherwise as in 003.
DROP VIEW error_log;

CREATE VIEW error_log AS
WITH ranked AS (
    SELECT id, word_id, typed, target, correct, at,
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
           AND lower(x.typed) <> lower(x.target)
         ORDER BY x.recency LIMIT 1)              AS last_wrong,
       w.mnemonic IS NOT NULL                     AS has_mnemonic,
       c.stability                                AS stability,
       c.fixed_day IS NOT NULL                    AS fixed,
       c.fixed_day                                AS fixed_day
FROM ranked r
JOIN words w ON w.id = r.word_id AND w.deleted_at IS NULL
LEFT JOIN cards c ON c.word_id = w.id
GROUP BY w.id
HAVING SUM(r.correct = 0) > 0;
