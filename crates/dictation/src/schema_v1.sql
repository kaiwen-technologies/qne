-- What the user taught Qne to write instead of what it hears.
CREATE TABLE dictation_word (
    -- In the form in which words are compared, so that each is there once.
    sought  TEXT PRIMARY KEY,
    heard   TEXT NOT NULL,
    written TEXT NOT NULL
) STRICT, WITHOUT ROWID;
