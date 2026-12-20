//! Planning the next macrocycle, over this build's store (#231).

use application::{
    DiaryStore as _, GenerationParameterStore as _, HolidayCalendar as _, PlanAuthor as _,
    PlanStore as _, StoreError,
    commit::CommitError,
    offer::{Offer, offers},
    one_rep_max::Heaviest,
    planning::{self, Answer, PlanningError, Stated},
    prescribe::Authoring,
};
use domain::{
    gym::exercise::{Exercise, RepsExercise},
    macrocycle::Macrocycle,
    measure::Kg,
    normalised::OperatorZone,
    prescription::{SlotId, candidates::SlotQuestion},
};
use infrastructure::peloton::catalogue::ClassCatalogue;

use crate::{holidays, store::Store};

/// Why planning could not go on.
#[derive(Debug, thiserror::Error)]
pub enum PlanningFailure {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Source(#[from] application::SourceError),
    #[error(transparent)]
    Planning(#[from] PlanningError),
    #[error(transparent)]
    Commit(#[from] CommitError),
    #[error(transparent)]
    Authoring(#[from] application::PrescriptionError),
    #[error("{0} has been planned already, or is under way")]
    NotToPlan(Macrocycle),
    #[error("there is no macrocycle to plan: the school calendar does not reach it")]
    Nothing,
}

/// The macrocycle to plan next as of `today`, by
/// [`application::commit::to_plan`].
///
/// # Errors
///
/// [`PlanningFailure`] if the plans or the school calendar cannot be read.
pub async fn to_plan(
    store: &Store,
    zone: &OperatorZone,
    today: jiff::civil::Date,
) -> Result<Option<Macrocycle>, PlanningFailure> {
    let plans = store.plans(zone).plans().await?;
    let holidays = holidays::calendars(store).holidays().await?;
    Ok(application::commit::to_plan(today, &holidays, &plans))
}

/// What the second step asks, for the lifts the first stated.
#[derive(Debug, Clone)]
pub struct Asked {
    /// Each slot, what is asked about it, and what it offers where it asks.
    pub slots: Vec<(SlotId, SlotQuestion, Vec<Offer>)>,
    /// What the record says the primary stands at.
    pub primary: Option<Heaviest>,
    pub secondary: Option<Heaviest>,
}

/// The slots and the record's standing for what `stated` states.
///
/// # Errors
///
/// [`PlanningFailure`] if the store cannot be read.
pub async fn asked(
    store: &Store,
    zone: &OperatorZone,
    stated: &Stated,
) -> Result<Asked, PlanningFailure> {
    let history = store.exercise_history();
    let mut slots = Vec::new();
    for (slot, question) in stated.questions() {
        let offered = match question {
            SlotQuestion::Stated(_) => Vec::new(),
            SlotQuestion::Accessory { .. } | SlotQuestion::Choice { .. } => {
                planning::offerable(&question, offers(&history, slot).await?)
            }
        };
        slots.push((slot, question, offered));
    }
    Ok(Asked {
        slots,
        primary: standing(store, zone, stated, stated.lift).await?,
        secondary: match stated.secondary {
            Some((_, lift)) => standing(store, zone, stated, lift).await?,
            None => None,
        },
    })
}

/// What the record says `lift` stands at, on its plate grid, before the
/// macrocycle opens.
async fn standing(
    store: &Store,
    zone: &OperatorZone,
    stated: &Stated,
    lift: RepsExercise,
) -> Result<Option<Heaviest>, PlanningFailure> {
    let start = stated.macrocycle.start();
    let scales = store.parameters().scales_on(start).await?;
    Ok(crate::one_rep_max::standing(store, zone)
        .heaviest(
            lift,
            start.yesterday().unwrap_or(start),
            scales.for_exercise(Exercise::Reps(lift)),
        )
        .await?)
}

/// Plan the macrocycle `stated` names: build its opening test week and write
/// the plan, following its chain.
///
/// `primary` and `secondary` are targets typed for the entry tests; where
/// none was, the record's standing is the target.
///
/// # Errors
///
/// [`PlanningFailure`] if that macrocycle is not the one to plan, the answers
/// do not make a plan, or the store refuses it.
pub async fn plan(
    store: &Store,
    zone: &OperatorZone,
    today: jiff::civil::Date,
    stated: &Stated,
    answer: impl Fn(SlotId) -> Answer,
    primary: Option<Kg>,
    secondary: Option<Kg>,
) -> Result<(), PlanningFailure> {
    let macrocycle = stated.macrocycle;
    if to_plan(store, zone, today).await? != Some(macrocycle) {
        return Err(PlanningFailure::NotToPlan(macrocycle));
    }
    let start = macrocycle.start();
    let record = standing(store, zone, stated, stated.lift).await?;
    let asserted = planning::anchor(record.as_ref(), primary, start)?.ok_or_else(|| {
        PlanningError::NoTarget {
            lift: stated.lift.name(),
        }
    })?;
    let secondary = match stated.secondary {
        Some((_, lift)) => {
            // Its test needs a target as the primary's does: without one, the
            // lighter session of the entry week has nothing to aim at.
            let record = standing(store, zone, stated, lift).await?;
            Some(
                planning::anchor(record.as_ref(), secondary, start)?
                    .ok_or_else(|| PlanningError::NoTarget { lift: lift.name() })?,
            )
        }
        None => None,
    };
    let opening = stated.opening(answer, asserted, secondary)?;

    let diary = store.diary().diary().await?;
    let classes = store.peloton_classes();
    let catalogue = ClassCatalogue::over(&classes, None);
    let plan = crate::macrocycle::committer(store, zone, catalogue)
        .opening(&opening, &diary, jiff::Timestamp::now())
        .await?;
    Authoring::new(store.plans(zone)).author(&plan).await?;
    Ok(())
}
