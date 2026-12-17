-- Teams are working groups of one meeting series (Server Team, Security Team),
-- not customer-wide or shared. Existing teams move to the series whose tasks
-- they own; a team that owns none is left without a series and not shown.
ALTER TABLE team ADD COLUMN series_id TEXT REFERENCES meeting_series (id);
CREATE INDEX team_series ON team (series_id);
UPDATE team SET series_id = (
    SELECT t.series_id FROM task_team tt JOIN task t ON t.id = tt.task_id
    WHERE tt.team_id = team.id AND tt.deleted_at IS NULL
    ORDER BY tt.created_at LIMIT 1
);
UPDATE team SET customer_id = (SELECT customer_id FROM meeting_series WHERE id = team.series_id)
WHERE series_id IS NOT NULL;
