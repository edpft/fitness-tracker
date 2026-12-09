//! Turning Hevy's account of one session into a performed gym session.
//!
//! **A session, not a workout** (§ 3.1). Hevy files one workout per record and
//! the operator split single sessions across several routines, so an account is
//! one or more records and the entity is what they were performed as. Which
//! records belong together is [`super::sessions`]'s question; this builds the
//! entity from the answer.
//!
//! Deterministic and total: the record's values plus the mapping plus the
//! declared zone resolve the entity with no further input. There is no clock
//! and no request in reach, which is what § 9 means and is why this takes
//! `&self` and returns without awaiting anything. The operator's edits are the
//! canonical layer's (§ II.2), not this one's.
//!
//! **What cannot be expressed is rejected, never coerced.** The grammatical
//! part of a record translates, the ungrammatical part does not, and
//! translation never guesses which repair was meant (§ 37). A refused set does
//! not cost its exercise; a refused exercise does not cost its workout; a
//! refused grouping does not cost its members, which fall back to being
//! ordinary items in the order the record gave them. A template the mapping does
//! not cover passes through under the name Hevy's catalogue gives it (§ 8,
//! #1008); the one thing that stops the run is a template the catalogue, as
//! last listed, does not hold either, so the run lists it again.

use application::{NormalisationError, Translation, ports::Translator};
use domain::{
    gym::{
        DistanceExercise, DurationExercise, GymWorkout, Load, Named, Performed, PerformedExercise,
        PerformedGymSession, RepsExercise, Rir, Set, SetKind, SignedKg, Superset, WorkoutItem,
        exercise::Exercise,
    },
    landing::{EventKind, LandedRecord},
    measure::{Distance, Duration, Kg, Metres, PositiveDuration, RepCount},
    normalised::{Refusal, RefusalLocus, RefusalReason, StatedZones},
    prescription::DeliveryReference,
    sequence::{AtLeastTwo, NonEmpty},
};
use std::fmt;

use crate::scribe::Scribe;

use jiff::Timestamp;

use super::{
    account::SessionAccount,
    exercises::{Counted, HevyExercises},
    mapping::{LoadReading, Mapped, lookup},
    payload::{ExerciseEntry, PerformedSet, Workout, WorkoutEnvelope, number},
};

/// The Hevy adapter's translator.
///
/// It holds no connection, and the zone arrives per call, so the same
/// translator answers for any declared configuration and a test can pin both
/// sides of a switchover without building two of them.
///
/// **It holds Hevy's exercise catalogue** (#1008), an interpretive parameter
/// read before the derivation, so a template none of ours is mapped to passes
/// through under the name the catalogue gives it. [`Default`] is the catalogue
/// never listed.
#[derive(Debug, Clone, Default)]
pub struct HevySessionTranslator {
    exercises: HevyExercises,
}

impl HevySessionTranslator {
    pub const fn new(exercises: HevyExercises) -> Self {
        Self { exercises }
    }
}

/// An entry's exercise, in the measure it is counted in, and how its weight
/// reads: one of ours from the mapping, or Hevy's from its catalogue.
#[derive(Debug, Clone)]
enum Placed {
    Reps(Named<RepsExercise>),
    Duration(Named<DurationExercise>),
    Distance(Named<DistanceExercise>),
}

impl Placed {
    /// Ours, for a refusal to name. A source's exercise has no key of ours.
    const fn ours(&self) -> Option<Exercise> {
        match self {
            Self::Reps(exercise) => match exercise.ours() {
                Some(exercise) => Some(Exercise::Reps(exercise)),
                None => None,
            },
            Self::Duration(exercise) => match exercise.ours() {
                Some(exercise) => Some(Exercise::Duration(exercise)),
                None => None,
            },
            Self::Distance(exercise) => match exercise.ours() {
                Some(exercise) => Some(Exercise::Distance(exercise)),
                None => None,
            },
        }
    }
}

#[derive(Debug, Clone)]
struct Reading {
    placed: Placed,
    load: LoadReading,
}

impl From<Mapped> for Reading {
    fn from(mapped: Mapped) -> Self {
        let placed = match mapped.exercise {
            Exercise::Reps(exercise) => Placed::Reps(Named::Ours(exercise)),
            Exercise::Duration(exercise) => Placed::Duration(Named::Ours(exercise)),
            Exercise::Distance(exercise) => Placed::Distance(Named::Ours(exercise)),
        };
        Self {
            placed,
            load: mapped.load,
        }
    }
}

impl Translator for HevySessionTranslator {
    type Account = SessionAccount;
    type Entity = PerformedGymSession;
    /// 2: an exercise is ours or Hevy's (#1008).
    const VERSION: u32 = 2;

    fn translate(
        &self,
        account: &SessionAccount,
        zones: &StatedZones,
    ) -> Result<Translation<PerformedGymSession>, NormalisationError> {
        // Anchored to the session's first workout, for a session-wide refusal
        // that belongs to no one part. A refusal has to point the operator at
        // something they can look up, and a session is not something the source
        // names.
        let mut session = Scribe::new(account.workouts().first());

        // The event kind comes from provenance, which the adapter recorded when
        // the record landed. Reading it again from the body would be a second
        // answer to a question that already has one.
        //
        // **A retraction of any part withdraws the whole session.** A session
        // missing one of the workouts it was performed as is not that session,
        // and keeping the rest would assert something the source has stopped
        // saying. The use case does the withdrawing, off `composes`.
        for record in account.workouts().iter() {
            let event = crate::store::served_by_a_feed(record.provenance())?;
            match event.kind() {
                EventKind::Deleted => {
                    return Ok(Translation::Retraction {
                        of: record.source_record_id().clone(),
                    });
                }
                EventKind::Unrecognised(kind) => {
                    return Ok(session.only(
                        RefusalLocus::Record,
                        RefusalReason::UnreadablePayload {
                            detail: format!("event kind {kind:?} is not one we translate"),
                        },
                    ));
                }
                EventKind::Updated => {}
            }
        }

        // **Every workout, or none**, as [`crate::peloton::translate`] does it.
        // § 37's ladder stops at the record: a refused set does not cost its
        // exercise and a refused exercise does not cost its workout, but a
        // session written without a part that refused would be a session
        // understating what was performed — and the run's arithmetic could not
        // say what became of that record, which is what § 38 exists to catch.
        //
        // **Each part keeps its own refusals.** They are raised against the
        // record they happened in rather than against the session's first, so
        // an operator is pointed at the workout they can open.
        let mut workouts = Vec::with_capacity(account.workouts().count());
        let mut refusals: Vec<Refusal> = Vec::new();
        let mut refused = false;

        for record in account.workouts().iter() {
            let mut scribe = Scribe::new(record);
            match self.workout(record, zones, &mut scribe)? {
                Some(workout) => workouts.push(workout),
                None => refused = true,
            }
            refusals.extend(scribe.into_refusals());
        }

        if refused {
            // Non-empty by construction: `workout` notes a reason on every path
            // that returns nothing. The fallback answers the type rather than
            // asserting that with a panic (§ 26).
            return Ok(NonEmpty::new(refusals).map_or_else(
                |_| session.only(RefusalLocus::Record, RefusalReason::NothingTranslatable),
                Translation::Refused,
            ));
        }

        let Ok(workouts) = NonEmpty::new(workouts) else {
            return Ok(session.only(RefusalLocus::Record, RefusalReason::NothingTranslatable));
        };

        Ok(Translation::Entity {
            entity: Box::new(PerformedGymSession::new(workouts)),
            refusals,
        })
    }
}

impl HevySessionTranslator {
    /// One record as one workout, or nothing with the reason noted.
    ///
    /// Every `None` path notes at least one refusal, which is what lets the
    /// caller refuse the session without inventing a reason for it.
    fn workout(
        &self,
        record: &LandedRecord,
        zones: &StatedZones,
        scribe: &mut Scribe,
    ) -> Result<Option<GymWorkout>, NormalisationError> {
        let envelope = match WorkoutEnvelope::read(record.payload().as_bytes()) {
            Ok(envelope) => envelope,
            Err(error) => {
                scribe.note(
                    RefusalLocus::Record,
                    RefusalReason::UnreadablePayload {
                        detail: error.detail,
                    },
                );
                return Ok(None);
            }
        };
        let Some(workout) = envelope.workout else {
            scribe.note(
                RefusalLocus::Record,
                RefusalReason::UnreadablePayload {
                    detail: "an updated event carrying no workout".to_owned(),
                },
            );
            return Ok(None);
        };

        let Ok(instant) = workout.start_time.parse::<Timestamp>() else {
            scribe.note(
                RefusalLocus::Record,
                RefusalReason::UnreadableValue {
                    field: "start_time",
                    detail: workout.start_time.clone(),
                },
            );
            return Ok(None);
        };

        let items = self.items(&workout.exercises, scribe, record)?;
        let Ok(items) = NonEmpty::new(items) else {
            // A workout whose every entry refused. The entry-level reasons are
            // already on the scribe; this only covers a record with no entries
            // at all, which would otherwise refuse silently.
            scribe.note(RefusalLocus::Record, RefusalReason::NothingTranslatable);
            return Ok(None);
        };

        // **An empty routine id is no routine id.** `DeliveryReference` refuses
        // an empty string, and a source that serves `""` is saying the same
        // thing as one that serves nothing — so it is read as absent rather
        // than refused, which would fail a whole workout over a field nothing
        // needed until recently.
        let performed_against = workout
            .routine_id
            .as_ref()
            .and_then(|id| DeliveryReference::try_from(id.clone()).ok());

        // **A duration the source states badly is noted, not fatal.** The sets
        // are the point of the record and refusing the whole workout over its
        // clock would lose every one of them; carrying `None` silently would
        // hide a field that stopped parsing. So the note lands on the scribe and
        // the workout stands without a duration — the state a sheet-logged
        // workout is in anyway.
        let duration = Self::duration(&workout, instant, scribe);

        Ok(Some(GymWorkout::new(
            items,
            zones.started_at(instant),
            duration,
            record.provenance().clone(),
            record.source_record_id().clone(),
            record.id(),
            performed_against,
        )))
    }

    /// How long the workout ran, from the two instants the source states.
    ///
    /// Hevy serves `end_time` on all 170 of the operator's workouts and every
    /// span is between 307 and 6,230 seconds, so each `None` below is a case the
    /// record has not shown rather than one it routinely holds.
    fn duration(
        workout: &Workout<'_>,
        started_at: Timestamp,
        scribe: &mut Scribe,
    ) -> Option<PositiveDuration> {
        let stated = workout.end_time.as_ref()?;
        let Ok(end) = stated.parse::<Timestamp>() else {
            scribe.note(
                RefusalLocus::Record,
                RefusalReason::UnreadableValue {
                    field: "end_time",
                    detail: stated.clone(),
                },
            );
            return None;
        };
        let seconds = end.as_second().checked_sub(started_at.as_second())?;
        let Ok(seconds) = u64::try_from(seconds) else {
            scribe.note(
                RefusalLocus::Record,
                RefusalReason::UnreadableValue {
                    field: "end_time",
                    detail: format!("{stated}, which precedes the start"),
                },
            );
            return None;
        };
        let Ok(duration) = PositiveDuration::from_seconds(seconds) else {
            scribe.note(
                RefusalLocus::Record,
                RefusalReason::UnreadableValue {
                    field: "end_time",
                    detail: format!("{stated}, the same second it started"),
                },
            );
            return None;
        };
        Some(duration)
    }

    /// The workout's ordered items, with groupings resolved.
    fn items(
        &self,
        entries: &[ExerciseEntry<'_>],
        scribe: &mut Scribe,
        record: &LandedRecord,
    ) -> Result<Vec<WorkoutItem>, NormalisationError> {
        let grouping = Grouping::read(entries, scribe);

        let mut items = Vec::new();
        let mut pending: Vec<PerformedExercise> = Vec::new();
        let mut pending_group: Option<u32> = None;

        for entry in entries {
            let Some(exercise) = self.entry(entry, scribe, record)? else {
                // A refused entry ends any run it was part of, because the
                // members either side of it are no longer back to back.
                flush(&mut items, &mut pending, &mut pending_group);
                continue;
            };

            match entry.superset_id.filter(|group| grouping.is_valid(*group)) {
                Some(group) if pending_group == Some(group) => pending.push(exercise),
                Some(group) => {
                    flush(&mut items, &mut pending, &mut pending_group);
                    pending_group = Some(group);
                    pending.push(exercise);
                }
                None => {
                    flush(&mut items, &mut pending, &mut pending_group);
                    items.push(WorkoutItem::Exercise(exercise));
                }
            }
        }
        flush(&mut items, &mut pending, &mut pending_group);

        Ok(items)
    }

    /// One exercise entry with its sets, or nothing if none of them survived.
    fn entry(
        &self,
        entry: &ExerciseEntry<'_>,
        scribe: &mut Scribe,
        record: &LandedRecord,
    ) -> Result<Option<PerformedExercise>, NormalisationError> {
        let Some(reading) = self.place(entry, scribe, record)? else {
            return Ok(None);
        };

        if entry.sets.is_empty() {
            scribe.note_for(
                RefusalLocus::Entry { entry: entry.index },
                reading.placed.ours(),
                RefusalReason::NoSetsInEntry,
            );
            return Ok(None);
        }

        Ok(Self::sets(entry, reading, scribe))
    }

    /// Which exercise an entry is, and how its weight reads.
    ///
    /// **Ours where the mapping holds the template, Hevy's where only the
    /// catalogue does** (§ 8's passthrough, #1008). A template neither holds
    /// stops the derivation naming itself, so the run lists the catalogue and
    /// derives again — unless the catalogue was listed after this record was
    /// served and still did not hold it, which is a custom exercise deleted
    /// after it was used, and only that entry is refused.
    fn place(
        &self,
        entry: &ExerciseEntry<'_>,
        scribe: &mut Scribe,
        record: &LandedRecord,
    ) -> Result<Option<Reading>, NormalisationError> {
        let template = &entry.exercise_template_id;
        if let Some(mapped) = lookup(template) {
            return Ok(Some(Reading::from(mapped)));
        }
        let locus = RefusalLocus::Entry { entry: entry.index };
        let Some(listed) = self.exercises.get(template) else {
            let listed_since = self
                .exercises
                .listed()
                .is_some_and(|listed| listed >= record.record().fetched_at().as_timestamp());
            if listed_since {
                scribe.note_for(
                    locus,
                    None,
                    RefusalReason::Uncatalogued {
                        exercise: template.clone(),
                    },
                );
                return Ok(None);
            }
            return Err(NormalisationError::UnmappedExercise {
                template_id: template.clone(),
                source_record_id: record.source_record_id().as_str().to_owned(),
            });
        };
        let (Some(counted), Some(exercise)) = (listed.counted(), listed.exercise()) else {
            scribe.note_for(
                locus,
                None,
                RefusalReason::Unmodelled {
                    detail: format!(
                        "Hevy's exercise {template} ({:?}), of type {:?},",
                        listed.title, listed.kind
                    ),
                },
            );
            return Ok(None);
        };
        Ok(Some(match counted {
            Counted::Reps(load) => Reading {
                placed: Placed::Reps(Named::Source(exercise)),
                load,
            },
            Counted::Duration(load) => Reading {
                placed: Placed::Duration(Named::Source(exercise)),
                load,
            },
            Counted::Distance(load) => Reading {
                placed: Placed::Distance(Named::Source(exercise)),
                load,
            },
        }))
    }

    /// The entry's sets, in the measure its exercise is counted in.
    ///
    /// Four arms rather than one, because a `Set<RepCount>` and a
    /// `Set<Duration>` are different types — which is the partition doing its
    /// work, and is what makes a set that disagrees with its exercise
    /// impossible to build rather than something to check for.
    fn sets(
        entry: &ExerciseEntry<'_>,
        reading: Reading,
        scribe: &mut Scribe,
    ) -> Option<PerformedExercise> {
        let (ours, load) = (reading.placed.ours(), reading.load);
        match reading.placed {
            Placed::Reps(exercise) => {
                let sets = Self::collect(entry, ours, load, scribe, reps_of);
                NonEmpty::new(sets)
                    .ok()
                    .map(|sets| PerformedExercise::ForReps { exercise, sets })
            }
            Placed::Duration(exercise) => {
                let sets = Self::collect(entry, ours, load, scribe, duration_of);
                NonEmpty::new(sets)
                    .ok()
                    .map(|sets| PerformedExercise::ForDuration { exercise, sets })
            }
            Placed::Distance(exercise) => {
                let sets = Self::collect(entry, ours, load, scribe, distance_of);
                NonEmpty::new(sets)
                    .ok()
                    .map(|sets| PerformedExercise::ForDistance { exercise, sets })
            }
        }
    }

    /// Every set of an entry that translates, with the rest noted.
    ///
    /// Generic over how the measure is read, so the load, the intensity and the
    /// kind — which are the same questions whatever a set is counted in — are
    /// asked once here rather than four times above.
    fn collect<M>(
        entry: &ExerciseEntry<'_>,
        ours: Option<Exercise>,
        load: LoadReading,
        scribe: &mut Scribe,
        measure_of: fn(&PerformedSet<'_>) -> Result<Performed<M>, RefusalReason>,
    ) -> Vec<Set<M>> {
        let mut translated = Vec::with_capacity(entry.sets.len());
        for set in &entry.sets {
            let locus = RefusalLocus::Set {
                entry: entry.index,
                set: set.index,
            };
            match Self::one_set(set, load, measure_of) {
                Ok(translated_set) => translated.push(translated_set),
                Err(reason) => scribe.note_for(locus, ours, reason),
            }
        }
        translated
    }

    fn one_set<M>(
        set: &PerformedSet<'_>,
        load: LoadReading,
        measure_of: fn(&PerformedSet<'_>) -> Result<Performed<M>, RefusalReason>,
    ) -> Result<Set<M>, RefusalReason> {
        Ok(Set {
            load: load_of(set, load)?,
            // The outcome comes from the measure reader, because the sentinel that
            // distinguishes a failed attempt *is* a measure: zero repetitions.
            // Only the repetition reader has one; a hold of no seconds and a run
            // of no distance are not attempts at anything.
            outcome: measure_of(set)?,
            intensity: intensity_of(set)?,
            kind: kind_of(&set.kind)?,
            // Hevy's logged set carries no rest field and no per-set
            // timestamps, and reconstructing it from a linked routine would be
            // prescription masquerading as observation (§ 11). Permanently
            // absent from this adapter, which is § 37 working rather than a gap.
            rest_after: None,
        })
    }
}

/// What a source called a set, in our two kinds.
///
/// `failure` and `dropset` are both working sets to the only question asked of
/// the field. A set taken to failure is zero reps in reserve, which is the
/// reliable signal anyway — the flag was used inconsistently and abandoned. An
/// unrecognised kind refuses rather than defaulting, because defaulting would
/// silently file a set the source meant something else by.
fn kind_of(kind: &str) -> Result<SetKind, RefusalReason> {
    match kind {
        "normal" | "failure" | "dropset" => Ok(SetKind::Working),
        "warmup" => Ok(SetKind::Warmup),
        other => Err(RefusalReason::UnknownSetKind {
            kind: other.to_owned(),
        }),
    }
}

/// Hevy's RPE onto our reps in reserve.
///
/// Hevy glosses RPE as reps in reserve in its own interface and it is used that
/// way, which makes reps in reserve the recorded fact. The mapping is total
/// across the eight positions the source offers; anything else refuses.
///
/// Matched on the number's own characters, so `9.5` never becomes a float on
/// its way to a comparison.
pub(super) fn intensity_of(set: &PerformedSet<'_>) -> Result<Option<Rir>, RefusalReason> {
    let Some(token) = number(set.rpe) else {
        // Absent is absent: not zero, and not carried forward from a neighbour.
        return Ok(None);
    };
    match token {
        "10" | "10.0" => Ok(Some(Rir::Zero)),
        "9.5" => Ok(Some(Rir::ZeroOrOne)),
        "9" | "9.0" => Ok(Some(Rir::One)),
        "8.5" => Ok(Some(Rir::OneOrTwo)),
        "8" | "8.0" => Ok(Some(Rir::Two)),
        "7.5" => Ok(Some(Rir::TwoOrThree)),
        "7" | "7.0" => Ok(Some(Rir::Three)),
        "6" | "6.0" => Ok(Some(Rir::FourOrMore)),
        other => Err(RefusalReason::UnrecognisedIntensity {
            value: other.to_owned(),
        }),
    }
}

/// The weight column, read the way this exercise's mapping says to.
///
/// An absent weight is not a missing value in either reading. On an absolute
/// exercise it is no external load — a bodyweight squat, a set of skipping — and
/// on a relative one it is plain bodyweight. Both are real observations, which
/// is why neither refuses.
fn load_of(set: &PerformedSet<'_>, reading: LoadReading) -> Result<Load, RefusalReason> {
    let unreadable = |error: &dyn fmt::Display| RefusalReason::UnreadableValue {
        field: "weight_kg",
        detail: error.to_string(),
    };
    let token = number(set.weight_kg);

    match reading {
        LoadReading::Absolute => {
            let Some(token) = token else {
                return Ok(Load::UNLOADED);
            };
            Kg::try_from(token)
                .map(Load::absolute)
                .map_err(|error| unreadable(&error))
        }
        LoadReading::Relative | LoadReading::RelativeNegated => {
            let Some(token) = token else {
                return Ok(Load::BODYWEIGHT);
            };
            let delta = SignedKg::try_from(token).map_err(|error| unreadable(&error))?;
            Ok(Load::relative(if reading == LoadReading::RelativeNegated {
                delta.negated()
            } else {
                delta
            }))
        }
    }
}

/// The repetition column, and the one place an outcome is decided.
///
/// **Zero repetitions is a failed attempt, and the count is the discriminator.**
/// Not the source's `failure` set type, which means "taken to failure" and sits on
/// 77 sets in the corpus against this one — keying on it would file 76 completed
/// working sets as attempts and take their volume out of every total. `0002`
/// refused this case as unmodelled; the prescribed side now gives it meaning, and
/// decision record `0007` records the reversal.
///
/// An *absent* rep count still refuses. A source serving no value at all on an
/// exercise counted in repetitions has told us nothing, which is a different thing
/// from telling us the lift was missed.
fn reps_of(set: &PerformedSet<'_>) -> Result<Performed<RepCount>, RefusalReason> {
    let Some(reps) = set.reps else {
        return Err(RefusalReason::UnreadableValue {
            field: "reps",
            detail: "absent on an exercise counted in repetitions".to_owned(),
        });
    };
    Ok(RepCount::new(reps).map_or(Performed::Failed, Performed::Completed))
}

fn duration_of(set: &PerformedSet<'_>) -> Result<Performed<Duration>, RefusalReason> {
    set.duration_seconds
        .map(Duration::from_seconds)
        .map(Performed::Completed)
        .ok_or_else(|| RefusalReason::UnreadableValue {
            field: "duration_seconds",
            detail: "absent on an exercise counted in elapsed time".to_owned(),
        })
}

fn metres_of(set: &PerformedSet<'_>) -> Result<Metres, RefusalReason> {
    let Some(token) = number(set.distance_meters) else {
        return Err(RefusalReason::UnreadableValue {
            field: "distance_meters",
            detail: "absent on an exercise counted in ground covered".to_owned(),
        });
    };
    Metres::try_from(token).map_err(|error| RefusalReason::UnreadableValue {
        field: "distance_meters",
        detail: error.to_string(),
    })
}

fn distance_of(set: &PerformedSet<'_>) -> Result<Performed<Distance>, RefusalReason> {
    metres_of(set).map(|metres| Performed::Completed(Distance { metres }))
}

/// Which of a workout's groupings are supersets, and which are malformed.
///
/// A superset is exercises performed back to back, so its members are
/// contiguous and there are at least two of them. Translation cannot repair a
/// record that breaks this, because every repair is a guess — so the grouping
/// does not translate, the omission is recorded, and its members become
/// ordinary items in their recorded order. The workout is not lost to a bad
/// grouping.
struct Grouping {
    valid: Vec<u32>,
}

impl Grouping {
    fn read(entries: &[ExerciseEntry<'_>], scribe: &mut Scribe) -> Self {
        let mut valid = Vec::new();
        let mut seen: Vec<u32> = Vec::new();

        for entry in entries {
            let Some(group) = entry.superset_id else {
                continue;
            };
            if seen.contains(&group) {
                continue;
            }
            seen.push(group);

            let positions: Vec<usize> = entries
                .iter()
                .enumerate()
                .filter(|(_, other)| other.superset_id == Some(group))
                .map(|(position, _)| position)
                .collect();

            let locus = RefusalLocus::Grouping { group };
            match positions.as_slice() {
                [] | [_] => scribe.note(locus, RefusalReason::SingleMemberGrouping),
                [first, .., last] if last.saturating_sub(*first) + 1 == positions.len() => {
                    valid.push(group);
                }
                _ => scribe.note(locus, RefusalReason::NonContiguousGrouping),
            }
        }

        Self { valid }
    }

    fn is_valid(&self, group: u32) -> bool {
        self.valid.contains(&group)
    }
}

/// Close off a run of grouped exercises.
///
/// Two or more make a superset. One means the grouping was valid when it was
/// read but has lost a member to a refusal since — so it degrades to an
/// ordinary item and the exercise that did translate is kept. Dropping it would
/// cost a good observation to a neighbour's bad one, which is the opposite of
/// what refusal is for. No refusal is noted: the member that went is already
/// recorded, and the grouping is not itself malformed.
fn flush(
    items: &mut Vec<WorkoutItem>,
    pending: &mut Vec<PerformedExercise>,
    group: &mut Option<u32>,
) {
    *group = None;
    let mut members = std::mem::take(pending).into_iter();
    match (members.next(), members.next()) {
        (Some(first), Some(second)) => items.push(WorkoutItem::Superset(Superset {
            members: AtLeastTwo::of(first, second, members.collect()),
        })),
        (Some(only), None) => items.push(WorkoutItem::Exercise(only)),
        _ => {}
    }
}

/// Nothing beyond the accounts it is handed (#809).
/// Hevy's exercise catalogue, which it is handed (#809, #1008).
impl application::Input for HevySessionTranslator {
    fn reads() -> application::Reads {
        application::Reads::of([application::Node::Interpretive(
            application::Interpretive::HevyExercises,
        )])
    }
}
