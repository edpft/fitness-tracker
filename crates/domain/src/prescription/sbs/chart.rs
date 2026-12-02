//! Stronger By Science's published charts, transcribed: *Squat 2x Int*, *DL 1x
//! Int* and *Squat 1x Int*.
//!
//! **A published chart, not a derivation** (decision 0024). Every other
//! programme in this crate computes its loads: [`linear`](super::linear) from a
//! rate, [`block`](super::block) from a chart of Prilepin's. This one is read
//! off a table somebody else published, and the operator settled that on
//! 2026-09-01 — *"I want to lean more heavily on published programmes instead of
//! trying to build our own."*
//!
//! That is not the reversal it looks like. What 0023 recorded him rejecting was
//! copying **his old gym's record**, which is history rather than intent. SBS is
//! a published programme with named authors, a rationale document and a
//! spreadsheet. Adopting one is a different act from reverse-engineering the
//! other.
//!
//! ```text
//! Squat 2x Int
//! week 1   5×5 @ 80%          1×8 @ 8RM, then 3×5–6 @ 8RM
//! week 2   4×3 @ 85%          1×5 @ 5RM, then 3×3–4 @ 5RM
//! week 3   3×1 @ 90%          1×3 @ 3RM, then 3×1–2 @ 3RM
//! week 4   3×3 @ 75%          1×1 @ 1RM
//!
//! DL 1x Int
//! week 1   4×5 @ 80%, 6×3 @ 60% EMOM
//! week 2   2×1 @ 90%, 3×3 @ 85%, 6×3 @ 65% EMOM
//! week 3   6×3 @ 70% EMOM
//! week 4   1×1 @ 1RM
//!
//! Squat 1x Int
//! week 1   AMRAP @ 75% (shoot for 10+), then 5×(AMRAP − 2)
//! week 2   AMRAP @ 85%, then 5×(AMRAP − 2); 6+ raises the maximum 2.5kg, 8+ 5kg
//! week 3   AMRAP @ 80% (shoot for 8+), then 5×(AMRAP − 2)
//! week 4   1×1 @ 1RM, then 3×10 @ 70%
//! ```
//!
//! **Nothing in *DL 1x Int* moves the maximum inside the cycle**: it has no
//! repetition-maximum day, so every share is of the maximum it opened on.
//!
//! ***Squat 1x Int* moves it once, on week 2's AMRAP**, by a stated amount
//! rather than through SBS's table: *"If you get 5 or less, keep your max the
//! same next week. If you get 6-7, bump your max up 5 pounds for next week. If
//! you get 8+, bump your max up 10 pounds."* Five and ten pounds are 2.5kg and
//! 5kg here, the nearest kilogram steps.
//!
//! **The operator runs the front squat on both days.** The published routine
//! puts a back squat on day 1 and a front squat on day 2; which lift a
//! programme trains is the programme's business and not this chart's, so
//! nothing here names one.
//!
//! **Week 4 day 1 is his, and it is a transposition rather than an invention.**
//! The published *intermediate* week 4 goes straight to the test. He took the
//! *beginner* sheet's `3×3 @ 70%` — five points below its own week 1 of 75% —
//! and moved it to sit five points below the intermediate's 80%. The taper is
//! the published one; only the reference point changed.
//!
//! **The maximum moves inside the cycle, and that is the whole mechanism.**
//! Every percentage is a share of the maximum *current that week*, and each
//! repetition-maximum day resets it through [`training_max_share`]. So week 4's
//! 75% may be heavier in kilograms than week 1's 80%, and is meant to be.
//!
//! `anchor.rs` says an anchor "is fixed for the block's duration" and that
//! "nothing performed moves it". **That is true of a block and is not a rule
//! about programmes.** The reason it gives — that a value climbing indefinitely
//! leaves a block with no endpoint to be the plan for — does not reach here: an
//! SBS cycle's terminus is a scheduled test on a known week, not a number.

use std::fmt;

use crate::{
    measure::{Kg, RepCount},
    prescription::{parameters::Percentage, target::Target},
    sequence::NonEmpty,
};

/// How a line's sets are spaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    /// With the operator's SBS rest between them (#192).
    Rested,
    /// A set starts on each minute, and the rest is whatever of the minute the
    /// set leaves. SBS write it "EMOM", and the operator, 2026-12-02: *"Keep
    /// EMOM as SBS write it."*
    EveryMinute,
}

/// One line of a percentage day: sets across at a share of the maximum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SbsLine {
    pub sets: RepCount,
    pub reps: RepCount,
    pub share: Percentage,
    pub pace: Pace,
}

impl SbsLine {
    /// Its working repetitions: sets times reps.
    #[must_use]
    pub const fn volume(&self) -> u32 {
        self.sets.as_u32().saturating_mul(self.reps.as_u32())
    }
}

impl fmt::Display for SbsLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}×{} @ {}", self.sets, self.reps, self.share)?;
        match self.pace {
            Pace::Rested => Ok(()),
            Pace::EveryMinute => f.write_str(" EMOM"),
        }
    }
}

/// What one day of the chart prescribes.
///
/// **Three cases, and the middle one is why this is not a percentage
/// programme.** A repetition-maximum day states no load at all: the operator
/// works up to the heaviest set of `reps` he can manage, and the back-offs are
/// at whatever that turned out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SbsDay {
    /// Lines of sets across, in the order the day runs them, each at a share
    /// of the maximum current this week. *Squat 2x Int* states one a day and
    /// *DL 1x Int* up to three.
    Percentage(NonEmpty<SbsLine>),
    /// Work up to a repetition maximum, then back off at that load.
    ///
    /// **A count and no load, because the load is discovered.** Decision 0023
    /// reached this shape for the periodised block and decision 0025 for the
    /// cycling FTP test; all three are the same move, and none was written for
    /// the others.
    RepMax {
        /// The set that finds the maximum.
        reps: RepCount,
        /// How many sets follow it, at the same load.
        back_off_sets: RepCount,
        /// What each back-off is taken for — a range in the chart.
        back_off_reps: Target<RepCount>,
    },
    /// As many repetitions as possible at a share of the maximum, then
    /// `back_off_sets` at the same load, each `short_by` fewer than it reached.
    ///
    /// **The load is stated and the count discovered**, the other way round
    /// from [`Self::RepMax`].
    Amrap {
        share: Percentage,
        /// What SBS tell the operator to shoot for, where they say.
        shoot_for: Option<RepCount>,
        back_off_sets: RepCount,
        short_by: RepCount,
        /// What the AMRAP set moves the maximum by, if anything.
        raises: Raises,
    },
    /// The test that closes the cycle and anchors the next, and any lines
    /// that follow it.
    ///
    /// **Those lines are shares of the maximum the test was aimed at**, not of
    /// the one it finds: *Squat 1x Int*'s `3×10 @ 70%` is `FLOOR(W3 MAX ×
    /// 0.7)` in the workbook.
    Test { reps: RepCount, then: Vec<SbsLine> },
}

/// What an AMRAP set moves the maximum by, by how many repetitions it reached.
///
/// Each raise is the least count that earns it and what it adds; the highest
/// one reached applies, and a count below all of them holds the maximum.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Raises(Vec<(RepCount, Kg)>);

impl Raises {
    /// None: the maximum holds, whatever the set reaches.
    pub const NONE: Self = Self(Vec::new());

    /// From pairs of the least count and what it adds, in any order.
    #[must_use]
    pub fn new(mut raises: Vec<(RepCount, Kg)>) -> Self {
        raises.sort_by_key(|(at_least, _)| *at_least);
        Self(raises)
    }

    /// Whether any count moves the maximum.
    #[must_use]
    pub const fn moves(&self) -> bool {
        !self.0.is_empty()
    }

    /// What a set of `reps` adds to the maximum: nothing below every raise.
    #[must_use]
    pub fn for_reps(&self, reps: RepCount) -> Kg {
        self.0
            .iter()
            .rev()
            .find(|(at_least, _)| reps >= *at_least)
            .map_or(Kg::NONE, |(_, by)| *by)
    }
}

impl SbsDay {
    /// Whether this day establishes a maximum the next week programmes from.
    #[must_use]
    pub const fn sets_the_maximum(&self) -> Option<RepCount> {
        match self {
            Self::RepMax { reps, .. } | Self::Test { reps, .. } => Some(*reps),
            Self::Percentage(_) | Self::Amrap { .. } => None,
        }
    }

    /// Whether what this day performs moves the maximum: a repetition
    /// maximum, the test, or an AMRAP with raises.
    #[must_use]
    pub const fn moves_the_maximum(&self) -> bool {
        match self {
            Self::RepMax { .. } | Self::Test { .. } => true,
            Self::Amrap { raises, .. } => raises.moves(),
            Self::Percentage(_) => false,
        }
    }

    /// The heaviest share the day states. `None` for a day that states no
    /// share, because it works up to a maximum.
    #[must_use]
    pub fn heaviest(&self) -> Option<Percentage> {
        match self {
            Self::Percentage(lines) => lines
                .iter()
                .map(|line| line.share)
                .max_by_key(|share| share.as_basis_points()),
            Self::Amrap { share, .. } => Some(*share),
            Self::RepMax { .. } | Self::Test { .. } => None,
        }
    }
}

impl fmt::Display for SbsDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Percentage(lines) => {
                let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
                f.write_str(&lines.join(", "))
            }
            Self::RepMax {
                reps,
                back_off_sets,
                back_off_reps,
            } => write!(f, "{reps}RM, then {back_off_sets}×{back_off_reps}"),
            Self::Amrap {
                share,
                shoot_for,
                back_off_sets,
                short_by,
                raises: _,
            } => {
                write!(f, "AMRAP @ {share}")?;
                if let Some(shoot_for) = shoot_for {
                    write!(f, " (shoot for {shoot_for}+)")?;
                }
                write!(f, ", then {back_off_sets}×(AMRAP − {short_by})")
            }
            Self::Test { reps, then } => {
                write!(f, "a test at {reps}")?;
                for line in then {
                    write!(f, ", then {line}")?;
                }
                Ok(())
            }
        }
    }
}

/// A set the record holds, as a repetition-maximum day is read from it.
///
/// **Completed only, because a failed attempt is not a maximum.** A failure
/// bounds one from above, which is what [`Anchor::failed`] carries for a test;
/// this chart has no use for that bound, because what it needs is a load that
/// went up for a stated count. So a failure is not representable here rather
/// than filtered out inside — and a day whose heaviest attempt failed no longer
/// loses the attempt below it that went up.
///
/// [`Anchor::failed`]: super::super::anchor::Anchor::failed
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompletedSet {
    load: Kg,
    reps: RepCount,
}

impl CompletedSet {
    pub const fn new(load: Kg, reps: RepCount) -> Self {
        Self { load, reps }
    }

    pub const fn load(self) -> Kg {
        self.load
    }

    pub const fn reps(self) -> RepCount {
        self.reps
    }
}

/// A day's position in the week. The chart runs two.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SbsSession {
    /// The week's first day: *Squat 2x Int*'s percentage day, and *DL 1x
    /// Int*'s only one.
    First,
    /// *Squat 2x Int*'s repetition-maximum day, and in week 4 its test.
    Second,
}

impl SbsSession {
    /// Both, in the order a week runs them.
    pub const ALL: [Self; 2] = [Self::First, Self::Second];

    /// The stable key. Persisted, so it outlives a rename.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::Second => "second",
        }
    }

    /// Where it falls in the week, from nought.
    const fn index(self) -> usize {
        match self {
            Self::First => 0,
            Self::Second => 1,
        }
    }
}

impl fmt::Display for SbsSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidSbs {
    /// A value in a published chart that does not build: a defect in this
    /// build, not anything the operator did.
    #[error("SBS's published chart will not build ({detail}) — this is a defect in this build")]
    Unbuildable { detail: String },
    #[error("the chart runs four weeks, so week {week} is not one of them")]
    NoSuchWeek { week: u32 },
    #[error(
        "the chart closes on a test in week 4's last session and holds no other, \
         and week {week}'s {session} session breaks that"
    )]
    TestOutOfPlace { week: u32, session: SbsSession },
    #[error("every week of a chart runs the same one or two sessions, and week {week} does not")]
    Uneven { week: u32 },
    #[error("week {week} of the chart has no {session} session")]
    NoSuchSession { week: u32, session: SbsSession },
    #[error("this build holds no SBS programme called {programme}")]
    Unpublished { programme: String },
    #[error(
        "SBS's table names no training maximum for a {reps}-repetition maximum, so \
         week {week} could not move the maximum"
    )]
    NoShare { week: u32, reps: RepCount },
}

/// How many weeks one cycle of the chart runs.
pub const WEEKS: u32 = 4;

/// One week of the chart: its days, in the order the week runs them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbsWeek(NonEmpty<SbsDay>);

impl SbsWeek {
    pub const fn new(days: NonEmpty<SbsDay>) -> Self {
        Self(days)
    }

    /// The day a session of the week runs, if the week has that many.
    #[must_use]
    pub fn day(&self, session: SbsSession) -> Option<&SbsDay> {
        self.0.iter().nth(session.index())
    }

    /// Its days, each with the session it is.
    pub fn days(&self) -> impl Iterator<Item = (SbsSession, &SbsDay)> {
        SbsSession::ALL.into_iter().zip(self.0.iter())
    }

    /// How many sessions it runs.
    #[must_use]
    pub const fn sessions(&self) -> usize {
        self.0.count()
    }
}

/// The chart: what each day of the four weeks prescribes.
///
/// **Its values are stated when the programme is designed, and its shape is
/// not** (§ 14.1, amended 2026-10-26, #192). Four weeks of the same one or two
/// sessions, closing on a test in week 4's last session and holding no other —
/// the test is what anchors the next cycle, and [`GymMesocycle::tests_in`] reads
/// the week it falls in from the shape. Every repetition maximum is one SBS's
/// table turns into a training maximum, because a day that cannot move the
/// maximum is not one this chart can run.
///
/// [`GymMesocycle::tests_in`]: crate::prescription::GymMesocycle::tests_in
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbsChart {
    weeks: [SbsWeek; 4],
}

impl SbsChart {
    /// # Errors
    ///
    /// [`InvalidSbs::Uneven`] for weeks of different lengths, or of more
    /// sessions than [`SbsSession`] names; [`InvalidSbs::TestOutOfPlace`] for a
    /// test anywhere but week 4's last session, or none there; and
    /// [`InvalidSbs::NoShare`] for a repetition maximum SBS's table does not
    /// name.
    pub fn new(weeks: [SbsWeek; 4]) -> Result<Self, InvalidSbs> {
        let sessions = weeks[0].sessions();
        for (week, days) in (1_u32..).zip(&weeks) {
            if days.sessions() != sessions || sessions > SbsSession::ALL.len() {
                return Err(InvalidSbs::Uneven { week });
            }
        }
        let chart = Self { weeks };
        for (week, session, day) in chart.days() {
            let closes = week == WEEKS && session.index().saturating_add(1) == sessions;
            if matches!(day, SbsDay::Test { .. }) != closes {
                return Err(InvalidSbs::TestOutOfPlace { week, session });
            }
            if let Some(reps) = day.sets_the_maximum()
                && training_max_share(reps).is_none()
            {
                return Err(InvalidSbs::NoShare { week, reps });
            }
        }
        Ok(chart)
    }

    /// Stronger By Science's two-day intermediate squat chart, as the operator
    /// runs it.
    ///
    /// **SBS's, and so not authored** (§ 14.1, amended 2026-10-27): *"it owns
    /// its percentage and rep schema"*. Verified against `Squat 2x Int` in the
    /// operator's copy of the workbook, and recorded in decision 0024. Week 4's
    /// first session is his: SBS's two-workout intermediate template runs a back
    /// squat day and a front squat day, he runs the front squat on both, and its
    /// taper is the beginner sheet's moved to sit five points below week 1.
    ///
    /// # Errors
    ///
    /// [`InvalidSbs::Unbuildable`] if a value written here does not build, which
    /// a test pins against.
    pub fn squat_2x_int() -> Result<Self, InvalidSbs> {
        let day = |line: Result<SbsLine, InvalidSbs>| -> Result<SbsDay, InvalidSbs> {
            Ok(SbsDay::Percentage(NonEmpty::of(line?, Vec::new())))
        };
        let week = |first: Result<SbsDay, InvalidSbs>,
                    second: Result<SbsDay, InvalidSbs>|
         -> Result<SbsWeek, InvalidSbs> {
            Ok(SbsWeek::new(NonEmpty::of(first?, vec![second?])))
        };
        Self::new([
            week(day(rested(5, 5, 8000)), rep_max(8, 3, 5, 6))?,
            week(day(rested(4, 3, 8500)), rep_max(5, 3, 3, 4))?,
            week(day(rested(3, 1, 9000)), rep_max(3, 3, 1, 2))?,
            week(
                day(rested(3, 3, 7500)),
                Ok(SbsDay::Test {
                    reps: count(1)?,
                    then: Vec::new(),
                }),
            )?,
        ])
    }

    /// Stronger By Science's one-day intermediate deadlift chart, as SBS
    /// publish it.
    ///
    /// Transcribed from the `DL 1x Int` tab of the operator's copy of SBS's *28
    /// Training Programs* workbook, read 2026-12-02. Its rows are dropped: a
    /// session's accessories are the operator's workout design (#192), as they
    /// were under *Squat 2x Int*, whose tab has none.
    ///
    /// # Errors
    ///
    /// [`InvalidSbs::Unbuildable`] if a value written here does not build, which
    /// a test pins against.
    pub fn dl_1x_int() -> Result<Self, InvalidSbs> {
        let day = |head: Result<SbsLine, InvalidSbs>,
                   tail: Vec<Result<SbsLine, InvalidSbs>>|
         -> Result<SbsWeek, InvalidSbs> {
            Ok(SbsWeek::new(NonEmpty::of(
                SbsDay::Percentage(NonEmpty::of(
                    head?,
                    tail.into_iter().collect::<Result<_, _>>()?,
                )),
                Vec::new(),
            )))
        };
        Self::new([
            day(rested(4, 5, 8000), vec![every_minute(6, 3, 6000)])?,
            day(
                rested(2, 1, 9000),
                vec![rested(3, 3, 8500), every_minute(6, 3, 6500)],
            )?,
            day(every_minute(6, 3, 7000), Vec::new())?,
            SbsWeek::new(NonEmpty::of(
                SbsDay::Test {
                    reps: count(1)?,
                    then: Vec::new(),
                },
                Vec::new(),
            )),
        ])
    }

    /// Stronger By Science's one-day intermediate squat chart, run on the leg
    /// press (#972).
    ///
    /// Transcribed from the `Squat 1x Int` tab of the operator's copy of SBS's
    /// *28 Training Programs* workbook, read 2026-12-02. The tab names week 4's
    /// lift "Bench Press", read as a slip: every other week is the squat. Its
    /// accessories are dropped, as on *DL 1x Int*.
    ///
    /// The operator, 2026-12-02, on running it on the leg press: *"programming
    /// leg press instead of a conventional squat"*. Which lift it trains is the
    /// mesocycle's business, so nothing here names one.
    ///
    /// # Errors
    ///
    /// [`InvalidSbs::Unbuildable`] if a value written here does not build, which
    /// a test pins against.
    pub fn squat_1x_int() -> Result<Self, InvalidSbs> {
        let one = |day: SbsDay| SbsWeek::new(NonEmpty::of(day, Vec::new()));
        let amrap = |points: i32, shoot_for: Option<u32>, raises: Raises| {
            Ok::<_, InvalidSbs>(one(SbsDay::Amrap {
                share: share(points)?,
                shoot_for: shoot_for.map(count).transpose()?,
                back_off_sets: count(5)?,
                short_by: count(2)?,
                raises,
            }))
        };
        Self::new([
            amrap(7500, Some(10), Raises::NONE)?,
            amrap(
                8500,
                None,
                Raises::new(vec![
                    (count(6)?, Kg::from_grams(2_500)),
                    (count(8)?, Kg::from_grams(5_000)),
                ]),
            )?,
            amrap(8000, Some(8), Raises::NONE)?,
            one(SbsDay::Test {
                reps: count(1)?,
                then: vec![rested(3, 10, 7000)?],
            }),
        ])
    }

    /// What the chart prescribes in a given week and session.
    ///
    /// # Errors
    ///
    /// [`InvalidSbs::NoSuchWeek`] outside weeks one to four, and
    /// [`InvalidSbs::NoSuchSession`] for a session the week does not run.
    pub fn day(&self, week: u32, session: SbsSession) -> Result<SbsDay, InvalidSbs> {
        let index = usize::try_from(week.checked_sub(1).ok_or(InvalidSbs::NoSuchWeek { week })?)
            .map_err(|_| InvalidSbs::NoSuchWeek { week })?;
        self.weeks
            .get(index)
            .ok_or(InvalidSbs::NoSuchWeek { week })?
            .day(session)
            .cloned()
            .ok_or(InvalidSbs::NoSuchSession { week, session })
    }

    /// How many sessions each of its weeks runs.
    #[must_use]
    pub const fn sessions(&self) -> usize {
        self.weeks[0].sessions()
    }

    /// The recovery session this chart provides (#336): its easiest day.
    ///
    /// The operator, 2026-11-12: *"For SBS it's the session before the test,
    /// because that's the easiest session in the programme."* **Easiest is
    /// derived rather than named**, so a chart whose values change keeps
    /// answering: the day whose heaviest share is smallest, and of two at the
    /// same share the one with fewer repetitions in all.
    ///
    /// **A day taken to a maximum is never easiest**: a repetition maximum, an
    /// AMRAP or a test. The lines that follow a test are not taken to one, so
    /// they stand as a day of their own; the operator, 2026-12-02, on *Squat 1x
    /// Int*: *"recovery is the 3×10 @ 70%"*. On *Squat 2x Int* it is week 4's
    /// first, `3×3 @ 75%`, and on *DL 1x Int* week 3's `6×3 @ 70%` on the
    /// minute.
    ///
    /// `None` only for a chart with no line short of a maximum at all.
    #[must_use]
    pub fn recovery(&self) -> Option<SbsDay> {
        self.days()
            .filter_map(|(_, _, day)| match day {
                SbsDay::Percentage(lines) => Some(lines),
                SbsDay::Test { then, .. } => {
                    let mut then = then.into_iter();
                    Some(NonEmpty::of(then.next()?, then.collect()))
                }
                SbsDay::RepMax { .. } | SbsDay::Amrap { .. } => None,
            })
            .filter_map(|lines| {
                let heaviest = lines
                    .iter()
                    .map(|line| line.share.as_basis_points())
                    .max()?;
                let volume = lines.iter().map(SbsLine::volume).sum::<u32>();
                Some((heaviest, volume, SbsDay::Percentage(lines)))
            })
            .min_by_key(|(share, volume, _)| (*share, *volume))
            .map(|(_, _, day)| day)
    }

    /// The day of a week that moves the maximum, if one does.
    ///
    /// # Errors
    ///
    /// [`InvalidSbs::NoSuchWeek`] outside weeks one to four.
    pub fn moving(&self, week: u32) -> Result<Option<SbsDay>, InvalidSbs> {
        let index = usize::try_from(week.checked_sub(1).ok_or(InvalidSbs::NoSuchWeek { week })?)
            .map_err(|_| InvalidSbs::NoSuchWeek { week })?;
        Ok(self
            .weeks
            .get(index)
            .ok_or(InvalidSbs::NoSuchWeek { week })?
            .days()
            .map(|(_, day)| day)
            .find(|day| day.moves_the_maximum())
            .cloned())
    }

    /// The week the chart tests in: the one holding its test day, which
    /// [`Self::new`] puts in week 4.
    #[must_use]
    pub fn test_week(&self) -> Option<&SbsWeek> {
        self.weeks.iter().find(|week| {
            week.days()
                .any(|(_, day)| matches!(day, SbsDay::Test { .. }))
        })
    }

    /// Every day, in order: week, session, and what it prescribes.
    pub fn days(&self) -> impl Iterator<Item = (u32, SbsSession, SbsDay)> + '_ {
        (1_u32..).zip(self.weeks.iter()).flat_map(|(week, days)| {
            days.days()
                .map(move |(session, day)| (week, session, day.clone()))
        })
    }
}

/// A value written into a published chart that does not build.
fn unbuildable(detail: &dyn fmt::Display) -> InvalidSbs {
    InvalidSbs::Unbuildable {
        detail: detail.to_string(),
    }
}

fn count(reps: u32) -> Result<RepCount, InvalidSbs> {
    RepCount::new(reps).map_err(|error| unbuildable(&error))
}

fn share(points: i32) -> Result<Percentage, InvalidSbs> {
    Percentage::from_basis_points(points).map_err(|error| unbuildable(&error))
}

fn line(sets: u32, reps: u32, points: i32, pace: Pace) -> Result<SbsLine, InvalidSbs> {
    Ok(SbsLine {
        sets: count(sets)?,
        reps: count(reps)?,
        share: share(points)?,
        pace,
    })
}

fn rested(sets: u32, reps: u32, points: i32) -> Result<SbsLine, InvalidSbs> {
    line(sets, reps, points, Pace::Rested)
}

fn every_minute(sets: u32, reps: u32, points: i32) -> Result<SbsLine, InvalidSbs> {
    line(sets, reps, points, Pace::EveryMinute)
}

fn rep_max(reps: u32, sets: u32, low: u32, high: u32) -> Result<SbsDay, InvalidSbs> {
    Ok(SbsDay::RepMax {
        reps: count(reps)?,
        back_off_sets: count(sets)?,
        back_off_reps: Target::between(count(low)?, count(high)?)
            .ok_or_else(|| unbuildable(&"a rep range runs low-high and must span"))?,
    })
}

/// What a repetition maximum is worth, as a share of the training maximum to
/// programme from next week.
///
/// **SBS's own table, and deliberately not [`rep_max`](super::repmax::rep_max).**
/// The two answer different questions and disagree by up to five points:
///
/// ```text
///        SBS      repmax.rs (RTS)
/// 8RM    80%      82.5%
/// 5RM    85%      90%
/// 3RM    90%      95%
/// ```
///
/// `repmax.rs` estimates a one-rep maximum from what was lifted. This decides
/// what to programme from next week, and **its generosity is the mechanism** —
/// it is how the bar goes up weekly without a test. A 100 kg triple implies a
/// 105.3 kg maximum under the domain's table and a 111.1 kg one under this.
///
/// Settled by the operator on 2026-09-01: *"yes, keep the SBS rep max
/// separate."* The workbook confirms there is no conservative discount hiding
/// anywhere — its `Maxes` sheet holds one number labelled `MAX`, applied
/// undiscounted.
///
/// `None` for a repetition count the published table does not name. It states
/// three and this does not extrapolate: a fourth row would be ours, not SBS's.
#[must_use]
pub fn training_max_share(reps: RepCount) -> Option<Percentage> {
    let points = match reps.as_u32() {
        1 => 10_000,
        3 => 9_000,
        5 => 8_500,
        8 => 8_000,
        _ => return None,
    };
    Percentage::from_basis_points(points).ok()
}

/// The training maximum to programme from next week, given what was lifted.
///
/// **Raised to the increment, and this departs from the programme notes.** They
/// say to round the inference down:
///
/// > "if you have a training max of 300 going into the week, and you get 235 for
/// > a 10RM, increase your max to 235/.75=313. When it's between two 5-pound
/// > increments, round down. So in this case, you'd use 310."
///
/// Their example works only because 300 is a round number. The operator's
/// counterexample, 2026-09-04: *"295 × 0.75 = 221.25, which rounds down to 220.
/// 220 ÷ 0.75 = 293.33, which rounds down to 290."* Five pounds a week, lost on
/// a **perfect** execution.
///
/// The maximum makes a round trip through the plate grid every repetition-maximum
/// day — down through [`working_load`] to a load, back up through here to a
/// maximum — and rounding down at both ends loses at both ends, amplified by the
/// division. Flooring both, this chart ran the operator from 92.5kg to 70kg over
/// the autumn's three cycles while he did exactly what it asked.
///
/// **So the two roundings are deliberately opposite, because they are different
/// acts.** [`working_load`] floors, because it names a load to put on the bar and
/// must never ask for more than has been shown. This raises, because it infers a
/// maximum from a load that was *already floored* — rounding down again would
/// compound the instruction's own rounding into the model.
///
/// A cycle where every target is met now holds the maximum where it was; one
/// where a target is beaten raises it; one where a target is missed lowers it.
/// None of those was true before.
///
/// `None` where the repetition count is not one the table names, or where the
/// arithmetic will not fit.
#[must_use]
pub fn advance(achieved: Kg, reps: RepCount, increment: Kg) -> Option<Kg> {
    let share = training_max_share(reps)?;
    let points = i64::from(share.as_basis_points());
    if points <= 0 {
        return None;
    }
    let grams = i64::try_from(achieved.as_grams()).ok()?;
    let raw = grams.checked_mul(10_000)?.checked_div(points)?;
    let step = i64::try_from(increment.as_grams()).ok()?;
    if step <= 0 {
        return None;
    }
    let remainder = raw.rem_euclid(step);
    let raised = if remainder == 0 {
        raw
    } else {
        raw.checked_add(step.checked_sub(remainder)?)?
    };
    u64::try_from(raised).ok().map(Kg::from_grams)
}

/// The load a percentage day calls for, floored to the increment.
///
/// **Floored, and never rounded up.** The workbook floors, and the difference is
/// not cosmetic: rounding up would prescribe a load the operator has not shown he
/// can hold, every week, compounding. [`advance`] rounds the other way on
/// purpose, and its documentation says why.
#[must_use]
pub fn working_load(maximum: Kg, share: Percentage, increment: Kg) -> Option<Kg> {
    let raw = i64::try_from(share.of(maximum).as_grams()).ok()?;
    let step = i64::try_from(increment.as_grams()).ok()?;
    if step <= 0 {
        return None;
    }
    let floored = raw - raw.rem_euclid(step);
    u64::try_from(floored).ok().map(Kg::from_grams)
}

/// What a week's repetition-maximum day achieved: the heaviest completed set
/// taken for at least the repetitions the chart asked for.
///
/// **The count is what makes it a maximum, and reading the heaviest set alone
/// got this wrong** (#360). The operator's 8RM day of 2 October 2026 recorded
/// `8 @ 75kg` and then `5 @ 77.5kg`, having gone up and not got the eight. His
/// 8RM was 75kg; taking the 77.5 put the training maximum at 97.5kg instead of
/// 95kg, and every week after it is a share of that.
///
/// **At least, rather than exactly.** Nine repetitions at 75kg proves the 8RM is
/// 75kg or more, so the set is evidence and the floor it gives is honest.
/// Demanding the exact count would discard it and reach further down the
/// record for a lighter set — which is the same error in the other direction.
///
/// **`None` where no set reached the count**, and the caller leaves the maximum
/// where it was. Seven repetitions at 75kg does say the 8RM is under 75kg, and
/// nothing in SBS's table says by how much: inventing a discount here would be
/// this crate's arithmetic wearing the chart's authority.
///
/// Also `None` for a week the chart does not name, and for one with no
/// repetition maximum or test in it.
#[must_use]
pub fn achieved(chart: &SbsChart, week: u32, sets: &[CompletedSet]) -> Option<Kg> {
    let wanted = chart.moving(week).ok()??.sets_the_maximum()?;
    sets.iter()
        .filter(|set| set.reps.as_u32() >= wanted.as_u32())
        .map(|set| set.load)
        .max()
}

/// The maximum a cycle is programming from, after the repetition-maximum days it
/// has already run.
///
/// **Where the chart's mechanism actually lives.** Each entry is a week and the
/// sets that week's second session recorded; [`achieved`] says which of them was
/// the repetition maximum and [`training_max_share`] turns it into what the next
/// week programmes from. Applying them in order is the whole of the progression.
///
/// **The sets go in, not a load**, and that is the fix for #360 rather than a
/// shape preference: handing this a number means the caller has already decided
/// which set was the maximum, and deciding that needs the chart's own repetition
/// count. What the record says is the caller's business; what it means is this
/// module's, and a signature that splits them differently invites the split to be
/// made in the wrong place again.
///
/// Entries are applied in the order given, because each advance is a share of
/// the one before it. A week the chart does not name, one whose session sets no
/// maximum, and one that did not reach the count are all skipped — a week nobody
/// trained leaves the maximum where it was, which is right rather than merely
/// convenient.
///
/// **This is the reason SBS reads the record at all**, and it is the ordinary
/// case rather than a special one: a linear ladder reads it too. What differs is
/// what each asks. A ladder asks whether the top set was completed; this asks
/// which set was the maximum and what it weighed.
#[must_use]
pub fn maximum_after(
    chart: &SbsChart,
    opening: Kg,
    performed: &[(u32, Vec<CompletedSet>)],
    increment: Kg,
) -> Kg {
    let mut maximum = opening;
    for (week, sets) in performed {
        let Ok(Some(day)) = chart.moving(*week) else {
            continue;
        };
        if let SbsDay::Amrap { share, raises, .. } = &day {
            if let Some(reached) = amrap_reached(maximum, *share, increment, sets) {
                maximum = Kg::from_grams(
                    maximum
                        .as_grams()
                        .saturating_add(raises.for_reps(reached).as_grams()),
                );
            }
            continue;
        }
        let Some(reps) = day.sets_the_maximum() else {
            continue;
        };
        let Some(achieved) = achieved(chart, *week, sets) else {
            continue;
        };
        if let Some(next) = advance(achieved, reps, increment) {
            maximum = next;
        }
    }
    maximum
}

/// How many repetitions an AMRAP reached: the most any completed set took at
/// the load the day called for or heavier.
///
/// **At the load or heavier**, because the AMRAP is the first set at it and
/// the ones after it are short of it by design. `None` where no set was at
/// the load, and the maximum holds.
fn amrap_reached(
    maximum: Kg,
    share: Percentage,
    increment: Kg,
    sets: &[CompletedSet],
) -> Option<RepCount> {
    let load = working_load(maximum, share, increment)?;
    sets.iter()
        .filter(|set| set.load >= load)
        .map(|set| set.reps)
        .max()
}
