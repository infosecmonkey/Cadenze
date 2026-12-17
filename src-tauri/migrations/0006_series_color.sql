-- A series' sidebar color, one of domain::series::COLORS. NULL means the default (red).
ALTER TABLE meeting_series ADD COLUMN color TEXT;
