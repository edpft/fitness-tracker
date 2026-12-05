//! The week's secondary lift (#973).
//!
//! **Two gym sessions a week have two patterns** (operator, 2026-12-05). Both
//! sessions run the primary lift, one heavier and one lighter; or one session
//! runs the primary and the other a *secondary* lift. Heavier and lighter mean
//! how taxing a session is, not the load on the bar: *"A 150kg leg press is not
//! as taxing as a 150kg deadlift."* So the primary is always the most taxing
//! lift of the week and takes the heavier session, exactly as it does when it
//! runs both, and the secondary always takes the lighter one. There is no role
//! to choose, which is why this type has none.
//!
//! **Its own lift, its own programme, its own maximum.** Spring 2027 runs the
//! deadlift under *DL 1x Int* and the leg press under *Squat 1x Int*: the leg
//! press is tested in the entry week beside the deadlift, and its week 2 AMRAP
//! moves its own maximum and nobody else's. The lighter session is prescribed
//! from [`GymMesocycle::into_session`](super::GymMesocycle::into_session), the
//! mesocycle seen from that session, in which the secondary is the primary.

use crate::{
    gym::exercise::Exercise,
    planner::{Relative, SessionRole},
    prescription::linear::PrimaryPattern,
    provider::ExternalProgramme,
};

/// The lift the lighter session runs in place of the primary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Secondary {
    pattern: PrimaryPattern,
    exercise: Exercise,
    /// The programme it follows: *Squat 1x Int* in spring 2027. `None` only
    /// beside a test week that nobody published.
    programme: Option<ExternalProgramme>,
}

impl Secondary {
    /// The session it takes: the lighter, because it is the less taxing lift.
    pub const ROLE: SessionRole = SessionRole::new(Relative::Lower, Relative::Higher);

    pub const fn new(
        pattern: PrimaryPattern,
        exercise: Exercise,
        programme: Option<ExternalProgramme>,
    ) -> Self {
        Self {
            pattern,
            exercise,
            programme,
        }
    }

    pub const fn pattern(&self) -> PrimaryPattern {
        self.pattern
    }

    pub const fn exercise(&self) -> Exercise {
        self.exercise
    }

    pub const fn programme(&self) -> Option<&ExternalProgramme> {
        self.programme.as_ref()
    }
}
