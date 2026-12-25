-- The manifest had the places of the game's saves when it was looked at with this base or one before
-- it: if it has them no longer, that is said. A custom game that was removed is no such case.
ALTER TABLE bases ADD COLUMN in_manifest INTEGER NOT NULL DEFAULT 0;
