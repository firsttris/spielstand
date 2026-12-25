-- What the files of a game are called (JSON: the portable paths of a version, here the base's). A
-- file keeps the name it has there, however it is found on this disk. Apart from `bases`: it still
-- holds when the base is forgotten.
CREATE TABLE file_names (
    game TEXT PRIMARY KEY,
    version TEXT NOT NULL,
    names TEXT NOT NULL
);
