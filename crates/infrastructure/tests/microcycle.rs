//! Issue #185's acceptance, against a real store.
//!
//! The week is the operator's own, 14 to 20 September 2026: Monday and Friday
//! evenings the gym's, Wednesday evening and Sunday morning cycling's, and a
//! holiday covering the Monday. Friday's gym session was delivered to Hevy;
//! the Wednesday ride was ridden.
//!
//! At the adapter's ring because what is under test is the join: the diary,
//! the plan, two delivery tables and two performed logs, read together into
//! one state per session. The rule itself is pinned in `domain`'s
//! `session_state`.
//!
//! **The performed logs are test adapters and the rest are real.** What a Hevy
//! session or a Peloton ride *is* has its own suites; here the question is only
//! which slot a date answers for.

use crate::support;
use domain::planner::Arrangement as _;

use application::{
    CyclingDeliveryStore as _, CyclingMesocycleStore, DestinationName, DiaryAuthor as _,
    DiaryStore as _, MesocycleStore, PerformedSessionLog, PlanAuthor as _, PlanStore as _,
    PrescribedWorkoutStore as _, PrescriptionDeliveryStore as _, RiddenSession, RiddenSessionLog,
    StoreError,
    microcycle::{Microcycle, MicrocyclePorts},
    prescribe::Authoring,
    reschedule::Rescheduled,
};
use domain::{
    canonical::Occurred,
    cycling::{
        CyclingMesocycle, CyclingMicrocycle, CyclingProvenance, CyclingSession, DeliveredRide,
        Interval, PlannedRide, PowerZone, Ride, RideVenue, SessionPosition,
    },
    measure::PositiveDuration,
    normalised::{OperatorZone, StartedAt},
    plan::{Mesocycles, Plan, PlanName},
    planner::{Completed, MicrocycleState, Rerun, SessionState},
    planner::{Discipline, Relative, SessionRole},
    prescription::{WeekIndex, WeekKind},
    provider::ProgrammeName,
    schedule::{AbsenceKind, DayPart, Illness, PartOfDay, Skip},
    sequence::NonEmpty,
};
use infrastructure::{
    SqliteCyclingDeliveryStore, SqliteCyclingMesocycleStore, SqliteDiaryStore,
    SqliteGymMesocycleStore, SqlitePlanStore, SqlitePrescribedWorkoutStore,
    SqlitePrescriptionDeliveryStore, connect,
};
use jiff::civil::{Date, DateTime};
use sqlx::SqlitePool;
use support::{corpus, mesocycle};

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;

/// The zone every moment in this suite is read in.
const TEST_ZONE: &str = "Europe/London";

/// Whatever sessions it was built with, whatever it is asked.
///
/// A test adapter for [`PerformedSessionLog`]: the question the standing puts
/// to the record is only when each session happened, and a real reader would
/// need a landed and derived corpus to answer it.
///
/// **Two grains, because the canonical layer has two** (#350). A visit no clocked
/// source recorded is dated to a day and no finer, and [`Self::on`] is how a test
/// says so — 61 of the operator's 389 gym visits are in that state.
struct Trained {
    started: Vec<DateTime>,
    dated: Vec<Date>,
}

impl Trained {
    const fn nothing() -> Self {
        Self {
            started: Vec::new(),
            dated: Vec::new(),
        }
    }

    const fn at(started: Vec<DateTime>) -> Self {
        Self {
            started,
            dated: Vec::new(),
        }
    }

    /// Sessions the record dates to a day and states no clock for.
    const fn on(dated: Vec<Date>) -> Self {
        Self {
            started: Vec::new(),
            dated,
        }
    }
}

impl PerformedSessionLog for Trained {
    async fn performed_between(&self, from: Date, to: Date) -> Result<Vec<Occurred>, StoreError> {
        let zone =
            OperatorZone::try_from(TEST_ZONE.to_owned()).map_err(|error| StoreError::Corrupt {
                detail: error.to_string(),
            })?;
        let mut happened: Vec<Occurred> = Vec::new();
        for started in self.started.iter().copied() {
            if started.date() < from || started.date() > to {
                continue;
            }
            let instant = started
                .to_zoned_datetime(zone.as_time_zone())
                .map_err(|error| StoreError::Corrupt {
                    detail: error.to_string(),
                })?
                .timestamp();
            happened.push(Occurred::At(StartedAt::new(instant, zone.clone())));
        }
        for day in self.dated.iter().copied() {
            if day >= from && day <= to {
                happened.push(Occurred::On(day));
            }
        }
        happened.sort_by_key(|occurred| {
            (
                occurred.day(),
                occurred
                    .instant()
                    .map(domain::normalised::StartedAt::instant),
            )
        });
        Ok(happened)
    }
}

/// Rides at given moments, at given classes.
///
/// A test adapter for [`RiddenSessionLog`]. The classes are what makes a ride
/// answer for the slot holding *its* role rather than for whichever slot it
/// happened to land after (#177), so a session ridden at no class is the case
/// where the record cannot say — a ride normalised before the column existed,
/// or one taken under the operator's own steam.
struct Ridden {
    sessions: Vec<(DateTime, Vec<RideVenue>)>,
}

impl Ridden {
    const fn nothing() -> Self {
        Self {
            sessions: Vec::new(),
        }
    }

    const fn of(sessions: Vec<(DateTime, Vec<RideVenue>)>) -> Self {
        Self { sessions }
    }
}

impl RiddenSessionLog for Ridden {
    async fn ridden_between(&self, from: Date, to: Date) -> Result<Vec<RiddenSession>, StoreError> {
        Ok(self
            .sessions
            .iter()
            .filter(|(started, _)| started.date() >= from && started.date() <= to)
            .map(|(started, at)| RiddenSession {
                started: *started,
                at: at.iter().cloned().collect(),
            })
            .collect())
    }
}

/// The harder, shorter ride of the operator's test week: the FTP test.
///
/// Two classes and one session, which is the case a match on class identity has
/// to cover — riding either is riding the test.
fn ftp_test() -> Fallible<PlannedRide> {
    Ok(PlannedRide::assembled(
        CyclingSession::new(
            PositiveDuration::from_seconds(600)?,
            Ride::Effort(PositiveDuration::from_seconds(1200)?),
            None,
        ),
        NonEmpty::of(
            RideVenue::new("1eabf70b", "10 min FTP Warm Up Ride")?,
            vec![RideVenue::new("4d302bef", "20 min FTP Test Ride")?],
        ),
        SessionRole::new(Relative::Higher, Relative::Lower),
    ))
}

/// The easier, longer ride: the one he actually rode, on the Wednesday.
fn endurance() -> Fallible<PlannedRide> {
    Ok(PlannedRide::assembled(
        CyclingSession::new(
            PositiveDuration::from_seconds(300)?,
            Ride::Intervals(NonEmpty::of(
                Interval::new(PowerZone::Two, PositiveDuration::from_seconds(2400)?),
                Vec::new(),
            )),
            Some(PositiveDuration::from_seconds(300)?),
        ),
        NonEmpty::of(
            RideVenue::new("725d6185", "45 min Power Zone Endurance Ride")?,
            Vec::new(),
        ),
        SessionRole::new(Relative::Lower, Relative::Higher),
    ))
}

/// A plan whose cycling week is the operator's test microcycle.
///
/// Cycling-only, because what is under test is which cycling slot a ride
/// answers for; the gym's half of the week has its own cases above.
async fn autumn_on_the_bike() -> Fallible<(SqlitePool, tempfile::TempDir)> {
    let directory = tempfile::tempdir()?;
    let pool = connect(&directory.path().join("test.db")).await?;
    mesocycle::record_the_week(&pool).await?;

    let rides = [
        (SessionPosition::new(1)?, endurance()?),
        (SessionPosition::new(2)?, ftp_test()?),
    ]
    .into_iter()
    .collect();
    let week = CyclingMicrocycle::new(rides)?;
    let mesocycle = CyclingMesocycle::new(
        CyclingProvenance::Assembled,
        Date::constant(2026, 9, 14),
        NonEmpty::of(week, Vec::new()),
    )?;

    mesocycle::design(&pool).await?;
    Authoring::new(SqlitePlanStore::new(pool.clone(), corpus::zone()?))
        .author(&Plan::new(
            PlanName::try_from("2026-autumn-bike".to_owned())?,
            jiff::Timestamp::now(),
            None,
            Some(Mesocycles::new(vec![mesocycle])?),
        )?)
        .await?;

    Ok((pool, directory))
}

/// A concurrent plan from Monday 14 September: the gym's block and the bike's
/// test week, then a second cycling mesocycle from the Monday after.
///
/// **Both disciplines, because the microcycle is the concurrent one** (#177):
/// whether a week is lost is read across the two, and what a lost week moves is
/// both programmes at once.
async fn autumn_together() -> Fallible<(SqlitePool, tempfile::TempDir)> {
    let directory = tempfile::tempdir()?;
    let pool = connect(&directory.path().join("test.db")).await?;
    mesocycle::record_the_week(&pool).await?;

    let rides = [
        (SessionPosition::new(1)?, endurance()?),
        (SessionPosition::new(2)?, ftp_test()?),
    ]
    .into_iter()
    .collect::<std::collections::BTreeMap<_, _>>();
    let test_week = CyclingMesocycle::new(
        CyclingProvenance::Assembled,
        Date::constant(2026, 9, 14),
        NonEmpty::of(CyclingMicrocycle::new(rides)?, Vec::new()),
    )?;
    let build = test_week.starting_on(Date::constant(2026, 9, 21));

    mesocycle::design(&pool).await?;
    Authoring::new(SqlitePlanStore::new(pool.clone(), corpus::zone()?))
        .author(&Plan::new(
            PlanName::try_from("2026-autumn".to_owned())?,
            jiff::Timestamp::now(),
            Some(Mesocycles::new(vec![mesocycle::as_mesocycle(
                mesocycle::linear_from(Date::constant(2026, 9, 14))?,
            )])?),
            Some(Mesocycles::new(vec![test_week, build])?),
        )?)
        .await?;

    Ok((pool, directory))
}

/// The operator's autumn as it began: both disciplines' entry tests in the
/// week of 14 September, the gym's linear block and the bike's next mesocycle
/// from the 21st.
///
/// **Both halves test that week**, which is what #190 turns on: a discipline
/// that completed its test holds while the other re-runs its own.
async fn autumn_tested() -> Fallible<(SqlitePool, tempfile::TempDir)> {
    let directory = tempfile::tempdir()?;
    let pool = connect(&directory.path().join("test.db")).await?;
    mesocycle::record_the_week(&pool).await?;

    let rides = [
        (SessionPosition::new(1)?, endurance()?),
        (SessionPosition::new(2)?, ftp_test()?),
    ]
    .into_iter()
    .collect::<std::collections::BTreeMap<_, _>>();
    let test_week = CyclingMesocycle::new(
        CyclingProvenance::Assembled,
        Date::constant(2026, 9, 14),
        NonEmpty::of(CyclingMicrocycle::new(rides)?, Vec::new()),
    )?;
    let build = test_week.starting_on(Date::constant(2026, 9, 21));

    mesocycle::design(&pool).await?;
    Authoring::new(SqlitePlanStore::new(pool.clone(), corpus::zone()?))
        .author(&Plan::new(
            PlanName::try_from("2026-autumn".to_owned())?,
            jiff::Timestamp::now(),
            Some(Mesocycles::new(vec![
                mesocycle::entry_test_from(Date::constant(2026, 9, 14))?,
                mesocycle::as_mesocycle(mesocycle::linear_from(Date::constant(2026, 9, 21))?),
            ])?),
            Some(Mesocycles::new(vec![test_week, build])?),
        )?)
        .await?;

    Ok((pool, directory))
}

/// Ill from Thursday 17 to Sunday 20 September, as the operator is extending
/// his record to say.
async fn ill_to_the_sunday(pool: &SqlitePool) -> Fallible<()> {
    SqliteDiaryStore::new(pool.clone())
        .record_illness(
            &Illness::new(Date::constant(2026, 9, 17)).ended(Date::constant(2026, 9, 21))?,
        )
        .await?;
    Ok(())
}

fn hevy() -> Fallible<DestinationName> {
    Ok(DestinationName::try_from("hevy".to_owned())?)
}

fn peloton() -> Fallible<DestinationName> {
    Ok(DestinationName::try_from("peloton".to_owned())?)
}

/// A store holding the operator's week and a plan covering the autumn.
///
/// The plan's *contents* do not matter to a state: what a slot is filled with
/// is the planner's answer and a state is read from the window and the record.
/// What the plan has to do is cover the week, so that there is a microcycle at
/// all.
async fn autumn() -> Fallible<(SqlitePool, tempfile::TempDir)> {
    let directory = tempfile::tempdir()?;
    let pool = connect(&directory.path().join("test.db")).await?;
    mesocycle::record_the_week(&pool).await?;

    mesocycle::design(&pool).await?;
    Authoring::new(SqlitePlanStore::new(pool.clone(), corpus::zone()?))
        .author(&mesocycle::as_plan(mesocycle::linear_from(
            Date::constant(2026, 9, 14),
        )?)?)
        .await?;

    Ok((pool, directory))
}

/// The Monday lost, as a skip.
///
/// **His diary records it as the end of the Rome holiday**, and until #673 that
/// is what this recorded. A family holiday now rearranges what its week has
/// left — the gym takes the Wednesday and the Sunday — so a holiday no longer
/// leaves a session to read as lost, and these tests are about one that is.
/// A skip takes the time and rearranges nothing.
async fn away_over_the_monday(pool: &SqlitePool) -> Fallible<()> {
    let from = domain::schedule::DayPart::new(Date::constant(2026, 9, 14), PartOfDay::Morning);
    let until = domain::schedule::DayPart::new(Date::constant(2026, 9, 16), PartOfDay::Morning);
    SqliteDiaryStore::new(pool.clone())
        .record_skip(&Skip::new(from, until, "away")?)
        .await?;
    Ok(())
}

/// A gym prescription for the Friday, issued and delivered.
async fn gym_delivered_for_the_friday(pool: &SqlitePool) -> Fallible<()> {
    let friday = Date::constant(2026, 9, 18);

    let prescriptions =
        SqlitePrescribedWorkoutStore::new(pool.clone(), corpus::zone()?.id().to_owned());
    let id = prescriptions
        .issue(&mesocycle::a_workout_for(friday)?)
        .await?;

    let destination = hevy()?;
    let reference = application::DeliveryReference::try_from("a-hevy-routine".to_owned())?;
    SqlitePrescriptionDeliveryStore::new(pool.clone())
        .record(
            id,
            &destination,
            &reference,
            // This suite asks whether a slot was delivered at all, not what
            // the routine said, so any digest does.
            &application::RenderingDigest::of(b"a rendered routine"),
            jiff::Timestamp::constant(1_758_000_000, 0),
        )
        .await?;
    Ok(())
}

fn a_delivered_ride(on: Date) -> Fallible<DeliveredRide> {
    Ok(DeliveredRide {
        prescribed_for: on,
        destination: peloton()?,
        programme: Some(ProgrammeName::try_from(
            "Build Your Power Zones".to_owned(),
        )?),
        microcycle: 1,
        session: SessionPosition::new(1)?,
        classes: NonEmpty::of(
            RideVenue::new("725d6185", "45 min Power Zone Endurance Ride")?,
            vec![RideVenue::new("9cc35942", "5 min Cool Down Ride")?],
        ),
        delivered_at: jiff::Timestamp::constant(1_758_000_000, 0),
    })
}

/// **A delivered ride round-trips**, cool-down and all.
///
/// The cool-down is the half that matters: it is chosen from the instructor at
/// the moment of delivery and is in no authored record, so if it is not stored
/// here it is nowhere.
#[test]
fn a_delivered_ride_keeps_every_class_that_went() {
    let read = corpus::block_on(async {
        let (pool, _directory) = autumn().await?;
        let store = SqliteCyclingDeliveryStore::new(pool.clone());
        let sunday = Date::constant(2026, 9, 20);
        store.record(&a_delivered_ride(sunday)?).await?;
        Ok::<_, Box<dyn std::error::Error>>(store.delivered_for(sunday, &peloton()?).await?)
    })
    .expect("a runtime is available")
    .expect("the store records and answers");

    let held = read.expect("the Sunday holds a delivery");
    assert_eq!(held.classes.iter().count(), 2);
    assert!(held.wrote("725d6185"), "the ride itself");
    assert!(held.wrote("9cc35942"), "and the cool-down chosen for it");
    assert_eq!(
        held.programme.as_ref().map(ProgrammeName::as_str),
        Some("Build Your Power Zones")
    );
}

/// **Delivering again for a date replaces what went.**
///
/// The stack is one list shared with everything else the operator queues, so
/// a second delivery displaces the first rather than joining it — and the
/// record has to say the same, or a comparison would read a class that is no
/// longer there.
#[test]
fn a_second_delivery_for_a_date_replaces_the_first() {
    let read = corpus::block_on(async {
        let (pool, _directory) = autumn().await?;
        let store = SqliteCyclingDeliveryStore::new(pool.clone());
        let sunday = Date::constant(2026, 9, 20);

        store.record(&a_delivered_ride(sunday)?).await?;
        let mut second = a_delivered_ride(sunday)?;
        second.session = SessionPosition::new(2)?;
        second.classes = NonEmpty::of(RideVenue::new("4d302bef", "20 min FTP Test Ride")?, vec![]);
        store.record(&second).await?;

        Ok::<_, Box<dyn std::error::Error>>(store.delivered_for(sunday, &peloton()?).await?)
    })
    .expect("a runtime is available")
    .expect("the store records and answers");

    let held = read.expect("the Sunday holds a delivery");
    assert_eq!(held.session.as_u8(), 2);
    assert_eq!(
        held.classes.iter().count(),
        1,
        "the first delivery's classes are gone"
    );
    assert!(held.wrote("4d302bef"));
}

/// **What went is compared without its cool-down** (#664): the same rides are
/// the same delivery whichever cool-down followed them, so nothing is sent
/// again.
#[test]
fn what_went_is_the_rides_before_the_cool_down() {
    let held = a_delivered_ride(Date::constant(2026, 9, 20)).expect("a delivery builds");
    let ride = |reference: &str| RideVenue::new(reference, "a ride").expect("a venue builds");
    assert!(held.went(&NonEmpty::of(ride("725d6185"), vec![])));
    assert!(
        !held.went(&NonEmpty::of(ride("4d302bef"), vec![])),
        "another ride is another delivery"
    );
    assert!(
        !held.went(&NonEmpty::of(ride("725d6185"), vec![ride("9cc35942")])),
        "the cool-down is not one of the rides"
    );
}

/// Every session of the week, read on the Friday evening.
#[test]
fn the_microcycle_reports_a_state_for_every_session() {
    let sessions = corpus::block_on(async {
        let (pool, _directory) = autumn().await?;
        away_over_the_monday(&pool).await?;
        gym_delivered_for_the_friday(&pool).await?;

        let standing = Microcycle::new(
            MicrocyclePorts {
                diary: SqliteDiaryStore::new(pool.clone()),
                plans: SqlitePlanStore::new(pool.clone(), corpus::zone()?),
                gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
                cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
                gym_performed: Trained::nothing(),
                cycling_performed: Ridden::of(vec![(
                    Date::constant(2026, 9, 16).at(19, 0, 0, 0),
                    Vec::new(),
                )]),
            },
            hevy()?,
            peloton()?,
        );

        Ok::<_, Box<dyn std::error::Error>>(
            standing
                .standing(DayPart::new(
                    Date::constant(2026, 9, 18),
                    PartOfDay::Evening,
                ))
                .await?
                .sessions,
        )
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    let read: Vec<String> = sessions
        .iter()
        .map(|session| {
            format!(
                "{} {} {} — {}",
                session.slot.discipline, session.number, session.slot.date, session.state
            )
        })
        .collect();

    assert_eq!(
        read,
        vec![
            "gym 1 2026-09-14 — skipped (away)",
            "cycling 1 2026-09-16 — performed",
            "gym 2 2026-09-18 — prescribed",
            "cycling 2 2026-09-20 — to be prescribed",
        ]
    );
}

/// **#390: a prescribed session still in its window is the current one.**
///
/// The same Friday evening: the Friday's gym session was delivered and not
/// yet trained, so it can still be performed until the day ends (#463). The Sunday ride is the first session *to be prescribed*, and
/// delivering it was the defect — the gym's second session in the operator's
/// week of 5 October was prescribed that way, from the previous microcycle's.
#[test]
fn a_prescribed_session_that_can_still_be_performed_is_the_current_one() {
    let standing = corpus::block_on(async {
        let (pool, _directory) = autumn().await?;
        away_over_the_monday(&pool).await?;
        gym_delivered_for_the_friday(&pool).await?;

        Ok::<_, Box<dyn std::error::Error>>(
            Microcycle::new(
                MicrocyclePorts {
                    diary: SqliteDiaryStore::new(pool.clone()),
                    plans: SqlitePlanStore::new(pool.clone(), corpus::zone()?),
                    gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
                    cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
                    gym_performed: Trained::nothing(),
                    cycling_performed: Ridden::of(vec![(
                        Date::constant(2026, 9, 16).at(19, 0, 0, 0),
                        Vec::new(),
                    )]),
                },
                hevy()?,
                peloton()?,
            )
            .standing(DayPart::new(
                Date::constant(2026, 9, 18),
                PartOfDay::Evening,
            ))
            .await?,
        )
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(
        standing.current().map(|session| (
            session.slot.discipline,
            session.slot.date,
            session.state.clone()
        )),
        Some((
            Discipline::Gym,
            Date::constant(2026, 9, 18),
            SessionState::Prescribed
        )),
        "the Friday's gym session is delivered again, and the Sunday ride waits"
    );
}

/// **#391: a skip takes what is left of the current session's window**, and
/// the session after it becomes current.
///
/// The same Friday evening as above, with the Friday's gym session delivered
/// and not trained. Skipping takes what is left of the Friday: the gym session reads *skipped (work dinner)* — through the store, so
/// the skip round-trips — and the ride is the one to deliver. Read again on the
/// Sunday morning, the gym session is still skipped rather than *not
/// performed*.
#[test]
fn a_skip_makes_the_session_after_it_current() {
    let friday_evening = DayPart::new(Date::constant(2026, 9, 18), PartOfDay::Evening);
    let sunday = DayPart::new(Date::constant(2026, 9, 20), PartOfDay::Morning);
    let (skipped, later) = corpus::block_on(async {
        let (pool, _directory) = autumn().await?;
        away_over_the_monday(&pool).await?;
        gym_delivered_for_the_friday(&pool).await?;

        let microcycle = || -> Fallible<_> {
            Ok(Microcycle::new(
                MicrocyclePorts {
                    diary: SqliteDiaryStore::new(pool.clone()),
                    plans: SqlitePlanStore::new(pool.clone(), corpus::zone()?),
                    gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
                    cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
                    gym_performed: Trained::nothing(),
                    cycling_performed: Ridden::of(vec![(
                        Date::constant(2026, 9, 16).at(19, 0, 0, 0),
                        Vec::new(),
                    )]),
                },
                hevy()?,
                peloton()?,
            ))
        };

        let before = microcycle()?.standing(friday_evening).await?;
        let until = before
            .current()
            .and_then(|session| session.closes)
            .ok_or("the Friday's window closes")?;
        SqliteDiaryStore::new(pool.clone())
            .record_skip(&Skip::new(friday_evening, until, "work dinner")?)
            .await?;

        Ok::<_, Box<dyn std::error::Error>>((
            microcycle()?.standing(friday_evening).await?,
            microcycle()?.standing(sunday).await?,
        ))
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    let work_dinner = SessionState::Skipped {
        absence: AbsenceKind::Skip {
            reason: "work dinner".to_owned(),
        },
    };
    let friday = |standing: &application::microcycle::Standing| {
        standing
            .sessions
            .iter()
            .find(|session| session.slot.date == Date::constant(2026, 9, 18))
            .map(|session| session.state.clone())
    };
    assert_eq!(friday(&skipped), Some(work_dinner.clone()));
    assert_eq!(friday(&later), Some(work_dinner));
    assert_eq!(
        skipped.current().map(|session| (
            session.slot.discipline,
            session.slot.date,
            session.state.clone()
        )),
        Some((
            Discipline::Cycling,
            Date::constant(2026, 9, 20),
            SessionState::ToBePrescribed
        )),
        "the Sunday ride is delivered in the same run"
    );
}

/// Once the prescribed session's window has closed, the next session is
/// current: on the Sunday morning the Friday's gym session is *not performed*,
/// and the ride is the one to deliver.
#[test]
fn the_next_session_is_current_once_the_window_closes() {
    let standing = corpus::block_on(async {
        let (pool, _directory) = autumn().await?;
        away_over_the_monday(&pool).await?;
        gym_delivered_for_the_friday(&pool).await?;

        Ok::<_, Box<dyn std::error::Error>>(
            Microcycle::new(
                MicrocyclePorts {
                    diary: SqliteDiaryStore::new(pool.clone()),
                    plans: SqlitePlanStore::new(pool.clone(), corpus::zone()?),
                    gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
                    cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
                    gym_performed: Trained::nothing(),
                    cycling_performed: Ridden::of(vec![(
                        Date::constant(2026, 9, 16).at(19, 0, 0, 0),
                        Vec::new(),
                    )]),
                },
                hevy()?,
                peloton()?,
            )
            .standing(DayPart::new(
                Date::constant(2026, 9, 20),
                PartOfDay::Morning,
            ))
            .await?,
        )
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(
        standing.current().map(|session| (
            session.slot.discipline,
            session.slot.date,
            session.state.clone()
        )),
        Some((
            Discipline::Cycling,
            Date::constant(2026, 9, 20),
            SessionState::ToBePrescribed
        )),
    );
}

/// **A ride recorded as delivered is prescribed** — the gap #185 exists to
/// close. Without the record the Sunday reads *to be prescribed* and a second
/// run would send the same session again.
#[test]
fn a_recorded_delivery_makes_a_ride_prescribed() {
    let sessions = corpus::block_on(async {
        let (pool, _directory) = autumn().await?;
        SqliteCyclingDeliveryStore::new(pool.clone())
            .record(&a_delivered_ride(Date::constant(2026, 9, 20))?)
            .await?;

        let standing = Microcycle::new(
            MicrocyclePorts {
                diary: SqliteDiaryStore::new(pool.clone()),
                plans: SqlitePlanStore::new(pool.clone(), corpus::zone()?),
                gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
                cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
                gym_performed: Trained::nothing(),
                cycling_performed: Ridden::nothing(),
            },
            hevy()?,
            peloton()?,
        );

        Ok::<_, Box<dyn std::error::Error>>(
            standing
                .standing(DayPart::new(
                    Date::constant(2026, 9, 20),
                    PartOfDay::Morning,
                ))
                .await?
                .sessions,
        )
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    let sunday = sessions
        .iter()
        .find(|session| session.slot.date == Date::constant(2026, 9, 20))
        .expect("the Sunday is a session of the week");
    assert_eq!(sunday.state, SessionState::Prescribed);
}

/// **An illness over what is left closes the window and is named.**
#[test]
fn an_illness_makes_a_prescribed_session_not_performed() {
    let sessions = corpus::block_on(async {
        let (pool, _directory) = autumn().await?;
        gym_delivered_for_the_friday(&pool).await?;

        SqliteDiaryStore::new(pool.clone())
            .record_illness(
                &Illness::new(Date::constant(2026, 9, 18)).ended(Date::constant(2026, 9, 20))?,
            )
            .await?;

        let standing = Microcycle::new(
            MicrocyclePorts {
                diary: SqliteDiaryStore::new(pool.clone()),
                plans: SqlitePlanStore::new(pool.clone(), corpus::zone()?),
                gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
                cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
                gym_performed: Trained::nothing(),
                cycling_performed: Ridden::nothing(),
            },
            hevy()?,
            peloton()?,
        );

        Ok::<_, Box<dyn std::error::Error>>(
            standing
                .standing(DayPart::new(
                    Date::constant(2026, 9, 18),
                    PartOfDay::Evening,
                ))
                .await?
                .sessions,
        )
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    let friday = sessions
        .iter()
        .find(|session| session.slot.date == Date::constant(2026, 9, 18))
        .expect("the Friday is a session of the week");
    assert_eq!(
        friday.state,
        SessionState::NotPerformed {
            absence: Some(AbsenceKind::Illness)
        }
    );
}

/// **The ride he actually rode answers for the slot its class belongs to**,
/// which is #177's correction to #185. On Wednesday 16 September the operator
/// rode the 45 min Power Zone Endurance Ride — the week's easier, longer
/// session. The Wednesday slot holds the FTP test.
///
/// Before this, the Wednesday read *performed* on nothing more than the day it
/// fell on, the FTP test went unridden into the first Build mesocycle, and that
/// mesocycle opened against an FTP estimated on 2026-07-22.
///
/// **Since 2026-10-22 the missed test moves to the Sunday.** The Wednesday's
/// window closed with the FTP test not ridden, so the Sunday rides it, and the
/// endurance ride answers for the Wednesday, which now holds its role. The test
/// is still owed and the ride is still done; what changed is that the week has
/// a slot left for the test.
#[test]
fn a_ride_answers_for_the_slot_holding_its_class() {
    let sessions = corpus::block_on(async {
        let (pool, _directory) = autumn_on_the_bike().await?;

        let standing = Microcycle::new(
            MicrocyclePorts {
                diary: SqliteDiaryStore::new(pool.clone()),
                plans: SqlitePlanStore::new(pool.clone(), corpus::zone()?),
                gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
                cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
                gym_performed: Trained::nothing(),
                cycling_performed: Ridden::of(vec![(
                    Date::constant(2026, 9, 16).at(19, 0, 0, 0),
                    vec![RideVenue::new(
                        "725d6185",
                        "45 min Power Zone Endurance Ride",
                    )?],
                )]),
            },
            hevy()?,
            peloton()?,
        );

        // The Friday evening, while the Friday's gym session can still be
        // done: by the Sunday nothing in the week is owed and it has ended
        // (#281).
        Ok::<_, Box<dyn std::error::Error>>(
            standing
                .standing(DayPart::new(
                    Date::constant(2026, 9, 18),
                    PartOfDay::Evening,
                ))
                .await?
                .sessions,
        )
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    // The gym's slots are in the week too — the diary holds them whatever the
    // plan programmes — and what is under test is which *cycling* slot the ride
    // answered for.
    let read: Vec<String> = sessions
        .iter()
        .filter(|session| session.slot.discipline == Discipline::Cycling)
        .map(|session| format!("{} — {}", session.slot.date, session.state.clone()))
        .collect();

    assert_eq!(
        read,
        vec!["2026-09-16 — performed", "2026-09-20 — to be prescribed"],
        "the FTP test is still owed, on the Sunday, and the endurance ride is done"
    );
}

/// **A ride at a class the plan does not name falls back to whose turn it
/// was.** A ride taken under the operator's own steam, or one normalised
/// before the class was recorded, says only when it was — and the rule that
/// answered before #177 still answers.
#[test]
fn a_ride_the_record_cannot_name_answers_for_whose_turn_it_was() {
    let sessions = corpus::block_on(async {
        let (pool, _directory) = autumn_on_the_bike().await?;

        let standing = Microcycle::new(
            MicrocyclePorts {
                diary: SqliteDiaryStore::new(pool.clone()),
                plans: SqlitePlanStore::new(pool.clone(), corpus::zone()?),
                gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
                cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
                gym_performed: Trained::nothing(),
                cycling_performed: Ridden::of(vec![(
                    Date::constant(2026, 9, 16).at(19, 0, 0, 0),
                    Vec::new(),
                )]),
            },
            hevy()?,
            peloton()?,
        );

        // The Friday evening, while the Friday's gym session can still be
        // done: by the Sunday nothing in the week is owed and it has ended
        // (#281).
        Ok::<_, Box<dyn std::error::Error>>(
            standing
                .standing(DayPart::new(
                    Date::constant(2026, 9, 18),
                    PartOfDay::Evening,
                ))
                .await?
                .sessions,
        )
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    let wednesday = sessions
        .iter()
        .find(|session| session.slot.date == Date::constant(2026, 9, 16))
        .expect("the Wednesday is a session of the week");
    assert_eq!(wednesday.state, SessionState::Performed);
}

/// **#177's acceptance, against a real store.** The operator's week of 14
/// September: the Monday lost to Rome, the entry test delivered for the Friday
/// and lost to illness, the Sunday lost too, and the one ride of the week the
/// *easier* one. Neither essential session was performed.
///
/// Run on the Monday after, the week is read as lost, and **the plan carries on
/// as written** (#732): the week of 21 September is the gym's second climbing
/// week, not a re-run of the first, and the next cycling mesocycle starts on
/// the 21st. With no term to carry it within, the missed FTP test is dropped.
#[test]
fn a_week_that_lost_both_essential_sessions_carries_on() {
    let (standing, (gym, attempt), wednesday, next_mesocycle) = corpus::block_on(async {
        let (pool, _directory) = autumn_together().await?;
        away_over_the_monday(&pool).await?;
        gym_delivered_for_the_friday(&pool).await?;
        ill_to_the_sunday(&pool).await?;

        let standing = Microcycle::new(
            MicrocyclePorts {
                diary: SqliteDiaryStore::new(pool.clone()),
                plans: SqlitePlanStore::new(pool.clone(), corpus::zone()?),
                gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
                cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
                // The last gym session he did, a week before the plan began.
                // It answers for nothing in it.
                gym_performed: Trained::at(vec![Date::constant(2026, 9, 7).at(19, 0, 0, 0)]),
                cycling_performed: Ridden::of(vec![(
                    Date::constant(2026, 9, 16).at(19, 0, 0, 0),
                    vec![RideVenue::new(
                        "725d6185",
                        "45 min Power Zone Endurance Ride",
                    )?],
                )]),
            },
            hevy()?,
            peloton()?,
        )
        .standing(DayPart::new(
            Date::constant(2026, 9, 21),
            PartOfDay::Evening,
        ))
        .await?;

        let diary = SqliteDiaryStore::new(pool.clone()).diary().await?;
        let reschedule = standing.reschedule(diary);
        let gym = Rescheduled::new(
            SqliteGymMesocycleStore::new(pool.clone(), corpus::zone()?),
            SqlitePlanStore::new(pool.clone(), corpus::zone()?),
            reschedule.clone(),
        );
        let bike = Rescheduled::new(
            SqliteCyclingMesocycleStore::new(pool.clone()),
            SqlitePlanStore::new(pool.clone(), corpus::zone()?),
            reschedule,
        );

        let monday = Date::constant(2026, 9, 21);
        let block = MesocycleStore::on(&gym, monday)
            .await?
            .map(|found| found.mesocycle)
            .ok_or("the block answers for the Monday")?;
        let gym_week = block.calendar().place(monday)?.0;
        let gym_attempt = MesocycleStore::rerun_on(&gym, monday).await?;

        let wednesday = Date::constant(2026, 9, 23);
        let (_, _, riding) = CyclingMesocycleStore::on(&bike, wednesday)
            .await?
            .ok_or("the test week answers for the Wednesday")?;
        let ridden = riding
            .microcycle_of(wednesday)
            .and_then(|number| riding.microcycle(number))
            .and_then(|week| week.for_role(SessionRole::new(Relative::Higher, Relative::Lower)))
            .map(|(_, ride)| ride.at().first().called().to_owned());

        Ok::<_, Box<dyn std::error::Error>>((
            standing,
            (gym_week, gym_attempt),
            ridden,
            riding.start(),
        ))
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(
        standing.weeks,
        vec![(Date::constant(2026, 9, 14), MicrocycleState::Incomplete)]
    );
    assert_eq!(standing.reruns, Vec::new(), "nothing runs again");
    assert_eq!(
        gym,
        WeekKind::Climbing(WeekIndex::FIRST.next()),
        "the gym moves on to its second week"
    );
    assert_eq!(attempt, None, "and it is no re-run");
    assert_eq!(
        wednesday.as_deref(),
        Some("10 min FTP Warm Up Ride"),
        "the next mesocycle's own first week, which this fixture also opens with a test"
    );
    assert_eq!(
        next_mesocycle,
        Date::constant(2026, 9, 21),
        "the next mesocycle starts as written"
    );
}

/// **A week whose essential sessions were performed moves nothing**, whatever
/// else it lost. Rome still takes the Monday; the entry test is done on the
/// Saturday and the FTP test on the Wednesday, so the plan runs as written.
#[test]
fn a_week_that_kept_both_essential_sessions_moves_nothing() {
    let standing = corpus::block_on(async {
        let (pool, _directory) = autumn_together().await?;
        away_over_the_monday(&pool).await?;
        gym_delivered_for_the_friday(&pool).await?;

        Ok::<_, Box<dyn std::error::Error>>(
            Microcycle::new(
                MicrocyclePorts {
                    diary: SqliteDiaryStore::new(pool.clone()),
                    plans: SqlitePlanStore::new(pool.clone(), corpus::zone()?),
                    gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
                    cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
                    gym_performed: Trained::at(vec![Date::constant(2026, 9, 19).at(10, 0, 0, 0)]),
                    cycling_performed: Ridden::of(vec![(
                        Date::constant(2026, 9, 16).at(19, 0, 0, 0),
                        vec![RideVenue::new("4d302bef", "20 min FTP Test Ride")?],
                    )]),
                },
                hevy()?,
                peloton()?,
            )
            .standing(DayPart::new(
                Date::constant(2026, 9, 21),
                PartOfDay::Evening,
            ))
            .await?,
        )
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(
        standing.weeks,
        vec![(Date::constant(2026, 9, 14), MicrocycleState::Completed)]
    );
    assert!(standing.reruns.is_empty(), "{:?}", standing.reruns);
}

/// The plan as it stands on Monday 21 September, read the way `fitness next`
/// and the prescriber read it.
struct After {
    standing: application::microcycle::Standing,
    /// Which gym mesocycle answers for the Mondays of the 21st and the 28th,
    /// and what its calendar makes of each.
    gym: Vec<(&'static str, WeekKind)>,
    /// Whether the bike holds on Wednesday the 23rd, and what it rides if not.
    holds: bool,
    wednesday: Option<String>,
    /// Where the cycling mesocycle after Wednesday's now starts, if one does.
    next_mesocycle: Option<Date>,
    /// What `cycling next` finds due from the Monday.
    due: application::cycling::Due,
    /// The cycling test week's identity.
    test_week: Option<domain::cycling::CyclingMesocycleId>,
}

/// The week of 14 September read on the Monday after, from what the record
/// says was done.
async fn after(
    pool: &SqlitePool,
    gym_performed: Trained,
    cycling_performed: Ridden,
) -> Fallible<After> {
    after_within(pool, None, gym_performed, cycling_performed).await
}

/// The same, with the walk given `term` to carry a missed test within.
async fn after_within(
    pool: &SqlitePool,
    term: Option<application::microcycle::Term>,
    gym_performed: Trained,
    cycling_performed: Ridden,
) -> Fallible<After> {
    let (gym_destination, cycling_destination) = (hevy()?, peloton()?);
    let zone = corpus::zone()?;
    let walk = Microcycle::new(
        MicrocyclePorts {
            diary: SqliteDiaryStore::new(pool.clone()),
            plans: SqlitePlanStore::new(pool.clone(), zone.clone()),
            gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
            cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
            gym_performed,
            cycling_performed,
        },
        gym_destination,
        cycling_destination,
    );
    let walk = match term {
        Some(term) => walk.within(term),
        None => walk,
    };
    let standing = walk
        .standing(DayPart::new(
            Date::constant(2026, 9, 21),
            PartOfDay::Evening,
        ))
        .await?;

    let diary = SqliteDiaryStore::new(pool.clone()).diary().await?;
    let reschedule = standing.reschedule(diary.clone());
    let gym = Rescheduled::new(
        SqliteGymMesocycleStore::new(pool.clone(), zone.clone()),
        SqlitePlanStore::new(pool.clone(), zone.clone()),
        reschedule.clone(),
    );
    let bike = Rescheduled::new(
        SqliteCyclingMesocycleStore::new(pool.clone()),
        SqlitePlanStore::new(pool.clone(), zone.clone()),
        reschedule,
    );

    let mut weeks = Vec::new();
    for monday in [Date::constant(2026, 9, 21), Date::constant(2026, 9, 28)] {
        let block = MesocycleStore::on(&gym, monday)
            .await?
            .map(|found| found.mesocycle)
            .ok_or("the block answers for the Monday")?;
        weeks.push((block.template(), block.calendar().place(monday)?.0));
    }

    let wednesday = Date::constant(2026, 9, 23);
    let (_, _, riding) = CyclingMesocycleStore::on(&bike, wednesday)
        .await?
        .ok_or("the test week answers for the Wednesday")?;
    let ridden = riding
        .microcycle_of(wednesday)
        .and_then(|number| riding.microcycle(number))
        .and_then(|week| week.for_role(SessionRole::new(Relative::Higher, Relative::Lower)))
        .map(|(_, ride)| ride.at().first().called().to_owned());

    let following = CyclingMesocycleStore::following(&bike, wednesday)
        .await?
        .map(|(_, _, following)| following.start());

    let monday = Date::constant(2026, 9, 21);
    let riding_week = diary
        .training_week(monday, Discipline::Cycling)
        .ok_or("cycling has a week")?;
    let (_, due) =
        application::cycling::next_ride(&bike, monday, &riding_week, &diary, &standing.missed)
            .await?;
    let test_week = CyclingMesocycleStore::on(&bike, Date::constant(2026, 9, 14))
        .await?
        .map(|(id, _, _)| id);

    Ok(After {
        test_week,
        standing,
        gym: weeks,
        holds: riding.holds_on(wednesday),
        wednesday: ridden,
        next_mesocycle: following,
        due,
    })
}

/// **#190, the FTP test ridden and the 1RM test missed.** The Wednesday ride
/// was the test; the entry test delivered for the Friday was lost to illness.
///
/// The gym re-runs its test week on the 21st. Cycling does not ride the FTP
/// test again: it holds, and the Wednesday is a holding ride rather than any
/// ride of the programme. Both start their next mesocycle on the 28th.
#[test]
fn the_ftp_test_ridden_and_the_1rm_test_missed_holds_the_bike() {
    let after = corpus::block_on(async {
        let (pool, _directory) = autumn_tested().await?;
        away_over_the_monday(&pool).await?;
        gym_delivered_for_the_friday(&pool).await?;
        ill_to_the_sunday(&pool).await?;
        after(
            &pool,
            Trained::at(vec![Date::constant(2026, 9, 7).at(19, 0, 0, 0)]),
            Ridden::of(vec![(
                Date::constant(2026, 9, 16).at(19, 0, 0, 0),
                vec![RideVenue::new("4d302bef", "20 min FTP Test Ride")?],
            )]),
        )
        .await
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(
        after.standing.weeks,
        vec![(
            Date::constant(2026, 9, 14),
            MicrocycleState::PartiallyCompleted {
                completed: Discipline::Cycling,
                lost: Discipline::Gym,
            }
        )]
    );
    assert_eq!(
        after.standing.reruns,
        vec![Rerun {
            monday: Date::constant(2026, 9, 14),
            holding: Some(Discipline::Cycling),
        }]
    );
    assert_eq!(
        after.standing.completed, None,
        "the test week is running again, so nothing has completed"
    );
    assert_eq!(
        after.gym,
        vec![
            ("test", WeekKind::Climbing(WeekIndex::FIRST)),
            ("linear", WeekKind::Climbing(WeekIndex::FIRST)),
        ],
        "the gym's entry test runs again, and its block starts on the 28th"
    );
    assert!(after.holds, "the bike holds on the Wednesday");
    let application::cycling::Due::Holding(day) = after.due else {
        panic!("a holding ride is due, not {:?}", after.due)
    };
    assert_eq!(day.date, Date::constant(2026, 9, 23));
    assert_eq!(
        day.role,
        SessionRole::new(Relative::Higher, Relative::Lower)
    );
    assert_eq!(day.week, 1, "the first week this mesocycle holds");
    assert_eq!(after.wednesday, None, "no ride of the programme is due");
    assert_eq!(
        after.next_mesocycle,
        Some(Date::constant(2026, 9, 28)),
        "the next mesocycle moves back a week, as the gym's does"
    );
}

/// **The entry test done and the FTP test missed** (#732). The entry test was
/// done on the Saturday; the one ride of the week was the easier one, so the
/// FTP test was missed.
///
/// Nothing runs again and nothing holds: the plan carries on as written, and
/// the FTP test is carried to the next cycling slot, Wednesday the 23rd, where
/// it is ridden as the test of the week it was due in.
#[test]
fn the_entry_test_done_and_the_ftp_test_missed_carries_the_test_to_the_wednesday() {
    let after = corpus::block_on(async {
        let (pool, _directory) = autumn_tested().await?;
        away_over_the_monday(&pool).await?;
        gym_delivered_for_the_friday(&pool).await?;
        after_within(
            &pool,
            Some(autumn_term()?),
            Trained::at(vec![Date::constant(2026, 9, 19).at(10, 0, 0, 0)]),
            Ridden::of(vec![(
                Date::constant(2026, 9, 16).at(19, 0, 0, 0),
                vec![RideVenue::new(
                    "725d6185",
                    "45 min Power Zone Endurance Ride",
                )?],
            )]),
        )
        .await
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(after.standing.reruns, Vec::new(), "nothing runs again");
    assert_eq!(
        after.standing.completed,
        Some((
            PlanName::try_from("2026-autumn".to_owned()).expect("a plan name"),
            Completed::new(Date::constant(2026, 9, 21), Vec::new())
        )),
        "the test week completed on the Sunday, running once"
    );
    assert_eq!(
        after.gym,
        vec![
            ("linear", WeekKind::Climbing(WeekIndex::FIRST)),
            ("linear", WeekKind::Climbing(WeekIndex::FIRST.next())),
        ],
        "the gym's block starts on the 21st as written"
    );
    assert!(!after.holds);
    let application::cycling::Due::Ride(ride) = after.due else {
        panic!("a ride is due, not {:?}", after.due)
    };
    assert_eq!(ride.date, Date::constant(2026, 9, 23));
    assert_eq!(
        Some(ride.mesocycle),
        after.test_week,
        "the Wednesday rides the test week's FTP test, carried"
    );
    assert!(ride.ride.session().is_test());
}

/// **#801, a completed mesocycle is read, not derived again.** The test week
/// was written as completed on the 28th, its week of the 14th run again with
/// the bike holding. A workout landing now on the Saturday 19th would, derived,
/// say the entry test was done and nothing ran again: what was written stands.
#[test]
fn a_completed_mesocycle_keeps_the_reruns_written_when_it_completed() {
    let rerun = Rerun {
        monday: Date::constant(2026, 9, 14),
        holding: Some(Discipline::Cycling),
    };
    let written = Completed::new(Date::constant(2026, 9, 28), vec![rerun]);
    let (after, read) = corpus::block_on(async {
        let (pool, _directory) = autumn_tested().await?;
        away_over_the_monday(&pool).await?;
        gym_delivered_for_the_friday(&pool).await?;
        let plans = SqlitePlanStore::new(pool.clone(), corpus::zone()?);
        let autumn = PlanName::try_from("2026-autumn".to_owned())?;
        plans.complete(&autumn, &written).await?;
        let read = plans.completed(&autumn).await?;
        let after = after(
            &pool,
            Trained::at(vec![Date::constant(2026, 9, 19).at(10, 0, 0, 0)]),
            Ridden::of(vec![(
                Date::constant(2026, 9, 16).at(19, 0, 0, 0),
                vec![RideVenue::new("4d302bef", "20 min FTP Test Ride")?],
            )]),
        )
        .await?;
        Fallible::Ok((after, read))
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(read, Some(written), "the store reads back what it wrote");
    assert_eq!(after.standing.reruns, vec![rerun]);
    assert_eq!(
        after.gym,
        vec![
            ("test", WeekKind::Climbing(WeekIndex::FIRST)),
            ("linear", WeekKind::Climbing(WeekIndex::FIRST)),
        ],
        "the test week is still 14 to 27 September"
    );
    assert_eq!(
        after.next_mesocycle,
        Some(Date::constant(2026, 9, 28)),
        "the bike's next mesocycle still starts on the 28th"
    );
}

/// The autumn term of 2026, as the walk is given it to carry a test within.
fn autumn_term() -> Fallible<application::microcycle::Term> {
    let holiday = |first: Date, last: Date| -> Fallible<domain::schedule::SchoolHoliday> {
        let days = u8::try_from((last - first).get_days() + 1)?;
        Ok(domain::schedule::SchoolHoliday::new(
            first,
            std::num::NonZeroU8::new(days).ok_or("a holiday of no days")?,
        ))
    };
    Ok(application::microcycle::Term {
        holidays: domain::schedule::Holidays::from_school(
            vec![
                holiday(Date::constant(2026, 7, 21), Date::constant(2026, 9, 5))?,
                holiday(Date::constant(2026, 12, 21), Date::constant(2027, 1, 3))?,
            ],
            Some(Date::constant(2027, 1, 3)),
        )
        .and(domain::schedule::Holidays::from_public(
            vec![
                domain::schedule::PublicHoliday::new(
                    Date::constant(2026, 8, 31),
                    "Summer bank holiday".to_owned(),
                )
                .naming(domain::schedule::SchoolHolidayKind::Summer),
                domain::schedule::PublicHoliday::new(
                    Date::constant(2026, 12, 25),
                    "Christmas Day".to_owned(),
                ),
            ],
            Some(Date::constant(2027, 12, 31)),
        )),
        identify: infrastructure::peloton::provider::identify,
    })
}

/// The week of 14 September read at `now`, from what the record says was done.
async fn standing_at(
    gym_performed: Trained,
    cycling_performed: Ridden,
    now: DayPart,
) -> Fallible<application::microcycle::Standing> {
    let (pool, _directory) = autumn_together().await?;
    away_over_the_monday(&pool).await?;
    let (gym_destination, cycling_destination) = (hevy()?, peloton()?);
    let zone = corpus::zone()?;
    Ok(Microcycle::new(
        MicrocyclePorts {
            diary: SqliteDiaryStore::new(pool.clone()),
            plans: SqlitePlanStore::new(pool.clone(), zone),
            gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
            cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
            gym_performed,
            cycling_performed,
        },
        gym_destination,
        cycling_destination,
    )
    .standing(now)
    .await?)
}

/// The FTP test on the Wednesday, and the endurance ride — the Sunday's
/// session — at a given moment.
fn both_rides(endurance: DateTime) -> Fallible<Ridden> {
    Ok(Ridden::of(vec![
        (
            Date::constant(2026, 9, 16).at(19, 0, 0, 0),
            vec![RideVenue::new("4d302bef", "20 min FTP Test Ride")?],
        ),
        (
            endurance,
            vec![RideVenue::new(
                "725d6185",
                "45 min Power Zone Endurance Ride",
            )?],
        ),
    ]))
}

/// **#281, the operator's own case.** The Sunday ride is the last session
/// still owed; riding it ends the microcycle there and then, so on the Sunday
/// evening the week of the 21st is already the current one.
#[test]
fn performing_the_final_session_ends_the_microcycle() {
    let standing = corpus::block_on(standing_at(
        Trained::at(vec![Date::constant(2026, 9, 18).at(19, 0, 0, 0)]),
        both_rides(Date::constant(2026, 9, 20).at(9, 0, 0, 0)).expect("rides"),
        DayPart::new(Date::constant(2026, 9, 20), PartOfDay::Evening),
    ))
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(standing.commencing, Some(Date::constant(2026, 9, 21)));
    assert_eq!(
        standing.weeks,
        vec![(Date::constant(2026, 9, 14), MicrocycleState::Completed)]
    );
    assert_eq!(
        standing
            .sessions
            .first()
            .map(|session| (session.slot.date, session.state.clone())),
        Some((Date::constant(2026, 9, 21), SessionState::ToBePrescribed)),
        "the next microcycle's first session is the one to prescribe"
    );
}

/// **Until the window closes the microcycle is still current**: on the Sunday
/// evening the Sunday ride can still be ridden, because its window runs to the
/// end of its day (#463).
#[test]
fn an_unperformed_final_session_holds_the_microcycle_until_its_window_closes() {
    let standing = corpus::block_on(standing_at(
        Trained::at(vec![Date::constant(2026, 9, 18).at(19, 0, 0, 0)]),
        Ridden::nothing(),
        DayPart::new(Date::constant(2026, 9, 20), PartOfDay::Evening),
    ))
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(standing.commencing, Some(Date::constant(2026, 9, 14)));
    assert!(standing.weeks.is_empty(), "{:?}", standing.weeks);
    assert_eq!(
        standing
            .sessions
            .last()
            .map(|session| (session.slot.date, session.state.clone())),
        Some((Date::constant(2026, 9, 20), SessionState::ToBePrescribed)),
    );
}

/// **And closes when its day ends** (#463): on the Monday morning the unridden
/// Sunday ride is out of time, and the week of the 21st is current, though
/// nothing is slotted before the Monday evening.
#[test]
fn an_unperformed_final_session_is_out_of_time_the_next_morning() {
    let standing = corpus::block_on(standing_at(
        Trained::at(vec![Date::constant(2026, 9, 18).at(19, 0, 0, 0)]),
        Ridden::nothing(),
        DayPart::new(Date::constant(2026, 9, 21), PartOfDay::Morning),
    ))
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(standing.commencing, Some(Date::constant(2026, 9, 21)));
    assert_eq!(
        standing
            .weeks
            .iter()
            .map(|(monday, _)| *monday)
            .collect::<Vec<_>>(),
        vec![Date::constant(2026, 9, 14)],
    );
}

/// **#463: the Monday gym is out of time on the Tuesday morning**, and the
/// Wednesday ride is the one to deliver.
#[test]
fn an_untrained_monday_gym_gives_way_to_the_wednesday_ride_on_the_tuesday() {
    let standing = corpus::block_on(standing_at(
        Trained::at(vec![Date::constant(2026, 9, 18).at(19, 0, 0, 0)]),
        both_rides(Date::constant(2026, 9, 20).at(9, 0, 0, 0)).expect("rides"),
        DayPart::new(Date::constant(2026, 9, 22), PartOfDay::Morning),
    ))
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(standing.commencing, Some(Date::constant(2026, 9, 21)));
    assert_eq!(
        standing
            .current()
            .map(|session| (session.slot.discipline, session.slot.date)),
        Some((Discipline::Cycling, Date::constant(2026, 9, 23))),
    );
}

/// **And trained on the Tuesday morning anyway, it is performed**: closing
/// the window early costs nothing when he does train late.
#[test]
fn a_monday_gym_trained_on_the_tuesday_morning_is_performed() {
    let standing = corpus::block_on(standing_at(
        Trained::at(vec![
            Date::constant(2026, 9, 18).at(19, 0, 0, 0),
            Date::constant(2026, 9, 22).at(7, 0, 0, 0),
        ]),
        both_rides(Date::constant(2026, 9, 20).at(9, 0, 0, 0)).expect("rides"),
        DayPart::new(Date::constant(2026, 9, 22), PartOfDay::Afternoon),
    ))
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(standing.commencing, Some(Date::constant(2026, 9, 21)));
    assert_eq!(
        standing
            .sessions
            .first()
            .map(|session| (session.slot.date, session.state.clone())),
        Some((Date::constant(2026, 9, 21), SessionState::Performed)),
    );
}

/// A final session ridden later on its own day is that microcycle's, and ends
/// it: the operator rode Sunday's ride at 13:17 on 4 October.
///
/// Nothing else settles it early: the Monday gym is covered by the holiday
/// and the Friday's was done.
#[test]
fn a_final_session_performed_later_that_day_is_its_own_microcycles() {
    let standing = corpus::block_on(standing_at(
        Trained::at(vec![Date::constant(2026, 9, 18).at(19, 0, 0, 0)]),
        both_rides(Date::constant(2026, 9, 20).at(13, 17, 0, 0)).expect("rides"),
        DayPart::new(Date::constant(2026, 9, 20), PartOfDay::Evening),
    ))
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(standing.commencing, Some(Date::constant(2026, 9, 21)));
    assert_eq!(
        standing.weeks,
        vec![(Date::constant(2026, 9, 14), MicrocycleState::Completed)]
    );
}

/// **The session that closes the window is the next microcycle's.** Nothing
/// was trained after the Wednesday; the gym on the Monday evening is gym 1 of
/// the week of the 21st, and does not stand in for the Friday it came after.
#[test]
fn the_session_that_closes_the_window_belongs_to_the_next_microcycle() {
    let standing = corpus::block_on(standing_at(
        Trained::at(vec![Date::constant(2026, 9, 21).at(19, 0, 0, 0)]),
        Ridden::of(vec![(
            Date::constant(2026, 9, 16).at(19, 0, 0, 0),
            vec![RideVenue::new("4d302bef", "20 min FTP Test Ride").expect("a venue")],
        )]),
        DayPart::new(Date::constant(2026, 9, 22), PartOfDay::Morning),
    ))
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(standing.commencing, Some(Date::constant(2026, 9, 21)));
    assert_ne!(
        standing.weeks,
        vec![(Date::constant(2026, 9, 14), MicrocycleState::Completed)],
        "the Friday was not trained"
    );
    assert_eq!(
        standing
            .sessions
            .first()
            .map(|session| (session.slot.date, session.state.clone())),
        Some((Date::constant(2026, 9, 21), SessionState::Performed)),
    );
}

/// **A session the record dates to a day accounts for its slot** (#350), where
/// the whole day falls inside the microcycle's window.
///
/// 61 of the operator's 389 gym visits are dated to a day and no finer, because
/// no source that recorded them held a clock. Asserted against the same week as
/// the clocked case above and expecting the same answer: the Friday is answered,
/// and the Sunday ride is still owed.
#[test]
fn a_session_dated_to_a_day_inside_the_window_accounts_for_its_slot() {
    let standing = corpus::block_on(standing_at(
        Trained::on(vec![Date::constant(2026, 9, 18)]),
        Ridden::nothing(),
        DayPart::new(Date::constant(2026, 9, 20), PartOfDay::Evening),
    ))
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(standing.commencing, Some(Date::constant(2026, 9, 14)));
    assert!(standing.weeks.is_empty(), "{:?}", standing.weeks);
    assert_eq!(
        standing
            .sessions
            .last()
            .map(|session| (session.slot.date, session.state.clone())),
        Some((Date::constant(2026, 9, 20), SessionState::ToBePrescribed)),
        "the Sunday ride is still owed, and the Friday was answered"
    );
}

/// **And accounts for nothing on the day a window closes**, because a day that
/// contains the boundary contains moments on both sides of it.
///
/// The gym on Monday the 21st: the week of the 14th closes as that Monday
/// begins and the week of the 21st opens there, so a session the record places
/// only on that day cannot be shown to be either microcycle's. Counting it would
/// spend a week on a session that may have belonged to the week before; leaving
/// it out leaves a session owed that the operator can see he performed, and that
/// is the error he can correct.
#[test]
fn a_session_dated_to_the_day_a_window_closes_accounts_for_neither_microcycle() {
    let standing = corpus::block_on(standing_at(
        Trained::on(vec![Date::constant(2026, 9, 21)]),
        Ridden::of(vec![(
            Date::constant(2026, 9, 16).at(19, 0, 0, 0),
            vec![RideVenue::new("4d302bef", "20 min FTP Test Ride").expect("a venue")],
        )]),
        DayPart::new(Date::constant(2026, 9, 22), PartOfDay::Morning),
    ))
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(standing.commencing, Some(Date::constant(2026, 9, 21)));
    assert_ne!(
        standing.weeks,
        vec![(Date::constant(2026, 9, 14), MicrocycleState::Completed)],
        "the Friday was not trained"
    );
    let monday = standing
        .sessions
        .first()
        .map(|session| (session.slot.date, session.state.clone()));
    assert!(
        matches!(
            monday,
            Some((date, ref state)) if date == Date::constant(2026, 9, 21)
                && *state != SessionState::Performed
        ),
        "the Monday's own slot is not answered by a session dated to that day: {monday:?}"
    );
}

/// **#392: a skipped essential ride takes the Sunday.** The FTP test is the
/// Wednesday's, and skipping it on the Wednesday evening takes the time up to
/// the Friday's gym slot. The Sunday is left, so it rides the test, and the endurance ride
/// is what the week gives up. Riding the test on the Sunday completes the microcycle, so
/// nothing runs again.
#[test]
fn a_skipped_essential_ride_is_ridden_on_the_sunday_instead() {
    let wednesday = DayPart::new(Date::constant(2026, 9, 16), PartOfDay::Evening);
    let monday = DayPart::new(Date::constant(2026, 9, 21), PartOfDay::Evening);
    let (skipped, after) = corpus::block_on(async {
        let (pool, _directory) = autumn_on_the_bike().await?;
        let microcycle = |ridden: Ridden| -> Fallible<_> {
            Ok(Microcycle::new(
                MicrocyclePorts {
                    diary: SqliteDiaryStore::new(pool.clone()),
                    plans: SqlitePlanStore::new(pool.clone(), corpus::zone()?),
                    gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
                    cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
                    gym_performed: Trained::nothing(),
                    cycling_performed: ridden,
                },
                hevy()?,
                peloton()?,
            ))
        };

        let before = microcycle(Ridden::of(Vec::new()))?
            .standing(wednesday)
            .await?;
        let until = before
            .current()
            .and_then(|session| session.closes)
            .ok_or("the Wednesday's window closes")?;
        SqliteDiaryStore::new(pool.clone())
            .record_skip(&Skip::new(wednesday, until, "work dinner")?)
            .await?;

        let ftp_on_the_sunday = Ridden::of(vec![(
            Date::constant(2026, 9, 20).at(9, 0, 0, 0),
            vec![RideVenue::new("4d302bef", "20 min FTP Test Ride")?],
        )]);
        Ok::<_, Box<dyn std::error::Error>>((
            microcycle(Ridden::of(Vec::new()))?
                .standing(wednesday)
                .await?,
            microcycle(ftp_on_the_sunday)?.standing(monday).await?,
        ))
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    // The plan rides only, so the Friday's gym slot comes between and is
    // programmed by nothing.
    let sunday = skipped
        .sessions
        .iter()
        .find(|session| session.slot.discipline == Discipline::Cycling && session.number == 2);
    assert_eq!(
        sunday.map(|session| (
            session.slot.date,
            session.slot.role,
            session.test,
            session.state.clone()
        )),
        Some((
            Date::constant(2026, 9, 20),
            Some(SessionRole::new(Relative::Higher, Relative::Lower)),
            true,
            SessionState::ToBePrescribed
        )),
        "the Sunday rides the FTP test"
    );
    assert!(
        after.reruns.is_empty(),
        "the test was ridden that week, so nothing runs again: {:?}",
        after.weeks
    );
}

/// **A missed essential ride takes the Sunday too** (2026-10-22). The operator
/// did not ride the Wednesday's FTP test and recorded no skip: *"if we get to
/// cycle 2's window and cycle 1 hasn't been done, we should re-prescribe cycling
/// 1."* Read on the Thursday, the Sunday rides the test and `cycling next`
/// prescribes it there; riding it on the Sunday completes the microcycle.
#[test]
fn a_missed_essential_ride_is_ridden_on_the_sunday_instead() {
    let thursday = DayPart::new(Date::constant(2026, 9, 17), PartOfDay::Morning);
    let monday = DayPart::new(Date::constant(2026, 9, 21), PartOfDay::Evening);
    let (on_thursday, due, after) = corpus::block_on(async {
        let (pool, _directory) = autumn_on_the_bike().await?;
        let microcycle = |ridden: Ridden| -> Fallible<_> {
            Ok(Microcycle::new(
                MicrocyclePorts {
                    diary: SqliteDiaryStore::new(pool.clone()),
                    plans: SqlitePlanStore::new(pool.clone(), corpus::zone()?),
                    gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
                    cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
                    gym_performed: Trained::nothing(),
                    cycling_performed: ridden,
                },
                hevy()?,
                peloton()?,
            ))
        };

        let on_thursday = microcycle(Ridden::of(Vec::new()))?
            .standing(thursday)
            .await?;

        let diary = SqliteDiaryStore::new(pool.clone()).diary().await?;
        let bike = Rescheduled::new(
            SqliteCyclingMesocycleStore::new(pool.clone()),
            SqlitePlanStore::new(pool.clone(), corpus::zone()?),
            on_thursday.reschedule(diary.clone()),
        );
        let riding_week = diary
            .training_week(thursday.date, Discipline::Cycling)
            .ok_or("cycling has a week")?;
        let (_, due) = application::cycling::next_ride(
            &bike,
            thursday.date,
            &riding_week,
            &diary,
            &on_thursday.missed,
        )
        .await?;

        let ftp_on_the_sunday = Ridden::of(vec![(
            Date::constant(2026, 9, 20).at(9, 0, 0, 0),
            vec![RideVenue::new("4d302bef", "20 min FTP Test Ride")?],
        )]);
        let after = microcycle(ftp_on_the_sunday)?.standing(monday).await?;
        Ok::<_, Box<dyn std::error::Error>>((on_thursday, due, after))
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    let sunday = on_thursday
        .sessions
        .iter()
        .find(|session| session.slot.discipline == Discipline::Cycling && session.number == 2);
    assert_eq!(
        sunday.map(|session| (
            session.slot.date,
            session.slot.role,
            session.test,
            session.state.clone()
        )),
        Some((
            Date::constant(2026, 9, 20),
            Some(SessionRole::new(Relative::Higher, Relative::Lower)),
            true,
            SessionState::ToBePrescribed
        )),
        "the Sunday rides the FTP test"
    );
    let ride = due
        .ride()
        .map(|next| (next.date, next.ride.at().first().called().to_owned()));
    assert!(
        matches!(
            ride,
            Some((date, ref called))
                if date == Date::constant(2026, 9, 20) && called.contains("FTP")
        ),
        "the prescriber rides the test on the Sunday: {ride:?}"
    );
    assert!(
        after.reruns.is_empty(),
        "the test was ridden that week, so nothing runs again: {:?}",
        after.weeks
    );
}

/// **An open illness stops the walk at the week now has reached** (#674).
///
/// Every session after its start reads taken by it, so every week after reads
/// ended, and until this was held the walk ran on towards the end of the
/// calendar. Ill since the Friday, and asked three weeks later, the week
/// reported is the one that Monday commences.
#[test]
fn an_open_illness_reports_the_week_now_is_in() {
    let standing = corpus::block_on(async {
        let (pool, _directory) = autumn().await?;
        SqliteDiaryStore::new(pool.clone())
            .record_illness(&Illness::new(Date::constant(2026, 9, 18)))
            .await?;

        let microcycle = Microcycle::new(
            MicrocyclePorts {
                diary: SqliteDiaryStore::new(pool.clone()),
                plans: SqlitePlanStore::new(pool.clone(), corpus::zone()?),
                gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
                cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
                gym_performed: Trained::nothing(),
                cycling_performed: Ridden::nothing(),
            },
            hevy()?,
            peloton()?,
        );

        Ok::<_, Box<dyn std::error::Error>>(
            microcycle
                .standing(DayPart::new(
                    Date::constant(2026, 10, 7),
                    PartOfDay::Evening,
                ))
                .await?,
        )
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    assert_eq!(standing.commencing, Some(Date::constant(2026, 10, 5)));
    assert!(
        standing.sessions.iter().all(|session| matches!(
            session.state,
            SessionState::Skipped {
                absence: AbsenceKind::Illness
            } | SessionState::NotPerformed {
                absence: Some(AbsenceKind::Illness)
            }
        )),
        "every session of it is the illness's: {:?}",
        standing.sessions
    );
}

/// Where the plan stands at every part of the day from 7 September to 12
/// October, each walked afresh and each carried on from the part of the day
/// before: the two pairs, one per part of the day.
async fn walked_and_carried_on(
    pool: &SqlitePool,
    term: Option<application::microcycle::Term>,
    gym_performed: Trained,
    cycling_performed: Ridden,
) -> Fallible<Vec<(DayPart, Walked, Walked)>> {
    let walk = Microcycle::new(
        MicrocyclePorts {
            diary: SqliteDiaryStore::new(pool.clone()),
            plans: SqlitePlanStore::new(pool.clone(), corpus::zone()?),
            gym_deliveries: SqlitePrescriptionDeliveryStore::new(pool.clone()),
            cycling_deliveries: SqliteCyclingDeliveryStore::new(pool.clone()),
            gym_performed,
            cycling_performed,
        },
        hevy()?,
        peloton()?,
    );
    let walk = match term {
        Some(term) => walk.within(term),
        None => walk,
    };
    let plans = SqlitePlanStore::new(pool.clone(), corpus::zone()?)
        .plans()
        .await?;
    let diary = SqliteDiaryStore::new(pool.clone()).diary().await?;
    let mut walked = Vec::new();
    let mut ended = None;
    let mut date = Date::constant(2026, 9, 7);
    while date <= Date::constant(2026, 10, 12) {
        for part in [PartOfDay::Morning, PartOfDay::Afternoon, PartOfDay::Evening] {
            let now = DayPart::new(date, part);
            let afresh = walk.standing_after(now, &plans, &diary, None).await?;
            let carried = walk
                .standing_after(now, &plans, &diary, ended.as_ref())
                .await?;
            ended.clone_from(&carried.1);
            walked.push((now, afresh, carried));
        }
        date = date.tomorrow()?;
    }
    Ok(walked)
}

/// A walk's standing and how far it got.
type Walked = (
    application::microcycle::Standing,
    Option<application::microcycle::Ended>,
);

/// Every pair differs where carrying on from the part of the day before
/// changed the walk.
fn differences(walked: &[(DayPart, Walked, Walked)]) -> Vec<String> {
    walked
        .iter()
        .filter(|(_, afresh, carried)| afresh != carried)
        .map(|(now, afresh, carried)| format!("{now:?}: {afresh:?} carried on as {carried:?}"))
        .collect()
}

/// **#830, a new part of the day walks on from where the walk before
/// stopped**, and stands where a walk from the plan's first week does.
///
/// Three autumns, each walked through every part of the day from the week
/// before the plan to three weeks after the test week: one whose test week
/// runs again, one whose missed FTP test is carried to the next Wednesday,
/// and one with an illness still open.
#[test]
fn a_walk_carried_on_from_the_part_of_the_day_before_stands_as_one_afresh() {
    let walked = corpus::block_on(async {
        let rerun = {
            let (pool, _directory) = autumn_tested().await?;
            away_over_the_monday(&pool).await?;
            gym_delivered_for_the_friday(&pool).await?;
            ill_to_the_sunday(&pool).await?;
            walked_and_carried_on(
                &pool,
                None,
                Trained::at(vec![Date::constant(2026, 9, 7).at(19, 0, 0, 0)]),
                Ridden::of(vec![(
                    Date::constant(2026, 9, 16).at(19, 0, 0, 0),
                    vec![RideVenue::new("4d302bef", "20 min FTP Test Ride")?],
                )]),
            )
            .await?
        };
        let carried = {
            let (pool, _directory) = autumn_tested().await?;
            away_over_the_monday(&pool).await?;
            gym_delivered_for_the_friday(&pool).await?;
            walked_and_carried_on(
                &pool,
                Some(autumn_term()?),
                Trained::at(vec![Date::constant(2026, 9, 19).at(10, 0, 0, 0)]),
                Ridden::of(vec![(
                    Date::constant(2026, 9, 16).at(19, 0, 0, 0),
                    vec![RideVenue::new(
                        "725d6185",
                        "45 min Power Zone Endurance Ride",
                    )?],
                )]),
            )
            .await?
        };
        let ill = {
            let (pool, _directory) = autumn().await?;
            SqliteDiaryStore::new(pool.clone())
                .record_illness(&Illness::new(Date::constant(2026, 9, 18)))
                .await?;
            walked_and_carried_on(&pool, None, Trained::nothing(), Ridden::nothing()).await?
        };
        Fallible::Ok([rerun, carried, ill])
    })
    .expect("a runtime is available")
    .expect("the store authors and answers");

    for (autumn, walked) in ["rerun", "carried", "ill"].iter().zip(&walked) {
        assert_eq!(differences(walked), Vec::<String>::new(), "{autumn}");
        assert!(
            walked
                .iter()
                .any(|(_, (standing, _), _)| standing.weeks.len() >= 3),
            "{autumn}: the walk reaches past three ended microcycles"
        );
    }
    let [rerun, carried, _] = &walked;
    assert!(
        rerun
            .iter()
            .any(|(_, (standing, _), _)| !standing.reruns.is_empty()),
        "a week runs again"
    );
    assert!(
        carried
            .iter()
            .any(|(_, (standing, _), _)| standing.missed != domain::planner::Missed::none()),
        "a test is carried"
    );
}
