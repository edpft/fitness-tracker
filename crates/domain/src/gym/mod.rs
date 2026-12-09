//! The gym workout: the normalised layer's entity for what happens in a gym.
//!
//! Declared, version-controlled and owned here (§ II.3), and sources are
//! translated into it rather than the reverse. Nothing in this module knows
//! that Hevy exists — the vocabulary is ours, and the mapping from any one
//! source's identifiers onto it lives with that source's adapter.
//!
//! The reasoning behind every type is in `docs/gym-workout-domain-model.md`,
//! which is the model of record. What is restated here is only what a reader of
//! the code needs in order not to undo it.

pub mod canonical;
pub mod canonicalise;
pub mod check;
pub mod edit;
pub mod equipment;
pub mod exercise;
pub mod identity;
pub mod intensity;
pub mod load;
pub mod manual;
pub mod measured;
pub mod normalised;
pub mod outcome;
pub mod performance;
pub mod performed;
pub mod set;
pub mod workout;

pub use canonical::{
    Account, CanonicalExercise, CanonicalGymSession, CanonicalItem, CanonicalSet, Identified,
    InvalidBounds,
};
pub use canonicalise::{REACHES, canonical_sessions, canonical_sessions_within};
pub use exercise::{
    BlankSourceExercise, DistanceExercise, DurationExercise, Exercise, Named, RepsExercise, Sides,
    SourceExercise, SourceExerciseId, SourceExerciseName, UnknownExercise,
};
pub use intensity::{Rir, UnrecognisedIntensity};
pub use load::{Load, SignedKg};
pub use manual::{Logged, ManualExercise, ManualGymSession, ManualItem, ManualSet};
pub use measured::{
    ComposedFrom, Guess, GuessedExercise, MeasuredGymSession, MeasuredSet, Recorded,
};
pub use normalised::{NormalisedGymSession, Recorder};
pub use outcome::Performed;
pub use performance::{Performance, PerformedSet};
pub use performed::PerformedGymSession;
pub use set::{Set, SetKind};
pub use workout::{GymWorkout, PerformedExercise, Superset, WorkoutItem};
