CREATE TABLE represcribed (
    reference       TEXT    PRIMARY KEY CHECK (reference <> ''),
    prescription    INTEGER NOT NULL UNIQUE REFERENCES prescribed_workout(id),
    represcribed_at TEXT    NOT NULL
) STRICT, WITHOUT ROWID;
