-- Packages in the store that no version names, and since when they were seen so. They are removed
-- after a while, not at once: the version may be stored a moment later, or the database be an
-- older copy that does not know it.
CREATE TABLE unused_packages (
    sha256 TEXT PRIMARY KEY,
    since TEXT NOT NULL
);
