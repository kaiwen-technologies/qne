-- What runs for every job or event must not read all of them.

-- Whether the jobs that depend on this cancelled one have been cancelled too.
ALTER TABLE job ADD COLUMN passed_on INTEGER NOT NULL DEFAULT 0;
CREATE INDEX job_to_pass_on ON job (id) WHERE state = 'cancelled' AND passed_on = 0;

-- The next job of one kind, and when one of them becomes due.
CREATE INDEX job_kind_due ON job (owner_module, job_type, priority DESC, next_attempt_at, id)
    WHERE state IN ('queued', 'retry_scheduled');
CREATE INDEX job_kind_next ON job (owner_module, job_type, next_attempt_at)
    WHERE state IN ('queued', 'retry_scheduled');

-- How many jobs of a module have not ended.
CREATE INDEX job_open ON job (owner_module) WHERE state NOT IN ('completed', 'cancelled');

-- The waiting deliveries of one consumer in the order they were published.
CREATE INDEX inbox_waiting ON inbox (consumer) WHERE state = 'pending';
