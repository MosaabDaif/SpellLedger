-- Example sentences I've hidden with gx: they never come back for that word, even
-- after lex.db is rebuilt (they're matched by their text).
CREATE TABLE hidden_sentences (
    word_id   INTEGER NOT NULL REFERENCES words(id) ON DELETE CASCADE,
    text      TEXT    NOT NULL,
    hidden_at INTEGER NOT NULL,
    PRIMARY KEY (word_id, text)
) WITHOUT ROWID;
