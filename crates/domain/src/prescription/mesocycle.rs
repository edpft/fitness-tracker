//! What a mesocycle is: a test, or a progression.
//!
//! **Two levels, because there are two questions** (decision 0013). The first is
//! whether this mesocycle measures or progresses — a test belongs to neither
//! neighbour and climbs nothing, so it is not a degenerate progression but the
//! other thing a mesocycle can be. The second only arises once the answer is
//! "progresses": how it progresses.
//!
//! ```text
//! GymMesocycle ─┬─ Test         one week, no ladder, a maximum
//!               └─ Progression ─┬─ Linear              a fixed increment a week
//!                               ├─ BlockPeriodisation  phases to a planned endpoint
//!                               └─ Sbs                 a published chart
//! ```
//!
//! Flattening these into one enum would put `Linear` and `Test` side by side and
//! lose the fact that the first two share an entry test, an anchor and a primary
//! that climbs, while a test shares none of it.
//!
//! **It was `Programme` until 2026-09-06**, and the level was wrong rather than
//! the shape. The operator's hierarchy is
//! `macrocycle → plan → programme → mesocycle → microcycle → session`: what this
//! type holds is four weeks of one discipline, which is a mesocycle, and a
//! *programme* is the set of them one discipline runs inside a plan. The enum
//! below was `Periodisation` in the same move — block periodisation is one way
//! of progressing rather than the category all of them belong to.
//!
//! **And `Mesocycle` until 2026-09-24** (#224). The hierarchy is now
//! `macrocycle → phase → mesocycle → microcycle → session`, and the mesocycle
//! at that level is the concurrent one: a gym mesocycle and a cycling
//! mesocycle together ([`crate::plan::Mesocycle`]). This is the gym's half.
//!
//! **`Sbs` is a name still owed a replacement.** It labels the method after the
//! publisher of one chart, where its siblings are named for what they do — and
//! the operator, 2026-09-06, on there being other SBS programmes: *Squat 2x Int*
//! is an external programme providing mesocycles, exactly as *Peak Your Power
//! Zones* is. What this variant really is, is a progression taken from such a
//! programme rather than derived here.
//!
//! **The discriminant is not a type.** [`linear`](super::linear) records why:
//! selecting a template is selecting among mesocycle types, so a `Template`
//! enum beside this one would be a second copy of the same distinction, free to
//! disagree with it. What the store needs is a stable string, and
//! [`GymMesocycle::template`] derives it from the variant in force.

use std::borrow::Cow;

use crate::{
    gym::exercise::Exercise,
    measure::RepCount,
    planner::SessionRole,
    prescription::{
        block::{BlockPeriodisation, BlockWeek, WeekPlan},
        linear::{Linear, PrimaryPattern, SlotFills},
        recovery::Recovery,
        sbs::{Sbs, chart},
        schedule::{Calendar, WeekIndex, WeekKind},
        secondary::Secondary,
    },
    provider::ProvidedFrom,
};

/// What was authored: one programme, of whichever kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GymMesocycle {
    Test(crate::prescription::test::Test),
    Progression(Progression),
    /// The transition's: the provider's recovery session, twice a week (#336).
    Recovery(Recovery),
}

/// A programme that progresses a lift, by one of the two models.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progression {
    Linear(Linear),
    BlockPeriodisation(BlockPeriodisation),
    /// Taken from an external programme rather than derived here.
    ///
    /// **Not a third way of deriving a progression — the case where we derive
    /// none.** Linear climbs at a rate and block periodisation computes its
    /// phases; this reads its loads off a table somebody else published, and
    /// what moves week to week is the *maximum* rather than a position on a
    /// ladder (decision 0024).
    ///
    /// **It was `Sbs` until 2026-09-06**, which named the variant after the
    /// publisher of one chart where its siblings are named for what they do. The
    /// operator, 2026-09-06, on there being other SBS programmes: *Squat 2x Int*
    /// is an external programme providing mesocycles in the same way *Peak Your
    /// Power Zones* is. Which external programme is a fact about this mesocycle,
    /// not a variant of this enum.
    ///
    /// **The payload is still the SBS cycle**, so the convergence the rename
    /// implies has not happened yet: a provided cycling mesocycle is a different
    /// type today, and whether the two collapse into one is settled by building
    /// both and looking rather than by predicting.
    Provided {
        /// Which microcycles of which external programme this is.
        from: ProvidedFrom,
        cycle: Sbs,
    },
}

impl GymMesocycle {
    /// The stable key. Persisted, so it outlives a rename.
    pub const fn template(&self) -> &'static str {
        match self {
            Self::Test(_) => "test",
            Self::Progression(periodisation) => periodisation.template(),
            Self::Recovery(_) => "recovery",
        }
    }

    pub const fn fills(&self) -> &SlotFills {
        match self {
            Self::Test(test) => test.fills(),
            Self::Progression(periodisation) => periodisation.fills(),
            Self::Recovery(recovery) => recovery.fills(),
        }
    }

    /// The chart its primary follows: the recorded programme's, where it is
    /// one of SBS's. `None` for a progression derived here and for a test
    /// nobody published.
    ///
    /// # Errors
    ///
    /// [`super::InvalidSbs::Unpublished`] for a programme this build does not
    /// hold.
    pub fn chart(&self) -> Result<Option<super::SbsChart>, super::InvalidSbs> {
        let programme = match self {
            Self::Progression(Progression::Provided { from, .. }) => Some(from.programme()),
            Self::Test(test) => test.programme(),
            Self::Recovery(recovery) => Some(recovery.programme()),
            Self::Progression(Progression::Linear(_) | Progression::BlockPeriodisation(_)) => None,
        };
        programme.map(super::PublishedSbs::chart_of).transpose()
    }

    /// The same mesocycle with its fills as changed on a date (#454).
    #[must_use]
    pub fn changed_on(mut self, changes: &super::FillChanges, date: jiff::civil::Date) -> Self {
        let fills = changes.apply(self.fills(), date);
        *self.fills_mut() = fills;
        self
    }

    const fn fills_mut(&mut self) -> &mut SlotFills {
        match self {
            Self::Test(test) => test.fills_mut(),
            Self::Progression(periodisation) => periodisation.fills_mut(),
            Self::Recovery(recovery) => recovery.fills_mut(),
        }
    }

    pub const fn calendar(&self) -> &Calendar {
        match self {
            Self::Test(test) => test.calendar(),
            Self::Progression(periodisation) => periodisation.calendar(),
            Self::Recovery(recovery) => recovery.calendar(),
        }
    }

    /// The same mesocycle on another calendar of the same length (#177).
    #[must_use]
    pub fn recalendared(&self, calendar: Calendar) -> Self {
        match self {
            Self::Test(test) => Self::Test(test.recalendared(calendar)),
            Self::Progression(periodisation) => {
                Self::Progression(periodisation.recalendared(calendar))
            }
            Self::Recovery(recovery) => Self::Recovery(recovery.recalendared(calendar)),
        }
    }

    /// The slot this programme's primary lift fills.
    ///
    /// For a test that is the lift being tested, which is the *next*
    /// programme's primary rather than the predecessor's.
    pub const fn primary(&self) -> PrimaryPattern {
        match self {
            Self::Test(test) => test.primary(),
            Self::Progression(periodisation) => periodisation.primary(),
            Self::Recovery(recovery) => recovery.primary(),
        }
    }

    pub const fn primary_exercise(&self) -> Exercise {
        match self {
            Self::Test(test) => test.primary_exercise(),
            Self::Progression(periodisation) => periodisation.primary_exercise(),
            Self::Recovery(recovery) => recovery.primary_exercise(),
        }
    }

    /// The lift the lighter session runs in place of the primary, where it
    /// runs one (#973).
    pub fn secondary(&self) -> Option<&Secondary> {
        match self {
            Self::Test(test) => test.secondary(),
            Self::Progression(Progression::Provided { cycle, .. }) => cycle.secondary(),
            Self::Recovery(recovery) => recovery.secondary(),
            Self::Progression(Progression::Linear(_) | Progression::BlockPeriodisation(_)) => None,
        }
    }

    /// The same mesocycle with a secondary lift on its lighter session.
    ///
    /// # Errors
    ///
    /// [`InconsistentMesocycle`] where the secondary does not fill its slot or
    /// has no programme to follow, or where this mesocycle is a linear
    /// progression or a block, which run none.
    pub fn with_secondary(
        self,
        secondary: Secondary,
        asserted: Option<crate::prescription::Anchor>,
    ) -> Result<Self, InconsistentMesocycle> {
        match self {
            Self::Test(test) => Ok(Self::Test(test.with_secondary(secondary, asserted)?)),
            Self::Progression(Progression::Provided { from, cycle }) => {
                if asserted.is_some() {
                    return Err(InconsistentMesocycle::SecondaryAssertsOutsideATest);
                }
                Ok(Self::Progression(Progression::Provided {
                    from,
                    cycle: cycle.with_secondary(secondary)?,
                }))
            }
            Self::Recovery(recovery) => {
                if asserted.is_some() {
                    return Err(InconsistentMesocycle::SecondaryAssertsOutsideATest);
                }
                Ok(Self::Recovery(recovery.with_secondary(secondary)?))
            }
            Self::Progression(Progression::Linear(_) | Progression::BlockPeriodisation(_)) => {
                Err(InconsistentMesocycle::SecondaryNeedsATestOrProvidedCycle)
            }
        }
    }

    /// The mesocycle as one session sees it.
    ///
    /// **The lighter session of a week with a secondary lift is that lift's**
    /// (#973): its own lift in the primary slot, its own programme's chart, its
    /// own maximum, and its own test. Everything else is the mesocycle as it
    /// is, so a mesocycle without a secondary is returned unchanged for either
    /// session.
    #[must_use]
    pub fn into_session(self, role: SessionRole) -> Self {
        if role == Secondary::ROLE
            && let Some(view) = self.as_secondary()
        {
            return view;
        }
        self
    }

    /// The mesocycle as the session that runs this lift sees it: the view from
    /// the secondary where it is the secondary's, and the mesocycle itself
    /// otherwise.
    ///
    /// What a maximum is read through: a leg press's maximum is what the leg
    /// press session measured, never what the deadlift's did.
    #[must_use]
    pub fn lifting(&self, exercise: Exercise) -> Cow<'_, Self> {
        if self.secondary().map(Secondary::exercise) == Some(exercise)
            && let Some(view) = self.as_secondary()
        {
            return Cow::Owned(view);
        }
        Cow::Borrowed(self)
    }

    fn as_secondary(&self) -> Option<Self> {
        match self {
            Self::Test(test) => test.as_secondary().map(Self::Test),
            Self::Progression(Progression::Provided { from, cycle }) => {
                let programme = cycle.secondary()?.programme()?.clone();
                Some(Self::Progression(Progression::Provided {
                    from: from.of(programme),
                    cycle: cycle.as_secondary()?,
                }))
            }
            Self::Recovery(recovery) => recovery.as_secondary().map(Self::Recovery),
            Self::Progression(Progression::Linear(_) | Progression::BlockPeriodisation(_)) => None,
        }
    }

    /// The maximum this programme leaves behind it, if it leaves one.
    ///
    /// **What a block asks of the programme before it** (decision 0013). A block
    /// opens from a measured maximum in its own lift, and there are exactly two
    /// things that produce one:
    ///
    /// ```text
    /// test      the lift it tested — that is the whole of what it is for
    /// block     its primary, measured by the exit test it always ends on
    /// linear    nothing, ever: a linear programme never includes a test
    /// ```
    ///
    /// The operator's six compositions fall out of comparing this against the
    /// next block's primary, and so do 0013's own six examples. A linear
    /// programme answers `None` even in the same lift, which is the row that
    /// most invites a wrong guess: its last heavy single feels like a test and is
    /// not one, because nothing peaked for it and nothing recorded it as a
    /// maximum.
    ///
    /// It says what the programme *plans* to measure, not what the record holds:
    /// a block abandoned in week three planned an exit test it never took. The
    /// recency rule beside it is what keeps that from anchoring anything, since
    /// an abandoned block's successor is not the week after its exit test.
    #[must_use]
    pub const fn produces_maximum(&self) -> Option<Exercise> {
        match self {
            Self::Test(test) => Some(test.primary_exercise()),
            Self::Progression(Progression::BlockPeriodisation(block)) => {
                Some(block.primary_exercise())
            }
            // **An SBS cycle always ends on a one-rep maximum.** Week 4 day 2
            // is a test and is not optional, so a cycle that runs to its end
            // leaves a measured maximum behind exactly as a block does — and
            // that maximum is what the next cycle opens from, which is what
            // makes the chart self-perpetuating (decision 0024).
            Self::Progression(Progression::Provided { cycle: sbs, .. }) => {
                Some(sbs.primary_exercise())
            }
            Self::Progression(Progression::Linear(_)) | Self::Recovery(_) => None,
        }
    }

    /// Whether the essential session of a week of this mesocycle is a test.
    ///
    /// **What makes a microcycle a test microcycle, for the gym** (#190): the
    /// one question the concurrent microcycle asks of each discipline, and asked
    /// of the session rather than the week, because the week does not always
    /// know. SBS week 4 places as a climbing week — its first session is a taper
    /// the chart states in full — and its second is the one-repetition maximum,
    /// which is where every version of the chart puts its test (#192).
    #[must_use]
    pub fn tests_in(&self, week: WeekKind) -> bool {
        match (self, week) {
            (_, WeekKind::Holding)
            | (Self::Recovery(_), _)
            | (Self::Progression(Progression::Linear(_)), WeekKind::Climbing(_)) => false,
            (Self::Test(_), _) | (_, WeekKind::Test) => true,
            (Self::Progression(Progression::BlockPeriodisation(block)), WeekKind::Climbing(at)) => {
                block.kind(at) == Some(WeekKind::Test)
            }
            (Self::Progression(Progression::Provided { .. }), WeekKind::Climbing(_)) => {
                self.published_week(week) == Some(chart::WEEKS)
            }
        }
    }

    /// Which week of the published chart a week of this mesocycle runs.
    ///
    /// **The published numbering, as [`ProvidedFrom`] keeps it.** A cycle cut
    /// to x-2-3-4 runs chart week 2 in its first calendar week (#732), so the
    /// calendar's index is not the chart's. `None` for a programme that was not
    /// provided, and for a week that is not one of its climbing weeks.
    ///
    /// [`ProvidedFrom`]: crate::provider::ProvidedFrom
    #[must_use]
    pub fn published_week(&self, week: WeekKind) -> Option<u32> {
        let (Self::Progression(Progression::Provided { from, .. }), WeekKind::Climbing(at)) =
            (self, week)
        else {
            return None;
        };
        let index = usize::try_from(at.as_u32().checked_sub(1)?).ok()?;
        from.microcycles().nth(index)
    }

    /// How many repetitions the test it programmes in `week` is for, where
    /// its essential session tests that week; `on` is the day, which tells a
    /// block's entry test from its exit test.
    ///
    /// **A test's max is the heaviest completed set of this many** (operator,
    /// 2026-10-30, #617): in a 3RM test, a later 2 × 95 kg above 3 × 92.5 kg
    /// leaves 92.5 kg. An SBS cycle's test is always a single. A block's entry
    /// test takes its first week, so any other test week is its exit test.
    #[must_use]
    pub fn tested_reps(&self, week: WeekKind, on: jiff::civil::Date) -> Option<RepCount> {
        if !self.tests_in(week) {
            return None;
        }
        match self {
            Self::Test(test) => Some(test.reps()),
            Self::Progression(Progression::Provided { .. }) => RepCount::new(1).ok(),
            Self::Progression(Progression::Linear(_)) | Self::Recovery(_) => None,
            Self::Progression(Progression::BlockPeriodisation(block)) => {
                let calendar = self.calendar();
                let first_week = calendar
                    .start()
                    .checked_add(jiff::Span::new().days(7))
                    .ok()?;
                if let (Some(entry), true) = (block.entry_test(), on < first_week) {
                    return Some(entry.reps());
                }
                let last = WeekIndex::new(calendar.duration_weeks()).ok()?;
                match block.week(last)? {
                    BlockWeek::Entry(entry) => Some(entry.reps()),
                    BlockWeek::Planned(WeekPlan::ExitTest { reps, .. }) => Some(reps),
                    BlockWeek::Planned(WeekPlan::Working { .. }) => None,
                }
            }
        }
    }

    /// Which session's top set advances the plan, where anything does.
    ///
    /// A test gates nothing: it has no ladder to advance and its own session is
    /// fixed at [`Test::ROLE`](crate::prescription::test::Test::ROLE). Nor
    /// does a recovery mesocycle, which climbs nothing.
    #[must_use]
    pub const fn gating_role(&self) -> Option<SessionRole> {
        match self {
            Self::Test(_) | Self::Recovery(_) => None,
            Self::Progression(periodisation) => Some(periodisation.gating_role()),
        }
    }
}

impl Progression {
    /// The stable key. Persisted.
    pub const fn template(&self) -> &'static str {
        match self {
            Self::Linear(_) => "linear",
            // **Still the old spellings, and deliberately.** These are
            // persisted keys, named by the store's own CHECK constraint, and
            // this method exists precisely so a variant can be renamed without
            // rewriting rows. They change when the schema does.
            Self::BlockPeriodisation(_) => "block",
            Self::Provided { .. } => "sbs",
        }
    }

    pub const fn fills(&self) -> &SlotFills {
        match self {
            Self::Linear(linear) => linear.fills(),
            Self::BlockPeriodisation(block) => block.fills(),
            Self::Provided { cycle: sbs, .. } => sbs.fills(),
        }
    }

    const fn fills_mut(&mut self) -> &mut SlotFills {
        match self {
            Self::Linear(linear) => linear.fills_mut(),
            Self::BlockPeriodisation(block) => block.fills_mut(),
            Self::Provided { cycle: sbs, .. } => sbs.fills_mut(),
        }
    }

    pub const fn calendar(&self) -> &Calendar {
        match self {
            Self::Linear(linear) => linear.calendar(),
            Self::BlockPeriodisation(block) => block.calendar(),
            Self::Provided { cycle: sbs, .. } => sbs.calendar(),
        }
    }

    fn recalendared(&self, calendar: Calendar) -> Self {
        match self {
            Self::Linear(linear) => Self::Linear(linear.recalendared(calendar)),
            Self::BlockPeriodisation(block) => {
                Self::BlockPeriodisation(block.recalendared(calendar))
            }
            Self::Provided { from, cycle } => Self::Provided {
                from: from.clone(),
                cycle: cycle.recalendared(calendar),
            },
        }
    }

    pub const fn primary(&self) -> PrimaryPattern {
        match self {
            Self::Linear(linear) => linear.primary(),
            Self::BlockPeriodisation(block) => block.primary(),
            Self::Provided { cycle: sbs, .. } => sbs.primary(),
        }
    }

    pub const fn primary_exercise(&self) -> Exercise {
        match self {
            Self::Linear(linear) => linear.primary_exercise(),
            Self::BlockPeriodisation(block) => block.primary_exercise(),
            Self::Provided { cycle: sbs, .. } => sbs.primary_exercise(),
        }
    }

    pub const fn gating_role(&self) -> SessionRole {
        match self {
            Self::Linear(linear) => linear.gating_role(),
            Self::BlockPeriodisation(block) => block.gating_role(),
            Self::Provided { cycle: sbs, .. } => sbs.gating_role(),
        }
    }
}

/// What the types could not catch about an authored programme.
///
/// **One enum across the three templates**, because the checks overlap almost
/// entirely: a primary that is not counted in repetitions and a primary that
/// does not fill its own slot are the same mistake whichever template made it,
/// and the store and the CLI report them the same way. What differs is which
/// variants a given template can produce, and that is not worth three types
/// which every reader would then have to hold apart.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InconsistentMesocycle {
    #[error(
        "this mesocycle gates on the {gating} session but never runs one, \
         so its ladder would never advance"
    )]
    GatingRoleNeverRuns { gating: SessionRole },
    #[error(
        "an SBS cycle runs weeks of the chart's four in order, one to each of \
         its {calendar} calendar weeks, and {weeks:?} is not that"
    )]
    NotTheChartsWeeks { weeks: Vec<u32>, calendar: u32 },
    #[error(
        "a test is taken on the {role} session and this one never runs it, \
         so the test would never be taken"
    )]
    TestNeverRunsItsSession { role: SessionRole },
    #[error("a test is one week and this one is {weeks}")]
    TestIsNotOneWeek { weeks: u32 },
    #[error(
        "a test at {reps} repetitions is too many for the repetition-maximum \
         table to convert into the maximum a mesocycle after it would anchor on"
    )]
    TestRepsTooMany { reps: u32 },
    #[error(
        "the primary exercise {primary} is counted in {measure}, and a top set \
         needs repetitions"
    )]
    PrimaryIsNotCountedInReps {
        primary: &'static str,
        measure: &'static str,
    },
    #[error(
        "this mesocycle names {pattern} as primary but fills that slot with \
         {fill} rather than the primary exercise {primary}"
    )]
    PrimaryDoesNotFillItsSlot {
        pattern: PrimaryPattern,
        primary: &'static str,
        fill: &'static str,
    },
    #[error(
        "a secondary lift beside a provided cycle needs a programme of its own \
         to follow, and this one names none"
    )]
    SecondaryFollowsNoProgramme,
    #[error(
        "a secondary lift runs only beside a test week, a provided cycle or a \
         recovery, and this mesocycle is none of them"
    )]
    SecondaryNeedsATestOrProvidedCycle,
    #[error(
        "only a test week states an anchor for its secondary lift: a cycle \
         programmes from what the test before it measured"
    )]
    SecondaryAssertsOutsideATest,
    #[error("the ladder is not a plan: {0}")]
    Ladder(#[from] crate::prescription::ladder::InvalidLadder),
    #[error("the block is not a plan: {0}")]
    Block(#[from] crate::prescription::block::InvalidBlock),
    #[error(
        "this mesocycle starts on {start} but its entry test is dated {tested},          which is not before it"
    )]
    EntryTestIsNotBeforeTheBlock {
        start: jiff::civil::Date,
        tested: jiff::civil::Date,
    },
}

/// The two checks that are about the lift rather than about the plan.
///
/// **One function because it is one rule twice, whatever the template.** A
/// primary that cannot carry a top set and a primary that does not fill the slot
/// it named are mistakes about the relationship between a template's slots and
/// the lift being progressed — and that relationship belongs to the template,
/// not to the model of periodisation.
///
/// The role is what the caller varies, and it is not the same question each
/// time: a linear programme and a block ask about their gating session, and a
/// test asks about its own. Whether the programme runs that session at all is
/// left to the caller, because the message for getting it wrong differs — a
/// ladder that never advances is not a test that is never taken.
///
/// # Errors
///
/// [`InconsistentMesocycle`] for either.
pub fn check_primary(
    pattern: PrimaryPattern,
    exercise: Exercise,
    fills: &SlotFills,
    role: SessionRole,
) -> Result<(), InconsistentMesocycle> {
    if !matches!(exercise, Exercise::Reps(_)) {
        return Err(InconsistentMesocycle::PrimaryIsNotCountedInReps {
            primary: exercise.as_str(),
            measure: exercise.measure(),
        });
    }
    let filled = *fills.primary(pattern, role);
    if filled != exercise {
        return Err(InconsistentMesocycle::PrimaryDoesNotFillItsSlot {
            pattern,
            primary: exercise.as_str(),
            fill: filled.as_str(),
        });
    }
    Ok(())
}
