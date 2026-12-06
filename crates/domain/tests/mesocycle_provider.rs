//! What a programme gives a plan, as a provider of mesocycles (#794).
//!
//! **The two standalone weeks are the programme's to choose**, and these pin
//! the choices: a test week holds the test, and a recovery week holds none.

use std::collections::BTreeMap;

use domain::{
    cycling::{
        CyclingProgramme, CyclingSession, Interval, PublishedCell, PublishedProgramme, Ride,
        RideVenue, ZoneProfile, zone::PowerZone,
    },
    measure::PositiveDuration,
    prescription::{PublishedSbs, SbsChart, SbsDay, SbsProgramme, SbsSession},
    provider::{ExternalProgramme, MesocycleProvider as _, ProgrammeName, Provider},
    sequence::NonEmpty,
};

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;

fn programme(publisher: &str, name: &str) -> Fallible<ExternalProgramme> {
    Ok(ExternalProgramme::new(
        Provider::try_from(publisher.to_owned())?,
        ProgrammeName::try_from(name.to_owned())?,
    ))
}

/// A cell riding `seconds` of zone three, or measuring FTP for twenty minutes.
fn cell(seconds: u64, called: &str, measures_ftp: bool) -> Fallible<(ZoneProfile, PublishedCell)> {
    let ride = if measures_ftp {
        Ride::Effort(PositiveDuration::from_seconds(1200)?)
    } else {
        Ride::Intervals(NonEmpty::new(vec![Interval::new(
            PowerZone::Three,
            PositiveDuration::from_seconds(seconds)?,
        )])?)
    };
    let profile = ZoneProfile::of([&ride]);
    let session = CyclingSession::new(PositiveDuration::from_seconds(600)?, ride, None);
    let venue = RideVenue::new("0bc8a790d8ca49cc8355cc7411842ca9", called)?;
    Ok((
        profile,
        PublishedCell {
            ride: Ok((session, NonEmpty::of(venue, Vec::new()))),
            measures_ftp,
        },
    ))
}

/// A programme of three sessions a week, `weeks` long: each week's three
/// rides of zone three at its length, the third measuring FTP in `tests`.
fn cycling(
    name: &str,
    weeks: &[[u64; 3]],
    tests: Option<u32>,
    ftp_test: bool,
) -> Fallible<CyclingProgramme> {
    let mut grid = Vec::new();
    let mut cells = BTreeMap::new();
    for (microcycle, week) in (1_u32..).zip(weeks) {
        for (session, seconds) in (1_u32..).zip(week) {
            let measures = tests == Some(microcycle) && session == 3;
            let called = format!("µ{microcycle} session {session}");
            let (profile, one) = cell(*seconds, &called, measures)?;
            grid.push(((microcycle, session), profile));
            cells.insert((microcycle, session), one);
        }
    }
    Ok(CyclingProgramme {
        from: programme("Peloton", name)?,
        grid: PublishedProgramme::new(grid),
        cells,
        ftp_test: if ftp_test {
            Some(cell(0, "20 min FTP Test Ride", true)?.1)
        } else {
            None
        },
    })
}

/// Four rising weeks and a deload whose third session is the FTP test, as
/// Build publishes it.
fn build_like() -> Fallible<CyclingProgramme> {
    cycling(
        "Build Your Power Zones",
        &[
            [3000, 3000, 3600],
            [3300, 3300, 3900],
            [3600, 3600, 4200],
            [3900, 3900, 4500],
            [2700, 2400, 0],
        ],
        Some(5),
        true,
    )
}

/// Two mesocycles of three rising weeks and a deload, and no FTP test, as
/// Base publishes it.
fn base_like() -> Fallible<CyclingProgramme> {
    cycling(
        "Boost Your Base",
        &[
            [3000, 3600, 4200],
            [3300, 3900, 4500],
            [3600, 4200, 4800],
            [1800, 2700, 3000],
            [3300, 3900, 4500],
            [3600, 4200, 4800],
            [3900, 4500, 5100],
            [1800, 2700, 3000],
        ],
        None,
        true,
    )
}

fn called(week: &[PublishedCell]) -> Vec<String> {
    week.iter()
        .filter_map(|cell| cell.ride.as_ref().ok())
        .map(|(_, venues)| venues.first().called().to_owned())
        .collect()
}

/// **Build's test week is its fifth**, the test taken and the week filled up
/// around it: the first Endurance ride and the test, in published order.
#[test]
fn a_programme_holding_a_test_gives_the_week_it_is_in() {
    let build = build_like().expect("the fixture programme is valid");
    let week = build.test_week(2).expect("Build gives a test week");
    assert_eq!(called(&week), ["µ5 session 1", "µ5 session 3"]);
    assert!(
        week.iter().any(|cell| cell.measures_ftp),
        "it holds the test"
    );
}

/// **Base places no test, so its test week is its first deload with the shorter
/// ride replaced by the publisher's FTP test** (operator, 2026-12-01).
#[test]
fn a_programme_holding_no_test_gives_its_deload_with_the_test_in_it() {
    let base = base_like().expect("the fixture programme is valid");
    let week = base.test_week(2).expect("Base gives a test week");
    assert_eq!(called(&week), ["20 min FTP Test Ride", "µ4 session 2"]);
}

/// **No test of its own and no publisher's test is no test week**, rather than
/// a week of ordinary riding wearing the name.
#[test]
fn nothing_to_test_with_is_no_test_week() {
    let base = cycling(
        "Boost Your Base",
        &[[3000, 3600, 4200], [3300, 3900, 4500], [1800, 2700, 3000]],
        None,
        false,
    )
    .expect("the fixture programme is valid");
    assert_eq!(base.test_week(2), None);
}

/// **A recovery week tests nothing** (#336): Build's is its fifth week without
/// the test.
#[test]
fn a_recovery_week_drops_the_test() {
    let build = build_like().expect("the fixture programme is valid");
    let week = build.recovery_week(2).expect("Build gives a recovery week");
    assert_eq!(called(&week), ["µ5 session 1", "µ5 session 2"]);
    assert!(!week.iter().any(|cell| cell.measures_ftp));
}

fn squat() -> Fallible<SbsProgramme> {
    Ok(SbsProgramme::new(
        programme("Stronger By Science", "Squat 2x Int")?,
        SbsChart::squat_2x_int()?,
    ))
}

/// **Squat 2x Int's test week is its taper and one-repetition maximum**, read
/// off the chart rather than named as week 4.
#[test]
fn squat_two_times_int_tests_in_its_taper_week() {
    let week = squat()
        .expect("the fixture programme is valid")
        .test_week(2)
        .expect("Squat 2x Int gives a test week");
    assert!(
        matches!(week.day(SbsSession::Second), Some(SbsDay::Test { .. })),
        "{week:?}"
    );
    assert!(
        matches!(week.day(SbsSession::First), Some(SbsDay::Percentage(_))),
        "{week:?}"
    );
}

/// **Its recovery week is its easiest day, twice** (#336).
#[test]
fn squat_two_times_int_recovers_on_its_easiest_day() {
    let squat = squat().expect("the fixture programme is valid");
    let week = squat
        .recovery_week(2)
        .expect("Squat 2x Int gives a recovery week");
    assert_eq!(
        week.day(SbsSession::First).cloned(),
        squat.chart().recovery()
    );
    assert_eq!(week.day(SbsSession::First), week.day(SbsSession::Second));
}

/// **A recorded programme finds its own chart** (#964): *DL 1x Int* by SBS's
/// name for it, and its test week is its one-repetition maximum alone.
#[test]
fn dl_one_times_int_is_found_by_its_name_and_tests_in_week_four() {
    let dl =
        SbsProgramme::of(programme("Stronger By Science", "DL 1x Int").expect("the name is valid"))
            .expect("this build holds DL 1x Int");
    assert_eq!(
        dl.chart(),
        &SbsChart::dl_1x_int().expect("the chart builds")
    );
    let week = dl.test_week(1).expect("DL 1x Int gives a test week");
    assert_eq!(week.sessions(), 1);
    assert!(matches!(
        week.day(SbsSession::First),
        Some(SbsDay::Test { .. })
    ));
    assert!(dl.test_week(2).is_none(), "one session a week, not two");
}

/// **Squat 1x Int is found by its name** (#972), tests in week 4 with its
/// 3×10 after the test, and recovers on that 3×10 alone.
#[test]
fn squat_one_times_int_tests_in_week_four_and_recovers_on_its_three_by_ten() {
    let squat = SbsProgramme::of(
        programme("Stronger By Science", "Squat 1x Int").expect("the name is valid"),
    )
    .expect("this build holds Squat 1x Int");
    let week = squat.test_week(1).expect("Squat 1x Int gives a test week");
    assert_eq!(
        week.day(SbsSession::First)
            .map(ToString::to_string)
            .as_deref(),
        Some("a test at 1, then 3×10 @ 70%")
    );
    let recovery = squat
        .recovery_week(1)
        .expect("Squat 1x Int gives a recovery week");
    assert_eq!(
        recovery
            .day(SbsSession::First)
            .map(ToString::to_string)
            .as_deref(),
        Some("3×10 @ 70%")
    );
}

/// **A programme this build does not hold is refused by name**, rather than
/// prescribed off another programme's chart.
#[test]
fn an_sbs_programme_this_build_does_not_hold_is_refused() {
    let unheld = programme("Stronger By Science", "DL 2x Int").expect("the name is valid");
    assert!(PublishedSbs::which(&unheld).is_none());
    assert!(SbsProgramme::of(unheld).is_err());
}

/// **A mesocycle is one cycle of the chart ending on its test**, cut from the
/// front when it is shorter (#732), and nothing longer than the chart.
#[test]
fn squat_two_times_int_gives_a_cycle_ending_on_its_test() {
    let squat = squat().expect("the fixture programme is valid");
    let weeks = |count: usize| -> Vec<Vec<u32>> {
        squat
            .mesocycles(count, 2)
            .iter()
            .map(|from| from.microcycles().collect())
            .collect()
    };
    assert_eq!(weeks(4), [vec![1, 2, 3, 4]]);
    assert_eq!(weeks(3), [vec![2, 3, 4]]);
    assert!(weeks(5).is_empty());
    assert!(weeks(0).is_empty());
}

/// Two mesocycles of three rising weeks and a deload, the second ending in
/// the FTP test, as Peak publishes it.
fn peak_like() -> Fallible<CyclingProgramme> {
    cycling(
        "Peak Your Power Zones",
        &[
            [3000, 3600, 4200],
            [3300, 3900, 4500],
            [3600, 4200, 4800],
            [1800, 2700, 3000],
            [3300, 3900, 4500],
            [3600, 4200, 4800],
            [3900, 4500, 5100],
            [1800, 2700, 0],
        ],
        Some(8),
        true,
    )
}

/// How many times each of weeks one to eight is ridden.
fn runs(ridden: &[u32]) -> Vec<usize> {
    (1..=8)
        .map(|week| ridden.iter().filter(|one| **one == week).count())
        .collect()
}

/// **A programme asked for its own length is the programme** (#970): the
/// fewest changes that fit are none.
#[test]
fn eight_weeks_of_eight_are_the_programme() {
    let base = base_like().expect("the fixture programme is valid");
    let answer = base.selection(8, 2).expect("Base gives eight weeks");
    assert_eq!(
        answer.microcycles().collect::<Vec<_>>(),
        (1..=8).collect::<Vec<_>>()
    );
}

/// **More weeks than a programme publishes double some of them** (#970): nine
/// of Base's eight ride every week, one of them twice, in the written order.
#[test]
fn nine_weeks_of_eight_double_one_week_in_order() {
    let base = base_like().expect("the fixture programme is valid");
    let answer = base.selection(9, 2).expect("Base gives nine weeks");
    let ridden: Vec<u32> = answer.microcycles().collect();

    assert!(
        ridden.windows(2).all(|pair| pair[0] <= pair[1]),
        "in published order: {ridden:?}"
    );
    let mut counted = runs(&ridden);
    counted.sort_unstable();
    assert_eq!(
        counted,
        [1, 1, 1, 1, 1, 1, 1, 2],
        "one week doubled: {ridden:?}"
    );
}

/// **Each mesocycle changes once before any changes twice** (operator,
/// 2026-12-06): ten weeks of eight double a week of each half, and twelve two
/// of each.
#[test]
fn extra_weeks_are_spread_across_mesocycles() {
    let base = base_like().expect("the fixture programme is valid");
    for (weeks, each) in [(10, 1), (12, 2)] {
        let answer = base.selection(weeks, 2).expect("Base gives the weeks");
        let counted = runs(&answer.microcycles().collect::<Vec<_>>());
        let (first, second) = counted.split_at(4);
        let doubled = |half: &[usize]| half.iter().filter(|times| **times == 2).count();
        assert_eq!(
            (doubled(first), doubled(second)),
            (each, each),
            "{weeks} weeks: {counted:?}"
        );
    }
}

/// **A week holding the FTP test is ridden once, with the test** (#970), so a
/// programme ending in its test still ends in it, and tests once.
#[test]
fn a_test_week_is_neither_dropped_nor_doubled() {
    let peak = peak_like().expect("the fixture programme is valid");
    for weeks in [6, 7, 9, 10, 12] {
        let answer = peak.selection(weeks, 2).expect("Peak gives the weeks");
        let tested: Vec<u32> = answer
            .weeks
            .iter()
            .filter(|week| peak.measures(week.microcycle, &week.sessions))
            .map(|week| week.microcycle)
            .collect();
        assert_eq!(tested, [8], "{weeks} weeks test once, in week eight");
        assert_eq!(
            answer.microcycles().last(),
            Some(8),
            "{weeks} weeks end in it"
        );
    }
    assert!(peak.selection(16, 2).is_none(), "week eight cannot double");
}

/// **A programme cannot be stretched past every week doubled.**
#[test]
fn no_more_weeks_than_every_week_doubled() {
    let base = base_like().expect("the fixture programme is valid");
    assert!(base.selection(16, 2).is_some(), "every week twice");
    assert!(base.selection(17, 2).is_none());
}
