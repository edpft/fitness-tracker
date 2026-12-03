//! What was issued (§ 12).
//!
//! Written once and never rewritten. The anchor and the parameters are recorded
//! by value, which is what makes § 14's "only the current value is required"
//! true: a superseded percentage answers no question because what it produced is
//! here.
//!
//! `(issued_for, issued_at)` is the unique key, so a date may be prescribed
//! more than once and the greatest `issued_at` is the one in force — the same
//! rule `generation_parameters` uses: a correction supersedes rather than
//! overwrites. § 12 no longer requires the superseded row, but nothing deletes
//! it either. FR-010's
//! idempotence is therefore the schema's rather than a caller's to remember.

use super::authoring::Authoring;
use application::{PrescribedWorkoutId, PrescribedWorkoutStore, SessionOrdinal, StoreError};
use domain::prescription::DeliveryReference;
use domain::{
    gym::{
        Load, Rir, SignedKg,
        equipment::{BandName, BandSetting, Combination, Maker, Model, Specific},
        exercise::{DistanceExercise, DurationExercise, RepsExercise},
    },
    measure::{Distance, Duration, Kg, Metres, RepCount, Spans},
    plan::PlanName,
    planner::{Relative, SessionRole},
    prescription::{
        Anchor, AnchorProvenance, DerivedFrom, MesocycleId, Prescribed, PrescribedExercise,
        PrescribedItem, PrescribedRest, PrescribedSet, PrescribedSuperset, PrescribedWorkout,
        SlotId, SupersetMember, Target, WeekIndex, WeekKind, WorkoutShape,
    },
    sequence::{AtLeastTwo, NonEmpty},
};
use jiff::civil::Date;
use sqlx::{Sqlite, SqliteConnection, SqlitePool, Transaction};

/// A session's role, from the two columns that carry it.
fn role_of(intensity: &str, volume: &str) -> Result<SessionRole, StoreError> {
    let side = |text: &str| Relative::try_from(text.to_owned()).map_err(|error| corrupt(&error));
    Ok(SessionRole::new(side(intensity)?, side(volume)?))
}

use super::{corrupt, store_error};

#[derive(Debug, Clone)]
pub struct SqlitePrescribedWorkoutStore {
    store: Authoring,
    /// The zone every issued date is recorded against. Configuration rather than
    /// programme data (§ II.3), so it arrives with the adapter.
    zone: String,
}

impl SqlitePrescribedWorkoutStore {
    pub const fn new(pool: SqlitePool, zone: String) -> Self {
        Self {
            store: Authoring::new(pool),
            zone,
        }
    }
}

/// A load on its way into the store.
fn load_for_storage(load: Load) -> Result<(&'static str, i64), StoreError> {
    Ok(match load {
        Load::Absolute(mass) => (
            "absolute",
            i64::try_from(mass.as_grams())
                .map_err(|_| corrupt(&"a load larger than the store can hold"))?,
        ),
        Load::Relative(delta) => ("relative", delta.as_grams()),
    })
}

fn load_from_storage(kind: &str, grams: i64) -> Result<Load, StoreError> {
    match kind {
        "absolute" => {
            let unsigned = u64::try_from(grams)
                .map_err(|_| corrupt(&"an absolute load stored as a negative mass"))?;
            Ok(Load::Absolute(Kg::from_grams(unsigned)))
        }
        "relative" => Ok(Load::Relative(SignedKg::from_grams(grams))),
        other => Err(corrupt(&format!("{other:?} is not a load kind"))),
    }
}

/// The measure columns of a `Target<M>`, flattened.
struct TargetColumns {
    kind: &'static str,
    low: i64,
    high: Option<i64>,
}

fn reps_target(target: Target<RepCount>) -> TargetColumns {
    match target {
        Target::Exactly(reps) => TargetColumns {
            kind: "reps",
            low: i64::from(reps.as_u32()),
            high: None,
        },
        range @ Target::Range { .. } => TargetColumns {
            kind: "reps",
            low: i64::from(range.minimum().as_u32()),
            high: Some(i64::from(range.maximum().as_u32())),
        },
    }
}

fn duration_target(target: Target<Duration>) -> Result<TargetColumns, StoreError> {
    let seconds = |value: Duration| {
        i64::try_from(value.as_seconds())
            .map_err(|_| corrupt(&"a duration longer than the store can hold"))
    };
    Ok(match target {
        Target::Exactly(value) => TargetColumns {
            kind: "duration",
            low: seconds(value)?,
            high: None,
        },
        range @ Target::Range { .. } => TargetColumns {
            kind: "duration",
            low: seconds(range.minimum())?,
            high: Some(seconds(range.maximum())?),
        },
    })
}

fn distance_target(target: Target<Distance>) -> Result<TargetColumns, StoreError> {
    let mm = |value: Distance| {
        i64::try_from(value.metres.as_millimetres())
            .map_err(|_| corrupt(&"a distance larger than the store can hold"))
    };
    Ok(match target {
        Target::Exactly(value) => TargetColumns {
            kind: "distance",
            low: mm(value)?,
            high: None,
        },
        range @ Target::Range { .. } => TargetColumns {
            kind: "distance",
            low: mm(range.minimum())?,
            high: Some(mm(range.maximum())?),
        },
    })
}

/// The columns recording what a session's primary loads came from.
///
/// **One of the two, never both.** A session issued from a programme that climbs
/// derives its loads from an anchor; one issued from a standalone test derives
/// them from the target the record put it at, and that programme has no anchor.
/// Migration 0016's `CHECK` says the same thing from the other side.
struct Origin {
    anchor_grams: Option<i64>,
    provenance: Option<&'static str>,
    anchor_from: Option<String>,
    anchor_failed: Option<i64>,
    target_grams: Option<i64>,
}

/// What a stored session derived from, from the columns that recorded it.
///
/// **Neither or both is corrupt, not a default.** The schema refuses either, so
/// a row reaching here with both set got past the database and saying so is more
/// use than picking one.
///
/// The provenance travels separately because it is a stored string on the way in
/// and a `&'static str` on the way out.
fn read_origin(origin: Origin, provenance: Option<String>) -> Result<DerivedFrom, StoreError> {
    match (origin.anchor_grams, origin.target_grams) {
        (Some(grams), None) => {
            let failed = origin
                .anchor_failed
                .map(|grams| {
                    u64::try_from(grams)
                        .map(Kg::from_grams)
                        .map_err(|_| corrupt(&"a failed load stored as a negative mass"))
                })
                .transpose()?;
            let provenance = provenance.ok_or_else(|| corrupt(&"an anchor from nowhere"))?;
            let from = origin
                .anchor_from
                .ok_or_else(|| corrupt(&"an anchor with no date"))?
                .parse::<Date>()
                .map_err(|_| corrupt(&"an anchor date that is not a date"))?;
            Ok(DerivedFrom::Anchor(
                Anchor::new(
                    u64::try_from(grams)
                        .map(Kg::from_grams)
                        .map_err(|_| corrupt(&"an anchor stored as a negative mass"))?,
                    failed,
                    AnchorProvenance::try_from(provenance).map_err(|error| corrupt(&error))?,
                    from,
                )
                .map_err(|error| corrupt(&error))?,
            ))
        }
        (None, Some(grams)) => Ok(DerivedFrom::Target(
            u64::try_from(grams)
                .map(Kg::from_grams)
                .map_err(|_| corrupt(&"a target stored as a negative mass"))?,
        )),
        (Some(_), Some(_)) => Err(corrupt(
            &"a prescription derived from both an anchor and a target",
        )),
        (None, None) => Err(corrupt(&"a prescription derived from nothing")),
    }
}

fn origin_of(derived_from: DerivedFrom) -> Result<Origin, StoreError> {
    let anchor = derived_from.anchor();
    Ok(Origin {
        anchor_grams: anchor
            .map(|anchor| {
                i64::try_from(anchor.load().as_grams())
                    .map_err(|_| corrupt(&"an anchor larger than the store can hold"))
            })
            .transpose()?,
        provenance: anchor.map(|anchor| anchor.provenance().as_str()),
        anchor_from: anchor.map(|anchor| anchor.from().to_string()),
        anchor_failed: anchor
            .and_then(Anchor::failed)
            .map(|failed| {
                i64::try_from(failed.as_grams())
                    .map_err(|_| corrupt(&"a failed load larger than the store can hold"))
            })
            .transpose()?,
        target_grams: derived_from
            .target()
            .map(|target| {
                i64::try_from(target.as_grams())
                    .map_err(|_| corrupt(&"a target larger than the store can hold"))
            })
            .transpose()?,
    })
}

/// One prescribed set, flattened.
struct SetColumns {
    variant: &'static str,
    load_kind: Option<&'static str>,
    load_grams: Option<i64>,
    target: Option<TargetColumns>,
    effort: Option<String>,
    /// Which rest it instructs: `after` a set, or `emom`. Absent is no
    /// instruction at all, which is a different fact from a rest of zero — a
    /// superset instructs zero, and a warm-up instructs nothing.
    rest_kind: Option<&'static str>,
    /// A rest after the set, as its two columns. `high` absent is an exact
    /// rest.
    rest: Option<(i64, Option<i64>)>,
    warmup: i64,
}

fn set_columns<M>(
    set: &PrescribedSet<M>,
    target_of: impl Fn(Target<M>) -> Result<TargetColumns, StoreError>,
) -> Result<SetColumns, StoreError>
where
    M: Copy + Spans,
{
    let (kind, grams) = load_for_storage(set.prescription.load())?;
    let (load_kind, load_grams) = (Some(kind), Some(grams));
    // A set short of an AMRAP states no measure, and its target columns hold
    // how far short instead: the variant decides what they mean.
    let target = match (set.prescription, set.prescription.measure()) {
        (Prescribed::ShortOfAmrap { short_by, .. }, _) => {
            Some(target_of(Target::Exactly(short_by))?)
        }
        (_, Some(measure)) => Some(target_of(*measure)?),
        (_, None) => None,
    };
    let (rest_kind, rest) = match set.rest {
        Some(PrescribedRest::After(rest)) => (Some("after"), Some(rest_bounds(rest)?)),
        Some(PrescribedRest::Emom) => (Some("emom"), None),
        None => (None, None),
    };

    Ok(SetColumns {
        variant: set.prescription.as_str(),
        load_kind,
        load_grams,
        target,
        effort: set.prescription.effort().map(|rir| rir.as_str().to_owned()),
        rest_kind,
        rest,
        warmup: i64::from(set.warmup),
    })
}

/// A rest as its two columns. `None` for the top of an exact rest.
fn rest_bounds(rest: Target<Duration>) -> Result<(i64, Option<i64>), StoreError> {
    let seconds = |value: Duration| {
        i64::try_from(value.as_seconds())
            .map_err(|_| corrupt(&"a rest longer than the store can hold"))
    };
    match rest {
        Target::Exactly(value) => Ok((seconds(value)?, None)),
        range @ Target::Range { .. } => {
            Ok((seconds(range.minimum())?, Some(seconds(range.maximum())?)))
        }
    }
}

async fn write_set(
    tx: &mut Transaction<'_, Sqlite>,
    workout: i64,
    item: i64,
    exercise: i64,
    position: i64,
    columns: &SetColumns,
) -> Result<(), StoreError> {
    let (target_kind, target_low, target_high) = columns
        .target
        .as_ref()
        .map_or((None, None, None), |target| {
            (Some(target.kind), Some(target.low), target.high)
        });
    let (rest_low, rest_high) = columns
        .rest
        .map_or((None, None), |(low, high)| (Some(low), high));
    sqlx::query!(
        r"
        INSERT INTO prescribed_set (
            workout, item_position, exercise_position, position,
            variant, load_kind, load_grams,
            target_kind, target_low, target_high,
            effort, rest_kind, rest_low_seconds, rest_high_seconds, warmup
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ",
        workout,
        item,
        exercise,
        position,
        columns.variant,
        columns.load_kind,
        columns.load_grams,
        target_kind,
        target_low,
        target_high,
        columns.effort,
        columns.rest_kind,
        rest_low,
        rest_high,
        columns.warmup
    )
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error(&error))?;
    Ok(())
}

/// One exercise and its sets.
async fn write_exercise(
    tx: &mut Transaction<'_, Sqlite>,
    workout: i64,
    item: i64,
    position: i64,
    exercise: &PrescribedExercise,
) -> Result<(), StoreError> {
    let key = exercise.exercise_key();
    let measure = exercise.measure();
    let assisted = match exercise {
        PrescribedExercise::ForReps { assisted, .. } => assisted.as_ref(),
        _ => None,
    };
    let maker = assisted.map(|setting| setting.specific.maker.as_str());
    let model = assisted.map(|setting| setting.specific.model.as_str());
    let nominal = assisted
        .map(|setting| i64::try_from(setting.nominal.as_grams()))
        .transpose()
        .map_err(|_| corrupt(&"a nominal load larger than the store can hold"))?;
    sqlx::query!(
        r"
        INSERT INTO prescribed_exercise
            (workout, item_position, position, exercise, measure,
             assisted_maker, assisted_model, assisted_grams)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?)
        ",
        workout,
        item,
        position,
        key,
        measure,
        maker,
        model,
        nominal
    )
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error(&error))?;
    if let Some(setting) = assisted {
        for (part, band) in setting.bands.iter().enumerate() {
            let part = ordinal_of(part)?;
            let band = band.as_str();
            sqlx::query!(
                r"
                INSERT INTO prescribed_exercise_band
                    (workout, item_position, position, part, band)
                VALUES (?, ?, ?, ?, ?)
                ",
                workout,
                item,
                position,
                part,
                band
            )
            .execute(&mut **tx)
            .await
            .map_err(|error| store_error(&error))?;
        }
    }

    match exercise {
        PrescribedExercise::ForReps { sets, .. } => {
            for (ordinal, set) in sets.iter().enumerate() {
                let columns = set_columns(set, |target| Ok(reps_target(target)))?;
                write_set(tx, workout, item, position, ordinal_of(ordinal)?, &columns).await?;
            }
        }
        PrescribedExercise::ForDuration { sets, .. } => {
            for (ordinal, set) in sets.iter().enumerate() {
                let columns = set_columns(set, duration_target)?;
                write_set(tx, workout, item, position, ordinal_of(ordinal)?, &columns).await?;
            }
        }
        PrescribedExercise::ForDistance { sets, .. } => {
            for (ordinal, set) in sets.iter().enumerate() {
                let columns = set_columns(set, distance_target)?;
                write_set(tx, workout, item, position, ordinal_of(ordinal)?, &columns).await?;
            }
        }
    }
    Ok(())
}

fn ordinal_of(position: usize) -> Result<i64, StoreError> {
    i64::try_from(position).map_err(|_| corrupt(&"more sets than the store can hold"))
}

/// Write one prescription, in full, inside the caller's transaction: an issue
/// on its own, or a re-prescription with the link that makes it one.
async fn written(
    tx: &mut Transaction<'_, Sqlite>,
    zone: &str,
    workout: &PrescribedWorkout,
) -> Result<i64, StoreError> {
    let mesocycle = workout.mesocycle().as_i64();
    let issued_for = workout.issued_for().to_string();
    let intensity = workout.session_role().intensity().as_str();
    let volume = workout.session_role().volume().as_str();
    let week_kind = workout.week().as_str();
    let week_index = workout
        .week()
        .index()
        .map(|index| i64::from(index.as_u32()));
    let Origin {
        anchor_grams,
        provenance,
        anchor_from,
        anchor_failed,
        target_grams,
    } = origin_of(workout.derived_from())?;
    let issued_at = workout.issued_at().to_string();

    let id = sqlx::query!(
        r#"
            INSERT INTO prescribed_workout (
                mesocycle, issued_for, zone, session_intensity, session_volume,
                week_kind, week_index,
                anchor_grams, anchor_provenance, anchor_from, anchor_failed_grams,
                target_grams, issued_at
            )
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            RETURNING id AS "id!: i64"
            "#,
        mesocycle,
        issued_for,
        zone,
        intensity,
        volume,
        week_kind,
        week_index,
        anchor_grams,
        provenance,
        anchor_from,
        anchor_failed,
        target_grams,
        issued_at
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| store_error(&error))?
    .id;

    for (position, item) in workout.shape().items().iter().enumerate() {
        let position = ordinal_of(position)?;
        let is_superset = i64::from(matches!(item, PrescribedItem::Superset(_)));
        sqlx::query!(
            r"
                INSERT INTO prescribed_item (workout, position, is_superset)
                VALUES (?, ?, ?)
                ",
            id,
            position,
            is_superset
        )
        .execute(&mut **tx)
        .await
        .map_err(|error| store_error(&error))?;

        for (member, slot) in item.slots().enumerate() {
            let member = ordinal_of(member)?;
            let slot = slot.as_str();
            sqlx::query!(
                r"
                    INSERT INTO prescribed_slot (workout, item_position, member_position, slot)
                    VALUES (?, ?, ?, ?)
                    ",
                id,
                position,
                member,
                slot
            )
            .execute(&mut **tx)
            .await
            .map_err(|error| store_error(&error))?;
        }

        for (ordinal, exercise) in item.exercises().enumerate() {
            write_exercise(tx, id, position, ordinal_of(ordinal)?, exercise).await?;
        }
    }

    Ok(id)
}

impl PrescribedWorkoutStore for SqlitePrescribedWorkoutStore {
    async fn issue(&self, workout: &PrescribedWorkout) -> Result<PrescribedWorkoutId, StoreError> {
        let mut tx = self.store.writing::<Self>().await?;
        let id = written(&mut tx, &self.zone, workout).await?;
        tx.commit().await?;
        Ok(PrescribedWorkoutId::new(id))
    }

    async fn represcribe(
        &self,
        performed: &DeliveryReference,
        workout: &PrescribedWorkout,
    ) -> Result<PrescribedWorkoutId, StoreError> {
        let mut tx = self.store.writing::<Self>().await?;
        let id = written(&mut tx, &self.zone, workout).await?;
        let reference = performed.as_str();
        let represcribed_at = workout.issued_at().to_string();
        // **The link is replaced, not added to**: a day re-prescribed twice is
        // answered by the second, and the first stays among the date's issues
        // as every superseded prescription does.
        sqlx::query!(
            r"
            INSERT INTO represcribed (reference, prescription, represcribed_at)
            VALUES (?, ?, ?)
            ON CONFLICT (reference) DO UPDATE
            SET prescription = excluded.prescription,
                represcribed_at = excluded.represcribed_at
            ",
            reference,
            id,
            represcribed_at
        )
        .execute(&mut **tx)
        .await
        .map_err(|error| store_error(&error))?;
        tx.commit().await?;
        Ok(PrescribedWorkoutId::new(id))
    }

    async fn issued_for(
        &self,
        date: Date,
    ) -> Result<Option<(PrescribedWorkoutId, PrescribedWorkout)>, StoreError> {
        let key = date.to_string();
        let Some(row) = sqlx::query!(
            r#"
            SELECT id AS "id!: i64", mesocycle AS "mesocycle!: i64",
                   session_intensity AS "session_intensity!: String",
                   session_volume AS "session_volume!: String",
                   week_kind AS "week_kind!: String", week_index AS "week_index: i64",
                   anchor_grams AS "anchor_grams: i64",
                   anchor_provenance AS "anchor_provenance: String",
                   anchor_from AS "anchor_from: String",
                   anchor_failed_grams AS "anchor_failed_grams: i64",
                   target_grams AS "target_grams: i64",
                   issued_at AS "issued_at!: String"
            FROM prescribed_workout
            WHERE issued_for = ?
            -- **A performed issue is in force whatever came after it**, and the
            -- ordering is where that rule lives rather than in any caller. The
            -- window it closes: a session is delivered, a re-derivation
            -- supersedes it while it is still merely published, and then the
            -- operator trains the routine already on their phone. Now the
            -- newest row is one nobody ever saw, and `compare` would measure
            -- the performance against it while `prescribe` would go on
            -- superseding a session that has been trained.
            --
            -- Otherwise the latest issue. A date may be prescribed more than
            -- once and a correction supersedes rather than overwrites, so the
            -- superseded rows are still here and still exactly as they were
            -- issued.
            --
            -- **Performed means answered** (#980): a day re-prescribed after
            -- it was trained is answered by the re-prescription, so that is
            -- the performed issue and the one it superseded is not.
            ORDER BY EXISTS (
                SELECT 1
                FROM gym_workout AS w
                LEFT JOIN represcribed AS r ON r.reference = w.performed_against
                LEFT JOIN prescription_delivery AS d
                  ON d.reference = w.performed_against AND r.reference IS NULL
                WHERE COALESCE(r.prescription, d.prescription) = prescribed_workout.id
            ) DESC, issued_at DESC
            LIMIT 1
            "#,
            key
        )
        .fetch_optional(&mut *self.store.reading().await?)
        .await
        .map_err(|error| store_error(&error))?
        else {
            return Ok(None);
        };

        let shape = read_shape(&mut *self.store.reading().await?, row.id).await?;

        let derived_from = read_origin(
            Origin {
                anchor_grams: row.anchor_grams,
                provenance: None,
                anchor_from: row.anchor_from,
                anchor_failed: row.anchor_failed_grams,
                target_grams: row.target_grams,
            },
            row.anchor_provenance,
        )?;

        let week = match row.week_kind.as_str() {
            "test" => WeekKind::Test,
            "holding" => WeekKind::Holding,
            "climbing" => {
                let index = row
                    .week_index
                    .ok_or_else(|| corrupt(&"a climbing week with no index"))?;
                let index = u32::try_from(index)
                    .map_err(|_| corrupt(&"a week index the domain cannot hold"))?;
                WeekKind::Climbing(WeekIndex::new(index).map_err(|error| corrupt(&error))?)
            }
            other => return Err(corrupt(&format!("{other:?} is not a week kind"))),
        };

        let workout = PrescribedWorkout::new(
            shape,
            date,
            role_of(&row.session_intensity, &row.session_volume)?,
            week,
            derived_from,
            MesocycleId::new(row.mesocycle),
            row.issued_at
                .parse()
                .map_err(|_| corrupt(&"an issue time that is not an instant"))?,
        );
        Ok(Some((PrescribedWorkoutId::new(row.id), workout)))
    }

    async fn ordinal_in(
        &self,
        plan: &PlanName,
        date: Date,
    ) -> Result<Option<SessionOrdinal>, StoreError> {
        let name = plan.as_str();
        let key = date.to_string();
        let counted = sqlx::query!(
            r#"
            SELECT COUNT(DISTINCT w.issued_for) AS "counted!: i64"
            FROM prescribed_workout AS w
            JOIN gym_mesocycle AS m ON m.id = w.mesocycle
            JOIN plan AS p ON p.id = m.plan
            -- **Every authoring of the name, not the one in force.** A plan
            -- re-authored keeps its old rows (§ 12) and a prescription goes on
            -- naming the mesocycle it was issued against, so filtering to the
            -- latest authoring would drop days the macrocycle really did
            -- prescribe for and renumber everything after them.
            WHERE p.name = ? AND w.issued_for <= ?
            "#,
            name,
            key
        )
        .fetch_one(&mut *self.store.reading().await?)
        .await
        .map_err(|error| store_error(&error))?
        .counted;

        let counted = u32::try_from(counted).map_err(|_| corrupt(&"more sessions than a u32"))?;
        Ok(SessionOrdinal::new(counted).ok())
    }
}

/// The issued shape, rebuilt from its four tables.
async fn read_shape(conn: &mut SqliteConnection, workout: i64) -> Result<WorkoutShape, StoreError> {
    let items = sqlx::query!(
        r#"
        SELECT position AS "position!: i64", is_superset AS "is_superset!: i64"
        FROM prescribed_item WHERE workout = ? ORDER BY position ASC
        "#,
        workout
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| store_error(&error))?;

    let mut built = Vec::new();
    for item in items {
        let slots = sqlx::query!(
            r#"
            SELECT slot AS "slot!: String"
            FROM prescribed_slot
            WHERE workout = ? AND item_position = ?
            ORDER BY member_position ASC
            "#,
            workout,
            item.position
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| store_error(&error))?;

        let exercises = read_exercises(&mut *conn, workout, item.position).await?;

        let mut slot_ids = Vec::with_capacity(slots.len());
        for slot in slots {
            slot_ids.push(SlotId::try_from(slot.slot).map_err(|error| corrupt(&error))?);
        }

        if item.is_superset == 0 {
            let (Some(slot), Some(exercise)) =
                (slot_ids.into_iter().next(), exercises.into_iter().next())
            else {
                return Err(corrupt(&"a single item with no exercise"));
            };
            built.push(PrescribedItem::Exercise { slot, exercise });
        } else {
            let mut members = slot_ids
                .into_iter()
                .zip(exercises)
                .map(|(slot, exercise)| SupersetMember { slot, exercise });
            let (Some(first), Some(second)) = (members.next(), members.next()) else {
                return Err(corrupt(&"a superset with fewer than two members"));
            };
            built.push(PrescribedItem::Superset(PrescribedSuperset {
                members: AtLeastTwo::of(first, second, members.collect()),
            }));
        }
    }

    let items = NonEmpty::new(built).map_err(|_| corrupt(&"a prescription with no items"))?;
    Ok(WorkoutShape::new(items))
}

async fn read_exercises(
    conn: &mut SqliteConnection,
    workout: i64,
    item: i64,
) -> Result<Vec<PrescribedExercise>, StoreError> {
    let rows = sqlx::query!(
        r#"
        SELECT position AS "position!: i64", exercise AS "exercise!: String",
               measure AS "measure!: String", assisted_maker, assisted_model,
               assisted_grams
        FROM prescribed_exercise
        WHERE workout = ? AND item_position = ?
        ORDER BY position ASC
        "#,
        workout,
        item
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| store_error(&error))?;

    let mut built = Vec::with_capacity(rows.len());
    for row in rows {
        let sets = sqlx::query!(
            r#"
            SELECT variant AS "variant!: String", load_kind AS "load_kind: String",
                   load_grams AS "load_grams: i64", target_low AS "target_low: i64",
                   target_high AS "target_high: i64", effort AS "effort: String",
                   rest_kind AS "rest_kind: String",
                   rest_low_seconds AS "rest_low_seconds: i64",
                   rest_high_seconds AS "rest_high_seconds: i64",
                   warmup AS "warmup!: i64"
            FROM prescribed_set
            WHERE workout = ? AND item_position = ? AND exercise_position = ?
            ORDER BY position ASC
            "#,
            workout,
            item,
            row.position
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| store_error(&error))?;

        let sets: Vec<SetRow> = sets
            .into_iter()
            .map(|set| SetRow {
                variant: set.variant,
                load_kind: set.load_kind,
                load_grams: set.load_grams,
                target_low: set.target_low,
                target_high: set.target_high,
                effort: set.effort,
                rest_kind: set.rest_kind,
                rest_low_seconds: set.rest_low_seconds,
                rest_high_seconds: set.rest_high_seconds,
                warmup: set.warmup,
            })
            .collect();

        let mut exercise = rebuild_exercise(&row.exercise, &row.measure, &sets)?;
        if let PrescribedExercise::ForReps { assisted, .. } = &mut exercise {
            *assisted = read_assisted(
                &mut *conn,
                (workout, item, row.position),
                row.assisted_maker,
                row.assisted_model,
                row.assisted_grams,
            )
            .await?;
        }
        built.push(exercise);
    }
    Ok(built)
}

/// The bands a prescribed exercise named, if it named any (#454).
async fn read_assisted(
    conn: &mut SqliteConnection,
    (workout, item, position): (i64, i64, i64),
    maker: Option<String>,
    model: Option<String>,
    nominal: Option<i64>,
) -> Result<Option<Box<BandSetting>>, StoreError> {
    let (Some(maker), Some(model), Some(nominal)) = (maker, model, nominal) else {
        return Ok(None);
    };
    let bands = sqlx::query_scalar!(
        r#"
        SELECT band AS "band!: String"
        FROM prescribed_exercise_band
        WHERE workout = ? AND item_position = ? AND position = ?
        ORDER BY part
        "#,
        workout,
        item,
        position
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| store_error(&error))?
    .into_iter()
    .map(|band| BandName::try_from(band).map_err(|error| corrupt(&error)))
    .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(Box::new(BandSetting {
        specific: Specific {
            maker: Maker::try_from(maker).map_err(|error| corrupt(&error))?,
            model: Model::try_from(model).map_err(|error| corrupt(&error))?,
        },
        bands: Combination::new(
            NonEmpty::new(bands).map_err(|_| corrupt(&"an assisted exercise with no bands"))?,
        ),
        nominal: Kg::from_grams(
            u64::try_from(nominal).map_err(|_| corrupt(&"a negative nominal load"))?,
        ),
    })))
}

/// One exercise, rebuilt in whichever measure its vocabulary fixes.
///
/// Three arms rather than one, because a `PrescribedSet<RepCount>` and a
/// `PrescribedSet<Duration>` are different types — the same partition the
/// performed side has, doing the same work.
fn rebuild_exercise(
    key: &str,
    measure: &str,
    sets: &[SetRow],
) -> Result<PrescribedExercise, StoreError> {
    let empty = || corrupt(&"an exercise with no sets");
    match measure {
        "reps" => {
            let mut built = Vec::with_capacity(sets.len());
            for set in sets {
                built.push(rebuild(set, |low, high| {
                    span(low, high, |value| {
                        u32::try_from(value)
                            .ok()
                            .and_then(|count| RepCount::new(count).ok())
                            .ok_or_else(|| corrupt(&"a repetition count the domain cannot hold"))
                    })
                })?);
            }
            Ok(PrescribedExercise::ForReps {
                exercise: RepsExercise::try_from(key.to_owned())
                    .map_err(|error| corrupt(&error))?,
                sets: NonEmpty::new(built).map_err(|_| empty())?,
                assisted: None,
            })
        }
        "duration" => {
            let mut built = Vec::with_capacity(sets.len());
            for set in sets {
                built.push(rebuild(set, |low, high| {
                    span(low, high, |value| {
                        u64::try_from(value)
                            .map(Duration::from_seconds)
                            .map_err(|_| corrupt(&"a negative duration"))
                    })
                })?);
            }
            Ok(PrescribedExercise::ForDuration {
                exercise: DurationExercise::try_from(key.to_owned())
                    .map_err(|error| corrupt(&error))?,
                sets: NonEmpty::new(built).map_err(|_| empty())?,
            })
        }
        "distance" => {
            let mut built = Vec::with_capacity(sets.len());
            for set in sets {
                built.push(rebuild(set, |low, high| {
                    span(low, high, |value| {
                        u64::try_from(value)
                            .map(|mm| Distance {
                                metres: Metres::from_millimetres(mm),
                            })
                            .map_err(|_| corrupt(&"a negative distance"))
                    })
                })?);
            }
            Ok(PrescribedExercise::ForDistance {
                exercise: DistanceExercise::try_from(key.to_owned())
                    .map_err(|error| corrupt(&error))?,
                sets: NonEmpty::new(built).map_err(|_| empty())?,
            })
        }
        other => Err(corrupt(&format!("{other:?} is not a measure"))),
    }
}

/// A `Target<M>` from its two columns. `high` absent means `Exactly`.
///
/// **The schema stores bounds and the domain holds a span**, so this is a
/// boundary rather than a translation: `Target::between` is the only fallible
/// way to build a range, and it exists for exactly this — reading back a pair
/// that something outside the domain wrote down. The column check should have
/// refused a non-spanning pair already, so the error arm means a corrupt row.
fn span<M: Spans>(
    low: i64,
    high: Option<i64>,
    of: impl Fn(i64) -> Result<M, StoreError>,
) -> Result<Target<M>, StoreError> {
    match high {
        Some(high) => Target::between(of(low)?, of(high)?)
            .ok_or_else(|| corrupt(&"a stored range that does not span")),
        None => Ok(Target::Exactly(of(low)?)),
    }
}

/// One set row back into a `PrescribedSet<M>`.
///
/// The variant decides which columns mean anything, which is the same rule the
/// schema's `CHECK` constraints hold. Reading it back through the variant rather
/// than "whichever column is filled" is what keeps the two in agreement.
fn rebuild<M: Spans>(
    row: &SetRow,
    target_of: impl Fn(i64, Option<i64>) -> Result<Target<M>, StoreError>,
) -> Result<PrescribedSet<M>, StoreError> {
    let load = match (row.load_kind.as_deref(), row.load_grams) {
        (Some(kind), Some(grams)) => Some(load_from_storage(kind, grams)?),
        _ => None,
    };
    let effort = match row.effort.as_deref() {
        Some(key) => Some(Rir::try_from(key.to_owned()).map_err(|error| corrupt(&error))?),
        None => None,
    };
    let target = match row.target_low {
        Some(low) => Some(target_of(low, row.target_high)?),
        None => None,
    };

    let prescription = match row.variant.as_str() {
        "fixed" => {
            let (Some(load), Some(measure)) = (load, target) else {
                return Err(corrupt(&"a fixed set with no load or no measure"));
            };
            Prescribed::Fixed {
                load,
                measure,
                effort,
            }
        }
        "to_effort" => {
            let (Some(load), Some(effort)) = (load, effort) else {
                return Err(corrupt(&"a to-effort set with no load or no effort"));
            };
            Prescribed::ToEffort {
                load,
                effort,
                predicted: target,
            }
        }
        "short_of_amrap" => {
            let (Some(load), Some(Target::Exactly(short_by))) = (load, target) else {
                return Err(corrupt(&"a set short of an AMRAP with no load or no count"));
            };
            Prescribed::ShortOfAmrap { load, short_by }
        }
        other => return Err(corrupt(&format!("{other:?} is not a prescription variant"))),
    };

    // No kind is no instruction; `low` alone is an exact rest, including a
    // rest of zero. The two are different facts and the schema keeps them
    // apart, so nothing here defaults one into the other.
    let rest = match (row.rest_kind.as_deref(), row.rest_low_seconds) {
        (None, None) => None,
        (Some("after"), Some(low)) => Some(PrescribedRest::After(rest_from_storage(
            low,
            row.rest_high_seconds,
        )?)),
        (Some("emom"), None) => Some(PrescribedRest::Emom),
        (kind, _) => {
            return Err(corrupt(&format!(
                "{kind:?} does not match its rest columns"
            )));
        }
    };

    Ok(PrescribedSet {
        prescription,
        rest,
        warmup: row.warmup != 0,
    })
}

/// A stored rest, as the span the domain holds.
fn rest_from_storage(low: i64, high: Option<i64>) -> Result<Target<Duration>, StoreError> {
    let seconds = |value: i64| {
        u64::try_from(value)
            .map(Duration::from_seconds)
            .map_err(|_| corrupt(&"a negative rest"))
    };
    match high {
        Some(high) => Target::between(seconds(low)?, seconds(high)?)
            .ok_or_else(|| corrupt(&"a stored rest range that does not span")),
        None => Ok(Target::Exactly(seconds(low)?)),
    }
}

/// The columns `rebuild` needs, lifted out of the anonymous record sqlx returns.
struct SetRow {
    variant: String,
    load_kind: Option<String>,
    load_grams: Option<i64>,
    target_low: Option<i64>,
    target_high: Option<i64>,
    effort: Option<String>,
    rest_kind: Option<String>,
    rest_low_seconds: Option<i64>,
    rest_high_seconds: Option<i64>,
    warmup: i64,
}

/// What was prescribed, and whether a workout names it as performed (#809).
impl application::Input for SqlitePrescribedWorkoutStore {
    fn reads() -> application::Reads {
        application::Reads::of([application::Node::PRESCRIPTIONS])
            .and(super::tables(&[super::table::GYM_SESSION]))
    }
}

impl application::NotRaw for SqlitePrescribedWorkoutStore {}

impl application::Authors for SqlitePrescribedWorkoutStore {
    fn authors() -> std::collections::BTreeSet<application::Node> {
        [application::Node::PRESCRIPTIONS].into()
    }
}

#[cfg(test)]
mod set_tests {
    use domain::{
        gym::Load,
        measure::{Kg, RepCount},
        prescription::{Prescribed, PrescribedRest, PrescribedSet, Target},
    };

    use super::{SetRow, rebuild, reps_target, set_columns, span};

    /// **A set short of an AMRAP keeps how far short through the store**
    /// (#972): its count lives in the target columns, and the variant says
    /// that is what they mean.
    #[test]
    fn a_set_short_of_an_amrap_survives_the_store() {
        let set = PrescribedSet {
            prescription: Prescribed::ShortOfAmrap {
                load: Load::Absolute(Kg::from_grams(150_000)),
                short_by: RepCount::new(2).expect("two is a repetition count"),
            },
            rest: None,
            warmup: false,
        };
        let columns = set_columns(&set, |target| Ok(reps_target(target))).expect("it flattens");
        let target = columns.target.as_ref().expect("the count is in the target");
        let row = SetRow {
            variant: columns.variant.to_owned(),
            load_kind: columns.load_kind.map(str::to_owned),
            load_grams: columns.load_grams,
            target_low: Some(target.low),
            target_high: target.high,
            effort: columns.effort.clone(),
            rest_kind: None,
            rest_low_seconds: None,
            rest_high_seconds: None,
            warmup: columns.warmup,
        };
        let rebuilt = rebuild(&row, |low, high| {
            span(low, high, |value| {
                u32::try_from(value)
                    .ok()
                    .and_then(|count| RepCount::new(count).ok())
                    .ok_or_else(|| super::corrupt(&"not a count"))
            })
        })
        .expect("it reads back");
        assert_eq!(rebuilt, set);
        assert_eq!(columns.variant, "short_of_amrap");
    }

    /// **A set on the minute keeps that through the store** (#974), and is
    /// not read back as a rest of nought, which is a superset's.
    #[test]
    fn a_set_on_the_minute_survives_the_store() {
        let set = PrescribedSet {
            rest: Some(PrescribedRest::Emom),
            ..PrescribedSet::fixed(
                Load::Absolute(Kg::from_grams(115_000)),
                Target::Exactly(RepCount::new(3).expect("three is a repetition count")),
            )
        };
        let columns = set_columns(&set, |target| Ok(reps_target(target))).expect("it flattens");
        let target = columns.target.as_ref().expect("the count is in the target");
        let (rest_low_seconds, rest_high_seconds) = columns
            .rest
            .map_or((None, None), |(low, high)| (Some(low), high));
        let row = SetRow {
            variant: columns.variant.to_owned(),
            load_kind: columns.load_kind.map(str::to_owned),
            load_grams: columns.load_grams,
            target_low: Some(target.low),
            target_high: target.high,
            effort: columns.effort.clone(),
            rest_kind: columns.rest_kind.map(str::to_owned),
            rest_low_seconds,
            rest_high_seconds,
            warmup: columns.warmup,
        };
        let rebuilt = rebuild(&row, |low, high| {
            span(low, high, |value| {
                u32::try_from(value)
                    .ok()
                    .and_then(|count| RepCount::new(count).ok())
                    .ok_or_else(|| super::corrupt(&"not a count"))
            })
        })
        .expect("it reads back");
        assert_eq!(rebuilt, set);
        assert_eq!(columns.rest_kind, Some("emom"));
        assert_eq!(rest_low_seconds, None);
    }
}
