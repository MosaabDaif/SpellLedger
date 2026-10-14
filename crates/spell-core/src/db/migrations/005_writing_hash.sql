-- A checked text is measured once: its 64-bit hash (16 hex digits) is kept, never the
-- text, so checking the same email again doesn't count its words and errors twice.
ALTER TABLE writings ADD COLUMN hash TEXT;
CREATE INDEX writings_hash ON writings(hash) WHERE hash IS NOT NULL;
