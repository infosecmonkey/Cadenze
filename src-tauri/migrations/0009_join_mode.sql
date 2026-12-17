-- How each attendee joined (in person, web meeting, phone), and each series'
-- usual mode, which check-ins start with. NULL on a series means Web.
ALTER TABLE roll_call ADD COLUMN join_mode TEXT
    CHECK (join_mode IN ('InPerson', 'Web', 'Phone'));
ALTER TABLE meeting_series ADD COLUMN default_join_mode TEXT
    CHECK (default_join_mode IN ('InPerson', 'Web', 'Phone'));
