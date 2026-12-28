-- Only in a backup, and in a profile that was restored from one until the installed modules have
-- been brought in line with it. When the backup was made, in milliseconds since 1970.
CREATE TABLE module_backup (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    made INTEGER NOT NULL
) STRICT;

-- What wrote the data in the backup. A module with data but without a row: nobody knows.
CREATE TABLE module_origin (
    module TEXT PRIMARY KEY,
    publisher TEXT NOT NULL,
    version TEXT NOT NULL,
    data_schema INTEGER NOT NULL
) STRICT;
