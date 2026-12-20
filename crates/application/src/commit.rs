//! Committing the next concurrent mesocycle when the one before it ends (#222).
//!
//! **One at a time.** The plan holds what has been committed and nothing past
//! it: each mesocycle is chosen when the one before it ends, because only then
//! is its entry test known. The macrocycle says which
//! ([`Macrocycle::next`]); this reads what it needs to ask, builds both halves
//! and appends them to the plan in force.
//!
//! **Here since #397**, so `fitness next` can be offered by any frontend. It was
//! in `cli` because building a cycling mesocycle read Peloton through the
//! `plan` wizard's code; [`PublishedProgrammes`] is that code's port.

use domain::planner::Arrangement as _;
use std::num::NonZeroU32;

use std::collections::BTreeSet;

use domain::{
    cycling::{CyclingMesocycle, CyclingProvenance, RideVenue},
    gym::exercise::{Exercise, RepsExercise},
    macrocycle::{Chain, Concurrent, Cycling, Gym, Macrocycle, PlannedMacrocycle, Whole},
    normalised::OperatorZone,
    plan::{Mesocycles, Plan, PlanName, Span},
    planner,
    planner::{BlockWeekError, Discipline},
    prescription::{
        Anchor, GymMesocycle, Progression, PublishedSbs, SbsProgramme, SlotFills,
        authored::{Authored, AuthoredSecondary, Shape},
        linear::PrimaryPattern,
        schedule::Skip,
    },
    provider::{ExternalProgramme, MesocycleProvider as _, ProvidedFrom},
    schedule::{DayPart, Diary, Holidays},
};
use jiff::civil::{Date, Weekday};

use crate::{
    GenerationParameterStore, HoldingRides, PlanStore, ProgressionStore, PublishedCycling,
    PublishedProgrammes, RiddenSessionLog, RiddenVenues, SourceError, StandaloneClasses,
    StoreError,
    holding::NoHoldingRide,
    microcycle::Standing,
    published::{self, BuildError, EASIER, HARDER},
    reschedule::ReschedulingPlans,
    substitute,
};

/// Microcycles and cycling sessions in a committed mesocycle: the shape the
/// `plan` wizard asks for by default.
const MICROCYCLES: usize = 4;
const SESSIONS: usize = 2;

/// Why the mesocycle due could not be committed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommitError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Source(#[from] SourceError),
    #[error(transparent)]
    Build(#[from] BuildError),
    #[error(transparent)]
    Holding(#[from] NoHoldingRide),
    /// No version of linear progression had been stored when the plan was
    /// made, and a hold's holding weeks climb by it (#192).
    #[error(
        "no version of linear progression had been stored when this plan was made, at \
         {planned_at}. `fitness init` stores the first"
    )]
    NotDesigned { planned_at: jiff::Timestamp },
    /// The plan does not say what to carry on with.
    #[error("{detail}")]
    NothingToCarryOn { detail: String },
    /// The schedule gives a discipline no day to train on.
    #[error("the schedule gives {discipline} no day of the week as of {at}")]
    NoDay { discipline: Discipline, at: Date },
    /// What the macrocycle chose is not a mesocycle the domain accepts.
    #[error("{detail}")]
    Unbuildable { detail: String },
    /// The gym's week cannot open a macrocycle with its test (#231).
    #[error(transparent)]
    Week(#[from] BlockWeekError),
}

fn unbuildable(error: &impl std::fmt::Display) -> CommitError {
    CommitError::Unbuildable {
        detail: error.to_string(),
    }
}

/// A concurrent mesocycle the macrocycle has chosen, before it is built.
///
/// **Deciding reads only the store and the calendar**, so what is due can
/// always be said. Building it reads the published programmes, which may not
/// answer (§ 36).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    plan: Plan,
    diary: Diary,
    pub concurrent: Concurrent,
    pub span: Span,
    /// What the macrocycle expects to run after it, whose programme gives a
    /// hold its test week (#794). `None` where nothing follows in term.
    after: Option<Cycling>,
    /// Every plan in force, which the cycle of classes is replayed from.
    plans: Vec<Plan>,
}

/// What the operator states when a macrocycle is planned (#231).
///
/// **Nothing the macrocycle already says**: no name, since the plan is named
/// for its macrocycle, and no date, since the macrocycle opens on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opening {
    pub macrocycle: Macrocycle,
    /// The cycling chain it follows to the end of term.
    pub chain: Chain,
    /// The gym programme, which sets the primary's pattern.
    pub programme: PublishedSbs,
    pub lift: RepsExercise,
    /// What the entry test aims the primary at.
    pub asserted: Anchor,
    /// The lift the lighter session runs, with its own programme (#973).
    pub secondary: Option<AuthoredSecondary>,
    pub fills: SlotFills,
}

impl Opening {
    pub const fn pattern(&self) -> PrimaryPattern {
        self.programme.pattern()
    }
}

/// `plan` with `gym` and `cycling` after what it holds.
fn extended(
    plan: &Plan,
    chain: domain::macrocycle::Chain,
    gym: Vec<GymMesocycle>,
    cycling: Vec<CyclingMesocycle>,
) -> Result<Plan, CommitError> {
    fn after<M: Clone + domain::plan::Occupies>(
        held: Option<&domain::plan::Mesocycles<M>>,
        more: Vec<M>,
    ) -> Result<Option<domain::plan::Mesocycles<M>>, CommitError> {
        let all: Vec<M> = held
            .into_iter()
            .flat_map(|side| side.mesocycles().cloned())
            .chain(more)
            .collect();
        if all.is_empty() {
            return Ok(None);
        }
        domain::plan::Mesocycles::new(all)
            .map(Some)
            .map_err(|error| unbuildable(&error))
    }
    Plan::new(
        plan.name().clone(),
        plan.authored_at(),
        after(plan.gym(), gym)?,
        after(plan.cycling(), cycling)?,
    )
    .map(|extended| extended.following(chain))
    .map_err(|error| unbuildable(&error))
}

/// Everything committing reads and writes.
pub struct CommitPorts<P, G, H, R, B> {
    pub plans: P,
    pub parameters: G,
    /// The catalogue a hold's holding weeks are chosen from, and a published
    /// programme's substitutes (#436).
    pub holding: H,
    /// What has been ridden, which a holding week does not offer again, nor a
    /// substitute in the same cycle.
    pub ridden: R,
    pub published: B,
}

/// The use case.
pub struct Committing<P, G, H, R, B> {
    ports: CommitPorts<P, G, H, R, B>,
    zone: OperatorZone,
}

crate::graph::through!(Committing<P, G, H, R, B>);

impl<P, G, H, R, B> Committing<P, G, H, R, B>
where
    P: PlanStore + Clone + Sync,
    G: GenerationParameterStore + ProgressionStore + Sync,
    H: HoldingRides + StandaloneClasses + Sync,
    R: RiddenVenues + RiddenSessionLog + Sync,
    B: PublishedProgrammes + Sync,
{
    pub const fn new(ports: CommitPorts<P, G, H, R, B>, zone: OperatorZone) -> Self {
        Self { ports, zone }
    }

    /// The next concurrent mesocycle, if the one before it has ended.
    ///
    /// `None` while the current one is still running, where no plan is in force
    /// this macrocycle, where the plan states no chain, or where the term has
    /// nothing left.
    ///
    /// Among `plans`, every plan in force as it now stands, as the walk read
    /// them: the plan is not read again (#830).
    #[must_use]
    pub fn due(
        &self,
        now: DayPart,
        holidays: &Holidays,
        standing: &Standing,
        diary: &Diary,
        plans: &[Plan],
    ) -> Option<Due> {
        let macrocycle = Macrocycle::on(now.date, holidays)?;
        let plan = in_force(plans, &macrocycle)?;
        let chain = plan.chain()?;

        // **Due once the plan has run out**, and from the current microcycle if it
        // ran out earlier: a week nothing was committed for is not given back.
        // The current microcycle, not the calendar week, because riding the
        // Sunday session starts the next one that evening (#281).
        let monday = standing
            .commencing
            .unwrap_or_else(|| planner::commencing(now.date));
        let end = plan.span().end();
        if end > monday {
            return None;
        }
        let start = end.max(monday);

        let previous = plan
            .cycling()
            .and_then(|side| side.mesocycles().last())
            .filter(|last| last.start() >= macrocycle.start())
            .and_then(|last| self.cycling_of(last));
        let concurrent = macrocycle.next(chain, previous, start)?;
        let after = macrocycle.following(chain, concurrent, start);
        Some(Due {
            plan,
            diary: diary.clone(),
            concurrent,
            span: Span::new(start, concurrent.weeks()),
            plans: plans.to_vec(),
            after,
        })
    }

    /// Build what is due and add it to the plan.
    ///
    /// # Errors
    ///
    /// [`CommitError`] if a published programme or the store cannot be read, or
    /// if what the macrocycle chose will not build. Nothing is written unless
    /// both halves built.
    pub async fn commit(&self, due: &Due) -> Result<(), CommitError> {
        let (gym, cycling) = self
            .build(
                &due.plan,
                &due.plans,
                &due.diary,
                due.concurrent,
                due.span.start(),
                due.after,
            )
            .await?;
        Ok(self
            .ports
            .plans
            .commit(due.plan.name(), &gym, &cycling)
            .await?)
    }

    /// The macrocycle as planned (#789): what is committed, then every
    /// mesocycle the macrocycle would choose after it, built as committing
    /// builds them and written nowhere (#742).
    ///
    /// **What it should be as of now, not what it will be.** A mesocycle is
    /// still committed only when the one before it is finished, and a missed
    /// test moved into the next week shortens the one after it (operator,
    /// 2026-11-09), so the planned ones are projected again on every call.
    ///
    /// `None` where no plan following a chain is in force this macrocycle.
    ///
    /// # Errors
    ///
    /// [`CommitError`] if the plan cannot be read, or a mesocycle the
    /// macrocycle would choose will not build.
    pub async fn planned(
        &self,
        now: DayPart,
        holidays: &Holidays,
        standing: &Standing,
        diary: &Diary,
    ) -> Result<Option<PlannedMacrocycle>, CommitError> {
        if Macrocycle::on(now.date, holidays).is_none() {
            return Ok(None);
        }
        let plans =
            ReschedulingPlans::new(self.ports.plans.clone(), standing.reschedule(diary.clone()))
                .plans()
                .await?;
        self.planned_among(now, holidays, standing, diary, &plans)
            .await
    }

    /// The macrocycle `now` falls in, as [`Self::planned`] plans it, among
    /// `plans`, every plan in force as it now stands: for a reader that read
    /// them already, as the walk does (#817).
    ///
    /// # Errors
    ///
    /// [`CommitError`] if a mesocycle the macrocycle would choose will not
    /// build.
    pub async fn planned_among(
        &self,
        now: DayPart,
        holidays: &Holidays,
        standing: &Standing,
        diary: &Diary,
        plans: &[Plan],
    ) -> Result<Option<PlannedMacrocycle>, CommitError> {
        let Some(macrocycle) = Macrocycle::on(now.date, holidays) else {
            return Ok(None);
        };
        let monday = standing
            .commencing
            .unwrap_or_else(|| planner::commencing(now.date));
        self.planned_in(macrocycle, monday, diary, plans).await
    }

    /// The macrocycle after the one `now` falls in, as [`Self::planned`]
    /// plans it (#231): `None` where it has no plan following a chain yet.
    ///
    /// # Errors
    ///
    /// [`CommitError`] if a mesocycle the macrocycle would choose will not
    /// build.
    pub async fn planned_after(
        &self,
        now: DayPart,
        holidays: &Holidays,
        standing: &Standing,
        diary: &Diary,
        plans: &[Plan],
    ) -> Result<Option<PlannedMacrocycle>, CommitError> {
        let Some(macrocycle) =
            Macrocycle::on(now.date, holidays).and_then(|current| current.after(holidays))
        else {
            return Ok(None);
        };
        let monday = standing
            .commencing
            .unwrap_or_else(|| planner::commencing(now.date));
        self.planned_in(macrocycle, monday, diary, plans).await
    }

    /// `macrocycle` as planned among `plans`, while the microcycle commencing
    /// on `monday` is current.
    async fn planned_in(
        &self,
        macrocycle: Macrocycle,
        monday: Date,
        diary: &Diary,
        plans: &[Plan],
    ) -> Result<Option<PlannedMacrocycle>, CommitError> {
        let Some(mut plan) = in_force(plans, &macrocycle) else {
            return Ok(None);
        };
        let Some(chain) = plan.chain() else {
            return Ok(None);
        };
        let mut start = plan.span().end().max(monday);
        let mut previous = plan
            .cycling()
            .and_then(|side| side.mesocycles().last())
            .filter(|last| last.start() >= macrocycle.start())
            .and_then(|last| self.cycling_of(last));
        while let Some(concurrent) = macrocycle.next(chain, previous, start) {
            let after = macrocycle.following(chain, concurrent, start);
            let (gym, cycling) = self
                .build(&plan, plans, diary, concurrent, start, after)
                .await?;
            plan = extended(&plan, chain, gym, cycling)?;
            previous = Some(concurrent.cycling());
            start = weeks_after(start, concurrent.weeks())?;
        }
        Ok(Some(PlannedMacrocycle::new(macrocycle, plan, monday)))
    }

    /// The plan for a macrocycle, as it is planned (#231): its first
    /// mesocycle, a test week in both disciplines, and the chain it follows.
    /// What comes after the test week is projected and committed as for every
    /// plan, so it is not written here.
    ///
    /// **The test week is the one a hold with nothing held is**, so the gym's
    /// is its programme's own test of the primary (and the secondary, where
    /// there is one), and cycling's the test week of the programme that runs
    /// after it (#794).
    ///
    /// # Errors
    ///
    /// [`CommitError`] if the schedule gives the gym no week to test in or
    /// cycling no day, linear progression has never been stored, a published
    /// programme cannot be read, or what the answers make will not build.
    pub async fn opening(
        &self,
        opening: &Opening,
        diary: &Diary,
        authored_at: jiff::Timestamp,
    ) -> Result<Plan, CommitError> {
        let macrocycle = opening.macrocycle;
        let start = macrocycle.start();
        let concurrent = Concurrent::hold(0);
        let after = macrocycle.following(opening.chain, concurrent, start);

        let (week, _) = diary.block_week(start)?;
        let programme = opening.programme.programme();
        let (gym_start, test) = gym_shapes(concurrent.gym(), start, programme.clone(), None)?
            .into_iter()
            .next()
            .ok_or_else(|| unbuildable(&"a test week is one week"))?;
        let test = match test {
            Shape::Test {
                reps, programme, ..
            } => Shape::Test {
                reps,
                programme,
                asserted: Some(opening.asserted),
            },
            other => other,
        };
        let gym = self
            .gym_week(
                authored_at,
                diary,
                Authored {
                    start: gym_start,
                    pattern: opening.pattern(),
                    primary_exercise: Exercise::Reps(opening.lift),
                    week,
                    shape: test,
                    secondary: opening.secondary.clone(),
                },
                opening.fills.clone(),
            )
            .await?;

        let riding_days = cycling_weekdays(diary, start)?;
        let which = after
            .and_then(PublishedCycling::of)
            .or_else(|| {
                opening
                    .chain
                    .mesocycles()
                    .first()
                    .copied()
                    .and_then(PublishedCycling::of)
            })
            .ok_or_else(|| CommitError::NothingToCarryOn {
                detail: "nothing says which programme gives the entry test".to_owned(),
            })?;
        let cycling = self.test_week(which, start, &riding_days).await?;

        Plan::new(
            PlanName::from(&macrocycle),
            authored_at,
            Some(Mesocycles::new(vec![gym]).map_err(|error| unbuildable(&error))?),
            Some(Mesocycles::new(vec![cycling]).map_err(|error| unbuildable(&error))?),
        )
        .map(|plan| plan.following(opening.chain))
        .map_err(|error| unbuildable(&error))
    }

    /// Both halves of a concurrent mesocycle starting on `start`, built after
    /// `plan` and written nowhere.
    async fn build(
        &self,
        plan: &Plan,
        plans: &[Plan],
        diary: &Diary,
        concurrent: Concurrent,
        start: Date,
        after: Option<Cycling>,
    ) -> Result<(Vec<GymMesocycle>, Vec<CyclingMesocycle>), CommitError> {
        let mut cycling = Vec::new();
        for built in self
            .cycling_side(plan, diary, concurrent.cycling(), start, after)
            .await?
        {
            cycling.push(
                self.rotated(built, concurrent.cycling(), plan, plans)
                    .await?,
            );
        }
        // **The gym runs the same weeks as the bike** (#732): a selection's
        // positions in the whole programme, each the week of the chart it falls
        // on, so the two reach their troughs together.
        let positions = match concurrent.cycling() {
            Cycling::Selection { .. } => cycling
                .first()
                .and_then(CyclingMesocycle::provided_from)
                .map(|provided| provided.microcycles().collect::<Vec<u32>>()),
            _ => None,
        };
        let gym = self
            .gym_side(plan, diary, concurrent.gym(), start, positions.as_deref())
            .await?;
        Ok((gym, cycling))
    }

    /// Which cycling mesocycle a committed one is ([`cycling_kind`]).
    fn cycling_of(&self, mesocycle: &CyclingMesocycle) -> Option<Cycling> {
        cycling_kind(mesocycle, |programme| self.ports.published.which(programme))
    }

    /// `built` on substitutes where it is not its kind's first round in the
    /// cycle (#436), and as published where it is.
    ///
    /// **After the test is put in, not before**: the substitution leaves a
    /// session of two classes as it is, so Base 2's test week keeps its test.
    ///
    /// **The history is every plan's**, `plan` standing for the stored plan of
    /// its name: a cycle runs across macrocycles, and the plan being projected
    /// holds mesocycles nothing has stored yet.
    async fn rotated(
        &self,
        built: CyclingMesocycle,
        kind: Cycling,
        plan: &Plan,
        plans: &[Plan],
    ) -> Result<CyclingMesocycle, CommitError> {
        let start = built.start();
        let mut held: Vec<&CyclingMesocycle> = plans
            .iter()
            .filter(|other| other.name() != plan.name())
            .chain(std::iter::once(plan))
            .filter_map(Plan::cycling)
            .flat_map(domain::plan::Mesocycles::mesocycles)
            .filter(|mesocycle| mesocycle.start() < start)
            .collect();
        held.sort_by_key(|mesocycle| mesocycle.start());
        let history: Vec<(Cycling, Date)> = held
            .iter()
            .filter_map(|mesocycle| {
                self.cycling_of(mesocycle)
                    .map(|kind| (kind, mesocycle.start()))
            })
            .collect();
        let Some(round) = substitute::round(&history, kind, start) else {
            return Ok(built);
        };
        if round.number == 1 {
            return Ok(built);
        }

        // Planned in this cycle, and ridden in it: neither is offered again.
        let mut taken: BTreeSet<RideVenue> = held
            .iter()
            .filter(|mesocycle| mesocycle.start() >= round.since)
            .flat_map(|mesocycle| mesocycle.microcycles().iter())
            .flat_map(|week| week.rides().values())
            .flat_map(|ride| ride.at().iter().cloned())
            .collect();
        taken.extend(
            self.ports
                .ridden
                .ridden_between(round.since, start)
                .await?
                .into_iter()
                .flat_map(|ridden| ridden.at),
        );
        Ok(substitute::substituted(&built, &self.ports.holding, &mut taken).await?)
    }

    /// The gym's half: SBS, or a hold's linear holding weeks and its test week.
    ///
    /// **What does not change is carried from the mesocycle before**: the lift,
    /// its slot, the accessories filling the rest, and the published programme.
    /// The plan was stated once; nothing here asks again.
    ///
    /// `positions` are the weeks a selection runs, counted through cycles of
    /// the chart taken end to end: 1-2-3-6-7-8 runs chart weeks 1-2-3-2-3-4.
    async fn gym_side(
        &self,
        plan: &Plan,
        diary: &Diary,
        gym: Gym,
        start: Date,
        positions: Option<&[u32]>,
    ) -> Result<Vec<GymMesocycle>, CommitError> {
        let before = plan
            .gym()
            .and_then(|side| side.mesocycles().last())
            .ok_or_else(|| CommitError::NothingToCarryOn {
                detail: "the plan holds no gym mesocycle to carry on from".to_owned(),
            })?;
        let programme = published_from(before).ok_or_else(|| CommitError::NothingToCarryOn {
            detail: "the last gym mesocycle names no published programme to carry on with"
                .to_owned(),
        })?;
        let shapes = gym_shapes(gym, start, programme, positions)?;

        let mut built = Vec::with_capacity(shapes.len());
        for (at, shape) in shapes {
            let week = diary
                .training_week(at, Discipline::Gym)
                .ok_or(CommitError::NoDay {
                    discipline: Discipline::Gym,
                    at,
                })?;
            // **The secondary lift is carried as the primary is** (#973), to
            // the shapes that run one: a test week tests it, a cycle takes it
            // through its own programme, and a recovery rests it on its own
            // programme's easiest day.
            let shape_takes_secondary = matches!(
                shape,
                Shape::Test { .. } | Shape::Provided { .. } | Shape::Recovery { .. }
            );
            let answers = Authored {
                start: at,
                pattern: before.primary(),
                primary_exercise: before.primary_exercise(),
                week,
                shape,
                secondary: before
                    .secondary()
                    .cloned()
                    .filter(|_| shape_takes_secondary)
                    .map(|lift| domain::prescription::AuthoredSecondary {
                        lift,
                        asserted: None,
                    }),
            };
            built.push(
                self.gym_week(plan.authored_at(), diary, answers, before.fills().clone())
                    .await?,
            );
        }
        Ok(built)
    }

    /// One gym mesocycle built from `answers`, losing the days the diary
    /// takes out of its window.
    ///
    /// **Linear progression as it stood when the plan was made**, because what
    /// is committed is part of the plan and was planned with it (#192); the
    /// scales are the start's (#450).
    async fn gym_week(
        &self,
        planned_at: jiff::Timestamp,
        diary: &Diary,
        answers: Authored,
        fills: SlotFills,
    ) -> Result<GymMesocycle, CommitError> {
        let (_, linear) = self
            .ports
            .parameters
            .linear_at(planned_at)
            .await?
            .ok_or(CommitError::NotDesigned { planned_at })?;
        let scales = self.ports.parameters.scales_on(answers.start).await?;
        let skips: Vec<Skip> = answers.window().map_or_else(Vec::new, |(from, until)| {
            diary
                .unavailable(from, until, Discipline::Gym)
                .into_iter()
                .map(Skip::day)
                .collect()
        });
        domain::prescription::authored::mesocycle(
            answers,
            fills,
            &skips,
            self.zone.as_time_zone(),
            &linear,
            &scales,
        )
        .map_err(|error| unbuildable(&error))
    }

    /// The cycling half of a recovery mesocycle (#336): the recovery week of
    /// the programme the last cycling mesocycle was taken from, its first
    /// deload, every week.
    async fn recovery_side(
        &self,
        plan: &Plan,
        weeks: u32,
        start: Date,
        riding_days: &[Weekday],
    ) -> Result<Vec<CyclingMesocycle>, CommitError> {
        let published = &self.ports.published;
        let nothing = || CommitError::NothingToCarryOn {
            detail: "the plan's last cycling mesocycle names no published programme \
                             to recover with"
                .to_owned(),
        };
        let which = self.programme_in_force(plan).ok_or_else(nothing)?;
        let read = published.read(which).await?;
        let week = read.recovery_week(SESSIONS).ok_or_else(|| {
            CommitError::Source(SourceError::Malformed {
                detail: format!("{} provides no recovery week", read.from.name()),
            })
        })?;
        let weeks = usize::try_from(weeks).map_err(|error| unbuildable(&error))?;
        Ok(vec![published::provided_week(
            CyclingProvenance::Recovery(read.from),
            start,
            &week,
            weeks,
            riding_days,
        )?])
    }

    /// The programme the plan's last cycling mesocycle was given by, whatever
    /// kind of week it gave.
    fn programme_in_force(&self, plan: &Plan) -> Option<PublishedCycling> {
        let last = plan.cycling()?.mesocycles().last()?;
        let programme = match last.provenance() {
            CyclingProvenance::Provided(programme)
            | CyclingProvenance::Recovery(programme)
            | CyclingProvenance::Test(programme) => programme,
            CyclingProvenance::Assembled => return None,
        };
        self.ports.published.which(programme)
    }

    /// Whose test week a hold ends in (#794): the programme that runs after
    /// it, and where nothing does in term, the one in force.
    fn testing(&self, plan: &Plan, after: Option<Cycling>) -> Option<PublishedCycling> {
        after
            .and_then(PublishedCycling::of)
            .or_else(|| self.programme_in_force(plan))
            .or_else(|| {
                plan.chain()
                    .and_then(|chain| chain.mesocycles().first().copied())
                    .and_then(PublishedCycling::of)
            })
    }

    /// The cycling half of a hold: its holding weeks, then the test week of the
    /// programme that runs after it (#794).
    async fn hold_side(
        &self,
        plan: &Plan,
        holding: u32,
        start: Date,
        riding_days: &[Weekday],
        after: Option<Cycling>,
    ) -> Result<Vec<CyclingMesocycle>, CommitError> {
        let mut built = Vec::new();
        if let Some(weeks) = NonZeroU32::new(holding) {
            built.push(
                crate::holding::weeks(
                    &self.ports.holding,
                    &self.ports.ridden,
                    start,
                    weeks,
                    HARDER,
                    EASIER,
                )
                .await?,
            );
        }
        let which = self
            .testing(plan, after)
            .ok_or_else(|| CommitError::NothingToCarryOn {
                detail: "nothing says which programme gives this hold its test week".to_owned(),
            })?;
        built.push(
            self.test_week(which, weeks_after(start, holding)?, riding_days)
                .await?,
        );
        Ok(built)
    }

    /// The test week `which` provides, from `at`.
    async fn test_week(
        &self,
        which: PublishedCycling,
        at: Date,
        riding_days: &[Weekday],
    ) -> Result<CyclingMesocycle, CommitError> {
        let testing = self.ports.published.read(which).await?;
        let week = testing.test_week(SESSIONS).ok_or_else(|| {
            CommitError::Source(SourceError::Malformed {
                detail: format!("{} provides no test week", testing.from.name()),
            })
        })?;
        Ok(published::provided_week(
            CyclingProvenance::Test(testing.from),
            at,
            &week,
            1,
            riding_days,
        )?)
    }

    /// The cycling half: a published mesocycle, a hold's holding weeks and the
    /// test week of the programme after it, or the recovery week of the
    /// programme the term ended on.
    async fn cycling_side(
        &self,
        plan: &Plan,
        diary: &Diary,
        cycling: Cycling,
        start: Date,
        after: Option<Cycling>,
    ) -> Result<Vec<CyclingMesocycle>, CommitError> {
        let riding_days = cycling_weekdays(diary, start)?;
        let published = &self.ports.published;

        let (which, half) = match cycling {
            Cycling::Recovery => {
                return self
                    .recovery_side(plan, cycling.weeks(), start, &riding_days)
                    .await;
            }
            Cycling::Hold { holding } => {
                return self
                    .hold_side(plan, holding, start, &riding_days, after)
                    .await;
            }
            Cycling::Selection { of, weeks } => {
                let which = match of {
                    Whole::Base => PublishedCycling::Base,
                    Whole::Peak => PublishedCycling::Peak,
                };
                let read = published.read(which).await?;
                let wanted = usize::try_from(weeks).map_err(|error| unbuildable(&error))?;
                let answer = read.selection(wanted, SESSIONS).ok_or_else(|| {
                    CommitError::Source(SourceError::Malformed {
                        detail: format!(
                            "{} offers no {weeks} weeks with one trough",
                            read.from.name()
                        ),
                    })
                })?;
                let built = published::build(start, &read, &answer.weeks, &riding_days)?;
                if of == Whole::Base {
                    return Ok(vec![published::ending_in_a_test(&built, &read)?]);
                }
                return Ok(vec![built]);
            }
            Cycling::Base1 => (PublishedCycling::Base, 0),
            Cycling::Base2 => (PublishedCycling::Base, 1),
            Cycling::Build => (PublishedCycling::Build, 0),
            Cycling::Peak1 => (PublishedCycling::Peak, 0),
            Cycling::Peak2 => (PublishedCycling::Peak, 1),
        };

        let read = published.read(which).await?;
        let offered = read.mesocycles(MICROCYCLES, SESSIONS);
        let answer = offered
            .get(half)
            .and_then(|one| one.answer.as_ref())
            .ok_or_else(|| {
                CommitError::Source(SourceError::Malformed {
                    detail: format!(
                        "{} offers no {cycling} of {MICROCYCLES} weeks",
                        read.from.name()
                    ),
                })
            })?;
        let built = published::build(start, &read, &answer.weeks, &riding_days)?;

        if cycling == Cycling::Base2 {
            return Ok(vec![published::ending_in_a_test(&built, &read)?]);
        }
        Ok(vec![built])
    }
}

/// The macrocycle to plan next (#231): the one `today` falls in, if it opens
/// this week and has no plan, otherwise the one after it, if that has none.
///
/// **Never one already under way**, because its opening test week would be
/// behind it: a macrocycle is planned before its first Monday, or on it.
#[must_use]
pub fn to_plan(today: Date, holidays: &Holidays, plans: &[Plan]) -> Option<Macrocycle> {
    let current = Macrocycle::on(today, holidays)?;
    let monday = planner::commencing(today);
    [Some(current), current.after(holidays)]
        .into_iter()
        .flatten()
        .find(|macrocycle| macrocycle.start() >= monday && in_force(plans, macrocycle).is_none())
}

/// The plan this macrocycle is following: the latest to start inside it.
fn in_force(plans: &[Plan], macrocycle: &Macrocycle) -> Option<Plan> {
    plans
        .iter()
        .filter(|plan| {
            let start = plan.span().start();
            start >= macrocycle.start() && start <= macrocycle.last()
        })
        .max_by_key(|plan| plan.span().start())
        .cloned()
}

/// Which cycling mesocycle a committed one is, from where it was taken.
///
/// A mesocycle assembled here is a hold's holding weeks; a programme's test
/// week is a hold with nothing held. `which` names the published programme a
/// provenance points at.
pub fn cycling_kind(
    mesocycle: &CyclingMesocycle,
    which: impl Fn(&ExternalProgramme) -> Option<PublishedCycling>,
) -> Option<Cycling> {
    match mesocycle.provenance() {
        CyclingProvenance::Recovery(_) => return Some(Cycling::Recovery),
        CyclingProvenance::Test(_) => return Some(Cycling::Hold { holding: 0 }),
        CyclingProvenance::Provided(_) | CyclingProvenance::Assembled => {}
    }
    let Some(provided) = mesocycle.provided_from() else {
        let holding = u32::try_from(mesocycle.duration_weeks()).ok()?;
        return Some(Cycling::Hold { holding });
    };
    let microcycles: Vec<u32> = provided.microcycles().collect();
    let second_half = microcycles.first().is_some_and(|first| *first > 4);
    let weeks = u32::try_from(microcycles.len()).ok()?;
    // Weeks from both halves are a selection of the whole (#732), and so is
    // any length but a half's own once weeks may be dropped or doubled (#970).
    let whole = weeks != Cycling::Peak1.weeks()
        || (microcycles.iter().any(|week| *week <= 4) && microcycles.iter().any(|week| *week > 4));
    match which(provided.programme())? {
        PublishedCycling::Base if whole => Some(Cycling::Selection {
            of: Whole::Base,
            weeks,
        }),
        PublishedCycling::Peak if whole => Some(Cycling::Selection {
            of: Whole::Peak,
            weeks,
        }),
        PublishedCycling::Build => Some(Cycling::Build),
        PublishedCycling::Base if second_half => Some(Cycling::Base2),
        PublishedCycling::Base => Some(Cycling::Base1),
        PublishedCycling::Peak if second_half => Some(Cycling::Peak2),
        PublishedCycling::Peak => Some(Cycling::Peak1),
    }
}

/// The gym's weeks for a concurrent mesocycle, each with the shape it is
/// authored as: SBS, a hold's linear holding weeks and its test week, or the
/// recovery mesocycle.
///
/// `positions` are the weeks a selection runs, counted through cycles of the
/// chart taken end to end: 1-2-3-6-7-8 runs chart weeks 1-2-3-2-3-4, and a
/// doubled bike week doubles the chart week it falls on, so 1-2-3-4-5-6-6-7-8
/// runs 1-2-3-4-1-2-2-3-4.
fn gym_shapes(
    gym: Gym,
    start: Date,
    programme: ExternalProgramme,
    positions: Option<&[u32]>,
) -> Result<Vec<(Date, Shape)>, CommitError> {
    let sbs = Gym::Sbs.weeks();
    let provider = SbsProgramme::of(programme.clone()).map_err(|error| unbuildable(&error))?;
    // **The programme's own sessions, not the week's** (#231): a one-day
    // programme runs one, and a secondary's programme runs the other.
    let sessions = provider.chart().sessions();
    let gives =
        |what: &str| unbuildable(&format!("{} gives no {what}", provider.programme().name()));
    Ok(match gym {
        Gym::Sbs => {
            let from = match positions {
                None => {
                    let weeks = usize::try_from(sbs).map_err(|error| unbuildable(&error))?;
                    provider
                        .mesocycles(weeks, sessions)
                        .into_iter()
                        .next()
                        .ok_or_else(|| gives("mesocycle of four weeks"))?
                }
                Some(positions) => ProvidedFrom::new(
                    programme,
                    positions
                        .iter()
                        .map(|position| {
                            position.saturating_sub(1).checked_rem(sbs).unwrap_or(0) + 1
                        })
                        .collect(),
                )
                .map_err(|error| unbuildable(&error))?,
            };
            vec![(start, Shape::Provided { from })]
        }
        Gym::Hold { holding } => {
            provider
                .test_week(sessions)
                .ok_or_else(|| gives("test week"))?;
            let test = Shape::Test {
                reps: domain::measure::RepCount::new(1).map_err(|error| unbuildable(&error))?,
                programme: Some(programme),
                asserted: None,
            };
            match holding {
                0 => vec![(start, test)],
                weeks => vec![
                    (
                        start,
                        Shape::Linear {
                            gating: HARDER,
                            weeks,
                        },
                    ),
                    (weeks_after(start, weeks)?, test),
                ],
            }
        }
        Gym::Recovery => {
            provider
                .recovery_week(sessions)
                .ok_or_else(|| gives("recovery week"))?;
            vec![(
                start,
                Shape::Recovery {
                    programme,
                    weeks: gym.weeks(),
                },
            )]
        }
    })
}

/// The published programme a gym mesocycle was taken from.
fn published_from(mesocycle: &GymMesocycle) -> Option<ExternalProgramme> {
    match mesocycle {
        GymMesocycle::Recovery(recovery) => Some(recovery.programme().clone()),
        GymMesocycle::Test(test) => test.programme().cloned(),
        GymMesocycle::Progression(Progression::Provided { from, .. }) => {
            Some(from.programme().clone())
        }
        GymMesocycle::Progression(_) => None,
    }
}

/// Which weekdays the schedule gives cycling, as of the start date.
///
/// **The schedule says which days are cycling's, and the programme says which
/// session each rides.**
///
/// # Errors
///
/// [`CommitError::NoDay`] where the schedule says nothing about the date, or
/// gives cycling no day.
pub fn cycling_weekdays(diary: &Diary, start: Date) -> Result<Vec<Weekday>, CommitError> {
    diary.riding_days(start).map_err(|_| CommitError::NoDay {
        discipline: Discipline::Cycling,
        at: start,
    })
}

/// The Monday `weeks` after this one.
fn weeks_after(date: Date, weeks: u32) -> Result<Date, CommitError> {
    date.checked_add(jiff::Span::new().weeks(i64::from(weeks)))
        .map_err(|error| unbuildable(&error))
}
