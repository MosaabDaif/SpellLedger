-- Version 2: hints.
--
-- How many letters `<leader>h` showed before I answered. Any hint makes a right
-- answer Hard; hints covering half the word or more make it Again, with no labels.
ALTER TABLE attempts ADD COLUMN hints INTEGER NOT NULL DEFAULT 0;
