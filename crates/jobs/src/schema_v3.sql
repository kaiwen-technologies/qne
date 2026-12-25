-- By the clock of the host. `occurred_at` is only what the publisher says. Events stored before
-- this count from now, so that none is forgotten early.
ALTER TABLE outbox ADD COLUMN published_at INTEGER NOT NULL DEFAULT 0;
UPDATE outbox SET published_at = unixepoch() * 1000;

CREATE INDEX job_finished ON job (updated_at) WHERE state IN ('completed', 'cancelled');
CREATE INDEX outbox_published ON outbox (published_at);
-- Without these, removing one row reads the whole other table.
CREATE INDEX job_dependents ON job_dependency (depends_on);
CREATE INDEX inbox_event ON inbox (workspace_id, source_module, event_id);
