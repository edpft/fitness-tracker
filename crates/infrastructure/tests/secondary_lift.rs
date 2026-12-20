//! A week of a primary and a secondary lift, prescribed end to end (#973).
//!
//! **Spring 2027's shape on the fixture's dates.** The deadlift under *DL 1x
//! Int* is the primary, on the heavier Friday; the leg press under *Squat 1x
//! Int* is the secondary, on the lighter Monday. The entry week tests both, a
//! leg press single on the Monday and a deadlift single on the Friday, and the
//! cycle after it runs each lift off its own test.
//!
//! What each chart prescribes is pinned against the workbook in
//! `domain/tests/sbs.rs`. What is pinned here is that each session reads its
//! own lift's chart, maximum and test, and that the leg press's week 2 AMRAP is
//! what moves its week 3.
//!
//! Tests return `()` and assert by panicking. See `store.rs` for why.

use crate::support;
use domain::gym::edit::Edits;

use application::{
    CanonicalGymSessionStore as _, PlanAuthor as _, WorkoutPrescriber as _,
    prescribe::{Authoring, Prescribing, PrescriptionPorts},
};
use domain::{
    canonical::{Attributed, NormalisedSessionId, Occurred},
    gym::{
        CanonicalExercise, CanonicalGymSession, CanonicalItem, CanonicalSet, Identified, Load,
        Performed, SetKind,
        exercise::{Exercise, RepsExercise},
    },
    measure::{Kg, RepCount},
    normalised::{OperatorZone, StartedAt},
    prescription::{
        Anchor, AnchorProvenance, Authored, AuthoredSecondary, ByIntensity, Fill, GymMesocycle,
        PrescribedExercise, PrimaryPattern, Secondary, Section, SlotFills, SlotId, authored::Shape,
    },
    provider::{ExternalProgramme, ProgrammeName, ProvidedFrom, Provider},
    sequence::NonEmpty,
};
use infrastructure::{
    SqliteCanonicalGymSessionStore, SqliteExerciseHistory, SqliteGenerationParameterStore,
    SqliteGymMesocycleStore, SqlitePlanStore, SqlitePrescribedWorkoutStore,
    SqlitePrescriptionDeliveryStore,
};
use jiff::civil::Date;
use support::{corpus, mesocycle};

type Failure = Box<dyn std::error::Error>;

type Prescriber = Prescribing<
    SqliteExerciseHistory,
    SqliteGymMesocycleStore,
    SqliteGenerationParameterStore,
    SqlitePrescribedWorkoutStore,
    SqlitePrescriptionDeliveryStore,
>;

const DEADLIFT: RepsExercise = RepsExercise::DeadliftBarbell;
const LEG_PRESS: RepsExercise = RepsExercise::LegPressMachine;

fn sbs(name: &str) -> Result<ExternalProgramme, Failure> {
    Ok(ExternalProgramme::new(
        Provider::try_from("Stronger By Science".to_owned())?,
        ProgrammeName::try_from(name.to_owned())?,
    ))
}

/// The fixture's slots, with each lower slot holding one session's lift and
/// the other session's accessory: the leg press on the lighter session and a
/// leg extension on the heavier, the deadlift on the heavier and a back
/// extension on the lighter.
fn fills() -> Result<SlotFills, Failure> {
    Ok(SlotFills {
        knee_dominant: Fill::Alternating(ByIntensity {
            lower: Exercise::Reps(LEG_PRESS),
            higher: Exercise::Reps(RepsExercise::LegExtensionMachine),
        }),
        hip_dominant: Fill::Alternating(ByIntensity {
            lower: Exercise::Reps(RepsExercise::BackExtensionMachine),
            higher: Exercise::Reps(DEADLIFT),
        }),
        ..mesocycle::fills()?
    })
}

/// A mesocycle with the deadlift as its primary and the leg press, under
/// *Squat 1x Int*, as its secondary.
fn authored(
    start: Date,
    shape: Shape,
    leg_press_asserted: Option<Anchor>,
) -> Result<GymMesocycle, Failure> {
    let parameters = mesocycle::parameters()?;
    Ok(domain::prescription::authored::mesocycle(
        Authored {
            start,
            pattern: PrimaryPattern::HipDominant,
            primary_exercise: Exercise::Reps(DEADLIFT),
            week: mesocycle::weekdays()?,
            shape,
            secondary: Some(AuthoredSecondary {
                lift: Secondary::new(
                    PrimaryPattern::KneeDominant,
                    Exercise::Reps(LEG_PRESS),
                    Some(sbs("Squat 1x Int")?),
                ),
                asserted: leg_press_asserted,
            }),
        },
        fills()?,
        &[],
        mesocycle::zone()?,
        &parameters.planned_with.linear,
        &parameters.scales,
    )?)
}

/// A target declared for a lift's first test, as the wizard takes one.
fn declared(grams: u64) -> Result<Anchor, Failure> {
    Ok(Anchor::new(
        Kg::from_grams(grams),
        None,
        AnchorProvenance::Asserted,
        Date::new(2026, 9, 7)?,
    )?)
}

/// The entry week from Monday 7 September: two test days, each aimed at a
/// target of its own, since nothing before it measured either lift.
fn entry_test() -> Result<GymMesocycle, Failure> {
    authored(
        Date::new(2026, 9, 7)?,
        Shape::Test {
            reps: RepCount::new(1)?,
            programme: Some(sbs("DL 1x Int")?),
            asserted: Some(declared(150_000)?),
        },
        Some(declared(220_000)?),
    )
}

/// The cycle from Monday 14 September: all four of *DL 1x Int*'s weeks, and
/// *Squat 1x Int*'s beside them.
fn cycle() -> Result<GymMesocycle, Failure> {
    authored(
        Date::new(2026, 9, 14)?,
        Shape::Provided {
            from: ProvidedFrom::new(sbs("DL 1x Int")?, vec![1, 2, 3, 4])?,
        },
        None,
    )
}

/// The recovery from Monday 12 October, the term's last two weeks: *DL 1x
/// Int*'s recovery session on the heavier day, and the leg press on *Squat 1x
/// Int*'s on the lighter.
fn recovery() -> Result<GymMesocycle, Failure> {
    authored(
        Date::new(2026, 10, 12)?,
        Shape::Recovery {
            programme: sbs("DL 1x Int")?,
            weeks: 2,
        },
        None,
    )
}

fn set(grams: u64, reps: u32, on: NormalisedSessionId) -> Result<CanonicalSet<RepCount>, Failure> {
    Ok(CanonicalSet {
        outcome: Attributed::new(Performed::Completed(Some(RepCount::new(reps)?)), on),
        load: Some(Attributed::new(Load::absolute(Kg::from_grams(grams)), on)),
        began: None,
        intensity: None,
        kind: Some(Attributed::new(SetKind::Working, on)),
        rest_after: None,
        sources: std::collections::BTreeSet::new(),
    })
}

/// One lift performed on a day, from `(grams, repetitions)` in order.
fn session(
    day: Date,
    lift: RepsExercise,
    recorded: &[(u64, u32)],
    stands_on: NormalisedSessionId,
) -> Result<CanonicalGymSession, Failure> {
    let mut sets = Vec::new();
    for &(grams, reps) in recorded {
        sets.push(set(grams, reps, stands_on)?);
    }
    let Some((first, rest)) = sets.split_first() else {
        return Err("a session records at least one set".into());
    };
    let exercise = CanonicalExercise::ForReps {
        identified: Attributed::new(Identified::Recorded(lift.into()), stands_on),
        sets: NonEmpty::of(first.clone(), rest.to_vec()),
    };
    Ok(CanonicalGymSession::new(
        Attributed::new(
            Occurred::At(StartedAt::new(
                format!("{day}T18:30:00Z").parse()?,
                OperatorZone::try_from("Europe/London".to_owned())?,
            )),
            NormalisedSessionId::FIRST,
        ),
        NonEmpty::of(CanonicalItem::exercise(exercise), vec![]),
        None,
        None,
        Vec::new(),
    ))
}

type Sessions<'a> = &'a [(Date, RepsExercise, &'a [(u64, u32)])];

/// A store holding the entry week and the cycle, and the sessions handed in.
async fn ready(performed: Sessions<'_>) -> Result<(Prescriber, tempfile::TempDir), Failure> {
    let (directory, pool) = support::store::derived_and_authored().await?;
    let zone = corpus::zone()?;

    let plan = mesocycle::named_plan("2026-autumn", vec![entry_test()?, cycle()?, recovery()?])?;
    mesocycle::design(&pool).await?;
    Authoring::new(SqlitePlanStore::new(pool.clone(), zone.clone()))
        .author(&plan)
        .await?;

    let stands_on = sqlx::query_scalar::<_, i64>("SELECT MIN(id) FROM gym_session")
        .fetch_one(&pool)
        .await?;
    let stands_on = NormalisedSessionId::try_from(stands_on)?;

    let canonical = SqliteCanonicalGymSessionStore::new(pool.clone());
    let mut sessions = canonical.all().await?;
    for &(day, lift, recorded) in performed {
        sessions.push(session(day, lift, recorded, stands_on)?);
    }
    canonical.replace(sessions, &Edits::default()).await?;

    Ok((
        Prescribing::new(PrescriptionPorts {
            history: SqliteExerciseHistory::new(pool.clone()),
            mesocycles: SqliteGymMesocycleStore::new(pool.clone(), zone),
            parameters: SqliteGenerationParameterStore::new(pool.clone()),
            prescriptions: SqlitePrescribedWorkoutStore::new(
                pool.clone(),
                "Europe/London".to_owned(),
            ),
            lifecycle: SqlitePrescriptionDeliveryStore::new(pool),
        }),
        directory,
    ))
}

/// The tests both lifts took in the entry week: a 220kg leg press single on
/// the Monday, a 150kg deadlift single on the Friday.
/// A day, the lift performed on it, and its sets as `(grams, repetitions)`.
type Session = (Date, RepsExercise, &'static [(u64, u32)]);

fn tested() -> Result<Vec<Session>, Failure> {
    Ok(vec![
        (Date::new(2026, 9, 7)?, LEG_PRESS, &[(220_000, 1)]),
        (Date::new(2026, 9, 11)?, DEADLIFT, &[(150_000, 1)]),
    ])
}

/// The strength block's first item: the session's lift, and the slot it fills.
fn lift_of(prescription: &application::Prescription) -> Option<(SlotId, &PrescribedExercise)> {
    let item = prescription.workout.shape().items().iter().find(|item| {
        item.slots()
            .next()
            .is_some_and(|slot| slot.section() == Section::Strength)
    })?;
    Some((item.slots().next()?, item.exercises().next()?))
}

/// What fills a slot on this session.
fn filling(prescription: &application::Prescription, slot: SlotId) -> Option<&'static str> {
    prescription
        .workout
        .shape()
        .items()
        .iter()
        .find(|item| item.slots().any(|held| held == slot))
        .and_then(|item| {
            item.slots()
                .zip(item.exercises())
                .find(|(held, _)| *held == slot)
                .map(|(_, exercise)| exercise.exercise_key())
        })
}

/// The working sets' loads in grams, warm-ups left out.
fn working_loads(exercise: &PrescribedExercise) -> Option<Vec<u64>> {
    let PrescribedExercise::ForReps { sets, .. } = exercise else {
        return None;
    };
    sets.iter()
        .filter(|set| !set.warmup)
        .map(|set| match set.prescription.load() {
            Load::Absolute(load) => Some(load.as_grams()),
            Load::Relative(_) => None,
        })
        .collect()
}

#[test]
fn the_entry_week_tests_the_leg_press_on_monday_and_the_deadlift_on_friday() {
    corpus::block_on(async {
        let (prescriber, _directory) = ready(&[]).await.expect("a store holding the plan");

        let monday = prescriber
            .prescribe(Date::new(2026, 9, 7).expect("a date"))
            .await
            .expect("the leg press test derives");
        let friday = prescriber
            .prescribe(Date::new(2026, 9, 11).expect("a date"))
            .await
            .expect("the deadlift test derives");

        let (slot, lift) = lift_of(&monday).expect("a strength block");
        assert_eq!(
            (slot, lift.exercise_key()),
            (SlotId::KneeDominant, "leg-press-machine")
        );
        assert_eq!(
            working_loads(lift).expect("absolute loads").get(2).copied(),
            Some(220_000),
            "the third attempt is the leg press's own target",
        );
        let (slot, lift) = lift_of(&friday).expect("a strength block");
        assert_eq!(
            (slot, lift.exercise_key()),
            (SlotId::HipDominant, "deadlift-barbell")
        );
        assert_eq!(
            working_loads(lift).expect("absolute loads").last().copied(),
            Some(150_000),
            "the last attempt is the deadlift's own target",
        );
        assert_eq!(
            filling(&monday, SlotId::HipDominant),
            Some("back-extension-machine"),
            "the leg press session's lower accessory is the hinge",
        );
        assert_eq!(
            filling(&friday, SlotId::KneeDominant),
            Some("leg-extension-machine"),
            "the deadlift session's lower accessory is the squat pattern",
        );
    })
    .expect("a runtime");
}

#[test]
fn each_session_runs_its_own_chart_off_its_own_test() {
    corpus::block_on(async {
        let tested = tested().expect("the entry week");
        let (prescriber, _directory) = ready(&tested).await.expect("a store holding the plan");

        let monday = prescriber
            .prescribe(Date::new(2026, 9, 14).expect("a date"))
            .await
            .expect("week 1's leg press derives");
        let (_, lift) = lift_of(&monday).expect("a strength block");
        assert_eq!(lift.exercise_key(), "leg-press-machine");
        assert_eq!(
            working_loads(lift).expect("absolute loads"),
            vec![165_000; 6],
            "Squat 1x Int week 1: an AMRAP at 75% of 220kg, then five sets \
             short of it at the same load",
        );

        let friday = prescriber
            .prescribe(Date::new(2026, 9, 18).expect("a date"))
            .await
            .expect("week 1's deadlift derives");
        let (_, lift) = lift_of(&friday).expect("a strength block");
        assert_eq!(lift.exercise_key(), "deadlift-barbell");
        let mut expected = vec![120_000; 4];
        expected.extend([90_000; 6]);
        assert_eq!(
            working_loads(lift).expect("absolute loads"),
            expected,
            "DL 1x Int week 1: 4×5 at 80% of 150kg, then 6×3 on the minute at 60%",
        );
    })
    .expect("a runtime");
}

#[test]
fn the_leg_press_week_two_amrap_moves_its_own_week_three() {
    corpus::block_on(async {
        let mut performed = tested().expect("the entry week");
        // Week 2: eight at 85% of 220kg, floored to 185kg, which SBS answers
        // with 5kg. The deadlift's Friday is taken as prescribed.
        performed.push((
            Date::new(2026, 9, 21).expect("a date"),
            LEG_PRESS,
            &[(185_000, 8), (185_000, 6), (185_000, 6)],
        ));
        performed.push((
            Date::new(2026, 9, 25).expect("a date"),
            DEADLIFT,
            &[(135_000, 1), (135_000, 1), (127_500, 3), (97_500, 3)],
        ));
        let (prescriber, _directory) = ready(&performed).await.expect("a store holding the plan");

        let monday = prescriber
            .prescribe(Date::new(2026, 9, 28).expect("a date"))
            .await
            .expect("week 3's leg press derives");
        let (_, lift) = lift_of(&monday).expect("a strength block");
        assert_eq!(
            working_loads(lift).expect("absolute loads"),
            vec![180_000; 6],
            "Squat 1x Int week 3 is 80% of 225kg, the maximum the eight moved \
             by 5kg — not 175kg, which is 80% of an unmoved 220kg",
        );

        let friday = prescriber
            .prescribe(Date::new(2026, 10, 2).expect("a date"))
            .await
            .expect("week 3's deadlift derives");
        let (_, lift) = lift_of(&friday).expect("a strength block");
        assert_eq!(
            working_loads(lift).expect("absolute loads"),
            vec![105_000; 6],
            "DL 1x Int week 3 is 6×3 on the minute at 70% of 150kg: nothing in \
             it moves the deadlift's maximum, and the leg press's does not either",
        );
    })
    .expect("a runtime");
}

#[test]
fn each_lift_recovers_on_its_own_programmes_easiest_day() {
    corpus::block_on(async {
        let tested = tested().expect("the entry week");
        let (prescriber, _directory) = ready(&tested).await.expect("a store holding the plan");

        let monday = prescriber
            .prescribe(Date::new(2026, 10, 12).expect("a date"))
            .await
            .expect("the leg press's recovery session derives");
        let friday = prescriber
            .prescribe(Date::new(2026, 10, 16).expect("a date"))
            .await
            .expect("the deadlift's recovery session derives");

        let (slot, lift) = lift_of(&monday).expect("a strength block");
        assert_eq!(
            (slot, lift.exercise_key()),
            (SlotId::KneeDominant, "leg-press-machine")
        );
        let pressed = working_loads(lift).expect("absolute loads");
        let (slot, lift) = lift_of(&friday).expect("a strength block");
        assert_eq!(
            (slot, lift.exercise_key()),
            (SlotId::HipDominant, "deadlift-barbell")
        );
        let pulled = working_loads(lift).expect("absolute loads");
        assert_eq!(
            pressed,
            vec![152_500; 3],
            "Squat 1x Int's recovery session: three sets at 70% of the leg \
             press's 220kg, on its plates",
        );
        assert_eq!(
            pulled,
            vec![105_000; 6],
            "DL 1x Int's: six sets at 70% of the deadlift's 150kg",
        );
        assert_eq!(
            filling(&monday, SlotId::HipDominant),
            Some("back-extension-machine"),
            "the leg press session keeps its hinge accessory",
        );
    })
    .expect("a runtime");
}
