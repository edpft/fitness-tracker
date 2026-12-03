CREATE TABLE prescribed_set_rebuilt (
    workout            INTEGER NOT NULL,
    item_position      INTEGER NOT NULL,
    exercise_position  INTEGER NOT NULL,
    position           INTEGER NOT NULL,

    variant            TEXT    NOT NULL
        CHECK (variant IN ('fixed', 'to_effort', 'short_of_amrap')),

    load_kind          TEXT    CHECK (load_kind IN ('absolute', 'relative')),
    load_grams         INTEGER,

    target_kind        TEXT    CHECK (target_kind IN ('reps', 'duration', 'distance')),
    target_low         INTEGER,
    target_high        INTEGER,

    effort             TEXT,

    rest_kind          TEXT    CHECK (rest_kind IN ('after', 'emom')),
    rest_low_seconds   INTEGER,
    rest_high_seconds  INTEGER,

    warmup             INTEGER NOT NULL CHECK (warmup IN (0, 1)),

    PRIMARY KEY (workout, item_position, exercise_position, position),
    FOREIGN KEY (workout, item_position, exercise_position)
        REFERENCES prescribed_exercise(workout, item_position, position),

    CHECK (variant != 'fixed'
           OR (load_kind IS NOT NULL AND target_kind IS NOT NULL)),

    CHECK (variant != 'to_effort'
           OR (load_kind IS NOT NULL AND effort IS NOT NULL)),

    CHECK (variant != 'short_of_amrap'
           OR (load_kind IS NOT NULL AND target_kind IS NOT NULL
               AND target_high IS NULL AND effort IS NULL)),

    CHECK ((load_kind IS NULL) = (load_grams IS NULL)),
    CHECK ((target_kind IS NULL) = (target_low IS NULL)),
    CHECK (target_high IS NULL OR target_low IS NOT NULL),

    CHECK (target_high IS NULL OR target_high > target_low),
    CHECK ((rest_high_seconds IS NULL) OR (rest_low_seconds IS NOT NULL)),
    CHECK (rest_high_seconds IS NULL OR rest_high_seconds > rest_low_seconds),
    CHECK ((rest_kind IS 'after') = (rest_low_seconds IS NOT NULL))
) STRICT, WITHOUT ROWID;

INSERT INTO prescribed_set_rebuilt (
    workout, item_position, exercise_position, position, variant,
    load_kind, load_grams, target_kind, target_low, target_high,
    effort, rest_kind, rest_low_seconds, rest_high_seconds, warmup
)
SELECT
    workout, item_position, exercise_position, position, variant,
    load_kind, load_grams, target_kind, target_low, target_high,
    effort, CASE WHEN rest_low_seconds IS NULL THEN NULL ELSE 'after' END,
    rest_low_seconds, rest_high_seconds, warmup
FROM prescribed_set;

DROP TABLE prescribed_set;
ALTER TABLE prescribed_set_rebuilt RENAME TO prescribed_set;
