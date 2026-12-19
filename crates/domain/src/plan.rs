//! The authored unit: a plan, each discipline's mesocycles, and the days they
//! occupy.
//!
//! **Neither `plan` nor `programme` is a level any more** (#224). The
//! operator, 2026-09-24, amending his hierarchy of 2026-09-06:
//!
//! ```text
//! macrocycle → phase → mesocycle → microcycle → session
//! ```
//!
//! where the macrocycle is a school term and the holiday that ends it
//! ([`crate::macrocycle`]), and the mesocycle is a gym and a cycling mesocycle
//! together ([`Mesocycle`]). `Plan` and `Mesocycles` stay only as the way
//! mesocycles are stored and superseded, and go when #222 realises mesocycles
//! one at a time instead of authoring a plan of them.
//!
//! What follows is how they came to be, under the hierarchy of 2026-09-06:
//! `macrocycle → plan → programme → mesocycle → microcycle → session`. Since
//! 2026-10-26 (#589) "programme" names only the programme design
//! ([`crate::prescription::Programme`]), and one discipline's mesocycles inside a
//! plan are [`Mesocycles`].
//!
//! The autumn is **one plan**. It holds a cycling programme and a gym
//! programme, and each of those holds four mesocycles: one entry test and three
//! progressions.
//!
//! **Containment does what succession was doing.** Until 2026-09-06 the
//! mesocycle was the authored unit, and four of them were held together by
//! nothing but successive start dates and a shared stem in their names — so
//! "the autumn plan" existed nowhere and there was no name for the thing being
//! authored (issue #86). A mesocycle has no name now; the plan has one, and
//! re-authoring under it supersedes every mesocycle at once.
//!
//! **The overlap rule mostly stops mattering.** It refused two *differently
//! named* programmes competing for a day, which is now two differently named
//! plans. Inside a plan the two disciplines compete for every day on purpose:
//! running the gym and the bike together is the point of the tool.
//!
//! **`Mesocycles` is generic over its mesocycle rather than written twice.** The
//! two disciplines' mesocycles are different types — one is a lift progressing,
//! the other is rides at zones — but what a plan does with them is
//! identical: keep them in order, refuse two that collide, and answer for a
//! date. Whether the mesocycles themselves converge is a separate question and
//! not settled here.

use std::fmt;

use jiff::{Timestamp, civil::Date};

use crate::{
    cycling::CyclingMesocycle,
    macrocycle::{Chain, Macrocycle},
    newtype::string_name,
    prescription::GymMesocycle,
    sequence::{NonEmpty, TooShort},
};

/// The days something occupies, without saying what.
///
/// **Calendar weeks, not training weeks.** A mesocycle interrupted for a
/// fortnight occupies those weeks whether or not it trains in them, and
/// something starting inside them would be competing for the same days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    start: Date,
    calendar_weeks: u32,
}

impl Span {
    pub const fn new(start: Date, calendar_weeks: u32) -> Self {
        Self {
            start,
            calendar_weeks,
        }
    }

    pub const fn start(self) -> Date {
        self.start
    }

    pub const fn calendar_weeks(self) -> u32 {
        self.calendar_weeks
    }

    /// The day after the last one this span occupies.
    ///
    /// Exclusive, so that a mesocycle starting the Monday after another ends is
    /// adjacent rather than overlapping — which is the common case and must not
    /// be refused.
    #[must_use]
    pub fn end(self) -> Date {
        let days = jiff::Span::new().days(i64::from(self.calendar_weeks).saturating_mul(7));
        self.start.checked_add(days).unwrap_or(self.start)
    }

    /// Whether two spans compete for a day.
    #[must_use]
    pub fn overlaps(self, other: Self) -> bool {
        self.start < other.end() && other.start < self.end()
    }

    /// Whether this span is the one that answers for a date.
    #[must_use]
    pub fn covers(self, date: Date) -> bool {
        date >= self.start && date < self.end()
    }

    /// The span covering both, and everything between them.
    #[must_use]
    pub fn joined(self, other: Self) -> Self {
        let start = if self.start <= other.start {
            self.start
        } else {
            other.start
        };
        let end = if self.end() >= other.end() {
            self.end()
        } else {
            other.end()
        };
        let days = (end - start).get_days();
        Self::new(start, u32::try_from(days / 7).unwrap_or(u32::MAX))
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} to {}",
            self.start,
            self.end().yesterday().unwrap_or(self.start)
        )
    }
}

/// Anything that occupies days: a mesocycle, or one discipline's mesocycles.
pub trait Occupies {
    fn span(&self) -> Span;
}

impl Occupies for GymMesocycle {
    fn span(&self) -> Span {
        Span::new(self.calendar().start(), self.calendar().calendar_weeks())
    }
}

impl Occupies for CyclingMesocycle {
    fn span(&self) -> Span {
        Span::new(
            self.start(),
            u32::try_from(self.calendar_weeks()).unwrap_or(u32::MAX),
        )
    }
}

/// The longest a plan's name may be.
///
/// A terminal line, not a rule about naming: it is printed beside a date and a
/// discipline, and something longer than this wraps.
pub const MAX_NAME: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidPlanName {
    #[error("a plan's name must not be empty")]
    Empty,
    #[error("a plan's name must be at most {MAX_NAME} characters, and this is {length}")]
    TooLong { length: usize },
    #[error("a plan's name must be one line of printable text")]
    NotPrintable,
}

/// What identifies a plan across re-authorings.
///
/// **Its macrocycle's name** (#231): a plan is planned for a macrocycle, so
/// spring 2027's plan is "spring 2027" and nobody types it. The start date was
/// never the key: correcting it would silently fork a new plan rather than
/// amend the one that exists.
///
/// **Free text underneath**, because the plans written before #231 were named
/// by hand ("2026-autumn"). The rules are the ones a label has to satisfy to be
/// an identity at all: surrounding whitespace is trimmed rather than rejected,
/// so `"autumn"` and `" autumn "` cannot become two plans.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlanName(String);

impl TryFrom<String> for PlanName {
    type Error = InvalidPlanName;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(InvalidPlanName::Empty);
        }
        let length = trimmed.chars().count();
        if length > MAX_NAME {
            return Err(InvalidPlanName::TooLong { length });
        }
        if trimmed.chars().any(char::is_control) {
            return Err(InvalidPlanName::NotPrintable);
        }
        Ok(Self(trimmed.to_owned()))
    }
}

string_name!(PlanName, InvalidPlanName);

impl From<&Macrocycle> for PlanName {
    fn from(macrocycle: &Macrocycle) -> Self {
        Self(macrocycle.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a plan numbers its mesocycles from one")]
pub struct InvalidMesocycleOrdinal;

/// Which mesocycle of its plan this is, counting from the first.
///
/// **The plan's number, not the store's identity.** [`PlanId`] and
/// `MesocycleId` are surrogate keys and say nothing an operator reads; this is
/// the number he means by "mesocycle 2" — the entry test is the first mesocycle
/// of the autumn whatever row it landed in. The two are told apart by the type
/// because they read identically in a store holding one plan, which is how
/// `programme show` (now `mesocycle show`) came to print a row id for two weeks (#314).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MesocycleOrdinal(u32);

impl MesocycleOrdinal {
    /// # Errors
    ///
    /// [`InvalidMesocycleOrdinal`] for a zero, which names no mesocycle.
    pub const fn new(value: u32) -> Result<Self, InvalidMesocycleOrdinal> {
        if value < 1 {
            return Err(InvalidMesocycleOrdinal);
        }
        Ok(Self(value))
    }

    /// The first mesocycle of a plan. What every plan has.
    pub const FIRST: Self = Self(1);

    pub const fn as_u32(self) -> u32 {
        self.0
    }
}

impl fmt::Display for MesocycleOrdinal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The identity the store gives a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlanId(i64);

impl PlanId {
    pub const fn new(value: i64) -> Self {
        Self(value)
    }

    pub const fn as_i64(self) -> i64 {
        self.0
    }
}

impl fmt::Display for PlanId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A plan's name and the days it occupies.
///
/// What the overlap rule reads. Carried separately from the plan itself because
/// deciding whether a new plan may be authored needs every existing plan's
/// *span* and none of their contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanWindow {
    name: PlanName,
    span: Span,
}

impl PlanWindow {
    pub const fn new(name: PlanName, span: Span) -> Self {
        Self { name, span }
    }

    pub const fn name(&self) -> &PlanName {
        &self.name
    }

    pub const fn span(&self) -> Span {
        self.span
    }

    /// Whether two plans compete for a day.
    ///
    /// **Versions of one plan never do.** Two windows sharing a name are the
    /// same plan re-authored, and only the latest is ever read, so they are
    /// permitted to sit on top of each other — which is what makes re-authoring
    /// the autumn legal without deleting anything.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        if self.name == other.name {
            return false;
        }
        self.span.overlaps(other.span)
    }
}

impl fmt::Display for PlanWindow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.name, self.span)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidMesocycles {
    #[error("a discipline's mesocycles are at least one")]
    NoMesocycles,
    #[error(
        "mesocycle {at} starts on {start}, which is not after mesocycle {before} ends — \
         two mesocycles of one discipline may not compete for a day"
    )]
    OutOfOrder {
        at: usize,
        before: usize,
        start: Date,
    },
}

/// One discipline's mesocycles inside a plan, in the order they are run.
///
/// **Ordered and non-overlapping, but gaps are legal.** A blank week between two
/// mesocycles is a real thing — a deload nobody programmed, a fortnight away —
/// and a date inside it belongs to neither. What is refused is two mesocycles
/// competing for one day, which would make the answer to "what am I doing today"
/// depend on the order rows came back in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mesocycles<M> {
    mesocycles: NonEmpty<M>,
}

impl<M: Occupies> Mesocycles<M> {
    /// # Errors
    ///
    /// [`InvalidMesocycles`] for no mesocycles at all, or for two that overlap or
    /// are out of order.
    pub fn new(mesocycles: Vec<M>) -> Result<Self, InvalidMesocycles> {
        for (at, pair) in mesocycles.windows(2).enumerate() {
            let (Some(before), Some(next)) = (pair.first(), pair.get(1)) else {
                continue;
            };
            let (before, next) = (before.span(), next.span());
            if next.start() < before.end() {
                return Err(InvalidMesocycles::OutOfOrder {
                    at: at.saturating_add(2),
                    before: at.saturating_add(1),
                    start: next.start(),
                });
            }
        }
        Ok(Self {
            mesocycles: NonEmpty::new(mesocycles)
                .map_err(|_: TooShort| InvalidMesocycles::NoMesocycles)?,
        })
    }

    pub fn mesocycles(&self) -> impl Iterator<Item = &M> {
        self.mesocycles.iter()
    }

    pub const fn first(&self) -> &M {
        self.mesocycles.first()
    }

    pub const fn count(&self) -> usize {
        self.mesocycles.count()
    }

    /// The mesocycle that answers for a date, and where it sits among these.
    ///
    /// `None` for a day in a gap, before the first, or after the last. A real
    /// state, not a fault.
    pub fn on(&self, date: Date) -> Option<(usize, &M)> {
        self.mesocycles
            .iter()
            .enumerate()
            .find(|(_, mesocycle)| mesocycle.span().covers(date))
    }

    /// The mesocycle immediately before a date, if there is one.
    ///
    /// **What a test takes its target from** (decision 0013). Inside a plan that
    /// is the previous element of a list rather than a question for the store —
    /// only a mesocycle at the very start of a plan has to ask.
    pub fn preceding(&self, date: Date) -> Option<&M> {
        self.mesocycles
            .iter()
            .filter(|mesocycle| mesocycle.span().end() <= date)
            .last()
    }

    /// The days these occupy, first mesocycle to last.
    #[must_use]
    pub fn span(&self) -> Span {
        self.mesocycles
            .iter()
            .map(Occupies::span)
            .reduce(Span::joined)
            .unwrap_or_else(|| self.mesocycles.first().span())
    }
}

impl<M: Occupies> Occupies for Mesocycles<M> {
    fn span(&self) -> Span {
        Self::span(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a plan trains something: it holds gym mesocycles, cycling mesocycles, or both")]
pub struct EmptyPlan;

/// What is authored: one plan, holding each discipline's mesocycles.
///
/// **A field per discipline rather than a list.** A plan with two gym sides
/// is not a thing, and a list would let one be built; a `KnownDiscipline` key
/// would be the same list with a lookup in front of it. What this costs is a line
/// per discipline when a third arrives, which is the right price for making the
/// wrong shape unrepresentable.
///
/// **Either may be absent, but not both.** A gym-only plan is what the store has
/// held all autumn, and a cycling-only one is what `fitness plan` writes today;
/// a plan holding neither trains nothing and is refused at construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    name: PlanName,
    authored_at: Timestamp,
    gym: Option<Mesocycles<GymMesocycle>>,
    cycling: Option<Mesocycles<CyclingMesocycle>>,
    /// The cycling chain the macrocycle follows (#222). `None` for a plan
    /// written before chains were stated, which nothing can be committed
    /// against until it is stated again.
    chain: Option<Chain>,
}

impl Plan {
    /// # Errors
    ///
    /// [`EmptyPlan`] if it holds no mesocycle at all.
    pub fn new(
        name: PlanName,
        authored_at: Timestamp,
        gym: Option<Mesocycles<GymMesocycle>>,
        cycling: Option<Mesocycles<CyclingMesocycle>>,
    ) -> Result<Self, EmptyPlan> {
        if gym.is_none() && cycling.is_none() {
            return Err(EmptyPlan);
        }
        Ok(Self {
            name,
            authored_at,
            gym,
            cycling,
            chain: None,
        })
    }

    /// The same plan, following a chain.
    #[must_use]
    pub const fn following(mut self, chain: Chain) -> Self {
        self.chain = Some(chain);
        self
    }

    pub const fn chain(&self) -> Option<Chain> {
        self.chain
    }

    pub const fn name(&self) -> &PlanName {
        &self.name
    }

    pub const fn authored_at(&self) -> Timestamp {
        self.authored_at
    }

    pub const fn gym(&self) -> Option<&Mesocycles<GymMesocycle>> {
        self.gym.as_ref()
    }

    pub const fn cycling(&self) -> Option<&Mesocycles<CyclingMesocycle>> {
        self.cycling.as_ref()
    }

    /// The days this plan occupies, across both disciplines.
    ///
    /// **The two need not start on the same day.** The autumn's do, and that is
    /// an outcome of planning rather than a rule: coherence is a constraint the
    /// planner applies, not an invariant of the type.
    #[must_use]
    pub fn span(&self) -> Span {
        match (self.gym.as_ref(), self.cycling.as_ref()) {
            (Some(gym), Some(cycling)) => gym.span().joined(cycling.span()),
            (Some(gym), None) => gym.span(),
            (None, Some(cycling)) => cycling.span(),
            // Unrepresentable: `new` refuses a plan with neither. Answered
            // rather than panicked, because a plan is not worth an unwrap.
            (None, None) => Span::new(
                self.authored_at
                    .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                    .date(),
                0,
            ),
        }
    }

    /// The name and the days, for the rule that two plans may not compete.
    #[must_use]
    pub fn window(&self) -> PlanWindow {
        PlanWindow::new(self.name.clone(), self.span())
    }

    /// The days of each mesocycle in it, oldest first.
    #[must_use]
    pub fn mesocycle_spans(&self) -> Vec<Span> {
        let span = self.span();
        let mut spans: Vec<Span> = Vec::new();
        for monday in span
            .start()
            .series(jiff::Span::new().weeks(1))
            .take_while(|monday| *monday < span.end())
        {
            if let Some(mesocycle) = self.mesocycle_on(monday)
                && spans.last() != Some(&mesocycle.span())
            {
                spans.push(mesocycle.span());
            }
        }
        spans
    }

    /// The mesocycle running on a date, both disciplines' halves of it.
    ///
    /// `None` for a day neither discipline covers: a gap, or outside the plan.
    #[must_use]
    pub fn mesocycle_on(&self, date: Date) -> Option<Mesocycle<'_>> {
        let gym = self
            .gym
            .as_ref()
            .and_then(|side| side.on(date))
            .map(|(_, mesocycle)| mesocycle);
        let cycling = self
            .cycling
            .as_ref()
            .and_then(|side| side.on(date))
            .map(|(_, mesocycle)| mesocycle);
        let span = gym
            .map(Occupies::span)
            .into_iter()
            .chain(cycling.map(Occupies::span))
            .reduce(Span::joined)?;
        Some(Mesocycle { gym, cycling, span })
    }
}

/// A mesocycle at its level of the hierarchy: a gym mesocycle and a cycling
/// mesocycle together (#224).
///
/// The operator, 2026-09-24: the hierarchy is `macrocycle → phase → mesocycle
/// → microcycle → session`, and the mesocycle in it is the concurrent one. Its
/// halves are each discipline's own type; this is the composition of them.
///
/// **Either half may be missing** while plans are still authored a discipline
/// at a time: a gym-only plan is what the store held all summer. Never both,
/// since then there is no mesocycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mesocycle<'a> {
    gym: Option<&'a GymMesocycle>,
    cycling: Option<&'a CyclingMesocycle>,
    span: Span,
}

impl<'a> Mesocycle<'a> {
    pub const fn gym(&self) -> Option<&'a GymMesocycle> {
        self.gym
    }

    pub const fn cycling(&self) -> Option<&'a CyclingMesocycle> {
        self.cycling
    }

    /// The days it occupies: from the earlier half's start to the later
    /// half's end.
    pub const fn span(&self) -> Span {
        self.span
    }
}
