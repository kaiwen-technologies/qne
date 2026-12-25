-- By the clock of the host. `occurred_at` is only what the publisher says. Events stored before
-- this count as old.
ALTER TABLE outbox ADD COLUMN published_at INTEGER NOT NULL DEFAULT 0;

CREATE INDEX job_finished ON job (updated_at) WHERE state IN ('completed', 'cancelled');
CREATE INDEX outbox_published ON outbox (published_at);
-- Without these, removing one row reads the whole other table.
CREATE INDEX job_dependents ON job_dependency (depends_on);
CREATE INDEX inbox_event ON inbox (workspace_id, source_module, event_id);
