-- More of my own sentences for a word: capturing a word I already have adds the new
-- sentence instead of replacing the first (words.captured_sentence stays the first).
-- Up to 3 of mine in all; practice shows them in turn, before any other sentence.
CREATE TABLE my_sentences (
    word_id  INTEGER NOT NULL REFERENCES words(id) ON DELETE CASCADE,
    text     TEXT    NOT NULL,
    source   TEXT,
    added_at INTEGER NOT NULL,
    PRIMARY KEY (word_id, text)
);
