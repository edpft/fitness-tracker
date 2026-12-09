CREATE TABLE hevy_exercise_template (
    id            TEXT NOT NULL CHECK (id <> ''),
    listed_at     TEXT NOT NULL,
    title         TEXT NOT NULL CHECK (title <> ''),
    exercise_type TEXT NOT NULL CHECK (exercise_type <> ''),
    PRIMARY KEY (id, listed_at)
) STRICT, WITHOUT ROWID;

CREATE TABLE hevy_exercise_listing (
    listed_at TEXT NOT NULL PRIMARY KEY
) STRICT, WITHOUT ROWID;

ALTER TABLE performed_exercise
    ADD COLUMN source_name TEXT CHECK (source_name IS NULL OR source_name <> '');

ALTER TABLE canonical_gym_exercise
    ADD COLUMN source_name TEXT
        CHECK (source_name IS NULL
               OR (source_name <> '' AND identified = 'recorded'
                   AND exercise IS NOT NULL AND movement IS NULL));
