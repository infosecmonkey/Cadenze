-- Who runs a series, and who ran a particular meeting when someone else
-- covered it. A meeting with no owner of its own has the series owner.
ALTER TABLE meeting_series ADD COLUMN owner_contact_id TEXT REFERENCES contact (id);
ALTER TABLE meeting ADD COLUMN owner_contact_id TEXT REFERENCES contact (id);
