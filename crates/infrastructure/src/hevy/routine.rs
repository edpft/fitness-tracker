//! Rendering an issued session as a Hevy routine.
//!
//! **A renderer, in the sense the terminal is one.** Nothing here decides what
//! to do in the gym; that was settled before this module was called. What it
//! decides is how an instruction survives the trip into a vocabulary that is
//! narrower than ours — and, where it cannot, that the loss is named rather than
//! quietly taken.
//!
//! ## What the source can hold, and what it cannot
//!
//! Verified against the published schema rather than remembered:
//!
//! - A rep **range** is native (`rep_range`), so `4-6` crosses as `4-6` rather
//!   than as a lie about four.
//! - A **warm-up** is a set type, so the ramp arrives marked as a ramp and does
//!   not inflate a volume count on the phone.
//! - **Supersets** are an id shared between exercises, and take as many members
//!   as we group.
//! - **Rest is per exercise, not per set.** Ours is per set, so the longest
//!   instruction found is written and anything that disagrees goes to the notes.
//!   Sets on the minute have no rest a timer can hold, so they go in an entry
//!   of their own, with no rest and the note "EMOM" (#974).
//! - There is **no effort field on a routine set** — `rpe` exists when logging a
//!   workout and not when prescribing one. Every effort target is therefore a
//!   note, which is a change of medium rather than a loss.
//!
//! ## One exercise, one template, however many signs
//!
//! A Hevy exercise entry names exactly one template, and which template an
//! exercise is written to depends on the *sign* of the load
//! ([`super::writable`]). Sets of one exercise are therefore grouped by the
//! template they resolve to, and a run of sets that changes sign becomes two
//! entries rather than one entry with a wrong number in it. In practice every
//! session so far produces exactly one group per exercise; the grouping is what
//! makes the case where it does not a correct routine instead of a silent
//! coercion.

use std::fmt;

use application::{Deliverable, Unexpressed};
use domain::{
    gym::{Exercise, Load, Rir},
    measure::{Kg, Spans},
    planner::Relative,
    prescription::{
        Prescribed, PrescribedExercise, PrescribedItem, PrescribedRest, PrescribedSet, Target,
    },
};
use serde::Serialize;
use serde_json::value::RawValue;

use super::writable::write_load;

/// The body of a create-routine request.
#[derive(Debug, Serialize)]
pub struct CreateRoutine {
    pub routine: RoutineBody,
}

#[derive(Debug, Serialize)]
pub struct RoutineBody {
    pub title: String,
    pub folder_id: Option<i64>,
    pub notes: String,
    pub exercises: Vec<RoutineExercise>,
}

#[derive(Debug, Serialize)]
pub struct RoutineExercise {
    pub exercise_template_id: String,
    /// Serialised even when absent. The published schema documents it as
    /// nullable with a null example, so an explicit null is what the source is
    /// described as expecting — omitting the key relies on a validator's
    /// tolerance instead.
    pub superset_id: Option<u32>,
    pub rest_seconds: Option<u64>,
    pub notes: String,
    pub sets: Vec<RoutineSet>,
}

#[derive(Debug, Serialize)]
pub struct RoutineSet {
    /// `normal` or `warmup`. The other two the source accepts — `dropset`,
    /// `failure` — describe how a set *went*, which is a performed fact and
    /// never something to prescribe.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// Serialised through [`RawValue`] rather than as an `f64`: a load is fixed
    /// point precisely so it survives a round trip, and turning 62.5 into a
    /// binary float on the way out would undo that at the last step.
    pub weight_kg: Option<Box<RawValue>>,
    pub reps: Option<u32>,
    /// **Omitted rather than null**, unlike its siblings. The published schema
    /// calls it nullable on both endpoints and `POST` agrees, but `PUT` refuses
    /// a null — "Expected object, received null", once per set without a range.
    /// Found live on 2026-09-15, on the first replacement ever sent: a stub
    /// takes whatever it is given, so only the source could say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rep_range: Option<RepRange>,
    pub distance_meters: Option<u64>,
    pub duration_seconds: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct RepRange {
    pub start: u32,
    pub end: u32,
}

/// A session, rendered — and whatever the source had no way to state.
pub struct Rendered {
    pub body: RoutineBody,
    pub unexpressed: Vec<Unexpressed>,
}

/// **Zero-padded, and the role after it.** The number orders the folder and the
/// role says what the session is; nothing else fits a phone's routine list at a
/// glance. Two digits because a macrocycle is a few dozen sessions, and a wider
/// one still sorts correctly — it is the padding that makes 9 come before 10,
/// not the width.
///
/// **The folder is the macrocycle, so the number is the macrocycle's** (#312).
/// It was the session's position in its *mesocycle* until 2026-09-30, which
/// restarted partway down a folder and put two `01`s in the autumn's.
///
/// **"Light" and "Heavy" are Hevy's words now, not the domain's.** A role is an
/// intensity and a volume since 2026-09-20 (issue #63) and prints as both; a
/// routine list on a phone has room for one word, and these are the two the
/// operator has been reading all year. Only the intensity is named because it
/// is what tells his two gym sessions apart.
fn title(session: &Deliverable) -> String {
    let role = match session.workout.session_role().intensity() {
        Relative::Lower => "Light",
        Relative::Higher => "Heavy",
    };
    format!("{:02} {role}", session.ordinal.as_u32())
}

/// What the routine says about itself, for an operator looking at it later.
///
/// **The session's address in the hierarchy, and nothing else** (#312): which
/// macrocycle, which mesocycle of it, which microcycle of that. The operator,
/// 2026-09-30, on what it should read: *"no date, just macrocycle, mesocycle,
/// microcycle"*. The date it was issued for went with the same change — Hevy
/// stamps a routine with the day it was created and the folder is one
/// macrocycle, so the note was spending a third of itself on the one fact the
/// phone already had.
///
/// Not the anchor and not the parameters: those are recorded on the
/// prescription, which is the record, and repeating them here would put a second
/// copy somewhere nothing keeps current.
fn notes(session: &Deliverable) -> String {
    // A holding week is no microcycle of this mesocycle, so it is named rather
    // than numbered (#190). Read from the resolved address and not from the
    // week's kind, so that what "no microcycle" means is decided in one place.
    let microcycle = session.microcycle.map_or_else(
        || "holding".to_owned(),
        |index| format!("microcycle {}", index.as_u32()),
    );
    // **A re-run says so, and only when it is one** (#313). The operator asked
    // for it because a second attempt at one microcycle otherwise reads as the
    // same routine twice, a week apart, with nothing to say why.
    let rerun = session
        .rerun
        .map_or_else(String::new, |rerun| format!(" (rerun {rerun})"));
    format!(
        "{} · mesocycle {} · {microcycle}{rerun}",
        session.plan, session.mesocycle
    )
}

/// Render a session, and say what would not go.
pub fn render(session: &Deliverable, folder_id: Option<i64>) -> Rendered {
    let mut exercises = Vec::new();
    let mut unexpressed = Vec::new();
    let mut next_superset = 0_u32;

    for item in session.workout.shape().items().iter() {
        match item {
            PrescribedItem::Exercise { exercise, .. } => {
                render_exercise(exercise, None, &mut exercises, &mut unexpressed);
            }
            PrescribedItem::Superset(superset) => {
                let id = next_superset;
                next_superset = next_superset.saturating_add(1);
                for member in superset.members.iter() {
                    render_exercise(&member.exercise, Some(id), &mut exercises, &mut unexpressed);
                }
            }
        }
    }

    Rendered {
        body: RoutineBody {
            title: title(session),
            folder_id,
            notes: notes(session),
            exercises,
        },
        unexpressed,
    }
}

/// One prescribed exercise, as however many entries its loads require.
fn render_exercise(
    prescribed: &PrescribedExercise,
    superset_id: Option<u32>,
    into: &mut Vec<RoutineExercise>,
    unexpressed: &mut Vec<Unexpressed>,
) {
    let (exercise, rendered) = match prescribed {
        PrescribedExercise::ForReps { exercise, sets, .. } => (
            Exercise::Reps(*exercise),
            sets.iter()
                .map(|set| reps_set(Exercise::Reps(*exercise), set))
                .collect::<Vec<_>>(),
        ),
        PrescribedExercise::ForDuration { exercise, sets } => (
            Exercise::Duration(*exercise),
            sets.iter()
                .map(|set| duration_set(Exercise::Duration(*exercise), set))
                .collect::<Vec<_>>(),
        ),
        PrescribedExercise::ForDistance { exercise, sets } => (
            Exercise::Distance(*exercise),
            sets.iter()
                .map(|set| distance_set(Exercise::Distance(*exercise), set))
                .collect::<Vec<_>>(),
        ),
    };

    let mut refused = 0_usize;
    let mut reason = String::new();
    // Keyed on the template and on whether the sets start on the minute.
    let mut groups: Vec<((String, bool), Vec<RoutineSet>)> = Vec::new();
    // **Which bands, first.** Hevy has a number for assistance and nowhere to
    // say what gives it, so the bands go in the note (#454).
    let bands: Vec<String> = match prescribed {
        PrescribedExercise::ForReps {
            assisted: Some(setting),
            ..
        } => vec![setting.to_string()],
        _ => Vec::new(),
    };
    // The rested sets' notes, and those of the sets on the minute: a rest
    // range is the rested sets' alone, and an entry carries only its own.
    let mut rested_notes = bands.clone();
    let mut emom_notes = [vec!["EMOM".to_owned()], bands].concat();
    let mut rest_seconds = None;

    for outcome in rendered {
        match outcome {
            SetOutcome::Written {
                template_id,
                set,
                annotation,
                rest,
                emom,
            } => {
                let annotations = if emom {
                    &mut emom_notes
                } else {
                    &mut rested_notes
                };
                if let Some(annotation) = annotation
                    && !annotations.contains(&annotation)
                {
                    annotations.push(annotation);
                }
                // **The longest, not the first.** The primary's ramp rests
                // into its working set at the bottom of the range and between
                // working sets across the whole of it, so taking the first rest
                // found would put the warm-up's number on the exercise.
                rest_seconds = rest_seconds.max(rest);
                let key = (template_id, emom);
                match groups.last_mut() {
                    // Consecutive sets on one template stay one entry; a change
                    // of sign opens a new one, and so does a change of pace.
                    Some((current, sets)) if *current == key => sets.push(set),
                    _ => groups.push((key, vec![set])),
                }
            }
            SetOutcome::Refused { message } => {
                refused = refused.saturating_add(1);
                reason = message;
            }
        }
    }

    if refused > 0 {
        unexpressed.push(Unexpressed {
            exercise,
            reason: format!("{refused} of its sets could not be written: {reason}"),
        });
    }

    for ((template_id, emom), sets) in groups {
        let (rest_seconds, notes) = if emom {
            (None, emom_notes.join("; "))
        } else {
            (rest_seconds, rested_notes.join("; "))
        };
        into.push(RoutineExercise {
            exercise_template_id: template_id,
            superset_id,
            rest_seconds,
            notes,
            sets,
        });
    }
}

/// What became of one prescribed set.
enum SetOutcome {
    Written {
        template_id: String,
        set: RoutineSet,
        /// What the source has no field for, in words.
        annotation: Option<String>,
        rest: Option<u64>,
        /// Whether the set starts on the minute.
        emom: bool,
    },
    Refused {
        message: String,
    },
}

/// The load and the template, or why neither.
///
/// A set that pins no load still needs a template, so it resolves one at zero —
/// which is the same template any unloaded set of that exercise would take.
fn resolve(exercise: Exercise, load: Load) -> Result<(String, Kg), String> {
    let written = write_load(exercise, load).map_err(|error| error.to_string())?;
    Ok((written.template_id.to_owned(), written.weight))
}

fn weight(kg: Kg) -> Option<Box<RawValue>> {
    RawValue::from_string(kg.to_string()).ok()
}

const fn kind(warmup: bool) -> &'static str {
    if warmup { "warmup" } else { "normal" }
}

/// The rest a set instructs, at its longest.
///
/// **The top of the range, not the bottom.** The source takes one number per
/// exercise where we prescribe one per set, so something has to be chosen, and
/// the operator's instruction is to take the longest — a rest cut short is a
/// worse error than one overrun, and the range itself survives in the notes.
fn rest_of<M: Spans>(set: &PrescribedSet<M>) -> Option<u64> {
    set.rest
        .and_then(PrescribedRest::after)
        .map(|rest| rest.maximum().as_seconds())
}

/// Whether a set starts on the minute.
const fn emom_of<M: Spans>(set: &PrescribedSet<M>) -> bool {
    matches!(set.rest, Some(PrescribedRest::Emom))
}

/// Everything about a set the source has no field for, as one phrase.
///
/// **This is the graceful-degradation path**, and it is deliberately the only
/// one: a routine set has no effort field, no per-set rest, and no range for a
/// hold or a carry — so each of those becomes words rather than being dropped.
/// An empty result means the source could state the set in full.
fn note_of<M: fmt::Display + Spans>(
    set: &PrescribedSet<M>,
    ranged: Option<String>,
) -> Option<String> {
    let parts: Vec<String> = [annotate(&set.prescription), ranged, rest_note(set)]
        .into_iter()
        .flatten()
        .collect();

    if parts.is_empty() {
        None
    } else {
        Some(parts.join("; "))
    }
}

/// The rest instruction as words, where it says more than one number can.
fn rest_note(set: &PrescribedSet<impl Spans>) -> Option<String> {
    match set.rest?.after()? {
        Target::Exactly(_) => None,
        range @ Target::Range { .. } => Some(format!("rest {range}")),
    }
}

/// The effort target, and anything else the source cannot state, in words.
fn annotate<M: std::fmt::Display + Spans>(prescription: &Prescribed<M>) -> Option<String> {
    match prescription {
        Prescribed::Fixed { effort, .. } => {
            effort.map(|effort| format!("{} in reserve", Rir::as_str(effort)))
        }
        Prescribed::ToEffort {
            effort, predicted, ..
        } => Some(predicted.as_ref().map_or_else(
            || format!("AMRAP, {} in reserve", Rir::as_str(*effort)),
            |measure| format!("AMRAP (~{measure}), {} in reserve", Rir::as_str(*effort)),
        )),
        Prescribed::ShortOfAmrap { short_by, .. } => Some(format!("AMRAP − {short_by}")),
    }
}

fn reps_set(exercise: Exercise, set: &PrescribedSet<domain::measure::RepCount>) -> SetOutcome {
    let (template_id, kg) = match resolve(exercise, set.prescription.load()) {
        Ok(resolved) => resolved,
        Err(message) => return SetOutcome::Refused { message },
    };

    let (reps, rep_range) = match set.prescription.measure() {
        Some(Target::Exactly(count)) => (Some(count.as_u32()), None),
        Some(range @ Target::Range { .. }) => (
            None,
            Some(RepRange {
                start: range.minimum().as_u32(),
                end: range.maximum().as_u32(),
            }),
        ),
        None => (None, None),
    };

    SetOutcome::Written {
        template_id,
        set: RoutineSet {
            kind: kind(set.warmup),
            weight_kg: weight(kg),
            reps,
            rep_range,
            distance_meters: None,
            duration_seconds: None,
        },
        annotation: note_of(set, None),
        rest: rest_of(set),
        emom: emom_of(set),
    }
}

fn duration_set(exercise: Exercise, set: &PrescribedSet<domain::measure::Duration>) -> SetOutcome {
    let (template_id, kg) = match resolve(exercise, set.prescription.load()) {
        Ok(resolved) => resolved,
        Err(message) => return SetOutcome::Refused { message },
    };

    // No range field for a hold, so the low bound is written and the range goes
    // to the notes — stated rather than rounded away.
    let (seconds, ranged) = match set.prescription.measure() {
        Some(Target::Exactly(duration)) => (Some(duration.as_seconds()), None),
        Some(range @ Target::Range { .. }) => {
            (Some(range.minimum().as_seconds()), Some(format!("{range}")))
        }
        None => (None, None),
    };

    SetOutcome::Written {
        template_id,
        set: RoutineSet {
            kind: kind(set.warmup),
            weight_kg: weight(kg),
            reps: None,
            rep_range: None,
            distance_meters: None,
            duration_seconds: seconds,
        },
        annotation: note_of(set, ranged),
        rest: rest_of(set),
        emom: emom_of(set),
    }
}

fn distance_set(exercise: Exercise, set: &PrescribedSet<domain::measure::Distance>) -> SetOutcome {
    let (template_id, kg) = match resolve(exercise, set.prescription.load()) {
        Ok(resolved) => resolved,
        Err(message) => return SetOutcome::Refused { message },
    };

    let metres = |distance: &domain::measure::Distance| distance.metres.as_millimetres() / 1_000;

    let (distance, ranged) = match set.prescription.measure() {
        Some(Target::Exactly(target)) => (Some(metres(target)), None),
        Some(range @ Target::Range { .. }) => {
            (Some(metres(&range.minimum())), Some(format!("{range}")))
        }
        None => (None, None),
    };

    SetOutcome::Written {
        template_id,
        set: RoutineSet {
            kind: kind(set.warmup),
            weight_kg: weight(kg),
            reps: None,
            rep_range: None,
            distance_meters: distance,
            duration_seconds: None,
        },
        annotation: note_of(set, ranged),
        rest: rest_of(set),
        emom: emom_of(set),
    }
}

#[cfg(test)]
mod tests {
    use domain::{
        gym::{Exercise, Load, RepsExercise, Rir},
        measure::{Kg, RepCount},
        prescription::{Prescribed, PrescribedSet, Target},
    };

    use super::{SetOutcome, reps_set};

    /// What a working set on the leg press crosses as: its reps, its range,
    /// and the note.
    fn crossed(prescription: Prescribed<RepCount>) -> Option<(Option<u32>, bool, Option<String>)> {
        let set = PrescribedSet {
            prescription,
            rest: None,
            warmup: false,
        };
        match reps_set(Exercise::Reps(RepsExercise::LegPressMachine), &set) {
            SetOutcome::Written {
                set, annotation, ..
            } => Some((set.reps, set.rep_range.is_some(), annotation)),
            SetOutcome::Refused { .. } => None,
        }
    }

    /// **An AMRAP and the sets short of it cross with no count** (#972): the
    /// count is found in the room, so the note says what the set is.
    #[test]
    fn an_amrap_and_the_sets_short_of_it_cross_with_no_count() {
        let load = Load::Absolute(Kg::from_grams(150_000));
        let ten = RepCount::new(10).expect("ten is a repetition count");
        let two = RepCount::new(2).expect("two is a repetition count");
        assert_eq!(
            crossed(Prescribed::ToEffort {
                load,
                effort: Rir::Zero,
                predicted: Some(Target::Exactly(ten)),
            }),
            Some((None, false, Some("AMRAP (~10), 0 in reserve".to_owned())))
        );
        assert_eq!(
            crossed(Prescribed::ShortOfAmrap {
                load,
                short_by: two
            }),
            Some((None, false, Some("AMRAP − 2".to_owned())))
        );
    }
}
