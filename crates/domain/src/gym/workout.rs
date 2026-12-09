//! The gym workout: ordered items, each an exercise or a superset.
//!
//! It is a gym workout, not a strength workout. 208 sets in the corpus are
//! running, skipping, sled work, stretching and isometric holds, and what the
//! entity is does not depend on which device recorded it — a session recorded
//! on a watch and the same session recorded here are two observations of one
//! event, reconciled at the canonical layer.
//!
//! **The session is above this, and it is the entity.** The source's workout
//! boundary is not the session boundary — 21 days in the corpus landed more than
//! one record each, three of them four, one training session split across
//! several Hevy routines so the parts could be composed. This module said for a
//! while that composing them was canonical-layer work, and constitution 3.2.0
//! settled it the other way: [`super::PerformedGymSession`] is the normalised
//! entity and a `GymWorkout` is a part of one.
//!
//! A part is still real. It has its own start, its own provenance and its own
//! [`GymWorkout::performed_against`], and every one of those is the part's
//! rather than the session's — which is why this type kept every field it had
//! when the session arrived above it.

use std::fmt;

use crate::landing::{LandingRecordId, Provenance, SourceRecordId};
use crate::prescription::DeliveryReference;

use crate::measure::{Distance, Duration, PositiveDuration, RepCount};
use crate::normalised::StartedAt;
use crate::sequence::{AtLeastTwo, NonEmpty};

use super::{
    exercise::{DistanceExercise, DurationExercise, Named, RepsExercise, SourceExercise},
    set::Set,
};

/// One exercise together with the sets performed of it.
///
/// "Exercise" is the right word for the container even though the literature
/// spends it on the movement. Programming compresses — `back squat 3×5 @ 80%` —
/// in a way recording cannot, since each performed set has its own reps,
/// intensity and rest, so the literature has no term for this and inventing one
/// is legitimate. An exercise holding its sets will not mislead anyone.
///
/// Which variant this is fixes the measure, so a set and its exercise cannot
/// disagree and nothing validates the pairing.
///
/// **The exercise is ours or the source's** ([`Named`]). A source's exercise
/// that nothing maps yet is passed through under its own name (§ 8, #1008)
/// rather than stopping the derivation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PerformedExercise {
    ForReps {
        exercise: Named<RepsExercise>,
        sets: NonEmpty<Set<RepCount>>,
    },
    ForDuration {
        exercise: Named<DurationExercise>,
        sets: NonEmpty<Set<Duration>>,
    },
    ForDistance {
        exercise: Named<DistanceExercise>,
        sets: NonEmpty<Set<Distance>>,
    },
}

impl PerformedExercise {
    /// Our stable key for the exercise, whichever vocabulary it came from.
    /// `None` for a source's exercise, which has no key of ours.
    pub const fn exercise_key(&self) -> Option<&'static str> {
        match self {
            Self::ForReps { exercise, .. } => match exercise.ours() {
                Some(exercise) => Some(exercise.as_str()),
                None => None,
            },
            Self::ForDuration { exercise, .. } => match exercise.ours() {
                Some(exercise) => Some(exercise.as_str()),
                None => None,
            },
            Self::ForDistance { exercise, .. } => match exercise.ours() {
                Some(exercise) => Some(exercise.as_str()),
                None => None,
            },
        }
    }

    /// The source's exercise, where it is one rather than ours.
    pub const fn source_exercise(&self) -> Option<&SourceExercise> {
        match self {
            Self::ForReps { exercise, .. } => exercise.source(),
            Self::ForDuration { exercise, .. } => exercise.source(),
            Self::ForDistance { exercise, .. } => exercise.source(),
        }
    }

    pub const fn measure(&self) -> &'static str {
        match self {
            Self::ForReps { .. } => "reps",
            Self::ForDuration { .. } => "duration",
            Self::ForDistance { .. } => "distance",
        }
    }

    /// How many sets were performed. Never zero.
    pub const fn set_count(&self) -> usize {
        match self {
            Self::ForReps { sets, .. } => sets.count(),
            Self::ForDuration { sets, .. } => sets.count(),
            Self::ForDistance { sets, .. } => sets.count(),
        }
    }
}

impl fmt::Display for PerformedExercise {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ForReps { exercise, .. } => write!(f, "{exercise}")?,
            Self::ForDuration { exercise, .. } => write!(f, "{exercise}")?,
            Self::ForDistance { exercise, .. } => write!(f, "{exercise}")?,
        }
        write!(f, " × {}", self.set_count())
    }
}

/// Exercises performed back to back.
///
/// That is the definition, so its members are contiguous and there are at least
/// two of them, and a container in the ordered sequence is the type that says
/// so. Contiguity is not carried here — a superset holds its members and knows
/// nothing of the sequence it came from — because it is a property of the
/// record's ordering, checked once where that ordering is visible. Nothing
/// downstream can break it, since nothing downstream reorders a workout.
///
/// Grouping *sets* rather than exercises is arguably more faithful to what
/// happens, and was rejected: it would require exercise identity to move onto
/// the set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Superset {
    pub members: AtLeastTwo<PerformedExercise>,
}

/// One position in a workout's ordered sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkoutItem {
    Exercise(PerformedExercise),
    Superset(Superset),
}

impl WorkoutItem {
    /// Every performed exercise in this item, in order — one, or a superset's
    /// members.
    ///
    /// `Send` on the box because a store writes these across an await, and a
    /// boxed iterator is not `Send` unless it says so. Cheaper than an enum
    /// iterator here, and the bound is honest: what it yields is a shared
    /// reference to a type with no interior mutability.
    pub fn exercises(&self) -> Box<dyn Iterator<Item = &PerformedExercise> + Send + '_> {
        match self {
            Self::Exercise(exercise) => Box::new(std::iter::once(exercise)),
            Self::Superset(superset) => Box::new(superset.members.iter()),
        }
    }
}

/// One workout, as one source recorded it. A part of a session, not a session.
///
/// Identified by the landing record it came from, not by the source's record
/// id. Two records sharing a source id are the same source contradicting
/// itself, and keying on the source id would collapse the pair silently —
/// which is the one thing this layer must not do.
///
/// **Which of them stands is decided before this type exists.** § 10 says the
/// later serving supersedes, and a session cannot leave that until later: two
/// servings of one workout are one workout told twice, and grouping them would
/// invent a session of two parts nobody trained. So the adapter sets the earlier
/// serving aside while it groups, counts it, and builds a workout only from the
/// serving that stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GymWorkout {
    items: NonEmpty<WorkoutItem>,
    started_at: StartedAt,
    /// How long the workout ran, where the source states it.
    ///
    /// **`None` is the source saying nothing, not a workout of no length**
    /// (§ 37). Hevy serves `end_time` on all 163 workouts in the corpus, so the
    /// absent case is a payload that omits it rather than a routine occurrence —
    /// but it is the state the other sources are in, and they are the reason a
    /// duration is not simply required. Beyond The White Board serves a `Date`
    /// and the historical spreadsheets a day, neither with a clock; both reach
    /// the same store table through [`super::ManualGymSession`], which states no
    /// duration at all. A session logged on a sheet still took an hour. What is
    /// missing is the record of it.
    ///
    /// **Positive, so a workout of no length cannot be written down** (§ 24).
    /// Every one of the corpus' 163 spans is between 307 and 6,177 seconds, and
    /// a workout that began and ended in the same second is not something a
    /// source has said.
    duration: Option<PositiveDuration>,
    provenance: Provenance,
    source_record_id: SourceRecordId,
    landed_as: LandingRecordId,
    /// The session this was performed against, as the destination named it.
    ///
    /// **This is what makes a prescription knowably performed.** A prescription
    /// delivered somewhere gets a reference back from that destination
    /// (decision 0017); a workout performed against it carries the same
    /// reference, so the two can be joined without guessing from the date. A
    /// heavy session prescribed for Friday and performed on Saturday morning is
    /// still that session performed, and this is what says so.
    ///
    /// `None` for a session performed freehand, or against a routine since
    /// deleted — which is most of the record before delivery existed, and is a
    /// real state rather than a gap to fill in.
    performed_against: Option<DeliveryReference>,
}

impl GymWorkout {
    /// Provenance is a constructor argument rather than a setter, so a workout
    /// that exists is a workout that knows where it came from (§ II.3).
    pub const fn new(
        items: NonEmpty<WorkoutItem>,
        started_at: StartedAt,
        duration: Option<PositiveDuration>,
        provenance: Provenance,
        source_record_id: SourceRecordId,
        landed_as: LandingRecordId,
        performed_against: Option<DeliveryReference>,
    ) -> Self {
        Self {
            items,
            started_at,
            duration,
            provenance,
            source_record_id,
            landed_as,
            performed_against,
        }
    }

    /// The session this was performed against, where the source named one.
    pub const fn performed_against(&self) -> Option<&DeliveryReference> {
        self.performed_against.as_ref()
    }

    pub const fn items(&self) -> &NonEmpty<WorkoutItem> {
        &self.items
    }

    pub const fn started_at(&self) -> &StartedAt {
        &self.started_at
    }

    /// How long the workout ran, where the source states it.
    pub const fn duration(&self) -> Option<PositiveDuration> {
        self.duration
    }

    /// The instant the workout ended, where the source stated how long it ran.
    ///
    /// Derived rather than stored: the source states a start and a length, and
    /// keeping the end as well would be two places for one fact that could
    /// disagree.
    pub fn ended_at(&self) -> Option<jiff::Timestamp> {
        let seconds = i64::try_from(self.duration?.as_seconds()).ok()?;
        self.started_at
            .instant()
            .checked_add(jiff::SignedDuration::from_secs(seconds))
            .ok()
    }

    pub const fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    pub const fn landed_as(&self) -> LandingRecordId {
        self.landed_as
    }

    pub const fn source_record_id(&self) -> &SourceRecordId {
        &self.source_record_id
    }

    /// Every performed exercise, flattened across items in their recorded
    /// order. What an entry count is over.
    pub fn exercises(&self) -> impl Iterator<Item = &PerformedExercise> {
        self.items.iter().flat_map(WorkoutItem::exercises)
    }

    pub fn set_count(&self) -> usize {
        self.exercises()
            .map(PerformedExercise::set_count)
            .sum::<usize>()
    }
}

impl fmt::Display for GymWorkout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} — {} items, {} sets",
            self.started_at,
            self.items.count(),
            self.set_count()
        )
    }
}
