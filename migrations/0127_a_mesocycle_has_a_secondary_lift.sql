CREATE TABLE gym_mesocycle_secondary (
    mesocycle          INTEGER PRIMARY KEY
                               REFERENCES gym_mesocycle(id) ON DELETE CASCADE,

    pattern            TEXT    NOT NULL
        CHECK (pattern IN ('knee_dominant', 'hip_dominant')),
    exercise           TEXT    NOT NULL CHECK (length(trim(exercise)) > 0),

    provider           TEXT    CHECK (provider IS NULL
                                      OR length(trim(provider)) > 0),
    provided_programme TEXT    CHECK (provided_programme IS NULL
                                      OR length(trim(provided_programme)) > 0),

    asserted_grams     INTEGER CHECK (asserted_grams IS NULL OR asserted_grams > 0),
    asserted_provenance TEXT
        CHECK (asserted_provenance IS NULL
               OR asserted_provenance IN ('tested', 'estimated', 'asserted')),
    asserted_from      TEXT,
    asserted_failed_grams INTEGER
        CHECK (asserted_failed_grams IS NULL
               OR asserted_failed_grams > asserted_grams),

    CHECK ((provider IS NULL) = (provided_programme IS NULL)),
    CHECK ((asserted_grams IS NULL) = (asserted_provenance IS NULL)),
    CHECK ((asserted_grams IS NULL) = (asserted_from IS NULL)),
    CHECK (asserted_grams IS NOT NULL OR asserted_failed_grams IS NULL)
) STRICT;
