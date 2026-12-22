-- What stays of a version removed for good: which versions it stood between, and which saves it
-- held. Without it the versions that grew from it would seem unrelated to those before it.
CREATE TABLE removed_versions (
    id TEXT PRIMARY KEY,
    game TEXT NOT NULL,
    parent TEXT,
    merged_from TEXT,
    -- NULL for an imported version: a disk holding its saves is not recognised by them.
    content_hash TEXT
);
CREATE INDEX removed_versions_content ON removed_versions(game, content_hash);
CREATE INDEX versions_content ON versions(game, content_hash);
