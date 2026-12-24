CREATE TABLE job (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    job_type         TEXT    NOT NULL,
    owner_module     TEXT    NOT NULL,
    workspace_id     TEXT    NOT NULL,
    -- References only. The length limits discourage storing content.
    payload_ref      TEXT    NOT NULL CHECK (length(payload_ref) <= 512),
    checkpoint       TEXT    CHECK (length(checkpoint) <= 512),
    state            TEXT    NOT NULL CHECK (state IN (
        'queued', 'running', 'waiting_network', 'retry_scheduled', 'paused',
        'auth_required', 'failed', 'completed', 'cancelled')),
    priority         INTEGER NOT NULL,
    attempt          INTEGER NOT NULL DEFAULT 0,
    max_attempts     INTEGER NOT NULL CHECK (max_attempts > 0),
    next_attempt_at  INTEGER NOT NULL,
    idempotency_key  TEXT    NOT NULL,
    lease_token      INTEGER NOT NULL DEFAULT 0,
    lease_expires_at INTEGER,
    heartbeat_at     INTEGER,
    progress         INTEGER NOT NULL DEFAULT 0 CHECK (progress BETWEEN 0 AND 100),
    error_class      TEXT,
    cancel_requested INTEGER NOT NULL DEFAULT 0,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL
) STRICT;

-- A cancelled job releases its key.
CREATE UNIQUE INDEX job_idempotency ON job (owner_module, workspace_id, job_type, idempotency_key)
    WHERE state <> 'cancelled';

CREATE INDEX job_due ON job (priority DESC, next_attempt_at, id)
    WHERE state IN ('queued', 'retry_scheduled');

CREATE TABLE job_dependency (
    job_id     INTEGER NOT NULL REFERENCES job (id) ON DELETE CASCADE,
    depends_on INTEGER NOT NULL REFERENCES job (id),
    PRIMARY KEY (job_id, depends_on)
) STRICT;

CREATE TABLE outbox (
    event_id      TEXT    NOT NULL,
    event_type    TEXT    NOT NULL,
    version       INTEGER NOT NULL,
    source_module TEXT    NOT NULL,
    workspace_id  TEXT    NOT NULL,
    payload_ref   TEXT    NOT NULL CHECK (length(payload_ref) <= 512),
    occurred_at   INTEGER NOT NULL,
    -- An id is chosen by its publisher, so it is only unique within that publisher.
    PRIMARY KEY (workspace_id, source_module, event_id)
) STRICT;

-- One row per event and consumer. It leaves 'pending' in the same transaction as the
-- consumer's effect, which is what makes the consumer idempotent.
CREATE TABLE inbox (
    consumer        TEXT    NOT NULL,
    workspace_id    TEXT    NOT NULL,
    source_module   TEXT    NOT NULL,
    event_id        TEXT    NOT NULL,
    state           TEXT    NOT NULL CHECK (state IN ('pending', 'done', 'dead')),
    attempts        INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL,
    error_class     TEXT,
    PRIMARY KEY (consumer, workspace_id, source_module, event_id),
    FOREIGN KEY (workspace_id, source_module, event_id)
        REFERENCES outbox (workspace_id, source_module, event_id)
) STRICT;

CREATE INDEX inbox_due ON inbox (consumer, next_attempt_at) WHERE state = 'pending';
