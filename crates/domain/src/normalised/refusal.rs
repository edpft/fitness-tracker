//! What a landing record asserted that the domain will not express.
//!
//! § 37: partial data is recorded as partial. That is not satisfied by
//! translating what fits — the grammatical part translates, the ungrammatical
//! part does not, and translation never guesses which repair was meant.
//!
//! A refusal is a value with a place and a reason, not a formatted sentence.
//! The prose satisfies a reader and defeats every other use: what has to be
//! assertable is that the refusals are *exactly* a known set, which is a query
//! over reasons and not a grep over text.
//!
//! The three kinds are the point of recording them at all. Each refusal is data
//! to fix at source, a limitation to declare, or a gap in the model — a model
//! that cannot hold a genuine case needs refining, whereas a model that rejects
//! a wrong record is working, and telling them apart is unavailable if the
//! refusal is a stack trace or a dropped row.

use std::fmt;

use crate::gym::exercise::Exercise;
use crate::landing::{LandingRecordId, SourceRecordId};

/// Where in a record the refused thing sat.
///
/// Positional, because Hevy publishes no identity below the workout — sets and
/// exercises carry only an index. That index moves under insertion or
/// reordering, which is a real limitation and is why an overlay anchored below
/// the workout is an open question; for a refusal it is enough, because a
/// refusal is read against the derivation that produced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RefusalLocus {
    /// The record as a whole.
    Record,
    /// One exercise entry within it.
    Entry { entry: u32 },
    /// One set of one entry.
    Set { entry: u32, set: u32 },
    /// A grouping, named by what the source called it.
    Grouping { group: u32 },
    /// One set of a flat sequence, where the source files sets under no
    /// exercise at all.
    ///
    /// A watch sees a set start, counts reps and sees it end; the movement is
    /// something it guesses afterwards, so there is no entry above the set to
    /// index from. Using [`Self::Set`] with a zero entry would name an exercise
    /// the record does not have.
    Ungrouped { set: u32 },
}

impl fmt::Display for RefusalLocus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Record => f.write_str("the record"),
            Self::Entry { entry } => write!(f, "exercise {entry}"),
            Self::Set { entry, set } => write!(f, "exercise {entry}, set {set}"),
            Self::Grouping { group } => write!(f, "superset {group}"),
            Self::Ungrouped { set } => write!(f, "set {set}"),
        }
    }
}

/// What sort of problem a refusal reports, and therefore what to do about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RefusalKind {
    /// The event is genuine and the recording is wrong. Fix it at source, or in
    /// the edit overlay.
    WrongData,
    /// The domain has declined to model this, knowingly. Nothing to fix.
    DeclaredLimitation,
    /// A real case the model does not hold yet. Evidence for a later feature.
    Unmodelled,
}

impl RefusalKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WrongData => "wrong data",
            Self::DeclaredLimitation => "declared limitation",
            Self::Unmodelled => "unmodelled",
        }
    }
}

impl fmt::Display for RefusalKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why something did not translate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefusalReason {
    /// Members either side of a non-member. "Back to back" is the definition, so
    /// this fails it rather than testing it.
    NonContiguousGrouping,
    /// One member, where the partner was never added.
    SingleMemberGrouping,
    /// An exercise entry carrying no sets at all.
    NoSetsInEntry,
    /// A set kind the domain does not recognise. Kept verbatim rather than
    /// normalised, because comparing it against a list we control would make the
    /// source's vocabulary ours.
    UnknownSetKind { kind: String },
    /// An exercise none of ours is mapped to, which the source's own catalogue
    /// no longer holds either, listed after the record was served: a custom
    /// exercise deleted after it was used (#1008). Its name and what it counts
    /// are nowhere left to read.
    Uncatalogued { exercise: String },
    /// An intensity outside the eight positions.
    UnrecognisedIntensity { value: String },
    /// A quantity that would not parse, or that the type rejects.
    UnreadableValue { field: &'static str, detail: String },
    /// Every item refused, so the record yields no entity. An entity holds a
    /// non-empty sequence by construction.
    NothingTranslatable,
    /// The payload itself could not be read.
    UnreadablePayload { detail: String },
    /// A real case, correctly recorded, that this model has no entity for.
    ///
    /// The operator's Peloton account holds 141 workouts that are not Bike+
    /// rides — stretching, yoga, strength, cardio — and *"they are separate
    /// entities, we're not modelling them right now"*. Forcing them into an
    /// existing type would be worse than refusing them and dropping them would
    /// be worse still (§ 37), so they are refused, counted, and listed as
    /// evidence for a later feature.
    ///
    /// The detail is the source's own words for what it was, kept verbatim:
    /// comparing it against a list we control would make the source's
    /// vocabulary ours.
    Unmodelled { detail: String },
    /// The entity composes more than one of the source's responses (§ 3.1) and
    /// one of them has not been collected.
    ///
    /// Not a defect in the data and not a limitation of the model: the two
    /// streams resume, run and lock independently, so a ride collected since
    /// the last walk of the graphs genuinely has no samples here yet. What
    /// fixes it is collecting the other stream, which is why it reads as
    /// something to put right at the source.
    CompanionNotLanded { stream: String },
    /// The source served a series and every reading in it was a sensor saying
    /// nothing.
    ///
    /// Distinct from the series being absent, which is not a refusal at all —
    /// nothing was worn, and § 37 wants that visible as an absence rather than
    /// as an empty series.
    NoReadingsInSeries { series: &'static str },
    /// The source served an entity missing a series it cannot be built without.
    MissingSeries { series: &'static str },
    /// The source served a summary missing a figure the entity cannot be built
    /// without.
    ///
    /// Distinct from [`Self::MissingSeries`], which is about a stream of
    /// readings: this is one stated number, and the two are not interchangeable
    /// — Garmin serves 23 nights it measured nothing on as a summary with no
    /// overnight average and a window two seconds long, and one night with a
    /// five-minute high and no average.
    ///
    /// The name is the figure alone, undetermined: [`fmt::Display`] puts it in
    /// "no {figure} was stated".
    MissingFigure { figure: &'static str },
    /// An activity the source states no length for, which is not a short
    /// activity.
    ///
    /// The operator, 2026-09-30: *"A 0 duration activity isn't an activity, by
    /// definition, nothing happened."* So this is a
    /// [`RefusalKind::DeclaredLimitation`] rather than wrong data: the source is
    /// telling the truth and there is nothing to fix at either end. Garmin
    /// states it once, on a yoga activity whose `duration` and
    /// `elapsedDuration` are both `0.0`.
    ///
    /// Distinct from [`Self::MissingFigure`], which is the source not stating a
    /// duration at all. A stated zero is a statement.
    NothingHappened,
    /// A reading from something other than the instrument the entity is for.
    ///
    /// The operator, 2026-09-17, of two weights typed into the Withings app:
    /// rejected *"because they don't come from the Body Scan device."* The
    /// detail says what it came from instead.
    NotTheInstrument { detail: String },
    /// A night the source served no baseline for, which is not a night with HRV.
    ///
    /// The operator, 2026-09-18: *"without a baseline, you can't actually report
    /// HRV"*. Garmin states `status: "NONE"` and no baseline for the first 18
    /// nights of a watch's life, while it gathers the three weeks of sleep its
    /// baseline needs. A declared limitation rather than something unmodelled:
    /// the nights are excluded because they say nothing comparable, not because
    /// an entity for them is still to be written.
    WithoutBaseline,
    /// A day the source holds and nothing was worn on.
    ///
    /// Garmin answers for every date it is asked about, and on a day no watch
    /// was on the wrist it answers with no resting heart rate and no readings —
    /// 550 of the operator's 3,204 days, every one of them both. That answer is
    /// the evidence the day is a gap (§ 37), so it is a declared limitation and
    /// not wrong data: the source is telling the truth.
    NothingWorn,
    /// A night the source holds and recorded no sleep on (#255).
    ///
    /// Garmin answers for every date it is asked about, and on 994 of the
    /// operator's 3,217 nights its sleep record states nothing at all. Not
    /// [`Self::NothingWorn`]: on 445 of them the watch was worn that day, so
    /// what the record says is that no sleep was recorded, not why. A gap
    /// (§ 37), and a declared limitation for [`Self::NothingWorn`]'s reason.
    NoSleepRecorded,
    /// A day the source holds and recorded no stress on (#517).
    ///
    /// On 553 of the operator's 3,232 days Garmin's summary states no average,
    /// or −1 for one. Every day that does state one is a day the watch was
    /// worn, and what the record says is still only that no stress was
    /// recorded. A gap (§ 37), and a declared limitation for
    /// [`Self::NothingWorn`]'s reason.
    NoStressRecorded,
    /// A reading the instrument could not attribute to the operator.
    ///
    /// The Body Scan did not recognise who stepped on it, and someone assigned
    /// the reading afterwards. Family members have done that by mistake, so
    /// the operator rejects them all (2026-09-17).
    Unattributed,
    /// The movement a source proposed, where this vocabulary holds no such
    /// movement.
    ///
    /// Distinct from the set refusing: what is dropped is the source's guess at
    /// what was performed, and the set keeps its clock, its reps and its load.
    /// Garmin's classifier proposes a movement for every set it records, in a
    /// vocabulary of its own — `PLANK_WITH_OBLIQUE_CRUNCH`, `EZ_BAR_PULLOVER` —
    /// and where ours has no member for one, keeping the word would make its
    /// vocabulary ours.
    ///
    /// The detail is the source's own term, so the refusals are the list of
    /// words the vocabulary would need in order to hold them.
    UnguessableMovement { term: String },
    /// A session whose only exercise data is the watch classifying on its own.
    ///
    /// The operator, 2026-09-28: *"it's possible that this is my watches
    /// attempt to automatically classify the exercise. If it is that, you'll
    /// usually see a single set with n reps and no load. If there's a
    /// corresponding record in another source with exercises, sets, reps, etc,
    /// we can safely ignore these."*
    ///
    /// It is one shape in his record and nothing else is: 124 of his gym
    /// activities hold exactly one active set, every one of them unloaded, 122
    /// of them since he started logging in Hevy, and 115 on days Hevy holds the
    /// session. No session with one active set carries a load. The heart rate
    /// still stands — the watch was on his wrist and the session happened.
    OnlyTheWatchClassifying,
    /// Part of a weigh-in, taken without one.
    ///
    /// A nerve reading on its own, 26 Jun: the operator does not want one kept
    /// by itself.
    WithoutWeighIn { part: &'static str },
}

impl RefusalReason {
    /// Which of the three this is, and therefore what an operator does with it.
    pub const fn kind(&self) -> RefusalKind {
        match self {
            Self::NonContiguousGrouping
            | Self::SingleMemberGrouping
            | Self::NoSetsInEntry
            | Self::UnknownSetKind { .. }
            | Self::Uncatalogued { .. }
            | Self::UnrecognisedIntensity { .. }
            | Self::UnreadableValue { .. }
            | Self::UnreadablePayload { .. }
            | Self::NoReadingsInSeries { .. }
            | Self::MissingSeries { .. }
            | Self::MissingFigure { .. }
            // Fixed by collecting the other stream, which is a thing to do at
            // the source rather than a gap in the model.
            | Self::CompanionNotLanded { .. }
            // Not a problem in itself — it is the consequence of the others,
            // recorded so the record is still accounted for. It sits with wrong
            // data because that is what an operator does about it.
            | Self::NothingTranslatable => RefusalKind::WrongData,
            // Both are a real case the model does not hold yet: one is a kind
            // of session, the other a movement the vocabulary has no member
            // for. The reasons stay apart because what an operator does about
            // them differs — the second names the word to add.
            Self::Unmodelled { .. } | Self::UnguessableMovement { .. } => RefusalKind::Unmodelled,
            Self::NotTheInstrument { .. }
            | Self::Unattributed
            | Self::WithoutBaseline
            | Self::NothingWorn
            | Self::NoSleepRecorded
            | Self::NoStressRecorded
            | Self::OnlyTheWatchClassifying
            | Self::NothingHappened
            | Self::WithoutWeighIn { .. } => RefusalKind::DeclaredLimitation,
        }
    }

    /// The stable key. Persisted and queried, so "the refusals are exactly
    /// these" is a `WHERE` clause rather than a grep over prose.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::NonContiguousGrouping => "non-contiguous-grouping",
            Self::SingleMemberGrouping => "single-member-grouping",
            Self::NoSetsInEntry => "no-sets-in-entry",
            Self::UnknownSetKind { .. } => "unknown-set-kind",
            Self::Uncatalogued { .. } => "uncatalogued",
            Self::UnrecognisedIntensity { .. } => "unrecognised-intensity",
            Self::UnreadableValue { .. } => "unreadable-value",
            Self::NothingTranslatable => "nothing-translatable",
            Self::UnreadablePayload { .. } => "unreadable-payload",
            Self::Unmodelled { .. } => "unmodelled",
            Self::CompanionNotLanded { .. } => "companion-not-landed",
            Self::NoReadingsInSeries { .. } => "no-readings-in-series",
            Self::MissingSeries { .. } => "missing-series",
            Self::MissingFigure { .. } => "missing-figure",
            Self::NothingHappened => "nothing-happened",
            Self::NotTheInstrument { .. } => "not-the-instrument",
            Self::Unattributed => "unattributed",
            Self::WithoutBaseline => "without-baseline",
            Self::NothingWorn => "nothing-worn",
            Self::NoSleepRecorded => "no-sleep-recorded",
            Self::NoStressRecorded => "no-stress-recorded",
            Self::WithoutWeighIn { .. } => "without-weigh-in",
            Self::UnguessableMovement { .. } => "unguessable-movement",
            Self::OnlyTheWatchClassifying => "only-the-watch-classifying",
        }
    }

    /// Whatever the source said, where the reason keeps it. `None` where the
    /// reason is complete without it.
    pub fn detail(&self) -> Option<String> {
        match self {
            Self::UnknownSetKind { kind } => Some(kind.clone()),
            Self::Uncatalogued { exercise } => Some(exercise.clone()),
            Self::UnrecognisedIntensity { value } => Some(value.clone()),
            Self::UnreadablePayload { detail }
            | Self::Unmodelled { detail }
            | Self::NotTheInstrument { detail } => Some(detail.clone()),
            Self::UnreadableValue { field, detail } => Some(format!("{field}: {detail}")),
            Self::CompanionNotLanded { stream } => Some(stream.clone()),
            Self::UnguessableMovement { term } => Some(term.clone()),
            Self::NoReadingsInSeries { series }
            | Self::MissingSeries { series }
            | Self::MissingFigure { figure: series }
            | Self::WithoutWeighIn { part: series } => Some((*series).to_owned()),
            _ => None,
        }
    }
}

impl fmt::Display for RefusalReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonContiguousGrouping => {
                f.write_str("superset members either side of a non-member")
            }
            Self::SingleMemberGrouping => f.write_str("a superset with a single member"),
            Self::NoSetsInEntry => f.write_str("an exercise entry with no sets"),
            Self::UnknownSetKind { kind } => write!(f, "unrecognised set kind {kind:?}"),
            Self::Uncatalogued { exercise } => write!(
                f,
                "exercise {exercise} is mapped to none of ours and the source's catalogue \
                 no longer holds it"
            ),
            Self::UnrecognisedIntensity { value } => write!(f, "unrecognised intensity {value:?}"),
            Self::UnreadableValue { field, detail } => write!(f, "unreadable {field}: {detail}"),
            Self::NothingTranslatable => f.write_str("nothing in the record translated"),
            Self::UnreadablePayload { detail } => write!(f, "unreadable payload: {detail}"),
            Self::Unmodelled { detail } => write!(f, "{detail} is not something we model yet"),
            Self::CompanionNotLanded { stream } => {
                write!(f, "nothing landed for it in {stream}")
            }
            Self::NoReadingsInSeries { series } => {
                write!(f, "every {series} reading was a sensor saying nothing")
            }
            Self::MissingSeries { series } => write!(f, "no {series} series was served"),
            Self::MissingFigure { figure } => write!(f, "no {figure} was stated"),
            Self::NothingHappened => f.write_str("an activity of no length, so nothing happened"),
            Self::NotTheInstrument { detail } => {
                write!(f, "{detail} is not a reading from the instrument")
            }
            Self::Unattributed => f.write_str("the scale did not know whose reading it was"),
            Self::WithoutBaseline => {
                f.write_str("a night with no baseline, which is not a night with HRV")
            }
            Self::NothingWorn => f.write_str("a day nothing was worn"),
            Self::NoSleepRecorded => f.write_str("a night no sleep was recorded"),
            Self::NoStressRecorded => f.write_str("a day no stress was recorded"),
            Self::WithoutWeighIn { part } => write!(f, "a {part} reading with no weigh-in"),
            Self::UnguessableMovement { term } => {
                write!(f, "{term} names no movement in the vocabulary")
            }
            Self::OnlyTheWatchClassifying => {
                f.write_str("one unloaded set, which is the watch classifying on its own")
            }
        }
    }
}

/// One thing the domain would not accept, and enough to act on it without
/// re-reading the payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub landed_as: LandingRecordId,
    pub source_record_id: SourceRecordId,
    pub locus: RefusalLocus,
    /// Which of our exercises the refused thing belonged to, where that was
    /// known by the time it was refused.
    ///
    /// A position alone is not enough to act on: "exercise 4, set 2" sends the
    /// operator back to the payload to find out what exercise 4 was, which is
    /// the trip a refusal exists to save them.
    ///
    /// `None` where the record failed before any exercise was resolved, and
    /// `None` throughout for an entity that has no vocabulary below itself: a
    /// Bike+ ride is refused whole or not at all, because a series with a hole
    /// we invented would be worse than no ride.
    pub exercise: Option<Exercise>,
    pub reason: RefusalReason,
}

impl Refusal {
    pub const fn kind(&self) -> RefusalKind {
        self.reason.kind()
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} — {}", self.source_record_id, self.locus)?;
        if let Some(exercise) = self.exercise {
            write!(f, " ({exercise})")?;
        }
        write!(f, ": {}", self.reason)
    }
}
