CREATE TABLE module_item (
    module TEXT NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (module, key)
) STRICT;

-- Kept with every change, because adding up all items for each one would get slower and slower.
CREATE TABLE module_usage (
    module TEXT PRIMARY KEY,
    items INTEGER NOT NULL CHECK (items >= 0),
    bytes INTEGER NOT NULL CHECK (bytes >= 0)
) STRICT;

-- One row even for a snapshot of no data.
CREATE TABLE module_snapshot (
    module TEXT NOT NULL,
    number INTEGER NOT NULL,
    items INTEGER NOT NULL,
    bytes INTEGER NOT NULL,
    PRIMARY KEY (module, number)
) STRICT;

CREATE TABLE module_snapshot_item (
    module TEXT NOT NULL,
    number INTEGER NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (module, number, key),
    FOREIGN KEY (module, number) REFERENCES module_snapshot (module, number) ON DELETE CASCADE
) STRICT;
