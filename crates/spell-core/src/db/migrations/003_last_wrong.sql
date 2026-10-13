-- The error log's last_wrong skips a miss that was giving up with hints: such an
-- attempt is a miss (graded, correct = 0), but what was typed is the right spelling,
-- so it isn't "how I spelt it". Otherwise the same view as in 001.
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
       (SUM(CASE WHEN r.recency <= 3 THEN r.correct ELSE 0 END) = 3
        AND COALESCE(c.stability, 0) >= 30)       AS fixed
FROM ranked r
JOIN words w ON w.id = r.word_id AND w.deleted_at IS NULL
LEFT JOIN cards c ON c.word_id = w.id
GROUP BY w.id
HAVING SUM(r.correct = 0) > 0;
