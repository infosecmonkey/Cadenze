-- A due time for tasks, local "HH:MM". Set with the due date (Settings gives
-- the default, 9:00). Tasks from before keep a date only: they count as due
-- at the end of that day, as they always did. Not back-filled, so upgrading
-- doesn't send every task through sync again.
ALTER TABLE task ADD COLUMN due_time TEXT;
