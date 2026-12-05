//! An authored SBS programme: the chart, bound to a lift and a calendar.
//!
//! **Almost nothing is authored, and that is the point of a published
//! programme.** [`Linear`](crate::prescription::linear::Linear) takes a climb
//! rate and a duration; [`BlockPeriodisation`](crate::prescription::block::BlockPeriodisation)
//! takes a duration that shapes its phases. This takes neither, because the
//! chart states every set, every repetition and every percentage itself
//! ([`chart`](super::chart)). What an operator supplies is which lift, which
//! days, what the opening maximum is, and what fills the other slots.
//!
//! **The duration is not an input either.** A cycle is the chart's weeks it
//! runs: all four, or fewer where the term has no room for them (#732), in the
//! chart's own order. Offering a duration would invite a five-week SBS cycle,
//! which is not a thing that exists.

use crate::{
    gym::exercise::Exercise,
    planner::{Relative, SessionRole},
    prescription::{
        linear::{Primary, PrimaryPattern, SlotFills},
        mesocycle::{InconsistentMesocycle, check_primary},
        schedule::Calendar,
        secondary::Secondary,
    },
};

use super::chart::WEEKS;

/// The session whose result moves the maximum.
///
/// **Not an input, because the chart already says.** Every other climbing
/// programme asks which session advances it, because the answer is genuinely the
/// operator's. Here the second session of every week is the repetition-maximum
/// day — and in week 4 the test — so the gating session is decided by the chart
/// and asking would be asking for a number already stated (decisions 0019 and
/// 0020). Which *weekday* that falls on is the calendar's business, and the
/// operator's schedule already records Friday as his heavy day.
pub const GATING: SessionRole = SessionRole::new(Relative::Higher, Relative::Lower);

/// A cycle of the SBS chart, as authored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sbs {
    primary: Primary,
    fills: SlotFills,
    calendar: Calendar,
    /// The lighter session's own lift and programme (#973). Boxed because
    /// it is rare and a mesocycle is held across every await of a
    /// prescription.
    secondary: Option<Box<Secondary>>,
}

impl Sbs {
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
    /// Build, running the checks the type system cannot.
    ///
    /// # Errors
    ///
    /// [`InconsistentMesocycle`] for a gating role the programme never runs, a
    /// primary not counted in repetitions, a primary exercise that does not fill
    /// the slot named as primary, or `weeks` that are not the chart's weeks,
    /// one to a week of the calendar.
    pub fn new(
        pattern: PrimaryPattern,
        exercise: Exercise,
        fills: SlotFills,
        calendar: Calendar,
        weeks: &[u32],
    ) -> Result<Self, InconsistentMesocycle> {
        let primary = Primary::new(pattern, exercise, GATING);

        check_primary(pattern, exercise, &fills, GATING)?;

        // The chart is four weeks, so a week it does not state is not this
        // programme run longer. A week may be taken more than once (#732).
        let charted = weeks.iter().all(|week| (1..=WEEKS).contains(week));
        let one_each = u32::try_from(weeks.len()).ok() == Some(calendar.duration_weeks());
        if weeks.is_empty() || !charted || !one_each {
            return Err(InconsistentMesocycle::NotTheChartsWeeks {
                weeks: weeks.to_vec(),
                calendar: calendar.duration_weeks(),
            });
        }

        Ok(Self {
            primary,
            fills,
            calendar,
            secondary: None,
        })
    }

    /// Rebuild one that is already stored, keeping the time it was authored.
    ///
    /// The checks are not re-run: a stored programme passed them when it was
    /// written, and re-refusing it now would make a rule change unreadable data.
    #[must_use]
    pub const fn stored(
        pattern: PrimaryPattern,
        exercise: Exercise,
        fills: SlotFills,
        calendar: Calendar,
    ) -> Self {
        Self {
            primary: Primary::new(pattern, exercise, GATING),
            fills,
            calendar,
            secondary: None,
        }
    }

    /// The same cycle with a secondary lift on its lighter session (#973).
    ///
    /// # Errors
    ///
    /// [`InconsistentMesocycle`] for a secondary not counted in repetitions,
    /// one that does not fill its slot on the lighter session, or one that
    /// follows no programme, which a cycle taken from one cannot run.
    pub fn with_secondary(self, secondary: Secondary) -> Result<Self, InconsistentMesocycle> {
        check_primary(
            secondary.pattern(),
            secondary.exercise(),
            &self.fills,
            Secondary::ROLE,
        )?;
        if secondary.programme().is_none() {
            return Err(InconsistentMesocycle::SecondaryFollowsNoProgramme);
        }
        Ok(Self {
            secondary: Some(Box::new(secondary)),
            ..self
        })
    }

    /// The secondary lift, where the lighter session runs one.
    pub fn secondary(&self) -> Option<&Secondary> {
        self.secondary.as_deref()
    }

    /// The cycle as its secondary lift sees it: that lift as the primary,
    /// gated on the lighter session, which is the only one it runs. `None`
    /// for a cycle with no secondary.
    #[must_use]
    pub fn as_secondary(&self) -> Option<Self> {
        let secondary = self.secondary.as_deref()?;
        Some(Self {
            primary: Primary::new(secondary.pattern(), secondary.exercise(), Secondary::ROLE),
            fills: self.fills.clone(),
            calendar: self.calendar.clone(),
            secondary: None,
        })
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

    pub const fn primary(&self) -> PrimaryPattern {
        self.primary.pattern()
    }

    pub const fn primary_exercise(&self) -> Exercise {
        self.primary.exercise()
    }

    /// The session whose result moves the maximum: [`GATING`], or the
    /// lighter session in the view from a secondary lift.
    pub const fn gating_role(&self) -> SessionRole {
        self.primary.gating_role()
    }
}
