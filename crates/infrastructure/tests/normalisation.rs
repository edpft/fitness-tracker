//! Deriving the normalised layer from the landed corpus.
//!
//! User story 1. These are the feature's steering signal (§ 29): they drive the
//! use case through its real ports with the real Hevy translator, against the
//! 164 records every figure in the model of record was checked against.
//!
//! They live in `infrastructure` rather than `application` because they need
//! the translator, and `application` may not depend on the ring above it. That
//! is the hexagon working rather than a compromise: the use case is generic
//! over its ports, so the test that supplies real ones belongs where real ones
//! live.

use crate::support;

use std::collections::BTreeMap;

use domain::gym::{
    Load, PerformedExercise, SetKind,
    exercise::{DurationExercise, Exercise, RepsExercise},
};
use infrastructure::hevy::{
    mapping::{self, LoadReading},
    payload,
};
use support::{corpus, derived};

/// Scenario 1. The counts the model of record produced on paper, reproduced by
/// code — which is the whole point of the feature.
#[test]
fn the_corpus_translates_to_the_model_of_records_figures() {
    let produced = derived!();

    let entries: usize = produced
        .workouts
        .iter()
        .map(|workout| workout.exercises().count())
        .sum();
    let sets: usize = produced
        .workouts
        .iter()
        .map(domain::gym::GymWorkout::set_count)
        .sum();
    let supersets: usize = produced
        .workouts
        .iter()
        .map(|workout| {
            workout
                .items()
                .iter()
                .filter(|item| matches!(item, domain::gym::WorkoutItem::Superset(_)))
                .count()
        })
        .sum();

    assert_eq!(produced.workouts.len(), 163, "workouts");
    assert_eq!(entries, 1_135, "every landed exercise entry translates");
    assert_eq!(supersets, 334, "every well-formed grouping is a superset");

    // **Composition changes the entity count and nothing else** (§ 3.1). The
    // corpus holds 163 workouts over 136 training days, 21 of which carry more
    // than one record and three of which carry four — one session each, split
    // across several Hevy routines. Every per-workout figure above is unchanged
    // by grouping them, which is what says the session gained parts rather than
    // the derivation losing or duplicating any.
    assert_eq!(
        produced.sessions.len(),
        136,
        "sessions, one per training day"
    );
    let composed: usize = produced
        .sessions
        .iter()
        .map(domain::gym::PerformedGymSession::part_count)
        .sum();
    assert_eq!(
        composed, 163,
        "every workout is part of exactly one session"
    );
    assert_eq!(
        produced
            .sessions
            .iter()
            .filter(|session| session.part_count() > 1)
            .count(),
        21,
        "the days he split across several routines"
    );
    assert_eq!(
        produced
            .sessions
            .iter()
            .filter(|session| session.part_count() == 4)
            .count(),
        3,
        "and the three he split across four"
    );

    // Every set in the corpus translates. The one that did not — 95 kg for zero
    // reps — is a failed attempt now rather than a refusal (US2), so what is left
    // refused is the two malformed groupings and nothing else.
    assert_eq!(sets, 3_779, "every landed set translates");
    assert_eq!(produced.refusals.len(), 2, "two groupings, and no set");
}

/// SC-003. Every template the corpus holds is covered, so no derivation of it
/// can hit FR-017's failure. Asserted over the payloads rather than over what
/// translated, because an entry whose sets all refused still had to resolve.
#[test]
fn every_landed_template_resolves() {
    let Ok(templates) = corpus::landed_template_ids() else {
        panic!("the corpus fixture loads")
    };

    let unmapped: Vec<&String> = templates
        .iter()
        .filter(|id| mapping::lookup(id).is_none())
        .collect();

    assert!(unmapped.is_empty(), "unmapped templates: {unmapped:?}");
    assert_eq!(templates.len(), 134, "distinct templates in the corpus");
}

/// A stand-in template still reads as the exercise it names.
///
/// Four movements had no Hevy exercise until the operator created them on
/// 2026-08-20, and until then he logged the nearest thing Hevy offered. Now that
/// both exist, the two must not be confused: `Pull Up (Assisted)` is an assisted
/// pull-up and not a neutral-grip one, however many neutral-grip pull-ups were
/// recorded under it. Reading a template as the movement he *meant* would make
/// the adapter assert something the source never said, and would silently
/// rewrite the record; correcting those workouts is the edit overlay's job, on
/// the canonical exercise (§ II.2).
///
/// Asserted rather than reviewed, because the table is long and the mistake it
/// catches is a one-line edit that looks like a rename.
#[test]
fn a_stand_in_template_still_reads_as_the_exercise_it_names() {
    let pairs = [
        ("2C37EC5E", Exercise::Reps(RepsExercise::PullUp)),
        ("A2D838BD", Exercise::Reps(RepsExercise::CableTwistUpToDown)),
        ("527DA061", Exercise::Duration(DurationExercise::Stretching)),
    ];

    for (template, expected) in pairs {
        let Some(mapped) = mapping::lookup(template) else {
            panic!("{template} is in the corpus and so must resolve")
        };
        assert_eq!(mapped.exercise, expected);
    }
}

/// The relative axis is exactly the movements Hevy also names in an assisted
/// form, and nothing else.
///
/// The module doc says `Relative` is for the pull-up, the chin-up and the dip,
/// because those are the movements the source sells twice — once plain and once
/// assisted — so one axis has to run through zero in both directions for the
/// pair to be one series. Every other template is `Absolute`, where the number
/// is external load.
///
/// **Asserted because the claim it replaces went unchecked and was false.** The
/// doc used to say `Absolute` meant no unloaded version of the movement existed
/// and offered the single-leg Romanian deadlift as a `Relative` specimen; it has
/// been `Absolute` since the module's first commit, and nothing noticed. A
/// sentence about a hundred-and-forty-entry table needs a test or it is a wish.
#[test]
fn the_relative_axis_is_the_assisted_family_and_nothing_else() {
    let Ok(templates) = corpus::landed_template_ids() else {
        panic!("the corpus fixture loads")
    };

    let mut relative: Vec<(&str, LoadReading)> = Vec::new();
    for template in &templates {
        let Some(mapped) = mapping::lookup(template) else {
            panic!("{template} is in the corpus and so must resolve")
        };
        if mapped.load != LoadReading::Absolute {
            relative.push((template.as_str(), mapped.load));
        }
    }
    relative.sort_unstable_by_key(|(template, _)| *template);

    // Six in the corpus; `Neutral Grip Pull Up` is the seventh and has never
    // been performed, so `the_newly_created_templates_resolve` covers it.
    let expected = [
        ("1B2B1E7C", LoadReading::Relative),        // Pull Up
        ("29083183", LoadReading::Relative),        // Chin Up
        ("2C37EC5E", LoadReading::RelativeNegated), // Pull Up (Assisted)
        ("56808FD2", LoadReading::RelativeNegated), // Pull Up (Band)
        ("6FCD7755", LoadReading::Relative),        // Chest Dip
        ("E9E4089F", LoadReading::RelativeNegated), // Chest Dip (Assisted)
    ];
    assert_eq!(relative, expected, "the relative family the corpus covers");

    for (template, _) in relative {
        let Some(mapped) = mapping::lookup(template) else {
            panic!("{template} resolved a moment ago")
        };
        assert!(
            matches!(
                mapped.exercise,
                Exercise::Reps(
                    RepsExercise::PullUp | RepsExercise::ChinUp | RepsExercise::ChestDip
                )
            ),
            "{template} is on the relative axis but is not a pull-up, chin-up or dip",
        );
    }
}

/// A zero load is a real observation on both axes, and the corpus says how many
/// of each it holds.
///
/// The two readings disagree about what a zero *means* — no external load on an
/// absolute template, no assistance on a negated one — and agree that it is a
/// set that happened. Neither refuses, which is the point: `Kg::NONE` is
/// documented as an observation rather than an absence, and 43 sets of the
/// operator's would be thrown away if it were not.
///
/// **This pins the number the module doc used to get wrong.** It claimed the
/// table was right if and only if seven of the 93 zeros refused. None of them
/// ever has.
#[test]
fn a_zero_load_translates_on_both_axes() {
    let Ok(records) = corpus::records() else {
        panic!("the corpus fixture loads")
    };

    let mut absolute = 0_usize;
    let mut negated = 0_usize;
    let mut relative = 0_usize;

    for record in &records {
        let Ok(envelope) = payload::WorkoutEnvelope::read(record.payload().as_bytes()) else {
            // The `deleted` record carries no workout.
            continue;
        };
        let Some(workout) = envelope.workout else {
            continue;
        };
        for entry in &workout.exercises {
            let Some(mapped) = mapping::lookup(&entry.exercise_template_id) else {
                panic!(
                    "{} is in the corpus and so must resolve",
                    entry.exercise_template_id
                )
            };
            for set in &entry.sets {
                if payload::number(set.weight_kg) != Some("0") {
                    continue;
                }
                match mapped.load {
                    LoadReading::Absolute => absolute += 1,
                    LoadReading::RelativeNegated => negated += 1,
                    LoadReading::Relative => relative += 1,
                }
            }
        }
    }

    assert_eq!(
        absolute, 43,
        "zeros on an absolute template: no external load"
    );
    assert_eq!(negated, 50, "zeros on an assisted template: no assistance");
    assert_eq!(
        relative, 0,
        "a plain relative template records no bare zero"
    );
    assert_eq!(absolute + negated + relative, 93, "zeros in the corpus");
}

/// The four exercises created on 2026-08-20 resolve to themselves.
///
/// None is in the corpus yet, so nothing else covers them: the first session
/// that uses one is the first time these entries are exercised, and a wrong
/// template id would surface as a refusal on real data rather than here.
///
/// **Each load reading is the template's own `type`.** `Neutral Grip Pull Up` is
/// declared `bodyweight_assisted`, so the number recorded is weight taken off
/// and negates — the same treatment every other assisted variant gets, because
/// assistance is a load and not a different movement.
#[test]
fn the_newly_created_templates_resolve() {
    let pairs = [
        (
            "72f032e8-d574-4dab-9bb3-b76377b973f8",
            Exercise::Reps(RepsExercise::NeutralGripPullUp),
            LoadReading::RelativeNegated,
        ),
        (
            "48fdc527-90a4-4713-a766-ced702d9295c",
            Exercise::Reps(RepsExercise::BentOverCableChop),
            LoadReading::Absolute,
        ),
        (
            "19ec9b58-0556-4a00-acbc-628a081d0be7",
            Exercise::Duration(DurationExercise::SquattingGroinStretch),
            LoadReading::Absolute,
        ),
        (
            "e459e508-356d-41be-8fac-301909a91c6c",
            Exercise::Duration(DurationExercise::StandingStraddleFold),
            LoadReading::Absolute,
        ),
    ];

    for (template, exercise, load) in pairs {
        let Some(mapped) = mapping::lookup(template) else {
            panic!("{template} was created in Hevy and is mapped")
        };
        assert_eq!(mapped.exercise, exercise);
        assert_eq!(mapped.load, load);
    }
}

/// Scenario 2. § 7's re-derivation, three ways: twice over the same input,
/// then over the input reversed.
///
/// The reversal is what separates an absorbing retraction from latest-wins. A
/// derivation whose result depends on the order raw is read in is one that has
/// resolved supersession by position.
#[test]
fn re_derivation_is_identical_and_order_does_not_matter() {
    let Ok(fixture) = corpus::derivation() else {
        panic!("the corpus fixture loads")
    };

    let Ok(Ok(first)) = corpus::block_on(fixture.run(false)) else {
        panic!("the first derivation succeeds")
    };
    let Ok(Ok(second)) = corpus::block_on(fixture.run(false)) else {
        panic!("the second derivation succeeds")
    };
    let Ok(Ok(reversed)) = corpus::block_on(fixture.run(true)) else {
        panic!("the reversed derivation succeeds")
    };

    assert_eq!(first.workouts, second.workouts, "workouts re-derive equal");
    assert_eq!(first.refusals, second.refusals, "refusals re-derive equal");

    // Reversed, the sequence differs but the set of workouts does not.
    let by_record = |produced: &corpus::Produced| {
        produced
            .workouts
            .iter()
            .map(|workout| (workout.landed_as(), workout.set_count()))
            .collect::<BTreeMap<_, _>>()
    };
    assert_eq!(
        by_record(&first),
        by_record(&reversed),
        "read order does not change what is derived"
    );
}

/// Scenario 3. Identity comes from the mapping, not the label — and the whole
/// argument for the load model rests on this collapse holding.
#[test]
fn assisted_and_unassisted_forms_are_one_series() {
    let produced = derived!();

    let mut loads: BTreeMap<&str, Vec<i64>> = BTreeMap::new();
    for exercise in produced
        .workouts
        .iter()
        .flat_map(domain::gym::GymWorkout::exercises)
    {
        let PerformedExercise::ForReps { exercise, sets } = exercise else {
            continue;
        };
        let Some(exercise) = exercise.ours() else {
            continue;
        };
        for set in sets.iter() {
            if let Load::Relative(delta) = set.load {
                loads
                    .entry(exercise.as_str())
                    .or_default()
                    .push(delta.as_grams());
            }
        }
    }

    let Some(pull_ups) = loads.get("pull-up") else {
        panic!("the corpus holds pull-ups")
    };
    // 97 plain + 159 assisted + 3 banded, one exercise, one series.
    assert_eq!(
        pull_ups.len(),
        259,
        "pull-up sets across all three templates"
    );
    assert!(
        pull_ups.iter().any(|grams| *grams < 0),
        "assistance is carried as negative load"
    );
    assert!(
        pull_ups.contains(&0),
        "a plain pull-up is a real zero, not an absence"
    );

    let Some(dips) = loads.get("chest-dip") else {
        panic!("the corpus holds chest dips")
    };
    // 84 plain + 277 assisted. The 30 assisted sets recording zero translate
    // too, as plain bodyweight, so the total is the full 361.
    assert_eq!(dips.len(), 361, "chest dip sets across both templates");
}

/// Scenario 6. Absence stays absent. Not zero, not carried forward from a
/// neighbouring set, and not reconstructed from a linked routine (§ 11, § 37).
#[test]
fn absence_is_absence() {
    let produced = derived!();

    let mut with_intensity = 0_usize;
    let mut without_intensity = 0_usize;
    let mut warmups = 0_usize;
    let mut with_rest = 0_usize;

    macro_rules! tally {
        ($sets:expr) => {
            for set in $sets.iter() {
                if set.intensity.is_some() {
                    with_intensity += 1;
                } else {
                    without_intensity += 1;
                }
                if set.kind == SetKind::Warmup {
                    warmups += 1;
                }
                if set.rest_after.is_some() {
                    with_rest += 1;
                }
            }
        };
    }

    for exercise in produced
        .workouts
        .iter()
        .flat_map(domain::gym::GymWorkout::exercises)
    {
        match exercise {
            PerformedExercise::ForReps { sets, .. } => tally!(sets),
            PerformedExercise::ForDuration { sets, .. } => tally!(sets),
            PerformedExercise::ForDistance { sets, .. } => tally!(sets),
        }
    }

    // 2,415 sets in the corpus record an intensity, and all of them reach the
    // normalised layer now: the last one to arrive sits on the zero-rep attempt,
    // which is a failed attempt rather than a refusal (US2). Its recorded RIR is
    // kept as the observation it is — a failure carries no *measure*, which is a
    // different absence from carrying no effort.
    assert_eq!(with_intensity, 2_415, "sets carrying an intensity");
    assert_eq!(with_intensity + without_intensity, 3_779, "sets in total");
    // No positional rule reconstructs these: the corpus opens workouts with
    // heavy bridging singles tagged as warm-ups.
    assert_eq!(warmups, 361, "warm-up sets");
    assert_eq!(
        with_rest, 0,
        "this source records no rest, and none is invented"
    );
}

/// Scenario 7. § II.3's wall clock, across both switchovers.
///
/// That no timestamp lacks a zone is a fact about the type rather than
/// something to test — `StartedAt` has no constructor taking an instant
/// alone. What can fail, and so is what is asserted, is the wall clock.
#[test]
fn the_wall_clock_survives_both_switchovers() {
    let produced = derived!();

    // Two real workouts, one either side of a switchover. Both were trained in
    // the evening, and both must read as the evening — which is the whole of
    // "8pm stays 8pm".
    let summer = corpus::workout_starting(&produced, "6d86320a-a93b-4b93-bc1a-925fb9690c17");
    let winter = corpus::workout_starting(&produced, "a1806fe2-2074-4193-89f0-a8b9e297003d");

    let Some(summer) = summer else {
        panic!("the June workout is in the corpus")
    };
    let Some(winter) = winter else {
        panic!("the December workout is in the corpus")
    };

    // 19:03 UTC in June is 20:03 in London; 20:33 UTC in December is 20:33.
    // An offset stored at write time would have got one of these wrong.
    assert_eq!(summer.started_at().wall_clock().hour(), 20, "June, BST");
    assert_eq!(winter.started_at().wall_clock().hour(), 20, "December, GMT");
    assert_eq!(summer.started_at().wall_clock().offset().seconds(), 3_600);
    assert_eq!(winter.started_at().wall_clock().offset().seconds(), 0);

    for workout in &produced.workouts {
        assert_eq!(
            workout.started_at().zone().id(),
            "Europe/London",
            "every workout carries the declared zone"
        );
    }
}

/// The zone is configuration, and changing it changes how instants read
/// without changing the instants. That is the difference between carrying a
/// zone and carrying an offset, and it is why § II.3 insists on the former.
#[test]
fn a_different_declared_zone_moves_the_wall_clock_and_not_the_instant() {
    let Ok(fixture) = corpus::derivation() else {
        panic!("the corpus fixture loads")
    };
    let Ok(elsewhere) = domain::normalised::OperatorZone::try_from("Australia/Sydney") else {
        panic!("Sydney is an IANA zone")
    };

    let Ok(Ok(london)) = corpus::block_on(fixture.run(false)) else {
        panic!("the London derivation succeeds")
    };
    let Ok(Ok(sydney)) = corpus::block_on(fixture.run_in(elsewhere, false)) else {
        panic!("the Sydney derivation succeeds")
    };

    assert_eq!(london.workouts.len(), sydney.workouts.len());
    let mut moved = 0_usize;
    for (here, there) in london.workouts.iter().zip(&sydney.workouts) {
        assert_eq!(
            here.started_at().instant(),
            there.started_at().instant(),
            "the instant is what the source served, and is untouched"
        );
        if here.started_at().wall_clock().hour() != there.started_at().wall_clock().hour() {
            moved += 1;
        }
    }
    assert_eq!(moved, london.workouts.len(), "every wall clock moves");
}

/// Scenario 10. Every record accounted for, exactly once (FR-005, SC-005).
#[test]
fn every_record_is_accounted_for() {
    let produced = derived!();
    let summary = produced.summary;

    assert_eq!(summary.records_read.as_usize(), 164, "records read");
    // **Entities, where every other number here counts records.** 163 workouts
    // compose 136 sessions, so this is the one figure grouping moves — and
    // `records_composed` is what keeps the reconciliation below about records.
    assert_eq!(summary.workouts_written.as_usize(), 136, "sessions written");
    assert_eq!(
        summary.records_composed.as_usize(),
        163,
        "records composed into them"
    );
    assert_eq!(
        summary.records_superseded.as_usize(),
        0,
        "the corpus serves no workout twice"
    );
    assert_eq!(summary.retractions_read.as_usize(), 1, "retractions served");
    assert_eq!(
        summary.workouts_retracted.as_usize(),
        0,
        "the one retraction names a workout that was never landed"
    );
    assert_eq!(
        summary.records_refused.as_usize(),
        0,
        "records refused whole"
    );
    assert!(summary.reconciles(), "the numbers add up: {summary:?}");
}

/// Every workout in the corpus carries the duration Hevy stated for it.
///
/// **Hevy states one on all 163**, so there is no arm of this the corpus
/// exercises through absence — which is why the sheets are tested for the
/// absence separately (`manual_gym_session`). What this pins is that the field
/// is read at all: it was in the payload from the first landing and went
/// unread until #323, and the figures below are what the landed records say.
#[test]
fn every_workout_carries_the_duration_the_source_stated() {
    let produced = derived!();

    let stated: Vec<_> = produced
        .workouts
        .iter()
        .filter_map(domain::gym::GymWorkout::duration)
        .collect();
    assert_eq!(
        stated.len(),
        produced.workouts.len(),
        "Hevy states an end_time on every workout it serves"
    );

    let total: u64 = stated.iter().map(|ran| ran.as_seconds()).sum();
    assert_eq!(total, 476_129, "the corpus' workouts ran this long in all");

    let shortest = stated.iter().map(|ran| ran.as_seconds()).min();
    let longest = stated.iter().map(|ran| ran.as_seconds()).max();
    assert_eq!(shortest, Some(307), "the shortest workout landed");
    assert_eq!(longest, Some(6_177), "the longest");
}

/// A session's duration covers the gaps between its parts, because they were
/// spent in the gym.
///
/// **Not the sum of the parts**, and the corpus makes the difference visible on
/// all 21 of its multi-part days. 2025-10-10 is the extreme: four Hevy records
/// spanning 3,703 seconds of which only 2,909 are inside a record, so 794
/// seconds were spent between routines. A session reported as 2,909 seconds
/// would be one nobody trained.
#[test]
fn a_sessions_duration_spans_its_parts_and_the_gaps_between_them() {
    let produced = derived!();

    let mut multi = 0;
    for session in &produced.sessions {
        let Some(duration) = session.duration() else {
            panic!("every corpus session states a duration");
        };
        let parts: u64 = session
            .workouts()
            .iter()
            .filter_map(domain::gym::GymWorkout::duration)
            .map(domain::measure::PositiveDuration::as_seconds)
            .sum();
        assert!(
            duration.as_seconds() >= parts,
            "a session is at least as long as its parts: {duration} against {parts}s"
        );
        if session.part_count() > 1 {
            multi += 1;
            assert!(
                duration.as_seconds() > parts,
                "a split session spent time between its routines: {duration} against {parts}s"
            );
        }
    }
    assert_eq!(
        multi, 21,
        "days the operator logged against several routines"
    );

    // The four-part session, by its figures rather than by its date: the only
    // one of the 136 that spans this long with this little inside a record.
    let four = produced
        .sessions
        .iter()
        .filter(|session| session.part_count() == 4)
        .filter_map(domain::gym::PerformedGymSession::duration)
        .map(domain::measure::PositiveDuration::as_seconds)
        .max();
    assert_eq!(four, Some(3_703), "2025-10-10, four routines in one visit");
}

/// **Its version names what it translates** (#606): the whole corpus, grouped
/// into sessions as the store groups it.
#[test]
fn its_version_names_what_it_translates() {
    use application::ports::Translator as _;
    use domain::normalised::StatedZones;
    use infrastructure::hevy::{HevySessionTranslator, group};

    let records = corpus::records().expect("the corpus");
    let zones = StatedZones::throughout(corpus::zone().expect("the zone"));
    let translations: Vec<_> = group(records)
        .iter()
        .map(|account| {
            HevySessionTranslator::default()
                .translate(account, &zones)
                .expect("translated")
        })
        .collect();

    if let Err(unpinned) = support::versions::pinned::<HevySessionTranslator>(&translations) {
        panic!("{unpinned}");
    }
}
