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
    updated_at       INTEGER NOT NULL,
    UNIQUE (owner_module, workspace_id, idempotency_key)
) STRICT;

CREATE INDEX job_due ON job (priority DESC, next_attempt_at, id)
    WHERE state IN ('queued', 'retry_scheduled');

CREATE TABLE job_dependency (
    job_id     INTEGER NOT NULL REFERENCES job (id) ON DELETE CASCADE,
    depends_on INTEGER NOT NULL REFERENCES job (id),
    PRIMARY KEY (job_id, depends_on)
) STRICT;

CREATE TABLE outbox (
    event_id      TEXT    PRIMARY KEY,
    event_type    TEXT    NOT NULL,
    version       INTEGER NOT NULL,
    source_module TEXT    NOT NULL,
    workspace_id  TEXT    NOT NULL,
    payload_ref   TEXT    NOT NULL CHECK (length(payload_ref) <= 512),
    occurred_at   INTEGER NOT NULL
) STRICT;

-- One row per event and consumer. It leaves 'pending' in the same transaction as the
-- consumer's effect, which is what makes the consumer idempotent.
CREATE TABLE inbox (
    consumer        TEXT    NOT NULL,
    event_id        TEXT    NOT NULL REFERENCES outbox (event_id),
    state           TEXT    NOT NULL CHECK (state IN ('pending', 'done', 'dead')),
    attempts        INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL,
    error_class     TEXT,
    PRIMARY KEY (consumer, event_id)
) STRICT;

CREATE INDEX inbox_due ON inbox (consumer, next_attempt_at) WHERE state = 'pending';
