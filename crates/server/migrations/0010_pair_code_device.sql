-- The device paired with a code, once it is: the web UI waits for exactly that one, also when a
-- device it knows already pairs again.
ALTER TABLE pair_codes ADD COLUMN device TEXT;
