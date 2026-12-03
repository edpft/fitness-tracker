//! The SBS chart, through its public surface.
//!
//! **The chart test is against the workbook, not against the code.** Every
//! prescription below was read off `Squat 2x Int` in the operator's own copy of
//! Stronger By Science's `28 Training Programs`, and is what decision 0024
//! records. If this file and the module disagree, the module is wrong.
//!
//! The second thing worth testing is the mechanism rather than the table: the
//! maximum moves *inside* the cycle, so a percentage day's load depends on what
//! was lifted the week before. `a_cycle_climbs_off_its_own_repetition_maxima`
//! walks a whole four weeks and is the one that would catch a wrong table.

use domain::{
    measure::{Kg, RepCount},
    prescription::{
        CompletedSet, Pace, SbsChart, SbsDay, SbsSession, achieved, advance, maximum_after,
        parameters::Percentage,
        sbs::{InvalidSbs, WEEKS, training_max_share, working_load},
        target::Target,
    },
};

/// 2.5 kg, the workbook's own rounding and the operator's plate grid.
const fn increment() -> Kg {
    Kg::from_grams(2_500)
}

/// SBS's published chart, which is the workbook's (#192: SBS owns it, and it
/// is not authored).
fn chart() -> Option<SbsChart> {
    SbsChart::squat_2x_int().ok()
}

fn reps(count: u32) -> Option<RepCount> {
    RepCount::new(count).ok()
}

/// What a repetition-maximum day recorded, as `(grams, repetitions)`.
///
/// Fallible and unwrapped at the call site, because the test exemptions for
/// `expect` do not reach a free function.
fn sets(recorded: &[(u64, u32)]) -> Option<Vec<CompletedSet>> {
    recorded
        .iter()
        .map(|&(grams, count)| Some(CompletedSet::new(Kg::from_grams(grams), reps(count)?)))
        .collect()
}

/// The whole chart, as the workbook states it.
///
/// `(week, session, description)` where a percentage day is `sets × reps @
/// share` and a repetition-maximum day is `reps, back-off sets, low–high`.
#[test]
fn the_chart_is_what_the_workbook_states() {
    let chart = chart().expect("the shipped chart builds");
    let percentage = |week, session, sets: u32, count: u32, points: i32| {
        let Ok(SbsDay::Percentage(lines)) = chart.day(week, session) else {
            panic!("week {week} should be a percentage day");
        };
        assert_eq!(lines.count(), 1, "week {week} states one line");
        let line = lines.first();
        assert_eq!(line.sets.as_u32(), sets, "week {week} sets");
        assert_eq!(line.reps.as_u32(), count, "week {week} reps");
        assert_eq!(line.share.as_basis_points(), points, "week {week} share");
        assert_eq!(line.pace, Pace::Rested, "week {week} pace");
    };

    percentage(1, SbsSession::First, 5, 5, 8_000);
    percentage(2, SbsSession::First, 4, 3, 8_500);
    percentage(3, SbsSession::First, 3, 1, 9_000);
    // The operator's transposition of the beginner sheet's taper: five points
    // below the intermediate's own week 1, as the beginner's is below its.
    percentage(4, SbsSession::First, 3, 3, 7_500);

    let rep_max = |week, top: u32, sets: u32, low: u32, high: u32| {
        let Ok(SbsDay::RepMax {
            reps: r,
            back_off_sets,
            back_off_reps,
        }) = chart.day(week, SbsSession::Second)
        else {
            panic!("week {week} day 2 should be a repetition maximum");
        };
        assert_eq!(r.as_u32(), top, "week {week} top set");
        assert_eq!(back_off_sets.as_u32(), sets, "week {week} back-off sets");
        assert_eq!(
            back_off_reps.minimum().as_u32(),
            low,
            "week {week} back-off floor",
        );
        assert_eq!(
            back_off_reps.maximum().as_u32(),
            high,
            "week {week} back-off ceiling",
        );
    };

    rep_max(1, 8, 3, 5, 6);
    rep_max(2, 5, 3, 3, 4);
    rep_max(3, 3, 3, 1, 2);

    let Ok(SbsDay::Test { reps: r, .. }) = chart.day(4, SbsSession::Second) else {
        panic!("week 4 day 2 is the test");
    };
    assert_eq!(r.as_u32(), 1, "and it is a single");
}

#[test]
fn the_cycle_runs_four_weeks_and_no_more() {
    let chart = chart().expect("the shipped chart builds");
    assert_eq!(WEEKS, 4);
    assert_eq!(
        chart.day(5, SbsSession::First),
        Err(InvalidSbs::NoSuchWeek { week: 5 }),
    );
    assert_eq!(
        chart.day(0, SbsSession::Second),
        Err(InvalidSbs::NoSuchWeek { week: 0 }),
    );
}

#[test]
fn only_the_second_session_sets_the_maximum() {
    let chart = chart().expect("the shipped chart builds");
    for week in 1..=WEEKS {
        let first = chart
            .day(week, SbsSession::First)
            .expect("the week is in the chart");
        assert_eq!(
            first.sets_the_maximum(),
            None,
            "week {week} day 1 programmes from the maximum, it does not set one",
        );

        let second = chart
            .day(week, SbsSession::Second)
            .expect("the week is in the chart");
        assert!(
            second.sets_the_maximum().is_some(),
            "week {week} day 2 establishes the number week {} programmes from",
            week + 1,
        );
    }
}

#[test]
fn the_sbs_table_is_not_the_domain_s() {
    let share = |count: u32| {
        reps(count)
            .and_then(training_max_share)
            .map(Percentage::as_basis_points)
    };
    assert_eq!(share(8), Some(8_000), "SBS counts an 8RM as 80%");
    assert_eq!(share(5), Some(8_500));
    assert_eq!(share(3), Some(9_000));
    assert_eq!(share(1), Some(10_000), "a single is the whole");

    // The RTS grid in `repmax.rs` says 82.5, 90 and 95 for the same counts.
    // They answer different questions and are kept apart deliberately.
    let rts = |count: u32| {
        reps(count)
            .and_then(domain::prescription::repmax::rep_max)
            .map(Percentage::as_basis_points)
    };
    assert_eq!(rts(8), Some(8_250));
    assert_eq!(rts(5), Some(9_000));
    assert_eq!(rts(3), Some(9_500));

    assert_eq!(
        share(4),
        None,
        "the published table names three counts and this does not extrapolate",
    );
}

#[test]
fn a_repetition_maximum_advances_the_training_maximum() {
    // A 100 kg triple. SBS counts it as 90% of next week's maximum.
    let achieved = Kg::from_grams(100_000);
    let three = reps(3).expect("three is a count");
    let advanced = advance(achieved, three, increment()).expect("the table names a triple");
    assert_eq!(
        advanced.as_grams(),
        112_500,
        "100 / 0.90 is 111.11, and the grid above it is 112.5",
    );
}

/// **A cycle that goes exactly to plan leaves the maximum where it was.**
///
/// The property the opposite roundings exist for. Flooring both ends ran a
/// perfect cycle from 92.5kg to 85kg, and three of them to 70kg, because the
/// maximum makes a round trip through the plate grid every repetition-maximum
/// day and rounding down at both ends loses at both ends.
#[test]
fn meeting_every_target_holds_the_maximum() {
    let step = increment();
    let mut maximum = Kg::from_grams(92_500);
    for _ in 0..3 {
        for count in [8_u32, 5, 3] {
            let count = reps(count).expect("the table names this count");
            let share = training_max_share(count).expect("the table names this count");
            // Exactly what the day prescribes, and no more.
            let prescribed = working_load(maximum, share, step).expect("the load computes");
            maximum = advance(prescribed, count, step).expect("the table names this count");
        }
    }
    assert_eq!(
        maximum.as_grams(),
        92_500,
        "three cycles of meeting every target should leave the maximum untouched",
    );
}

/// Beating a target still raises it, and missing one still lowers it.
///
/// Holding on an exact hit is worth nothing if it holds on a miss too — that was
/// the flaw in clamping the maximum at its previous value instead.
#[test]
fn the_maximum_still_moves_with_the_performance() {
    let step = increment();
    let maximum = Kg::from_grams(92_500);
    let eight = reps(8).expect("eight is a count");
    let share = training_max_share(eight).expect("the table names eight");
    let prescribed = working_load(maximum, share, step).expect("the load computes");

    let beaten = advance(Kg::from_grams(prescribed.as_grams() + 2_500), eight, step)
        .expect("the table names eight");
    let missed = advance(Kg::from_grams(prescribed.as_grams() - 2_500), eight, step)
        .expect("the table names eight");
    assert!(
        beaten.as_grams() > maximum.as_grams(),
        "a target beaten raises the maximum",
    );
    assert!(
        missed.as_grams() < maximum.as_grams(),
        "a target missed lowers it",
    );
}

#[test]
fn a_load_is_floored_and_never_rounded_up() {
    // 80% of 111 kg is 88.8, which is not on the grid. Flooring gives 87.5;
    // rounding to nearest would give 90 and prescribe a load never demonstrated.
    let maximum = Kg::from_grams(111_000);
    let share = Percentage::from_basis_points(8_000).expect("80% is a percentage");
    let load = working_load(maximum, share, increment()).expect("the load computes");
    assert_eq!(load.as_grams(), 87_500);
    assert!(
        load.as_grams() < 88_800,
        "flooring never prescribes above the true share",
    );
}

#[test]
fn a_count_the_table_does_not_name_advances_nothing() {
    let four = reps(4).expect("four is a count");
    assert_eq!(
        advance(Kg::from_grams(100_000), four, increment()),
        None,
        "a fourth row would be ours rather than SBS's",
    );
}

/// A whole cycle, with the maximum moving off each repetition-maximum day.
///
/// **This is the test that would catch a wrong table**, because every load after
/// week 1 depends on one. The rep maxima below are invented for the walk — they
/// are not the operator's numbers and nothing is fitted to them.
#[test]
fn a_cycle_climbs_off_its_own_repetition_maxima() {
    let chart = chart().expect("the shipped chart builds");
    let step = increment();
    let load_on = |week: u32, maximum: Kg| -> Kg {
        let Some(share) = chart
            .day(week, SbsSession::First)
            .ok()
            .and_then(|day| day.heaviest())
        else {
            panic!("week {week} day 1 is a percentage day");
        };
        working_load(maximum, share, step).expect("the load computes")
    };

    // Opening maximum, from the standalone week-4 test that runs first.
    let mut maximum = Kg::from_grams(100_000);

    // Week 1: 5×5 at 80% of 100 is 80.
    assert_eq!(load_on(1, maximum).as_grams(), 80_000);
    // He gets 82.5 for eight. SBS counts that as 80% of the new maximum.
    maximum = advance(
        Kg::from_grams(82_500),
        reps(8).expect("eight is a count"),
        step,
    )
    .expect("an 8RM advances");
    assert_eq!(
        maximum.as_grams(),
        105_000,
        "82.5 / 0.80 is 103.125 → 105.0"
    );

    // Week 2: 4×3 at 85% of 105 is 89.25 → 87.5.
    assert_eq!(load_on(2, maximum).as_grams(), 87_500);
    maximum = advance(
        Kg::from_grams(90_000),
        reps(5).expect("five is a count"),
        step,
    )
    .expect("a 5RM advances");
    assert_eq!(maximum.as_grams(), 107_500, "90 / 0.85 is 105.88 → 107.5");

    // Week 3: 3×1 at 90% of 107.5 is 96.75 → 95.0.
    assert_eq!(load_on(3, maximum).as_grams(), 95_000);
    maximum = advance(
        Kg::from_grams(97_500),
        reps(3).expect("three is a count"),
        step,
    )
    .expect("a 3RM advances");
    assert_eq!(maximum.as_grams(), 110_000, "97.5 / 0.90 is 108.3 → 110.0");

    // Week 4 day 1: 3×3 at 75% of 110 is 82.5.
    let taper = load_on(4, maximum);
    assert_eq!(taper.as_grams(), 82_500);

    // **The taper is a taper in percentage and not in kilograms.** Week 1 opened
    // at 80 kg from 80% of 100; week 4 asks 82.5 kg from 75% of 110. Five points
    // lighter as a share, and heavier on the bar, because the maximum moved ten
    // kilos underneath it. The operator was told this and confirmed it
    // (decision 0024).
    assert!(
        taper.as_grams() >= load_on(1, Kg::from_grams(100_000)).as_grams(),
        "a taper in percentage is not a taper in kilograms",
    );
}

#[test]
fn a_back_off_range_is_a_range() {
    let chart = chart().expect("the shipped chart builds");
    let Ok(SbsDay::RepMax { back_off_reps, .. }) = chart.day(1, SbsSession::Second) else {
        panic!("week 1 day 2 is a repetition maximum");
    };
    assert!(
        matches!(back_off_reps, Target::Range { .. }),
        "5–6 is a range rather than an exact count",
    );
}

/// The whole progression, as the prescriber drives it: an opening maximum and
/// what was lifted on each repetition-maximum day.
///
/// **This is the mechanism, and it is the ordinary case.** A linear ladder reads
/// the record too; what differs is what it asks. A ladder asks whether the top
/// set was completed, and this asks what it weighed.
#[test]
fn the_maximum_is_what_the_performed_rep_max_days_make_it() {
    let chart = chart().expect("the shipped chart builds");
    let step = increment();
    let opening = Kg::from_grams(100_000);

    // Nothing performed yet — week 1 programmes from the opening, unchanged.
    assert_eq!(
        maximum_after(&chart, opening, &[], step).as_grams(),
        100_000,
        "an untrained cycle stands where it was authored",
    );

    // Week 1's eight-rep day made 82.5. 82.5 / 0.80 is 103.125 → 105.0.
    let week_one = sets(&[(82_500, 8)]).expect("the sets build");
    assert_eq!(
        maximum_after(&chart, opening, &[(1, week_one.clone())], step).as_grams(),
        105_000,
    );

    // And week 2's five-rep day made 90. Applied in order, on top of the first.
    let week_two = sets(&[(90_000, 5)]).expect("the sets build");
    assert_eq!(
        maximum_after(&chart, opening, &[(1, week_one), (2, week_two)], step).as_grams(),
        107_500,
        "90 / 0.85 is 105.88 → 107.5, from the maximum week 1 left behind",
    );
}

#[test]
fn a_week_nobody_trained_leaves_the_maximum_where_it_was() {
    let chart = chart().expect("the shipped chart builds");
    let step = increment();
    let opening = Kg::from_grams(100_000);

    // Week 1 skipped, week 2 trained. The week 2 result still advances, off the
    // opening rather than off a week that never happened.
    let week_two = sets(&[(90_000, 5)]).expect("the sets build");
    let skipped = maximum_after(&chart, opening, &[(2, week_two)], step);
    assert_eq!(skipped.as_grams(), 107_500);
}

#[test]
fn a_week_the_chart_does_not_name_advances_nothing() {
    let chart = chart().expect("the shipped chart builds");
    let step = increment();
    let opening = Kg::from_grams(100_000);
    let anything = sets(&[(90_000, 8)]).expect("the sets build");
    assert_eq!(
        maximum_after(&chart, opening, &[(9, anything)], step).as_grams(),
        100_000,
        "the chart runs four weeks, and a fifth is not one of them",
    );
}

/// Week 1's percentage day against the maximum a performed week 1 produces.
///
/// Ties the two halves together: the chart states 85% for week 2, and what that
/// is 85% *of* is what week 1's rep-max day made.
#[test]
fn week_two_is_a_share_of_what_week_one_produced() {
    let chart = chart().expect("the shipped chart builds");
    let step = increment();
    let maximum = maximum_after(
        &chart,
        Kg::from_grams(100_000),
        &[(1, sets(&[(82_500, 8)]).expect("the sets build"))],
        step,
    );

    let Some(share) = chart
        .day(2, SbsSession::First)
        .ok()
        .and_then(|day| day.heaviest())
    else {
        panic!("week 2 day 1 is a percentage day");
    };
    let load = working_load(maximum, share, step).expect("the load computes");

    assert_eq!(
        load.as_grams(),
        87_500,
        "85% of 105 is 89.25, floored to the grid at 87.5",
    );
}

/// The operator's own 8RM day, 2 October 2026 (#360).
///
/// He worked up, got eight at 75, went to 77.5 and got five, then took the
/// back-offs at 75. Reading the heaviest set alone called 77.5 his 8RM and put
/// the training maximum at 97.5 — so the Monday after was prescribed 82.5
/// instead of 80, and every week of the cycle after that would have been a
/// share of a number he had not lifted.
#[test]
fn the_rep_max_is_the_heaviest_set_that_reached_the_count() {
    let chart = chart().expect("the shipped chart builds");
    let performed = sets(&[
        (72_500, 8),
        (75_000, 8),
        (77_500, 5),
        (75_000, 6),
        (75_000, 5),
        (75_000, 5),
    ])
    .expect("the sets build");

    assert_eq!(
        achieved(&chart, 1, &performed).map(Kg::as_grams),
        Some(75_000),
        "the 8RM is the heaviest set taken for eight, not the heaviest set",
    );

    assert_eq!(
        maximum_after(
            &chart,
            Kg::from_grams(92_500),
            &[(1, performed)],
            increment()
        )
        .as_grams(),
        95_000,
        "75 / 0.80 is 93.75, raised to the grid at 95",
    );
}

/// Beating the count is evidence, and the floor it gives is honest.
#[test]
fn a_set_past_the_count_still_measures_the_maximum() {
    let chart = chart().expect("the shipped chart builds");
    let performed = sets(&[(75_000, 9), (77_500, 5)]).expect("the sets build");
    assert_eq!(
        achieved(&chart, 1, &performed).map(Kg::as_grams),
        Some(75_000),
        "nine at 75 proves the 8RM is at least 75",
    );
}

/// A day that never reached the count leaves the maximum alone.
///
/// Seven at 75 does say the 8RM is under 75, and no row of SBS's table says by
/// how much — so the chart declines rather than inventing a discount.
#[test]
fn a_day_short_of_the_count_advances_nothing() {
    let chart = chart().expect("the shipped chart builds");
    let performed = sets(&[(72_500, 7), (75_000, 7)]).expect("the sets build");
    assert_eq!(achieved(&chart, 1, &performed), None);
    assert_eq!(
        maximum_after(
            &chart,
            Kg::from_grams(92_500),
            &[(1, performed)],
            increment()
        )
        .as_grams(),
        92_500,
    );
}

/// A failed attempt no longer silences the set below it.
///
/// Week 4 is the test. Completing 95 and failing 97.5 is a test that found the
/// ceiling, and the maximum it leaves is 95 — the old reading took the heaviest
/// set of any outcome and then skipped the whole day because it had failed.
#[test]
fn a_failure_above_a_completed_set_does_not_lose_the_day() {
    let chart = chart().expect("the shipped chart builds");
    // A failure is not representable: only what went up is handed over.
    let performed = sets(&[(90_000, 1), (95_000, 1)]).expect("the sets build");
    assert_eq!(
        achieved(&chart, 4, &performed).map(Kg::as_grams),
        Some(95_000)
    );
    assert_eq!(
        maximum_after(
            &chart,
            Kg::from_grams(92_500),
            &[(4, performed)],
            increment()
        )
        .as_grams(),
        95_000,
        "a one-rep maximum is its own training maximum",
    );
}

/// Back-off sets are at the maximum's load and under its count, so they neither
/// raise nor lower it.
#[test]
fn back_offs_do_not_set_the_maximum() {
    let chart = chart().expect("the shipped chart builds");
    // Week 2 is a 5RM with back-offs of three to four.
    let performed = sets(&[(85_000, 5), (85_000, 4), (85_000, 3)]).expect("the sets build");
    assert_eq!(
        achieved(&chart, 2, &performed).map(Kg::as_grams),
        Some(85_000)
    );
}

/// A week whose second session measures nothing has no maximum to give.
#[test]
fn only_a_rep_max_day_is_read() {
    let chart = chart().expect("the shipped chart builds");
    let performed = sets(&[(80_000, 5)]).expect("the sets build");
    assert_eq!(
        achieved(&chart, 9, &performed),
        None,
        "the chart runs four weeks, and a ninth is not one of them",
    );
}

/// **The recovery session is the easiest day, which is the one before the
/// test** (#336): week 4's first, `3×3 @ 75%`.
#[test]
fn the_recovery_session_is_the_taper_before_the_test() {
    let chart = chart().expect("the published chart builds");
    let taper = chart
        .day(WEEKS, SbsSession::First)
        .expect("week 4 has a first session");
    assert_eq!(chart.recovery(), Some(taper));
    assert_eq!(
        chart.recovery().map(|day| day.to_string()).as_deref(),
        Some("3×3 @ 75%")
    );
}

/// **DL 1x Int, line by line against the workbook's `DL 1x Int` tab** (#964):
/// one session a week, the shares all of the maximum it opened on, and the
/// last line of each of the first three weeks on the minute.
#[test]
fn dl_1x_int_is_what_the_workbook_states() {
    let chart = SbsChart::dl_1x_int().expect("the shipped chart builds");
    let weeks: Vec<(u32, SbsSession, String)> = chart
        .days()
        .map(|(week, session, day)| (week, session, day.to_string()))
        .collect();
    assert_eq!(
        weeks,
        [
            (1, SbsSession::First, "4×5 @ 80%, 6×3 @ 60% EMOM".to_owned()),
            (
                2,
                SbsSession::First,
                "2×1 @ 90%, 3×3 @ 85%, 6×3 @ 65% EMOM".to_owned()
            ),
            (3, SbsSession::First, "6×3 @ 70% EMOM".to_owned()),
            (4, SbsSession::First, "a test at 1".to_owned()),
        ]
    );
    assert_eq!(chart.sessions(), 1);
}

/// **Nothing in DL 1x Int moves the maximum**: it has no repetition-maximum
/// day, so a cycle's record leaves it where it opened.
#[test]
fn dl_1x_int_programmes_every_week_off_its_opening_maximum() {
    let chart = SbsChart::dl_1x_int().expect("the shipped chart builds");
    let opening = Kg::from_grams(180_000);
    let maximum = maximum_after(
        &chart,
        opening,
        &[
            (1, sets(&[(150_000, 5)]).expect("the sets build")),
            (2, sets(&[(165_000, 1)]).expect("the sets build")),
        ],
        increment(),
    );
    assert_eq!(maximum, opening);
}

/// **Its recovery session is week 3's**, the day whose heaviest share is
/// smallest (#336).
#[test]
fn dl_1x_int_recovers_on_week_three() {
    let chart = SbsChart::dl_1x_int().expect("the shipped chart builds");
    assert_eq!(
        chart.recovery().map(|day| day.to_string()).as_deref(),
        Some("6×3 @ 70% EMOM")
    );
}

/// **Squat 1x Int, line by line against the workbook's `Squat 1x Int` tab**
/// (#972): one session a week, three AMRAP days and the test, with the 3×10
/// after it.
#[test]
fn squat_1x_int_is_what_the_workbook_states() {
    let chart = SbsChart::squat_1x_int().expect("the shipped chart builds");
    let weeks: Vec<(u32, SbsSession, String)> = chart
        .days()
        .map(|(week, session, day)| (week, session, day.to_string()))
        .collect();
    assert_eq!(
        weeks,
        [
            (
                1,
                SbsSession::First,
                "AMRAP @ 75% (shoot for 10+), then 5×(AMRAP − 2)".to_owned()
            ),
            (
                2,
                SbsSession::First,
                "AMRAP @ 85%, then 5×(AMRAP − 2)".to_owned()
            ),
            (
                3,
                SbsSession::First,
                "AMRAP @ 80% (shoot for 8+), then 5×(AMRAP − 2)".to_owned()
            ),
            (
                4,
                SbsSession::First,
                "a test at 1, then 3×10 @ 70%".to_owned()
            ),
        ]
    );
    assert_eq!(chart.sessions(), 1);
}

/// **Week 2's AMRAP moves the maximum, and nothing else before the test
/// does**: 5 or fewer holds it, 6–7 adds 2.5kg (SBS's 5lb), 8 or more 5kg
/// (their 10lb). Off 200kg, week 2's AMRAP is at 170kg.
#[test]
fn squat_1x_int_moves_its_maximum_on_week_two_s_amrap() {
    let chart = SbsChart::squat_1x_int().expect("the shipped chart builds");
    let opening = Kg::from_grams(200_000);
    let after = |reached: u32| {
        maximum_after(
            &chart,
            opening,
            &[
                // Week 1's AMRAP, however good, moves nothing.
                (
                    1,
                    sets(&[(150_000, 14), (150_000, 12)]).expect("the sets build"),
                ),
                (
                    2,
                    sets(&[(170_000, reached), (170_000, 4)]).expect("the sets build"),
                ),
            ],
            increment(),
        )
        .as_grams()
    };
    assert_eq!(
        [1, 5, 6, 7, 8, 12].map(after),
        [200_000, 200_000, 202_500, 202_500, 205_000, 205_000]
    );
}

/// **A set below the AMRAP's load is not the AMRAP**: a week 2 recorded only
/// lighter than the 170kg it asked for leaves the maximum where it was.
#[test]
fn squat_1x_int_holds_its_maximum_on_an_amrap_below_the_load() {
    let chart = SbsChart::squat_1x_int().expect("the shipped chart builds");
    let opening = Kg::from_grams(200_000);
    let maximum = maximum_after(
        &chart,
        opening,
        &[(2, sets(&[(160_000, 10)]).expect("the sets build"))],
        increment(),
    );
    assert_eq!(maximum, opening);
}

/// **Its recovery session is the 3×10 @ 70% after the test** (#336): every
/// other day is taken to a maximum. The operator, 2026-12-02: *"recovery is
/// the 3×10 @ 70%"*.
#[test]
fn squat_1x_int_recovers_on_the_lines_after_its_test() {
    let chart = SbsChart::squat_1x_int().expect("the shipped chart builds");
    assert_eq!(
        chart.recovery().map(|day| day.to_string()).as_deref(),
        Some("3×10 @ 70%")
    );
}
