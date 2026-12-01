-- no-transaction
PRAGMA foreign_keys = OFF;

DROP INDEX IF EXISTS cycling_mesocycle_start;

CREATE TABLE cycling_mesocycle_rebuilt (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,

    plan               INTEGER NOT NULL REFERENCES plan(id) ON DELETE CASCADE,
    ordinal            INTEGER NOT NULL CHECK (ordinal > 0),

    provider           TEXT    CHECK (provider IS NULL
                                      OR length(trim(provider)) > 0),
    provided_programme TEXT    CHECK (provided_programme IS NULL
                                      OR length(trim(provided_programme)) > 0),

    start_date         TEXT    NOT NULL,

    week               TEXT    CHECK (week IS NULL
                                      OR (week IN ('recovery', 'test')
                                          AND provider IS NOT NULL)),

    CHECK ((provider IS NULL) = (provided_programme IS NULL)),

    UNIQUE (plan, ordinal)
) STRICT;

INSERT INTO cycling_mesocycle_rebuilt (
    id, plan, ordinal, provider, provided_programme, start_date, week
)
SELECT
    id, plan, ordinal, provider,
    CASE provided_programme
        WHEN 'Power Zone test' THEN 'Build Your Power Zones'
        ELSE provided_programme
    END,
    start_date,
    CASE
        WHEN provider = 'Peloton' AND provided_programme = 'Power Zone test' THEN 'test'
        ELSE week
    END
FROM cycling_mesocycle;

DROP TABLE cycling_mesocycle;
ALTER TABLE cycling_mesocycle_rebuilt RENAME TO cycling_mesocycle;

CREATE INDEX cycling_mesocycle_start ON cycling_mesocycle(start_date);

UPDATE cycling_ride
   SET published_microcycle = NULL,
       published_session = NULL
 WHERE mesocycle IN (SELECT id FROM cycling_mesocycle WHERE week = 'test');

UPDATE cycling_delivery
   SET programme = 'Build Your Power Zones'
 WHERE programme = 'Power Zone test';

DELETE FROM gym_microcycle
 WHERE mesocycle IN (SELECT id FROM gym_mesocycle WHERE template = 'test');

DELETE FROM kept_drawing WHERE drawing LIKE '%Power Zone test%';

PRAGMA foreign_keys = ON;
