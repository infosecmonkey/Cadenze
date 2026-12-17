-- A one-off meeting is a meeting that isn't part of a series. Underneath it
-- keeps a series of its own (one meeting, hidden in the UI), so its tasks,
-- people, minutes and handoff work as for any meeting. "Make it a series"
-- clears the flag and the meeting becomes the first of a real series.
ALTER TABLE meeting_series ADD COLUMN one_off INTEGER NOT NULL DEFAULT 0;
