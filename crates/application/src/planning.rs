//! Planning a macrocycle (#231): what is asked, and what the answers make.
//!
//! **Two steps, because the second depends on the first.** The programmes and
//! the lifts decide which slots are asked at all: the primary fills its own,
//! and a secondary takes its slot on the lighter session (#973). So the lifts
//! are stated, then the slots and the entry tests' targets are asked, then
//! [`Committing::opening`](crate::commit::Committing::opening) builds the
//! plan.

use domain::{
    gym::exercise::{Exercise, RepsExercise},
    macrocycle::{Chain, Macrocycle},
    measure::{Kg, RepCount},
    planner::Relative,
    prescription::{
        Anchor, AnchorProvenance, ByIntensity, Fill, PublishedSbs, Secondary, SlotFills, SlotId,
        StaticFill,
        authored::AuthoredSecondary,
        candidates::{SlotQuestion, for_primary},
        linear::PrimaryPattern,
    },
};
use jiff::civil::Date;

use crate::{commit::Opening, offer::Offer, one_rep_max::Heaviest};

/// What the first step states: the programmes, their lifts and the chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stated {
    pub macrocycle: Macrocycle,
    pub chain: Chain,
    pub programme: PublishedSbs,
    pub lift: RepsExercise,
    /// The lighter session's programme and lift, where it runs one (#973).
    pub secondary: Option<(PublishedSbs, RepsExercise)>,
}

/// Why the answers do not make a plan.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanningError {
    #[error("{lift} is not a {pattern} lift, which {programme} trains")]
    NotItsPattern {
        lift: &'static str,
        pattern: PrimaryPattern,
        programme: &'static str,
    },
    #[error(
        "the secondary's programme is {pattern}, as the primary's is: the two sessions \
         train a squat and a hinge"
    )]
    SamePattern { pattern: PrimaryPattern },
    #[error("{slot} needs an exercise")]
    Unanswered { slot: SlotId },
    #[error("{slot} needs its sets and reps")]
    NoCount { slot: SlotId },
    #[error("the record has no {lift} to aim the entry test at, so it needs a target of your own")]
    NoTarget { lift: &'static str },
    #[error("{0}")]
    Anchor(String),
}

impl Stated {
    /// # Errors
    ///
    /// [`PlanningError`] if a lift is not one its programme's pattern offers,
    /// or the secondary's programme trains the primary's pattern.
    pub fn new(
        macrocycle: Macrocycle,
        chain: Chain,
        programme: PublishedSbs,
        lift: RepsExercise,
        secondary: Option<(PublishedSbs, RepsExercise)>,
    ) -> Result<Self, PlanningError> {
        offered_for(programme, lift)?;
        if let Some((other, other_lift)) = secondary {
            if other.pattern() == programme.pattern() {
                return Err(PlanningError::SamePattern {
                    pattern: programme.pattern(),
                });
            }
            offered_for(other, other_lift)?;
        }
        Ok(Self {
            macrocycle,
            chain,
            programme,
            lift,
            secondary,
        })
    }

    /// What is asked about each slot, in [`SlotId::ALL`] order.
    #[must_use]
    pub fn questions(&self) -> Vec<(SlotId, SlotQuestion)> {
        SlotId::ALL
            .iter()
            .map(|slot| {
                (
                    *slot,
                    slot.question(self.programme.pattern(), self.primary(), self.secondary()),
                )
            })
            .collect()
    }

    const fn primary(&self) -> Exercise {
        Exercise::Reps(self.lift)
    }

    fn secondary(&self) -> Option<(PrimaryPattern, Exercise)> {
        self.secondary
            .map(|(programme, lift)| (programme.pattern(), Exercise::Reps(lift)))
    }

    /// The plan's opening, from the answers to the second step.
    ///
    /// `answer` gives what was chosen for a slot, and is asked only about the
    /// slots [`Self::questions`] asks; `primary` and `secondary` are the entry
    /// tests' targets.
    ///
    /// # Errors
    ///
    /// [`PlanningError`] if a slot asked is unanswered, or a static one has no
    /// count.
    pub fn opening(
        &self,
        answer: impl Fn(SlotId) -> Answer,
        primary: Anchor,
        secondary: Option<Anchor>,
    ) -> Result<Opening, PlanningError> {
        let single = |slot: SlotId| self.single(slot, &answer(slot));
        let fixed = |slot: SlotId| fixed(slot, &answer(slot));
        let fills = SlotFills {
            plyometric: fixed(SlotId::Plyometric)?,
            power: fixed(SlotId::Power)?,
            knee_dominant: single(SlotId::KneeDominant)?,
            upper_push: single(SlotId::UpperPush)?,
            upper_pull: single(SlotId::UpperPull)?,
            hip_dominant: single(SlotId::HipDominant)?,
            biceps: single(SlotId::Biceps)?,
            triceps: single(SlotId::Triceps)?,
            wrist_flexion: single(SlotId::WristFlexion)?,
            wrist_extension: single(SlotId::WristExtension)?,
            core: single(SlotId::Core)?,
            handstand_hold: single(SlotId::HandstandHold)?,
            dead_hang: single(SlotId::DeadHang)?,
            hip_flexor_stretch: single(SlotId::HipFlexorStretch)?,
            hip_external_rotator_stretch: single(SlotId::HipExternalRotatorStretch)?,
            hamstring_stretch: single(SlotId::HamstringStretch)?,
            groin_stretch: single(SlotId::GroinStretch)?,
        };
        Ok(Opening {
            macrocycle: self.macrocycle,
            chain: self.chain,
            programme: self.programme,
            lift: self.lift,
            asserted: primary,
            secondary: self.secondary.map(|(programme, lift)| AuthoredSecondary {
                lift: Secondary::new(
                    programme.pattern(),
                    Exercise::Reps(lift),
                    Some(programme.programme()),
                ),
                asserted: secondary,
            }),
            fills,
        })
    }

    fn single(&self, slot: SlotId, answer: &Answer) -> Result<Fill<Exercise>, PlanningError> {
        let chosen = || answer.exercise.ok_or(PlanningError::Unanswered { slot });
        Ok(
            match slot.question(self.programme.pattern(), self.primary(), self.secondary()) {
                SlotQuestion::Stated(fill) => fill,
                SlotQuestion::Accessory { lift, lift_on } => {
                    let accessory = chosen()?;
                    Fill::Alternating(match lift_on {
                        Relative::Higher => ByIntensity {
                            lower: accessory,
                            higher: lift,
                        },
                        Relative::Lower => ByIntensity {
                            lower: lift,
                            higher: accessory,
                        },
                    })
                }
                SlotQuestion::Choice { may_alternate } => {
                    let exercise = chosen()?;
                    answer
                        .other
                        .filter(|other| may_alternate && *other != exercise)
                        .map_or(Fill::Same(exercise), |other| {
                            Fill::Alternating(ByIntensity {
                                lower: exercise,
                                higher: other,
                            })
                        })
                }
            },
        )
    }
}

/// What was chosen for one slot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Answer {
    /// The exercise, or the lighter session's where it alternates.
    pub exercise: Option<Exercise>,
    /// The heavier session's, where it is a different one.
    pub other: Option<Exercise>,
    /// A static slot's sets and reps.
    pub sets: Option<RepCount>,
    pub reps: Option<RepCount>,
}

fn fixed(slot: SlotId, answer: &Answer) -> Result<Fill<StaticFill>, PlanningError> {
    let exercise = answer.exercise.ok_or(PlanningError::Unanswered { slot })?;
    let (Some(sets), Some(reps)) = (answer.sets, answer.reps) else {
        return Err(PlanningError::NoCount { slot });
    };
    Ok(Fill::Same(StaticFill {
        exercise,
        sets,
        reps,
    }))
}

/// What a slot offers, given what it asks: nothing where it is stated, and
/// never the lift itself as the other session's accessory.
#[must_use]
pub fn offerable(question: &SlotQuestion, offers: Vec<Offer>) -> Vec<Offer> {
    match question {
        SlotQuestion::Stated(_) => Vec::new(),
        SlotQuestion::Accessory { lift, .. } => offers
            .into_iter()
            .filter(|offer| offer.exercise != *lift)
            .collect(),
        SlotQuestion::Choice { .. } => offers,
    }
}

/// The lifts a programme may be run on: its pattern's primaries.
#[must_use]
pub fn lifts(programme: PublishedSbs) -> Vec<RepsExercise> {
    for_primary(programme.pattern())
        .iter()
        .filter_map(|key| match Exercise::named(key) {
            Some(Exercise::Reps(lift)) => Some(lift),
            _ => None,
        })
        .collect()
}

fn offered_for(programme: PublishedSbs, lift: RepsExercise) -> Result<(), PlanningError> {
    if lifts(programme).contains(&lift) {
        Ok(())
    } else {
        Err(PlanningError::NotItsPattern {
            lift: lift.name(),
            pattern: programme.pattern(),
            programme: programme.name(),
        })
    }
}

/// What an entry test aims at: `typed` where one was typed, asserted from
/// `start`; otherwise what the record stands at, dated to the session it was
/// read off (#249).
///
/// **The record's own figure, typed back, is still the record's**: a form
/// offers it filled in, and leaving it is not asserting it.
///
/// # Errors
///
/// [`PlanningError::Anchor`] if the load cannot anchor a test.
pub fn anchor(
    record: Option<&Heaviest>,
    typed: Option<Kg>,
    start: Date,
) -> Result<Option<Anchor>, PlanningError> {
    let typed = typed.filter(|load| record.is_none_or(|record| record.on_the_grid != *load));
    let anchored = match (typed, record) {
        (Some(load), _) => Anchor::new(load, None, AnchorProvenance::Asserted, start),
        (None, Some(record)) => Anchor::new(
            record.on_the_grid,
            None,
            AnchorProvenance::Estimated,
            record.point.on,
        ),
        (None, None) => return Ok(None),
    };
    anchored
        .map(Some)
        .map_err(|error| PlanningError::Anchor(error.to_string()))
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU8;

    use domain::{
        analytical::{
            Estimate,
            one_rep_max::{Point, Reading},
        },
        gym::{exercise::Exercise, intensity::Rir},
        macrocycle::{Chain, Macrocycle},
        measure::{Kg, RepCount},
        prescription::{
            AnchorProvenance, ByIntensity, Fill, PublishedSbs, SlotId, candidates::SlotQuestion,
        },
        schedule::{Holidays, PublicHoliday, SchoolHoliday, SchoolHolidayKind},
    };
    use jiff::civil::{Date, date};

    use super::{Answer, PlanningError, Stated, anchor};
    use crate::one_rep_max::Heaviest;

    fn holiday(first: Date, days: u8) -> SchoolHoliday {
        SchoolHoliday::new(first, NonZeroU8::new(days).expect("a day at least"))
    }

    /// **The next macrocycle is offered until it opens, and on its first
    /// Monday**, never once it is under way (#231).
    #[test]
    fn spring_is_offered_until_it_opens() {
        let holidays = calendar();
        let offered = |today| crate::commit::to_plan(today, &holidays, &[]);

        assert_eq!(offered(date(2026, 12, 19)), Some(spring()));
        assert_eq!(offered(date(2027, 1, 4)), Some(spring()));
        assert_eq!(offered(date(2027, 1, 11)), None);
    }

    /// Spring 2027, from the school's calendar.
    fn spring() -> Macrocycle {
        Macrocycle::on(date(2027, 1, 4), &calendar()).expect("spring 2027")
    }

    /// Summer and Christmas 2026, and Easter 2027.
    fn calendar() -> Holidays {
        let school = Holidays::from_school(
            vec![
                holiday(date(2026, 7, 21), 47),
                holiday(date(2026, 12, 21), 14),
                holiday(date(2027, 3, 22), 12),
            ],
            Some(date(2027, 4, 2)),
        );
        let public = Holidays::from_public(
            vec![
                PublicHoliday::new(date(2026, 8, 31), "Summer bank holiday".to_owned())
                    .naming(SchoolHolidayKind::Summer),
                PublicHoliday::new(date(2026, 12, 25), "Christmas Day".to_owned())
                    .naming(SchoolHolidayKind::Christmas),
                PublicHoliday::new(date(2027, 3, 26), "Good Friday".to_owned())
                    .naming(SchoolHolidayKind::Easter),
            ],
            Some(date(2027, 12, 31)),
        );
        school.and(public)
    }

    fn lift(key: &str) -> domain::gym::exercise::RepsExercise {
        match Exercise::named(key) {
            Some(Exercise::Reps(lift)) => lift,
            _ => panic!("{key} is a lift counted in repetitions"),
        }
    }

    fn kg(typed: &str) -> Kg {
        Kg::try_from(typed.to_owned()).expect("a load")
    }

    /// The operator's spring: DL 1x Int on the deadlift, and Squat 1x Int on
    /// the leg press on the lighter session (#973).
    fn deadlift_and_leg_press() -> Stated {
        Stated::new(
            spring(),
            Chain::BuildThenPeak,
            PublishedSbs::Dl1xInt,
            lift("deadlift-barbell"),
            Some((PublishedSbs::Squat1xInt, lift("leg-press-machine"))),
        )
        .expect("the lifts go with their programmes")
    }

    #[test]
    fn a_lift_must_be_one_its_programme_trains() {
        let refused = Stated::new(
            spring(),
            Chain::BuildThenPeak,
            PublishedSbs::Dl1xInt,
            lift("front-squat-barbell"),
            None,
        );

        assert!(
            matches!(refused, Err(PlanningError::NotItsPattern { .. })),
            "{refused:?}"
        );
    }

    #[test]
    fn the_secondary_trains_the_other_pattern() {
        let refused = Stated::new(
            spring(),
            Chain::BuildThenPeak,
            PublishedSbs::Squat2xInt,
            lift("front-squat-barbell"),
            Some((PublishedSbs::Squat1xInt, lift("leg-press-machine"))),
        );

        assert!(
            matches!(refused, Err(PlanningError::SamePattern { .. })),
            "{refused:?}"
        );
    }

    /// **Each lift takes its slot on its own session**, so the hip slot is
    /// stated and the knee slot asks only the heavier session's accessory.
    #[test]
    fn the_lifts_decide_which_slots_are_asked() {
        let questions = deadlift_and_leg_press().questions();
        let of = |slot| {
            questions
                .iter()
                .find(|(each, _)| *each == slot)
                .map(|(_, question)| question.clone())
                .expect("every slot is listed")
        };

        assert_eq!(questions.len(), SlotId::ALL.len());
        assert!(
            matches!(of(SlotId::HipDominant), SlotQuestion::Accessory { .. }),
            "{:?}",
            of(SlotId::HipDominant)
        );
        assert!(
            matches!(of(SlotId::KneeDominant), SlotQuestion::Accessory { .. }),
            "{:?}",
            of(SlotId::KneeDominant)
        );
        assert_eq!(
            of(SlotId::UpperPush),
            SlotQuestion::Choice {
                may_alternate: true
            }
        );
    }

    /// **The answers make the opening**: the lifts in their slots, an
    /// accessory beside each, a different exercise on the heavier session
    /// only where one was chosen, and a static slot with its count.
    #[test]
    fn the_answers_make_the_opening() {
        let stated = deadlift_and_leg_press();
        let row = lift("bent-over-row-barbell");
        let press = lift("overhead-press-barbell");
        let squat = lift("back-squat-barbell");
        let rdl = lift("romanian-deadlift-barbell");
        let answer = |slot: SlotId| Answer {
            exercise: Some(Exercise::Reps(match slot {
                SlotId::KneeDominant => squat,
                SlotId::HipDominant => rdl,
                SlotId::UpperPull => row,
                _ => press,
            })),
            other: (slot == SlotId::UpperPull).then_some(Exercise::Reps(press)),
            sets: RepCount::new(3).ok(),
            reps: RepCount::new(5).ok(),
        };
        let target = anchor(None, Some(kg("150")), spring().start())
            .expect("a load anchors")
            .expect("one was typed");

        let opening = stated
            .opening(answer, target, None)
            .expect("every slot is answered");

        assert_eq!(opening.pattern(), PublishedSbs::Dl1xInt.pattern());
        assert_eq!(
            opening.fills.hip_dominant,
            Fill::Alternating(ByIntensity {
                lower: Exercise::Reps(rdl),
                higher: Exercise::Reps(lift("deadlift-barbell")),
            })
        );
        assert_eq!(
            opening.fills.knee_dominant,
            Fill::Alternating(ByIntensity {
                lower: Exercise::Reps(lift("leg-press-machine")),
                higher: Exercise::Reps(squat),
            })
        );
        assert_eq!(
            opening.fills.upper_pull,
            Fill::Alternating(ByIntensity {
                lower: Exercise::Reps(row),
                higher: Exercise::Reps(press),
            })
        );
        assert_eq!(opening.fills.upper_push, Fill::Same(Exercise::Reps(press)));
        assert!(opening.secondary.is_some());
    }

    #[test]
    fn a_static_slot_needs_its_count() {
        let refused = deadlift_and_leg_press().opening(
            |_| Answer {
                exercise: Some(Exercise::Reps(lift("overhead-press-barbell"))),
                ..Answer::default()
            },
            anchor(None, Some(kg("150")), spring().start())
                .expect("a load anchors")
                .expect("one was typed"),
            None,
        );

        assert_eq!(
            refused.err(),
            Some(PlanningError::NoCount {
                slot: SlotId::Plyometric
            })
        );
    }

    fn record(load: &str, on: Date) -> Heaviest {
        Heaviest {
            point: Point {
                on,
                estimate: Estimate {
                    one_rep_max: kg(load),
                    load: kg(load),
                    reps: RepCount::new(1).expect("one"),
                    rir: Rir::Zero,
                },
                reading: Reading::Estimated,
            },
            on_the_grid: kg(load),
        }
    }

    /// **The record's figure, left as offered, is the record's**: estimated,
    /// and dated to the session it came from. Another figure is asserted from
    /// the macrocycle's start.
    #[test]
    fn a_target_is_the_records_unless_another_is_typed() {
        let start = spring().start();
        let best = record("160", date(2026, 6, 1));

        let left = anchor(Some(&best), Some(kg("160")), start)
            .expect("a load anchors")
            .expect("the record speaks");
        let typed = anchor(Some(&best), Some(kg("155")), start)
            .expect("a load anchors")
            .expect("one was typed");

        assert_eq!(left.provenance(), AnchorProvenance::Estimated);
        assert_eq!(left.from(), date(2026, 6, 1));
        assert_eq!(typed.provenance(), AnchorProvenance::Asserted);
        assert_eq!(typed.from(), start);
        assert_eq!(anchor(None, None, start), Ok(None));
    }
}
