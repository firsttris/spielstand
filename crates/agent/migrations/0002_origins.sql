-- Where the saves of the base were found (JSON: the anchor of their portable paths, and the folder
-- it was then). NULL: not known, from an agent before this or right after a load.
ALTER TABLE bases ADD COLUMN origins TEXT;
