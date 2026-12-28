-- A notification that is scheduled (`shown` is null) or was shown. Times are in milliseconds
-- since 1970.
CREATE TABLE notification (
    id     INTEGER PRIMARY KEY AUTOINCREMENT,
    module TEXT    NOT NULL,
    -- The module's own name for it, so that it can replace or cancel it.
    key    TEXT,
    title  TEXT    NOT NULL,
    body   TEXT    NOT NULL,
    due    INTEGER NOT NULL,
    job    INTEGER NOT NULL,
    shown  INTEGER,
    missed INTEGER NOT NULL DEFAULT 0,
    read   INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE UNIQUE INDEX notification_key ON notification (module, key) WHERE shown IS NULL;
CREATE INDEX notification_scheduled ON notification (module) WHERE shown IS NULL;
CREATE INDEX notification_of ON notification (module) WHERE shown IS NOT NULL;
CREATE INDEX notification_shown ON notification (shown) WHERE shown IS NOT NULL;
CREATE INDEX notification_unread ON notification (id) WHERE shown IS NOT NULL AND read = 0;

-- A request whose answer goes into the module's storage under `key`. It is removed when that has
-- happened.
CREATE TABLE fetch (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    module  TEXT    NOT NULL,
    key     TEXT    NOT NULL,
    url     TEXT    NOT NULL,
    headers TEXT    NOT NULL,
    job     INTEGER NOT NULL,
    UNIQUE (module, key)
) STRICT;
