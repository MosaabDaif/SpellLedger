-- A checked text is measured once, at its first check. The hash of the text as I
-- saved it after fixing is kept too, so checking it again doesn't measure it twice.
-- Americanisms are counted apart from errors: register slips, not misspellings.
ALTER TABLE writings ADD COLUMN end_hash TEXT;
ALTER TABLE writings ADD COLUMN americanisms INTEGER NOT NULL DEFAULT 0;
CREATE INDEX writings_end_hash ON writings(end_hash) WHERE end_hash IS NOT NULL;
