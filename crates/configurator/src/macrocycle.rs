//! The macrocycle as planned, over this build's store: what Plan opens with
//! (#770, #789).

use std::sync::Arc;

use application::graph::{Input, Reads};
use application::next::PlanStanding;
use application::{
    HolidayCalendar as _,
    commit::{CommitError, CommitPorts, Committing},
    next::Scope,
};
use domain::{
    macrocycle::{Macrocycle, PlannedMacrocycle},
    normalised::OperatorZone,
};
use infrastructure::{
    SqliteCanonicalCyclingSessionStore, SqliteGenerationParameterStore, SqlitePlanStore,
    peloton::{PelotonHoldingRides, PelotonProgrammes, catalogue::ClassCatalogue},
};
use tracing::Instrument as _;

use crate::clock::Now;
use crate::store::Spanned;
use crate::{
    holidays::{self, Calendars},
    next::NextFailure,
    rescheduling::{Walk, Walked},
    store::Store,
};

/// Why the planned macrocycle could not be read.
#[derive(Debug, thiserror::Error)]
pub enum PlannedFailure {
    #[error(transparent)]
    Wiring(#[from] NextFailure),
    #[error(transparent)]
    Commit(#[from] CommitError),
}

/// What builds Plan's planned mesocycles after the written ones: the plans,
/// how each workout prescribes, the classes the cycling mesocycles are built
/// from, and the rides done.
type Committer<'a> = Committing<
    Spanned<SqlitePlanStore>,
    Spanned<SqliteGenerationParameterStore>,
    Spanned<PelotonHoldingRides<'a>>,
    Spanned<SqliteCanonicalCyclingSessionStore>,
    Spanned<PelotonProgrammes<'a>>,
>;

/// What Plan reads (#805).
///
/// The walk through the plan, which reads the plans, the diary and the
/// calendars its term is read from; what the committer does; the calendars
/// again where the walk could not read them; and the part of the day it is
/// planned from.
#[must_use]
pub fn reads() -> Reads {
    Walk::reads()
        .and(<Committer<'static> as Input>::reads())
        .and(Calendars::reads())
        .and(Now::reads())
}

/// What planning the macrocycle among the walk's plans reads: what the
/// committer does, and the calendars where the walk could not read them.
pub type Planning = (Committer<'static>, Calendars);

/// The parts a run collecting what Plan reads takes (#809).
#[must_use]
pub fn collects() -> Scope {
    crate::graph::scope(&reads())
}

/// What Plan shows: the macrocycle it is now in and the one after it, each as
/// planned, and the one to plan next (#231).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planned {
    /// `None` where the calendar does not reach it or no plan following a
    /// chain is in force.
    pub now: Option<PlannedMacrocycle>,
    /// `None` where it has not been planned yet.
    pub after: Option<PlannedMacrocycle>,
    /// [`application::commit::to_plan`].
    pub to_plan: Option<Macrocycle>,
}

/// The macrocycle it is now in and the one after it, as planned, and which
/// one is to be planned next.
///
/// **Read from the store alone.** The planned mesocycles are built from the
/// Peloton classes already stored, as committing builds them without a login,
/// so opening Plan reaches no source.
///
/// **What the walk read is read once** (#817): the plans, the diary and the
/// holidays it walked through are the ones the macrocycle is planned from.
///
/// # Errors
///
/// [`PlannedFailure`] if the store or the school calendar cannot be read, or
/// a planned mesocycle will not build.
pub async fn planned(
    store: &Store,
    zone: &OperatorZone,
    now: &Now,
) -> Result<Planned, PlannedFailure> {
    let classes = store.peloton_classes();
    let catalogue = ClassCatalogue::over(&classes, None);
    let committer = committer(store, zone, catalogue);
    let walk = Walk::over(store, zone).await?;
    async {
        let walked = walk
            .walked_on(now.day_part())
            .await
            .map_err(CommitError::from)?;
        // The calendars are read again only where the walk could not read
        // them, so that their failure is said as it always was.
        let holidays = match walked.plans.holidays() {
            Some(holidays) => holidays.clone(),
            None => holidays::calendars(store)
                .holidays()
                .await
                .map_err(CommitError::from)?,
        };
        let day = now.day_part();
        let plans = walked.plans.now();
        Ok::<_, CommitError>(Planned {
            now: committer
                .planned_among(day, &holidays, &walked.standing, &walked.diary, plans)
                .await?,
            after: committer
                .planned_after(day, &holidays, &walked.standing, &walked.diary, plans)
                .await?,
            to_plan: application::commit::to_plan(day.date, &holidays, plans),
        })
    }
    .instrument(crate::telemetry::reading("macrocycle"))
    .await
    .map_err(PlannedFailure::from)
}

/// Where the plan stands, as `walked` says, as a run says it.
///
/// **The walk is not walked again**, nor the plans read again: what it read
/// is what the macrocycle is planned among.
///
/// # Errors
///
/// [`NextFailure`] if the store cannot be read.
pub(crate) async fn stood(
    store: &Store,
    zone: &OperatorZone,
    walked: Arc<Walked>,
) -> Result<PlanStanding, NextFailure> {
    let classes = store.peloton_classes();
    let catalogue = ClassCatalogue::over(&classes, None);
    let committer = committer(store, zone, catalogue);
    let holidays = match walked.plans.holidays() {
        Some(holidays) => Ok(holidays.clone()),
        None => holidays::calendars(store).holidays().await,
    };
    Ok(application::next::plan_standing(
        &committer,
        walked.plans.now(),
        walked.now,
        holidays,
        &walked.standing,
        &walked.diary,
    )
    .await?)
}

/// The committer over `store`, building cycling mesocycles from the classes
/// in `catalogue`.
pub(crate) fn committer<'a>(
    store: &Store,
    zone: &OperatorZone,
    catalogue: ClassCatalogue<'a>,
) -> Committer<'a> {
    Committing::new(
        CommitPorts {
            plans: store.adapter_with(SqlitePlanStore::new, zone.clone()),
            parameters: store.adapter(SqliteGenerationParameterStore::new),
            holding: Spanned::new(PelotonHoldingRides::new(catalogue)),
            ridden: store.adapter(SqliteCanonicalCyclingSessionStore::new),
            published: store.kept(PelotonProgrammes::new(catalogue)),
        },
        zone.clone(),
    )
}
