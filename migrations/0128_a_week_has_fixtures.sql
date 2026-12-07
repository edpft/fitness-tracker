CREATE TABLE training_fixture (
    pattern INTEGER NOT NULL REFERENCES training_pattern(id) ON DELETE CASCADE,
    weekday TEXT    NOT NULL
        CHECK (weekday IN ('monday', 'tuesday', 'wednesday', 'thursday',
                           'friday', 'saturday', 'sunday')),
    part    TEXT    NOT NULL
        CHECK (part IN ('morning', 'afternoon', 'evening')),
    name    TEXT    NOT NULL CHECK (name <> '' AND name = trim(name)),

    PRIMARY KEY (pattern, weekday, part)
) STRICT, WITHOUT ROWID;
