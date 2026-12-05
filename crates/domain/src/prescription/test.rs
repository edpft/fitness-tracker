//! A test: a programme in its own right, belonging to neither neighbour.
//!
//! **One week, no ladder** (decision 0013). A linear programme never includes a
//! test and a periodised block always ends in one, which leaves the case that is
//! neither — the week between a linear programme and the block that needs an
//! entry test — with nowhere to live. This is that week.
//!
//! **It is not a whole programme's worth of authoring.** The operator does not
//! re-author seventeen slots for two sessions, so a test document names what
//! changes — the lift being tested and any accessory variant moving with it —
//! and the rest is inherited from the programme it follows. That inheritance is
//! resolved when the document is read, not when a session is derived: what this
//! type holds is a complete [`SlotFills`] exactly as a linear programme does, so
//! nothing downstream can tell the difference and re-authoring the predecessor
//! cannot retroactively move what this test prescribes (§ 12, § 14).
//!
//! **The week is two sessions and only one of them is the test.**
//!
//! ```text
//! light   the published week's other session, off the target the heavy day is
//!         an attempt at — or, where nobody published this week, the
//!         predecessor's session at the light load its progression stands at
//! heavy   the test: a ramp into the first of three attempts a step apart, the
//!         last at the target (#136)
//! ```
//!
//! **The light day was the predecessor's in every case until 2026-09-09**, which
//! left the first week of a plan with no light session at all: there is no
//! predecessor to inherit from, and the week that opens a plan is exactly the
//! week that has none. The operator settled it — *"the light SBS session before
//! a heavy SBS session in a test week should take the heavy's expected target as
//! it's anchor"* — and a published week already states what that session is, so
//! the target is the only thing it was missing.
//!
//! That asymmetry is why the tested exercise and the predecessor's may both
//! appear in the fills, as the two halves of one [`Fill::Alternating`]. Where the
//! test changes the primary pattern they occupy different slots instead, and
//! where it does not they share one.
//!
//! [`Fill::Alternating`]: crate::prescription::Fill::Alternating

use jiff::{civil::Date, tz::TimeZone};

use crate::{
    gym::exercise::Exercise,
    measure::RepCount,
    planner::{Relative, SessionRole, TrainingWeek},
    prescription::{
        anchor::Anchor,
        linear::{PrimaryPattern, SlotFills},
        mesocycle::{InconsistentMesocycle, check_primary},
        repmax::rep_max,
        schedule::{Calendar, InvalidCalendar, Skip},
        secondary::Secondary,
        shape::SlotId,
    },
    provider::ExternalProgramme,
};

/// What is being tested, and how it is being measured.
///
/// **One argument because they are one decision**, which is the reasoning
/// [`Primary`](crate::prescription::Primary) is built on: the pattern names a
/// slot, the exercise fills it, and the repetition count says what the resulting
/// number will mean. Choosing a lift to test without saying what a successful
/// attempt at it looks like is not a decision anyone makes.
///
/// Where [`Primary`] carries a gating role, this carries a repetition count.
/// That is the whole difference between progressing a lift and measuring one.
///
/// [`Primary`]: crate::prescription::Primary
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tested {
    pattern: PrimaryPattern,
    exercise: Exercise,
    reps: RepCount,
}

impl Tested {
    pub const fn new(pattern: PrimaryPattern, exercise: Exercise, reps: RepCount) -> Self {
        Self {
            pattern,
            exercise,
            reps,
        }
    }

    pub const fn pattern(self) -> PrimaryPattern {
        self.pattern
    }

    pub const fn exercise(self) -> Exercise {
        self.exercise
    }

    pub const fn reps(self) -> RepCount {
        self.reps
    }
}

/// A standalone test week.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Test {
    /// The lift being tested, the slot it fills — which is the *next*
    /// programme's primary pattern, not the predecessor's — and what the attempt
    /// is performed at.
    ///
    /// **A single before a linear programme, a triple before a block.** The
    /// choice belongs to what the test is for: `block.rs` enters on a triple
    /// deliberately, because a cold maximal single measures technique as much as
    /// strength, and exits on a single because that is what its realisation
    /// weeks prepared. A test that anchors nothing in particular is a single.
    ///
    /// The count is consumed where the [`Anchor`](crate::prescription::Anchor)
    /// is built from what the test achieved, through
    /// [`rep_max`](crate::prescription::rep_max) — so by the time any programme
    /// reads that anchor it is a one-rep maximum and this number is history.
    tested: Tested,
    /// Complete, and resolved from the predecessor's when the document was read.
    fills: SlotFills,
    /// One week, always: [`Test::new`] builds it and nothing else may.
    calendar: Calendar,
    /// The programme whose test week this is, where one gave it (#794).
    ///
    /// **The programme, never a microcycle of it.** Which of its weeks it tests
    /// in is the programme's to say (operator, 2026-11-12), so the record names
    /// the kind of week and who gave it. **Optional, unlike a progression's**: a
    /// week that exists only to measure a lift before something else begins was
    /// given by nobody, and may not claim otherwise.
    programme: Option<ExternalProgramme>,
    /// The anchor this week's own loads are shares of, where nothing before it
    /// can supply one.
    ///
    /// **The only authored anchor in the model, and the provenance says why.**
    /// Every other week reads one off the record — a test happened, and the
    /// weeks after it are shares of what it measured. A test at the *front* of a
    /// sequence has nothing behind it to read, so the operator states a number
    /// and it carries [`AnchorProvenance::Asserted`]: not a measurement, a
    /// bootstrap.
    ///
    /// `None` is the ordinary case, which is a test with a predecessor. It is
    /// not a missing number — it is a test that defers, and what it defers to is
    /// resolved when a session is asked for.
    ///
    /// **It is the attempt's target as well as the week's anchor**, and those
    /// are one thing rather than two: what the heavy session works up to is what
    /// the week is programming from.
    ///
    /// [`AnchorProvenance::Asserted`]: crate::prescription::AnchorProvenance::Asserted
    asserted: Option<Anchor>,
    /// The session the attempt is taken on: [`Self::ROLE`], except in the
    /// view of a week from its secondary lift (#973), whose attempt is on the
    /// lighter session.
    role: SessionRole,
    /// The secondary lift, tested on the lighter session of the same week
    /// (#973): *"this mesocycle would have two test days in it's test week
    /// because it has 2 primary lifts"* (operator, 2026-12-02).
    ///
    /// Boxed because it is rare and a mesocycle is held across every await
    /// of a prescription.
    secondary: Option<Box<TestedSecondary>>,
}

/// A secondary lift in a test week, and what its attempt aims at.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TestedSecondary {
    lift: Secondary,
    /// The anchor the secondary's attempt states, where nothing before this
    /// week measured that lift: the same seed as [`Test::asserted`], for the
    /// other lift.
    asserted: Option<Anchor>,
}

impl Test {
    /// The same mesocycle on another calendar of the same length (#177).
    ///
    /// **Only the dates move.** Everything validated against the duration —
    /// the ladder, the phases, the chart — is unchanged because the duration
    /// is, which is why this skips the checks `new` runs.
    pub(crate) fn recalendared(&self, calendar: Calendar) -> Self {
        Self {
            calendar,
            ..self.clone()
        }
    }
    /// The week a test occupies.
    ///
    /// One, by definition. A test that ran for two weeks would be two attempts
    /// at one maximum, and the second would be reading the first as history.
    pub const WEEKS: u32 = 1;

    /// The session the test is taken on.
    ///
    /// **Heavy, and not a choice the document makes.** The heavy session is
    /// replaced by the test and the light one is not; what the light one runs
    /// is the module doc's business. A test programme that names a gating role
    /// would be naming something with no ladder to gate, which is why [`Test`]
    /// has no such field where [`Linear`](crate::prescription::Linear) does.
    pub const ROLE: SessionRole = SessionRole::new(Relative::Higher, Relative::Lower);

    /// The week a test occupies, as a calendar.
    ///
    /// **The only way to build one for a test.** [`Self::WEEKS`] is applied
    /// here, so a duration is not something a caller can get wrong — and a
    /// document that tries to state one has nowhere to put it.
    ///
    /// # Errors
    ///
    /// [`InvalidCalendar`] where the week the test occupies is interrupted away,
    /// which is a test that is never taken.
    pub fn week(
        start: Date,
        interruptions: &[Skip],
        week: TrainingWeek,
        zone: TimeZone,
    ) -> Result<Calendar, InvalidCalendar> {
        Calendar::new(start, Self::WEEKS, interruptions, week, zone)
    }

    /// Build, running the checks the type system cannot.
    ///
    /// # Errors
    ///
    /// [`InconsistentMesocycle`] for a calendar longer than a test's one week, a
    /// tested exercise not counted in repetitions, one that does not fill the
    /// slot the pattern names, a repetition count the maximum table cannot
    /// convert, or a weekday map that never runs the session the test is taken
    /// on.
    pub fn new(
        tested: Tested,
        fills: SlotFills,
        calendar: Calendar,
        programme: Option<ExternalProgramme>,
        asserted: Option<Anchor>,
    ) -> Result<Self, InconsistentMesocycle> {
        Self::check(tested, &fills, &calendar)?;
        Ok(Self {
            tested,
            fills,
            calendar,
            programme,
            asserted,
            role: Self::ROLE,
            secondary: None,
        })
    }

    /// Rebuild a test that was already authored.
    ///
    /// Runs the same checks: they depend on nothing but the test itself, so a
    /// stored test failing one is corrupt rather than inconsistent and the store
    /// reports it that way.
    ///
    /// # Errors
    ///
    /// As [`Self::new`].
    pub fn rehydrate(
        tested: Tested,
        fills: SlotFills,
        calendar: Calendar,
        programme: Option<ExternalProgramme>,
        asserted: Option<Anchor>,
    ) -> Result<Self, InconsistentMesocycle> {
        Self::check(tested, &fills, &calendar)?;
        Ok(Self {
            tested,
            fills,
            calendar,
            programme,
            asserted,
            role: Self::ROLE,
            secondary: None,
        })
    }

    /// The same week testing a secondary lift on its lighter session as well.
    ///
    /// # Errors
    ///
    /// [`InconsistentMesocycle`] for a secondary not counted in repetitions,
    /// or one that does not fill its slot on the lighter session.
    pub fn with_secondary(
        self,
        secondary: Secondary,
        asserted: Option<Anchor>,
    ) -> Result<Self, InconsistentMesocycle> {
        check_primary(
            secondary.pattern(),
            secondary.exercise(),
            &self.fills,
            Secondary::ROLE,
        )?;
        Ok(Self {
            secondary: Some(Box::new(TestedSecondary {
                lift: secondary,
                asserted,
            })),
            ..self
        })
    }

    /// The secondary lift this week also tests, where it has one.
    pub fn secondary(&self) -> Option<&Secondary> {
        self.secondary.as_deref().map(|tested| &tested.lift)
    }

    /// The anchor the secondary's attempt states, where it states one.
    pub fn secondary_asserted(&self) -> Option<Anchor> {
        self.secondary.as_deref().and_then(|tested| tested.asserted)
    }

    /// The session the attempt is taken on.
    pub const fn role(&self) -> SessionRole {
        self.role
    }

    /// The week as its secondary lift's lighter session sees it: that lift's
    /// attempt, on that session, under its own programme. `None` for a week
    /// with no secondary.
    ///
    /// **The secondary's own assertion, never the primary's.** An asserted
    /// anchor is a number for one lift, and no evidence about another.
    #[must_use]
    pub fn as_secondary(&self) -> Option<Self> {
        let TestedSecondary { lift, asserted } = self.secondary.as_deref()?;
        Some(Self {
            tested: Tested::new(lift.pattern(), lift.exercise(), self.reps()),
            fills: self.fills.clone(),
            calendar: self.calendar.clone(),
            programme: lift.programme().cloned(),
            asserted: *asserted,
            role: Secondary::ROLE,
            secondary: None,
        })
    }

    /// The anchor this test states, where it is the one at the front.
    #[must_use]
    pub const fn asserted(&self) -> Option<Anchor> {
        self.asserted
    }

    /// The four checks that need nothing but the test.
    fn check(
        tested: Tested,
        fills: &SlotFills,
        calendar: &Calendar,
    ) -> Result<(), InconsistentMesocycle> {
        // 1. A test is one week. `Self::week` is the only builder that says so,
        //    and a calendar can also arrive from the store, so this is what
        //    holds for a row somebody wrote by hand.
        if calendar.duration_weeks() != Self::WEEKS {
            return Err(InconsistentMesocycle::TestIsNotOneWeek {
                weeks: calendar.duration_weeks(),
            });
        }

        // 2. The tested lift has to be countable in repetitions and has to fill
        //    the slot it named. The role matters here in a way it does not for a
        //    linear programme: the light session of this week may legitimately
        //    fill the same slot with the predecessor's lift, so it is the test's
        //    own session that has to agree.
        check_primary(tested.pattern(), tested.exercise(), fills, Self::ROLE)?;

        // 4. And what the test measures has to be convertible into the maximum
        //    every programme after it derives from. This check used to live on
        //    `Block::new`, where it asked the same question of a number the
        //    block held; the number belongs to the test, so the check follows
        //    it.
        if rep_max(tested.reps()).is_none() {
            return Err(InconsistentMesocycle::TestRepsTooMany {
                reps: tested.reps().as_u32(),
            });
        }
        Ok(())
    }

    /// The programme whose test week this is.
    pub const fn programme(&self) -> Option<&ExternalProgramme> {
        self.programme.as_ref()
    }

    /// What is being tested, whole.
    pub const fn tested(&self) -> Tested {
        self.tested
    }

    /// The slot the tested lift fills.
    pub const fn primary(&self) -> PrimaryPattern {
        self.tested.pattern()
    }

    /// The lift being tested.
    pub const fn primary_exercise(&self) -> Exercise {
        self.tested.exercise()
    }

    /// What the test is performed at: a single, or a triple before a block.
    pub const fn reps(&self) -> RepCount {
        self.tested.reps()
    }

    pub const fn fills(&self) -> &SlotFills {
        &self.fills
    }

    pub const fn fills_mut(&mut self) -> &mut SlotFills {
        &mut self.fills
    }

    pub const fn calendar(&self) -> &Calendar {
        &self.calendar
    }

    /// Whether this slot is the one being tested.
    ///
    /// **Asked of a role as well as a slot**, unlike the linear equivalent. On
    /// the light session the same slot is an ordinary primary and gets a
    /// primary's treatment, not a test's.
    #[must_use]
    pub fn is_tested(&self, slot: SlotId, role: SessionRole) -> bool {
        role == self.role && self.tested.pattern().slot() == slot
    }
}
