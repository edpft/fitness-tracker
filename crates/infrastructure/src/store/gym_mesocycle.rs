//! The gym mesocycles of an authored plan (§ 12).
//!
//! Written once and kept, superseded by the plan's `authored_at`. A plan is a
//! record of intent, so nothing regenerates it and nothing replaces it
//! wholesale.
//!
//! **Identity is the plan's** (issue #86). A mesocycle has no name and no
//! authoring time of its own: it is the *n*th gym mesocycle of a plan, and
//! re-authoring that plan supersedes every one of them at once. What this module
//! reads is therefore always joined to the plan in force under its name.
//!
//! **Reading uses `rehydrate`, not `new`.** The consistency checks that depend
//! on nothing but the programme are re-run, because a row edited by hand should
//! be caught. Linear's ladder check is not: its climb comes from linear
//! progression, so on read it would be asserting something about a version this
//! store does not read. Leaving it out is also what lets this store answer
//! without reading another one, so a programme can still be shown when the
//! versions are what is broken.
//!
//! **One table, three templates, and the row shape is conditional.** A test has
//! no anchor and no gating role and does have a repetition count; migration 0016
//! makes each column's presence a `CHECK` on the template rather than leaving
//! them all nullable, so a half-formed row cannot be written and this module
//! reads what the template promises. Where it does not find it, the row is
//! corrupt rather than merely unexpected, which is the same verdict a failed
//! consistency check gets.

use std::{collections::BTreeMap, num::NonZeroU8};

use super::authoring::Authoring;
use application::{FillChangeStore, MesocycleInForce, MesocycleStore, StoreError};
use domain::{
    gym::{
        equipment::{Maker, Model, Specific},
        exercise::{Exercise, Implement},
    },
    measure::{Kg, RepCount},
    normalised::OperatorZone,
    plan::{MesocycleOrdinal, Occupies, PlanName},
    planner::RerunOrdinal,
    planner::{Discipline, Relative, SessionRole},
    prescription::{
        Anchor, AnchorProvenance, BlockPeriodisation, ByIntensity, Calendar, FillChange,
        FillChanges, GymMesocycle, Linear, MesocycleId, Progression, Recovery, Sbs, Secondary,
        Skip, SlotId, Test, Tested,
        block::EntryTest,
        linear::{Fill, Primary, PrimaryPattern, SlotFills, StaticFill},
    },
    provider::{ExternalProgramme, ProgrammeName, ProvidedFrom, Provider},
};
use jiff::{
    Timestamp,
    civil::{Date, Weekday},
};
use sqlx::{SqliteConnection, SqlitePool};

use super::{corrupt, store_error};

/// A weekday's stable key.
///
/// `jiff::civil::Weekday` has no text form we own, so the mapping is written out
/// rather than derived from `Debug` — a `Debug` representation is not a stable
/// key, and this one is persisted.
pub(super) const fn weekday_key(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "monday",
        Weekday::Tuesday => "tuesday",
        Weekday::Wednesday => "wednesday",
        Weekday::Thursday => "thursday",
        Weekday::Friday => "friday",
        Weekday::Saturday => "saturday",
        Weekday::Sunday => "sunday",
    }
}

pub(super) fn weekday_of(key: &str) -> Result<Weekday, StoreError> {
    match key {
        "monday" => Ok(Weekday::Monday),
        "tuesday" => Ok(Weekday::Tuesday),
        "wednesday" => Ok(Weekday::Wednesday),
        "thursday" => Ok(Weekday::Thursday),
        "friday" => Ok(Weekday::Friday),
        "saturday" => Ok(Weekday::Saturday),
        "sunday" => Ok(Weekday::Sunday),
        other => Err(corrupt(&format!("{other:?} is not a weekday"))),
    }
}

/// One fill row, flattened.
///
/// `intensity` is `None` where the slot does not alternate. It is an intensity
/// rather than a whole role because that is what `ByIntensity` is keyed on:
/// what fills a slot differs between the gym's two sessions because one is
/// heavier, not because one is longer.
struct FillRow {
    slot: SlotId,
    intensity: Option<Relative>,
    exercise: Exercise,
    /// Present only for a static slot, which carries its whole prescription.
    statics: Option<(RepCount, RepCount)>,
}

/// The fills for one slot, grouped out of the flat rows.
///
/// A slot is either the same on both sessions or one per role, and either single
/// or a superset. Four combinations, and the template fixes which two apply to
/// each slot — so this assembles what it finds and the caller checks it against
/// the shape the slot must have.
#[derive(Default)]
struct SlotRows {
    same: Vec<Exercise>,
    light: Vec<Exercise>,
    heavy: Vec<Exercise>,
    same_static: Vec<StaticFill>,
    light_static: Vec<StaticFill>,
    heavy_static: Vec<StaticFill>,
}

impl SlotRows {
    /// A single-exercise fill.
    fn single(&self, slot: SlotId) -> Result<Fill<Exercise>, StoreError> {
        if !self.same.is_empty() {
            let [only] = self.same.as_slice() else {
                return Err(corrupt(&format!(
                    "slot {slot} is single but holds {} exercises",
                    self.same.len()
                )));
            };
            return Ok(Fill::Same(*only));
        }
        let ([light], [heavy]) = (self.light.as_slice(), self.heavy.as_slice()) else {
            return Err(corrupt(&format!(
                "slot {slot} alternates but does not hold one exercise per role"
            )));
        };
        Ok(Fill::Alternating(ByIntensity {
            lower: *light,
            higher: *heavy,
        }))
    }

    /// A statically prescribed fill.
    fn statics(&self, slot: SlotId) -> Result<Fill<StaticFill>, StoreError> {
        if let [only] = self.same_static.as_slice() {
            return Ok(Fill::Same(*only));
        }
        let ([light], [heavy]) = (self.light_static.as_slice(), self.heavy_static.as_slice())
        else {
            return Err(corrupt(&format!(
                "slot {slot} is static and does not hold one prescription per role"
            )));
        };
        Ok(Fill::Alternating(ByIntensity {
            lower: *light,
            higher: *heavy,
        }))
    }
}

#[derive(Debug, Clone)]
pub struct SqliteGymMesocycleStore {
    store: Authoring,
    /// The zone the operator declares they train in.
    ///
    /// Configuration rather than programme data, so it is supplied here and not
    /// read from a row (§ II.3). The calendar needs one to answer "today", and
    /// answering it in UTC is how a session lands on the wrong day for anyone
    /// who trains in the evening — or, in a zone ahead of UTC, first thing in
    /// the morning.
    zone: OperatorZone,
}

impl SqliteGymMesocycleStore {
    pub const fn new(pool: SqlitePool, zone: OperatorZone) -> Self {
        Self {
            store: Authoring::new(pool),
            zone,
        }
    }
}

/// Every gym mesocycle of every plan in force, earliest start first.
///
/// **The plan in force under a name is its latest authoring**, and a mesocycle
/// belonging to a superseded one is not read at all — which is what makes
/// re-authoring the autumn legal without deleting anything.
///
/// **One query for two readers.** The plan store groups these by plan and the
/// mesocycle store reads them flat, and a second query filtered by plan id would
/// be the same joins written twice with two chances to disagree about which
/// authoring is current.
pub(super) async fn in_force(
    conn: &mut SqliteConnection,
    zone: &OperatorZone,
) -> Result<Vec<(i64, MesocycleInForce)>, StoreError> {
    let rows = sqlx::query!(
        r#"
        SELECT m.id AS "id!: i64", m.plan AS "plan!: i64",
               m.ordinal AS "ordinal!: i64",
               pl.name AS "plan_name!: String",
               m.template AS "template!: String",
               m.provider AS "provider: String",
               m.provided_programme AS "provided_programme: String",
               m.primary_pattern AS "primary_pattern!: String",
               m.primary_exercise AS "primary_exercise!: String",
               m.asserted_grams AS "asserted_grams: i64",
               m.asserted_provenance AS "asserted_provenance: String",
               m.asserted_from AS "asserted_from: String",
               m.asserted_failed_grams AS "asserted_failed_grams: i64",
               m.gating_intensity AS "gating_intensity: String",
               m.gating_volume AS "gating_volume: String",
               m.start_date AS "start_date!: String",
               m.duration_weeks AS "duration_weeks!: i64",
               m.test_reps AS "test_reps: i64",
               m.entry_test_reps AS "entry_test_reps: i64",
               m.entry_test_light_grams AS "entry_test_light_grams: i64"
        FROM gym_mesocycle AS m
        JOIN plan AS pl ON pl.id = m.plan
        WHERE pl.authored_at = (
            SELECT MAX(q.authored_at) FROM plan AS q WHERE q.name = pl.name
        )
        ORDER BY m.start_date ASC, m.id ASC
        "#
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| store_error(&error))?;

    let planned = first_authored(&mut *conn).await?;
    let mut mesocycles = Vec::with_capacity(rows.len());
    for row in rows {
        let planned_at = *planned
            .get(&row.plan_name)
            .ok_or_else(|| corrupt(&"a mesocycle whose plan was never authored"))?;
        let fills = read_fills(&mut *conn, row.id).await?;
        let interruptions = read_interruptions(&mut *conn, row.id).await?;

        let start = row
            .start_date
            .parse::<Date>()
            .map_err(|_| corrupt(&"a start date that is not a date"))?;
        let calendar =
            calendar_of(&mut *conn, zone, start, row.duration_weeks, &interruptions).await?;

        let plan = PlanName::try_from(row.plan_name).map_err(|error| corrupt(&error))?;
        let pattern =
            PrimaryPattern::try_from(row.primary_pattern).map_err(|error| corrupt(&error))?;
        let exercise = exercise_of(&row.primary_exercise)?;
        let programme = programme_of(row.provider, row.provided_programme)?;
        // A recovery or test week names the programme that gives it and takes
        // no microcycles of it: which week is the programme's to say (#336,
        // #794).
        let provided = match (row.template.as_str(), programme.clone()) {
            ("recovery" | "test", _) | (_, None) => None,
            (_, Some(programme)) => Some(read_provided(&mut *conn, row.id, programme).await?),
        };

        let common = Common {
            pattern,
            exercise,
            fills,
            calendar,
            provided,
        };
        // What the row asserts, read once: a test takes it as its own, and a
        // periodised block's entry test as what it measured.
        let asserted = read_anchor(
            row.asserted_grams,
            row.asserted_failed_grams,
            row.asserted_provenance,
            row.asserted_from,
        )?;
        let mesocycle = match row.template.as_str() {
            "test" => rehydrate_test(common, programme, row.test_reps, asserted)?,
            "recovery" => rehydrate_recovery(common, programme)?,
            template @ ("linear" | "block" | "sbs") => rehydrate_periodisation(
                common,
                template,
                gating_of(row.gating_intensity, row.gating_volume)?,
                read_entry_test(row.entry_test_reps, row.entry_test_light_grams, asserted)?,
            )?,
            other => {
                return Err(corrupt(&format!(
                    "{other:?} is not a template this build can read"
                )));
            }
        };

        let mesocycle = read_secondary(&mut *conn, row.id, mesocycle).await?;
        let changes = read_changes(&mut *conn, row.id).await?;
        mesocycles.push((
            row.plan,
            MesocycleInForce {
                id: MesocycleId::new(row.id),
                ordinal: ordinal_in_plan(row.ordinal)?,
                plan,
                planned_at,
                mesocycle,
                changes,
            },
        ));
    }
    Ok(carried(mesocycles))
}

/// When each plan was made: its first authoring under its name (#192).
///
/// **Not the authoring in force.** Re-authoring a plan edits it — a cycling hold
/// rewritten, a mesocycle added — and an edit moves it onto no newer version of
/// the programme or its progressions; only a new plan does. Compared as instants
/// rather than as text, because a timestamp prints only the fractional digits it
/// needs.
async fn first_authored(
    conn: &mut SqliteConnection,
) -> Result<BTreeMap<String, Timestamp>, StoreError> {
    let rows = sqlx::query!(
        r#"SELECT name AS "name!: String", authored_at AS "authored_at!: String" FROM plan"#
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| store_error(&error))?;
    let mut first: BTreeMap<String, Timestamp> = BTreeMap::new();
    for row in rows {
        let at: Timestamp = row
            .authored_at
            .parse()
            .map_err(|_| corrupt(&"a plan authored at something that is not an instant"))?;
        first
            .entry(row.name)
            .and_modify(|earliest| *earliest = (*earliest).min(at))
            .or_insert(at);
    }
    Ok(first)
}

/// Each mesocycle with every change made earlier in its plan, followed by its
/// own (#578). `mesocycles` is in order of start.
fn carried(mut mesocycles: Vec<(i64, MesocycleInForce)>) -> Vec<(i64, MesocycleInForce)> {
    let mut earlier: BTreeMap<i64, FillChanges> = BTreeMap::new();
    for (plan, found) in &mut mesocycles {
        let so_far = earlier.entry(*plan).or_default();
        found.changes = so_far.followed_by(&found.changes);
        so_far.clone_from(&found.changes);
    }
    mesocycles
}

/// The calendar a stored mesocycle runs against.
///
/// **The week is read from the schedule, not from the mesocycle.** `gym_weekday`
/// held a copy of it per row until 2026-09-20 (issue #63); the week belongs to
/// the operator, and a block is rebuilt against the one in force when it
/// started.
async fn calendar_of(
    conn: &mut SqliteConnection,
    zone: &OperatorZone,
    start: Date,
    duration_weeks: i64,
    interruptions: &[Skip],
) -> Result<Calendar, StoreError> {
    let week = super::schedule::training_week(&mut *conn, start, Discipline::Gym)
        .await?
        .ok_or_else(|| {
            corrupt(&format!(
                "the schedule gives the gym no day of the week as of {start}, \
                 so a block starting then has nothing to run on"
            ))
        })?;
    let duration =
        u32::try_from(duration_weeks).map_err(|_| corrupt(&"a duration the domain cannot hold"))?;
    Calendar::new(start, duration, interruptions, week, zone.as_time_zone())
        .map_err(|error| corrupt(&error))
}

/// Which mesocycle of its plan a row is, from the column that numbers them.
///
/// A `CHECK` keeps it above zero and `UNIQUE (plan, ordinal)` keeps it unique,
/// so a row failing this was edited by hand — which is corrupt rather than
/// merely unexpected, the verdict every other reading in this module gives.
fn ordinal_in_plan(ordinal: i64) -> Result<MesocycleOrdinal, StoreError> {
    u32::try_from(ordinal)
        .ok()
        .and_then(|ordinal| MesocycleOrdinal::new(ordinal).ok())
        .ok_or_else(|| corrupt(&"a mesocycle numbered from something other than one"))
}

/// Which microcycles of which published programme a mesocycle is.
///
/// **Both columns or neither** — a `CHECK` says so from the other side — and the
/// microcycle numbers are rows of their own, because a mesocycle taking µ1-2-4-5
/// is four facts rather than a string to be parsed back.
/// The published programme a row names, where it names one.
fn programme_of(
    provider: Option<String>,
    programme: Option<String>,
) -> Result<Option<ExternalProgramme>, StoreError> {
    let (Some(provider), Some(programme)) = (provider, programme) else {
        return Ok(None);
    };
    Ok(Some(ExternalProgramme::new(
        Provider::try_from(provider).map_err(|error| corrupt(&error))?,
        ProgrammeName::try_from(programme).map_err(|error| corrupt(&error))?,
    )))
}

async fn read_provided(
    conn: &mut SqliteConnection,
    mesocycle: i64,
    published: ExternalProgramme,
) -> Result<ProvidedFrom, StoreError> {
    let rows = sqlx::query!(
        r#"
        SELECT microcycle AS "microcycle!: i64"
        FROM gym_microcycle
        WHERE mesocycle = ?
        ORDER BY position ASC
        "#,
        mesocycle
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| store_error(&error))?;

    let mut microcycles = Vec::with_capacity(rows.len());
    for row in rows {
        microcycles.push(
            u32::try_from(row.microcycle)
                .map_err(|_| corrupt(&"a published microcycle number the domain cannot hold"))?,
        );
    }
    ProvidedFrom::new(published, microcycles).map_err(|error| corrupt(&error))
}

/// The columns whose presence depends on the template.
///
/// **Every `None` here is an absence, not a default.** Migration 0016 says the
/// same thing from the other side: what a row must carry is decided by what kind
/// of programme it is, so a test with an anchor and a linear programme without
/// one are both refused by the database as well as unrepresentable here.
struct Columns {
    asserted_grams: Option<i64>,
    provenance: Option<&'static str>,
    asserted_from: Option<String>,
    asserted_failed: Option<i64>,
    gating_intensity: Option<&'static str>,
    gating_volume: Option<&'static str>,
    test_reps: Option<i64>,
    entry_test_reps: Option<i64>,
    entry_test_light: Option<i64>,
}

fn columns_of(mesocycle: &GymMesocycle) -> Result<Columns, StoreError> {
    let entry_test = match mesocycle {
        GymMesocycle::Progression(Progression::BlockPeriodisation(block)) => block.entry_test(),
        // An SBS cycle has no entry test: its test is the last session of the
        // last week, not a week in front (decision 0024).
        GymMesocycle::Progression(Progression::Linear(_) | Progression::Provided { .. })
        | GymMesocycle::Test(_)
        | GymMesocycle::Recovery(_) => None,
    };
    let entry_test_light = entry_test
        .and_then(EntryTest::light)
        .map(|load| {
            i64::try_from(load.as_grams())
                .map_err(|_| corrupt(&"a light load larger than the store can hold"))
        })
        .transpose()?;

    // **Only an entry test carries one, and only the one at the front of a
    // sequence.** Every other week's anchor is a function of a test that
    // happened and is read off the record when a session is asked for; this is
    // the seed, which nothing can derive because nothing came before it. A
    // standalone test and a block that measures its own entry are the same case
    // in two shapes.
    let asserted = match mesocycle {
        GymMesocycle::Test(test) => test.asserted(),
        GymMesocycle::Progression(Progression::BlockPeriodisation(block)) => {
            block.entry_test().and_then(EntryTest::asserted)
        }
        GymMesocycle::Progression(Progression::Linear(_) | Progression::Provided { .. })
        | GymMesocycle::Recovery(_) => None,
    };
    let test_reps = match mesocycle {
        GymMesocycle::Test(test) => Some(i64::from(test.reps().as_u32())),
        GymMesocycle::Progression(_) | GymMesocycle::Recovery(_) => None,
    };

    Ok(Columns {
        asserted_grams: asserted
            .map(|anchor| {
                i64::try_from(anchor.load().as_grams())
                    .map_err(|_| corrupt(&"an anchor larger than the store can hold"))
            })
            .transpose()?,
        provenance: asserted.map(|anchor| anchor.provenance().as_str()),
        asserted_from: asserted.map(|anchor| anchor.from().to_string()),
        asserted_failed: asserted
            .and_then(Anchor::failed)
            .map(|failed| {
                i64::try_from(failed.as_grams())
                    .map_err(|_| corrupt(&"a failed load larger than the store can hold"))
            })
            .transpose()?,
        gating_intensity: mesocycle
            .gating_role()
            .map(|role| role.intensity().as_str()),
        gating_volume: mesocycle.gating_role().map(|role| role.volume().as_str()),
        test_reps,
        entry_test_reps: entry_test.map(|test| i64::from(test.reps().as_u32())),
        entry_test_light,
    })
}

/// What every template's row carries, once parsed.
///
/// A struct rather than seven arguments: the two rehydrations below take all of
/// it and differ only in what they take *besides* it.
struct Common {
    pattern: PrimaryPattern,
    exercise: Exercise,
    fills: SlotFills,
    calendar: Calendar,
    provided: Option<ProvidedFrom>,
}

/// A test, from the two columns only a test carries.
fn rehydrate_test(
    common: Common,
    programme: Option<ExternalProgramme>,
    test_reps: Option<i64>,
    asserted: Option<Anchor>,
) -> Result<GymMesocycle, StoreError> {
    let reps = test_reps.ok_or_else(|| corrupt(&"a test with no repetition count"))?;
    let reps = u32::try_from(reps)
        .ok()
        .and_then(|count| RepCount::new(count).ok())
        .ok_or_else(|| corrupt(&"a test at no repetitions"))?;
    // Null is the ordinary case: a test with something behind it defers to
    // whatever that measured, which is read off the record when a session is
    // asked for. A number here is the seed at the front of a sequence.
    Ok(GymMesocycle::Test(
        Test::rehydrate(
            Tested::new(common.pattern, common.exercise, reps),
            common.fills,
            common.calendar,
            programme,
            asserted,
        )
        .map_err(|error| corrupt(&error))?,
    ))
}

/// A recovery mesocycle (#336), from the programme whose recovery session it
/// runs.
fn rehydrate_recovery(
    common: Common,
    programme: Option<ExternalProgramme>,
) -> Result<GymMesocycle, StoreError> {
    Ok(GymMesocycle::Recovery(Recovery::stored(
        common.pattern,
        common.exercise,
        common.fills,
        common.calendar,
        programme.ok_or_else(|| corrupt(&"a recovery mesocycle that names no programme"))?,
    )))
}

/// A programme that climbs, by whichever of the three models.
fn rehydrate_periodisation(
    common: Common,
    template: &str,
    gating: Option<SessionRole>,
    entry_test: Option<EntryTest>,
) -> Result<GymMesocycle, StoreError> {
    let gating =
        gating.ok_or_else(|| corrupt(&"a mesocycle that climbs with nothing gating it"))?;
    let primary = Primary::new(common.pattern, common.exercise, gating);
    if template == "sbs" {
        // A `CHECK` refuses an `sbs` row without a provider, so a `None` here is
        // a row that got past the database rather than a state to default.
        let from = common
            .provided
            .ok_or_else(|| corrupt(&"a provided cycle that names no programme"))?;
        // `stored` rather than `new`: the checks ran when it was written, and
        // re-refusing a row now would make a rule change unreadable data.
        return Ok(GymMesocycle::Progression(Progression::Provided {
            from,
            cycle: Sbs::stored(
                common.pattern,
                common.exercise,
                common.fills,
                common.calendar,
            ),
        }));
    }

    Ok(GymMesocycle::Progression(if template == "linear" {
        Progression::Linear(
            Linear::rehydrate(primary, common.fills, common.calendar)
                .map_err(|error| corrupt(&error))?,
        )
    } else {
        Progression::BlockPeriodisation(
            BlockPeriodisation::rehydrate(primary, common.fills, entry_test, common.calendar)
                .map_err(|error| corrupt(&error))?,
        )
    }))
}

/// A block's entry-test week, where it has one.
///
/// The light load is null for a week that runs only its test, which is a real
/// state rather than a missing value: there is nothing to derive a light load
/// from when the lift's maximum is what the week is about to measure.
fn read_entry_test(
    reps: Option<i64>,
    light_grams: Option<i64>,
    asserted: Option<Anchor>,
) -> Result<Option<EntryTest>, StoreError> {
    let Some(reps) = reps else {
        return Ok(None);
    };
    let reps = u32::try_from(reps)
        .ok()
        .and_then(|count| RepCount::new(count).ok())
        .ok_or_else(|| corrupt(&"an entry test at no repetitions"))?;
    let light = light_grams
        .map(|grams| {
            u64::try_from(grams)
                .map(Kg::from_grams)
                .map_err(|_| corrupt(&"a light load stored as a negative mass"))
        })
        .transpose()?;
    Ok(Some(
        EntryTest::new(reps, light, asserted).map_err(|error| corrupt(&error))?,
    ))
}

/// The anchor a test asserts, from the four columns only a test may carry.
///
/// **`None` is the ordinary case**, and it is a statement rather than a gap: a
/// test with something behind it defers to whatever that measured, and what it
/// resolves to is read off the record when a session is asked for. A number is
/// the seed at the front of a sequence, where nothing came before to measure
/// one.
fn read_anchor(
    grams: Option<i64>,
    failed_grams: Option<i64>,
    provenance: Option<String>,
    from: Option<String>,
) -> Result<Option<Anchor>, StoreError> {
    let Some(grams) = grams else {
        return Ok(None);
    };
    let load = u64::try_from(grams)
        .map(Kg::from_grams)
        .map_err(|_| corrupt(&"an anchor stored as a negative mass"))?;
    let failed = failed_grams
        .map(|grams| {
            u64::try_from(grams)
                .map(Kg::from_grams)
                .map_err(|_| corrupt(&"a failed load stored as a negative mass"))
        })
        .transpose()?;
    let provenance = provenance.ok_or_else(|| corrupt(&"an anchor from nowhere"))?;
    let from = from
        .ok_or_else(|| corrupt(&"an anchor with no date"))?
        .parse::<Date>()
        .map_err(|_| corrupt(&"an anchor date that is not a date"))?;
    let anchor = Anchor::new(
        load,
        failed,
        AnchorProvenance::try_from(provenance).map_err(|error| corrupt(&error))?,
        from,
    )
    .map_err(|error| corrupt(&error))?;

    Ok(Some(anchor))
}

impl MesocycleStore for SqliteGymMesocycleStore {
    async fn on(&self, date: Date) -> Result<Option<MesocycleInForce>, StoreError> {
        Ok(in_force(&mut *self.store.reading().await?, &self.zone)
            .await?
            .into_iter()
            .map(|(_, found)| found)
            .find(|found| found.mesocycle.span().covers(date)))
    }

    async fn preceding(&self, date: Date) -> Result<Option<MesocycleInForce>, StoreError> {
        // The latest mesocycle that has finished by this date. `in_force` is
        // ordered by start, so the last one whose span ends at or before the
        // date is the one immediately before it.
        Ok(in_force(&mut *self.store.reading().await?, &self.zone)
            .await?
            .into_iter()
            .map(|(_, found)| found)
            .rfind(|found| found.mesocycle.span().end() <= date))
    }

    async fn following(&self, date: Date) -> Result<Option<MesocycleInForce>, StoreError> {
        // Ordered by start, so the first one beginning after the date is the
        // next in the sequence.
        Ok(in_force(&mut *self.store.reading().await?, &self.zone)
            .await?
            .into_iter()
            .map(|(_, found)| found)
            .find(|found| found.mesocycle.span().start() > date))
    }

    /// **Nothing has been attempted, as far as an authored plan knows** (#313).
    /// A re-run is a microcycle the record shows was not completed, and this
    /// store reads the plan rather than the record — so it answers for the plan
    /// as authored and [`application::reschedule::Rescheduled`] answers for the
    /// plan as it now stands, which is the division every other method here
    /// already follows.
    async fn rerun_on(&self, _date: Date) -> Result<Option<RerunOrdinal>, StoreError> {
        Ok(None)
    }

    /// **The authored plan's roles stand**, for the reason `rerun_on` answers
    /// `None`: a moved session is a fact about the diary, which this store does
    /// not read.
    async fn role_on(&self, _date: Date) -> Result<Option<SessionRole>, StoreError> {
        Ok(None)
    }

    /// Any authoring's row, since a prescription keeps naming the one it was
    /// issued from after its plan is authored again.
    async fn holds(&self, id: MesocycleId) -> Result<bool, StoreError> {
        let id = id.as_i64();
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM gym_mesocycle WHERE id = ?) AS "held!: bool""#,
            id
        )
        .fetch_one(&mut *self.store.reading().await?)
        .await
        .map_err(|error| store_error(&error))
    }
}

/// Write one gym mesocycle of a plan, inside the plan's own transaction.
///
/// **Not a port method.** A mesocycle is not authored on its own since #86: the
/// plan is what is written, and a half-written one is not a state the store
/// should be able to hold — so this is a step of [`PlanStore::author`] rather
/// than an entry point of its own.
///
/// [`PlanStore::author`]: application::PlanStore::author
pub(super) async fn write(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    plan: i64,
    ordinal: i64,
    mesocycle: &GymMesocycle,
) -> Result<MesocycleId, StoreError> {
    let template = mesocycle.template();
    let pattern = mesocycle.primary().as_str();
    let primary = mesocycle.primary_exercise().as_str();
    let start = mesocycle.calendar().start().to_string();
    let duration = i64::from(mesocycle.calendar().duration_weeks());
    let provided_from = provided_of(mesocycle);
    let programme = match mesocycle {
        GymMesocycle::Recovery(recovery) => Some(recovery.programme()),
        GymMesocycle::Test(test) => test.programme(),
        GymMesocycle::Progression(_) => provided_from.map(ProvidedFrom::programme),
    };
    let provider = programme.map(|programme| programme.provider().to_string());
    let provided_programme = programme.map(|programme| programme.name().to_string());
    let Columns {
        asserted_grams,
        provenance,
        asserted_from,
        asserted_failed,
        gating_intensity,
        gating_volume,
        test_reps,
        entry_test_reps,
        entry_test_light,
    } = columns_of(mesocycle)?;

    let id = sqlx::query!(
        r#"
        INSERT INTO gym_mesocycle (
            plan, ordinal, provider, provided_programme, template,
            primary_pattern, primary_exercise,
            asserted_grams, asserted_provenance, asserted_from, asserted_failed_grams,
            gating_intensity, gating_volume, start_date, duration_weeks,
            test_reps, entry_test_reps, entry_test_light_grams
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        RETURNING id AS "id!: i64"
        "#,
        plan,
        ordinal,
        provider,
        provided_programme,
        template,
        pattern,
        primary,
        asserted_grams,
        provenance,
        asserted_from,
        asserted_failed,
        gating_intensity,
        gating_volume,
        start,
        duration,
        test_reps,
        entry_test_reps,
        entry_test_light
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| store_error(&error))?
    .id;

    if let Some(from) = provided_from {
        write_microcycles(tx, id, from).await?;
    }

    write_fills(tx, id, mesocycle).await?;
    write_calendar(tx, id, mesocycle.calendar()).await?;
    write_secondary(tx, id, mesocycle).await?;
    Ok(MesocycleId::new(id))
}

/// The lift the lighter session runs instead of the primary (#973), where
/// the mesocycle has one.
async fn write_secondary(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    mesocycle_id: i64,
    mesocycle: &GymMesocycle,
) -> Result<(), StoreError> {
    let Some(secondary) = mesocycle.secondary() else {
        return Ok(());
    };
    let asserted = match mesocycle {
        GymMesocycle::Test(test) => test.secondary_asserted(),
        GymMesocycle::Progression(_) | GymMesocycle::Recovery(_) => None,
    };
    let pattern = secondary.pattern().as_str();
    let exercise = secondary.exercise().as_str();
    let provider = secondary
        .programme()
        .map(|programme| programme.provider().to_string());
    let programme = secondary
        .programme()
        .map(|programme| programme.name().to_string());
    let grams = asserted
        .map(|anchor| {
            i64::try_from(anchor.load().as_grams())
                .map_err(|_| corrupt(&"an anchor larger than the store can hold"))
        })
        .transpose()?;
    let provenance = asserted.map(|anchor| anchor.provenance().as_str());
    let from = asserted.map(|anchor| anchor.from().to_string());
    let failed = asserted
        .and_then(Anchor::failed)
        .map(|failed| {
            i64::try_from(failed.as_grams())
                .map_err(|_| corrupt(&"a failed load larger than the store can hold"))
        })
        .transpose()?;
    sqlx::query!(
        r#"
        INSERT INTO gym_mesocycle_secondary (
            mesocycle, pattern, exercise, provider, provided_programme,
            asserted_grams, asserted_provenance, asserted_from, asserted_failed_grams
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
        mesocycle_id,
        pattern,
        exercise,
        provider,
        programme,
        grams,
        provenance,
        from,
        failed
    )
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error(&error))?;
    Ok(())
}

/// The mesocycle with its secondary lift, where the store holds one.
///
/// **The checks run again**, as `rehydrate` runs them: a secondary that does
/// not fill its slot on the lighter session is a corrupt row.
async fn read_secondary(
    conn: &mut SqliteConnection,
    mesocycle_id: i64,
    mesocycle: GymMesocycle,
) -> Result<GymMesocycle, StoreError> {
    let Some(row) = sqlx::query!(
        r#"
        SELECT pattern AS "pattern!: String", exercise AS "exercise!: String",
               provider AS "provider: String",
               provided_programme AS "provided_programme: String",
               asserted_grams AS "asserted_grams: i64",
               asserted_provenance AS "asserted_provenance: String",
               asserted_from AS "asserted_from: String",
               asserted_failed_grams AS "asserted_failed_grams: i64"
        FROM gym_mesocycle_secondary
        WHERE mesocycle = ?
        "#,
        mesocycle_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| store_error(&error))?
    else {
        return Ok(mesocycle);
    };
    let secondary = Secondary::new(
        PrimaryPattern::try_from(row.pattern).map_err(|error| corrupt(&error))?,
        exercise_of(&row.exercise)?,
        programme_of(row.provider, row.provided_programme)?,
    );
    let asserted = read_anchor(
        row.asserted_grams,
        row.asserted_failed_grams,
        row.asserted_provenance,
        row.asserted_from,
    )?;
    mesocycle
        .with_secondary(secondary, asserted)
        .map_err(|error| corrupt(&error))
}

/// Which of a published programme's microcycles this mesocycle took, in order.
///
/// The position is the order they are ridden in, not the number they carry:
/// *Squat 2x Int* µ5 taken as the entry test is position 0 and microcycle 5.
async fn write_microcycles(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    mesocycle: i64,
    from: &ProvidedFrom,
) -> Result<(), StoreError> {
    for (at, microcycle) in from.microcycles().enumerate() {
        let position = i64::try_from(at)
            .map_err(|_| corrupt(&"more microcycles than the store can number"))?;
        let number = i64::from(microcycle);
        sqlx::query!(
            r"
            INSERT INTO gym_microcycle (mesocycle, position, microcycle)
            VALUES (?, ?, ?)
            ",
            mesocycle,
            position,
            number
        )
        .execute(&mut **tx)
        .await
        .map_err(|error| store_error(&error))?;
    }
    Ok(())
}

/// What fills each of the template's slots, flattened to one row per fill.
async fn write_fills(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    id: i64,
    mesocycle: &GymMesocycle,
) -> Result<(), StoreError> {
    for fill in flatten(mesocycle.fills()) {
        let slot_key = fill.slot.as_str();
        let intensity_key = fill.intensity.map(Relative::as_str);
        let exercise_key = fill.exercise.as_str();
        let (static_sets, static_reps) = fill.statics.map_or((None, None), |(sets, reps)| {
            (
                Some(i64::from(sets.as_u32())),
                Some(i64::from(reps.as_u32())),
            )
        });
        sqlx::query!(
            r"
            INSERT INTO gym_slot_fill (
                mesocycle, slot, intensity, position, exercise, static_sets, static_reps
            )
            -- `position` ordered the members of a supersetted slot. Every slot
            -- now holds one exercise, so it is always zero; the column stays
            -- because dropping it is a migration this change does not need.
            VALUES (?, ?, ?, 0, ?, ?, ?)
            ",
            id,
            slot_key,
            intensity_key,
            exercise_key,
            static_sets,
            static_reps
        )
        .execute(&mut **tx)
        .await
        .map_err(|error| store_error(&error))?;
    }
    Ok(())
}

/// What provided a mesocycle, where anything did.
///
/// A provided progression must say; a derived one — linear, or block
/// periodisation — was provided by nobody and may not claim to be. A test or
/// recovery week names its programme and none of its microcycles (#794).
const fn provided_of(mesocycle: &GymMesocycle) -> Option<&ProvidedFrom> {
    match mesocycle {
        GymMesocycle::Progression(Progression::Provided { from, .. }) => Some(from),
        GymMesocycle::Progression(Progression::Linear(_) | Progression::BlockPeriodisation(_))
        | GymMesocycle::Test(_)
        | GymMesocycle::Recovery(_) => None,
    }
}

/// Every slot fill for one mesocycle.
///
/// Split out of `current` so that function stays inside the line budget, and
/// because "assemble the fills" is a whole job on its own: the rows are flat, and
/// any of them may alternate by role.
async fn read_fills(conn: &mut SqliteConnection, mesocycle: i64) -> Result<SlotFills, StoreError> {
    let fill_rows = sqlx::query!(
        r#"
        SELECT slot AS "slot!: String", intensity AS "intensity: String",
               exercise AS "exercise!: String",
               static_sets AS "static_sets: i64", static_reps AS "static_reps: i64"
        FROM gym_slot_fill
        WHERE mesocycle = ?
        ORDER BY slot ASC, position ASC
        "#,
        mesocycle
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| store_error(&error))?;

    let mut parsed = Vec::with_capacity(fill_rows.len());
    for fill in fill_rows {
        parsed.push(FillRow {
            slot: SlotId::try_from(fill.slot).map_err(|error| corrupt(&error))?,
            intensity: match fill.intensity {
                Some(side) => Some(Relative::try_from(side).map_err(|error| corrupt(&error))?),
                None => None,
            },
            exercise: exercise_of(&fill.exercise)?,
            statics: match (fill.static_sets, fill.static_reps) {
                (Some(sets), Some(reps)) => Some((count_of(sets)?, count_of(reps)?)),
                _ => None,
            },
        });
    }

    let mut grouped: std::collections::BTreeMap<SlotId, SlotRows> =
        std::collections::BTreeMap::new();
    for fill in parsed {
        let entry = grouped.entry(fill.slot).or_default();
        if let Some((sets, reps)) = fill.statics {
            let fixed = StaticFill {
                exercise: fill.exercise,
                sets,
                reps,
            };
            match fill.intensity {
                None => entry.same_static.push(fixed),
                Some(Relative::Lower) => entry.light_static.push(fixed),
                Some(Relative::Higher) => entry.heavy_static.push(fixed),
            }
            continue;
        }
        match fill.intensity {
            None => entry.same.push(fill.exercise),
            Some(Relative::Lower) => entry.light.push(fill.exercise),
            Some(Relative::Higher) => entry.heavy.push(fill.exercise),
        }
    }
    let rows_for = |slot: SlotId| -> Result<&SlotRows, StoreError> {
        grouped
            .get(&slot)
            .ok_or_else(|| corrupt(&format!("the stored mesocycle has no fill for {slot}")))
    };

    Ok(SlotFills {
        plyometric: rows_for(SlotId::Plyometric)?.statics(SlotId::Plyometric)?,
        power: rows_for(SlotId::Power)?.statics(SlotId::Power)?,
        knee_dominant: rows_for(SlotId::KneeDominant)?.single(SlotId::KneeDominant)?,
        upper_push: rows_for(SlotId::UpperPush)?.single(SlotId::UpperPush)?,
        upper_pull: rows_for(SlotId::UpperPull)?.single(SlotId::UpperPull)?,
        hip_dominant: rows_for(SlotId::HipDominant)?.single(SlotId::HipDominant)?,
        biceps: rows_for(SlotId::Biceps)?.single(SlotId::Biceps)?,
        triceps: rows_for(SlotId::Triceps)?.single(SlotId::Triceps)?,
        wrist_flexion: rows_for(SlotId::WristFlexion)?.single(SlotId::WristFlexion)?,
        wrist_extension: rows_for(SlotId::WristExtension)?.single(SlotId::WristExtension)?,
        core: rows_for(SlotId::Core)?.single(SlotId::Core)?,
        handstand_hold: rows_for(SlotId::HandstandHold)?.single(SlotId::HandstandHold)?,
        dead_hang: rows_for(SlotId::DeadHang)?.single(SlotId::DeadHang)?,
        hip_flexor_stretch: rows_for(SlotId::HipFlexorStretch)?.single(SlotId::HipFlexorStretch)?,
        hip_external_rotator_stretch: rows_for(SlotId::HipExternalRotatorStretch)?
            .single(SlotId::HipExternalRotatorStretch)?,
        hamstring_stretch: rows_for(SlotId::HamstringStretch)?.single(SlotId::HamstringStretch)?,
        groin_stretch: rows_for(SlotId::GroinStretch)?.single(SlotId::GroinStretch)?,
    })
}

/// When the block does not run.
///
/// **Only the interruptions, since 2026-09-20.** The weekdays went with
/// `gym_weekday` (issue #63): which days the gym trains is the schedule's, read
/// back from `training_slot` rather than copied here once per mesocycle. What
/// the block *skipped* stays, because it is what was planned — a holiday coming
/// off the calendar afterwards must not retroactively move what was prescribed
/// (§ 12).
async fn write_calendar(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    mesocycle: i64,
    calendar: &domain::prescription::Calendar,
) -> Result<(), StoreError> {
    for skip in calendar.interruptions().iter() {
        let start = skip.start().to_string();
        let days = i64::from(skip.days().get());
        sqlx::query!(
            r"
            INSERT INTO gym_interruption (mesocycle, start_date, days)
            VALUES (?, ?, ?)
            ",
            mesocycle,
            start,
            days
        )
        .execute(&mut **tx)
        .await
        .map_err(|error| store_error(&error))?;
    }

    Ok(())
}

/// The weeks the block does not run.
///
/// Ordered by the stored date so a rebuilt programme reads back the same
/// calendar it was authored with, whatever order the rows were written in.
async fn read_interruptions(
    conn: &mut SqliteConnection,
    mesocycle: i64,
) -> Result<Vec<Skip>, StoreError> {
    let rows = sqlx::query!(
        r#"
        SELECT start_date AS "start_date!: String", days AS "days!: i64"
        FROM gym_interruption
        WHERE mesocycle = ?
        ORDER BY start_date ASC
        "#,
        mesocycle
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| store_error(&error))?;

    let mut skips = Vec::with_capacity(rows.len());
    for row in rows {
        let start = row
            .start_date
            .parse::<Date>()
            .map_err(|_| corrupt(&"an interruption that does not start on a date"))?;
        let days = u8::try_from(row.days)
            .ok()
            .and_then(NonZeroU8::new)
            .ok_or_else(|| corrupt(&"an interruption of no days, which skips nothing"))?;
        skips.push(Skip::new(start, days));
    }
    Ok(skips)
}

/// Our exercise vocabulary, from its stored key.
/// The gating role, from the pair of columns that carry it.
///
/// `None` for a test, which advances nothing and gates on nothing. A row with
/// one half of the pair got past the `CHECK` that ties them together.
fn gating_of(
    intensity: Option<String>,
    volume: Option<String>,
) -> Result<Option<SessionRole>, StoreError> {
    let side = |text: String| Relative::try_from(text).map_err(|error| corrupt(&error));
    match (intensity, volume) {
        (None, None) => Ok(None),
        (Some(intensity), Some(volume)) => {
            Ok(Some(SessionRole::new(side(intensity)?, side(volume)?)))
        }
        _ => Err(corrupt(
            &"a gating role that is half an intensity and half a volume",
        )),
    }
}

/// Every change to one mesocycle's fills (#454).
async fn read_changes(
    conn: &mut SqliteConnection,
    mesocycle: i64,
) -> Result<FillChanges, StoreError> {
    let rows = sqlx::query!(
        r#"
        SELECT slot AS "slot!: String",
               intensity,
               valid_from AS "valid_from!: String",
               recorded_at AS "recorded_at!: String",
               exercise AS "exercise!: String",
               assisted_maker,
               assisted_model,
               loaded_implement,
               static_sets,
               static_reps
        FROM gym_slot_fill_change
        WHERE mesocycle = ?
        ORDER BY id
        "#,
        mesocycle
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| store_error(&error))?;
    let mut changes = Vec::new();
    for row in rows {
        let assisted_by = match (row.assisted_maker, row.assisted_model) {
            (Some(maker), Some(model)) => Some(Specific {
                maker: Maker::try_from(maker).map_err(|error| corrupt(&error))?,
                model: Model::try_from(model).map_err(|error| corrupt(&error))?,
            }),
            (None, None) => None,
            _ => return Err(corrupt(&"a specific with a maker or a model but not both")),
        };
        changes.push(FillChange {
            slot: SlotId::try_from(row.slot).map_err(|error| corrupt(&error))?,
            intensity: row
                .intensity
                .map(Relative::try_from)
                .transpose()
                .map_err(|error| corrupt(&error))?,
            from: row
                .valid_from
                .parse()
                .map_err(|_| corrupt(&"a change that does not start on a date"))?,
            recorded_at: row
                .recorded_at
                .parse()
                .map_err(|_| corrupt(&"a recording time that is not an instant"))?,
            exercise: exercise_of(&row.exercise)?,
            assisted_by,
            loaded_by: row
                .loaded_implement
                .map(Implement::try_from)
                .transpose()
                .map_err(|error| corrupt(&error))?,
            sets: row.static_sets.map(count_of).transpose()?,
            reps: row.static_reps.map(count_of).transpose()?,
        });
    }
    Ok(FillChanges::new(changes))
}

impl FillChangeStore for SqliteGymMesocycleStore {
    async fn record_change(
        &self,
        mesocycle: MesocycleId,
        change: &FillChange,
    ) -> Result<(), StoreError> {
        let mut tx = self.store.writing::<Self>().await?;
        write_change(&mut tx, mesocycle, change).await?;
        tx.commit().await
    }
}

/// Record a change to one mesocycle's fills (#454).
async fn write_change(
    conn: &mut SqliteConnection,
    mesocycle: MesocycleId,
    change: &FillChange,
) -> Result<(), StoreError> {
    let mesocycle = mesocycle.as_i64();
    let slot = change.slot.as_str();
    let intensity = change.intensity.map(Relative::as_str);
    let from = change.from.to_string();
    let recorded_at = change.recorded_at.to_string();
    let exercise = change.exercise.as_str();
    let maker = change
        .assisted_by
        .as_ref()
        .map(|specific| specific.maker.as_str());
    let model = change
        .assisted_by
        .as_ref()
        .map(|specific| specific.model.as_str());
    let loaded = change.loaded_by.map(Implement::as_str);
    let sets = change.sets.map(|count| i64::from(count.as_u32()));
    let reps = change.reps.map(|count| i64::from(count.as_u32()));
    sqlx::query!(
        r"
        INSERT INTO gym_slot_fill_change
            (mesocycle, slot, intensity, valid_from, recorded_at, exercise,
             assisted_maker, assisted_model, loaded_implement, static_sets, static_reps)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ",
        mesocycle,
        slot,
        intensity,
        from,
        recorded_at,
        exercise,
        maker,
        model,
        loaded,
        sets,
        reps
    )
    .execute(&mut *conn)
    .await
    .map_err(|error| store_error(&error))?;
    Ok(())
}

fn exercise_of(key: &str) -> Result<Exercise, StoreError> {
    use domain::gym::exercise::{DistanceExercise, DurationExercise, RepsExercise};
    if let Ok(reps) = RepsExercise::try_from(key.to_owned()) {
        return Ok(Exercise::Reps(reps));
    }
    if let Ok(duration) = DurationExercise::try_from(key.to_owned()) {
        return Ok(Exercise::Duration(duration));
    }
    if let Ok(distance) = DistanceExercise::try_from(key.to_owned()) {
        return Ok(Exercise::Distance(distance));
    }
    Err(corrupt(&format!(
        "{key:?} does not name an exercise in the vocabulary"
    )))
}

/// Every fill as a flat row, ready to write.
///
/// Exhaustive over the eleven slots by construction: each is named once, so
/// adding a slot to the template leaves this function failing to compile until it
/// is handled.
fn flatten(fills: &SlotFills) -> Vec<FlatFill> {
    let mut rows = Vec::new();

    let mut statics = |slot: SlotId, fill: &Fill<StaticFill>| {
        let mut push = |intensity, fixed: &StaticFill| {
            rows.push(FlatFill {
                slot,
                intensity,
                exercise: fixed.exercise,
                statics: Some((fixed.sets, fixed.reps)),
            });
        };
        match fill {
            Fill::Same(fixed) => push(None, fixed),
            Fill::Alternating(by_intensity) => {
                push(Some(Relative::Lower), &by_intensity.lower);
                push(Some(Relative::Higher), &by_intensity.higher);
            }
        }
    };
    statics(SlotId::Plyometric, &fills.plyometric);
    statics(SlotId::Power, &fills.power);

    let mut single = |slot: SlotId, fill: &Fill<Exercise>| {
        let mut push = |intensity, exercise| {
            rows.push(FlatFill {
                slot,
                intensity,
                exercise,
                statics: None,
            });
        };
        match fill {
            Fill::Same(exercise) => push(None, *exercise),
            Fill::Alternating(by_intensity) => {
                push(Some(Relative::Lower), by_intensity.lower);
                push(Some(Relative::Higher), by_intensity.higher);
            }
        }
    };
    single(SlotId::KneeDominant, &fills.knee_dominant);
    single(SlotId::UpperPush, &fills.upper_push);
    single(SlotId::UpperPull, &fills.upper_pull);
    single(SlotId::HipDominant, &fills.hip_dominant);
    single(SlotId::Biceps, &fills.biceps);
    single(SlotId::Triceps, &fills.triceps);
    single(SlotId::WristFlexion, &fills.wrist_flexion);
    single(SlotId::WristExtension, &fills.wrist_extension);
    single(SlotId::Core, &fills.core);
    single(SlotId::HandstandHold, &fills.handstand_hold);
    single(SlotId::DeadHang, &fills.dead_hang);
    single(SlotId::HipFlexorStretch, &fills.hip_flexor_stretch);
    single(
        SlotId::HipExternalRotatorStretch,
        &fills.hip_external_rotator_stretch,
    );
    single(SlotId::HamstringStretch, &fills.hamstring_stretch);
    single(SlotId::GroinStretch, &fills.groin_stretch);

    rows
}

/// One fill row, ready to write.
struct FlatFill {
    slot: SlotId,
    intensity: Option<Relative>,
    exercise: Exercise,
    statics: Option<(RepCount, RepCount)>,
}

/// A repetition count as the store holds it.
fn count_of(value: i64) -> Result<RepCount, StoreError> {
    let count = u32::try_from(value).map_err(|_| corrupt(&"a count the domain cannot hold"))?;
    RepCount::new(count).map_err(|error| corrupt(&error))
}

/// The gym's mesocycles, committed from the plans (#809).
impl application::Input for SqliteGymMesocycleStore {
    fn reads() -> application::Reads {
        application::Reads::of([application::Node::PLAN])
    }
}

impl application::NotRaw for SqliteGymMesocycleStore {}

impl application::Authors for SqliteGymMesocycleStore {
    fn authors() -> std::collections::BTreeSet<application::Node> {
        [application::Node::PLAN].into()
    }
}
