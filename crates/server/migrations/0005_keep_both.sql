-- A version that keeps both sides of a conflict has two parents: `parent` (the head it replaced)
-- and `merged_from` (the branch). Ancestry follows both.
ALTER TABLE versions ADD COLUMN merged_from TEXT;
