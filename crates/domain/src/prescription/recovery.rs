//! A recovery mesocycle: the gym's half of the transition (#336).
//!
//! **The provider's recovery session, twice a week, and neither is
//! essential.** The operator, 2026-11-12: *"Mesocycle providers, like SBS and
//! Peak need to be able to provide recovery weeks … For SBS it's the session
//! before the test, because that's the easiest session in the programme."* And
//! on how many: *"We'd programme it as two sessions with the assumption that 1
//! may be dropped and we don't know which one."* So both sessions of a week are
//! the same session, whichever role the slot rides, and one of them done is the
//! week done.
//!
//! **What the session is, is the chart's**, through
//! [`SbsChart::recovery`](crate::prescription::SbsChart::recovery), and its
//! load is a share of the maximum the term's last test measured. Nothing here
//! names a day or a percentage, so a chart that changes keeps answering.
//!
//! **Each lift recovers on its own programme's easiest day** (operator,
//! 2026-12-19). Where the lighter session runs a [`Secondary`] (#973), that
//! session runs the secondary's programme's recovery session on the secondary
//! lift, as it runs that lift's test and that lift's cycle; the heavier runs
//! the primary's.
//!
//! **No test, no gating role, and no interruptions.** It climbs nothing, so
//! nothing gates; it measures nothing, so the next macrocycle opens with its
//! own entry test; and its weeks are the holiday's, which a closed gym does not
//! push into the next term.

use crate::{
    gym::exercise::Exercise,
    planner::{Relative, SessionRole},
    prescription::{
        linear::{PrimaryPattern, SlotFills},
        mesocycle::{InconsistentMesocycle, check_primary},
        schedule::Calendar,
        secondary::Secondary,
    },
    provider::ExternalProgramme,
};

/// Both sessions of every week of it: the two roles a gym week rides.
const ROLES: [SessionRole; 2] = [
    SessionRole::new(Relative::Higher, Relative::Lower),
    SessionRole::new(Relative::Lower, Relative::Higher),
];

/// The gym's recovery mesocycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recovery {
    pattern: PrimaryPattern,
    exercise: Exercise,
    fills: SlotFills,
    calendar: Calendar,
    /// Whose recovery session it runs: the programme in force when the term
    /// ended.
    programme: ExternalProgramme,
    /// The lift the lighter session recovers on, under its own programme.
    secondary: Option<Box<Secondary>>,
}

impl Recovery {
    /// Build, running the checks the type system cannot.
    ///
    /// # Errors
    ///
    /// [`InconsistentMesocycle`] for a primary not counted in repetitions, or
    /// one that does not fill the slot named as primary on either session;
    /// with a `secondary`, the lighter session is checked against it instead.
    pub fn new(
        pattern: PrimaryPattern,
        exercise: Exercise,
        fills: SlotFills,
        calendar: Calendar,
        programme: ExternalProgramme,
        secondary: Option<Secondary>,
    ) -> Result<Self, InconsistentMesocycle> {
        let recovery = Self::stored(pattern, exercise, fills, calendar, programme);
        if let Some(secondary) = secondary {
            return recovery.with_secondary(secondary);
        }
        for role in ROLES {
            check_primary(pattern, exercise, &recovery.fills, role)?;
        }
        Ok(recovery)
    }

    /// The same recovery with a secondary lift on its lighter session.
    ///
    /// # Errors
    ///
    /// [`InconsistentMesocycle`] where the primary does not fill its slot on
    /// the heavier session, the secondary does not fill its own on the
    /// lighter, or the secondary follows no programme whose recovery session
    /// it could run.
    pub fn with_secondary(self, secondary: Secondary) -> Result<Self, InconsistentMesocycle> {
        let [heavier, _] = ROLES;
        check_primary(self.pattern, self.exercise, &self.fills, heavier)?;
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

    /// The recovery as its secondary lift sees it: that lift as the primary,
    /// recovering on its own programme's session. `None` with no secondary.
    #[must_use]
    pub fn as_secondary(&self) -> Option<Self> {
        let secondary = self.secondary.as_deref()?;
        Some(Self::stored(
            secondary.pattern(),
            secondary.exercise(),
            self.fills.clone(),
            self.calendar.clone(),
            secondary.programme()?.clone(),
        ))
    }

    /// Rebuild one that is already stored. The checks are not re-run.
    #[must_use]
    pub const fn stored(
        pattern: PrimaryPattern,
        exercise: Exercise,
        fills: SlotFills,
        calendar: Calendar,
        programme: ExternalProgramme,
    ) -> Self {
        Self {
            pattern,
            exercise,
            fills,
            calendar,
            programme,
            secondary: None,
        }
    }

    /// The same mesocycle on another calendar of the same length (#177).
    pub(crate) fn recalendared(&self, calendar: Calendar) -> Self {
        Self {
            calendar,
            ..self.clone()
        }
    }

    pub const fn primary(&self) -> PrimaryPattern {
        self.pattern
    }

    pub const fn primary_exercise(&self) -> Exercise {
        self.exercise
    }

    pub const fn fills(&self) -> &SlotFills {
        &self.fills
    }

    pub(crate) const fn fills_mut(&mut self) -> &mut SlotFills {
        &mut self.fills
    }

    pub const fn calendar(&self) -> &Calendar {
        &self.calendar
    }

    pub const fn programme(&self) -> &ExternalProgramme {
        &self.programme
    }
}
