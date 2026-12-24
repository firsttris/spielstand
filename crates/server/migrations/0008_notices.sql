-- What needs the person right now, and whether they were told on their phone (src/notify).
-- A row goes once it is settled, so the same thing happening again is told again.
CREATE TABLE notices (
    key TEXT PRIMARY KEY,
    seen_at TEXT NOT NULL,
    told_at TEXT
);
