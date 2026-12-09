//! `next`, over this build's adapters.
//!
//! **The use case is `application::next`** (#397); what is here is which
//! adapters it runs over, so `cli` and `web` start the same run and neither
//! composes it for itself (#398).

use std::sync::OnceLock;

use tracing::Instrument as _;

use application::{
    Clock, DerivedFrom, FetchLog, Fetched, NormalisationError, NormalisationSummary,
    NormalisedLayers, Rederivation, RunLockError, StoreError,
    commit::{CommitPorts, Committing},
    cycling::RidingPorts,
    microcycle::{Microcycle, MicrocyclePorts},
    next::{
        CanonicalPorts, CyclingPorts, Done, GymPorts, GymReads, HeldNodes, IfGoing, Next,
        NextError, NextPorts, NoAccess, Progress, Refetch, Report, Scope, Unheld,
    },
};
use domain::{
    landing::{FetchedAt, LandingStream},
    normalised::OperatorZone,
    planner::Discipline,
    prescription::{DestinationName, InvalidDelivery},
    schedule::DayPart,
};
use infrastructure::{
    SqliteCanonicalCyclingSessionStore, SqliteCanonicalGymSessionStore,
    SqliteCanonicalWeighInStore, SqliteCyclingDeliveryStore, SqliteCyclingMesocycleStore,
    SqliteDerivationLedger, SqliteDiaryStore, SqliteExerciseHistory, SqliteExtractionRunLog,
    SqliteFtpHistory, SqliteGenerationParameterStore, SqliteGymMesocycleStore,
    SqliteNormalisedCyclingSessionReader, SqliteNormalisedGymSessionReader,
    SqliteNormalisedWeighInReader, SqlitePlanStore, SqlitePrescribedWorkoutStore,
    SqlitePrescriptionDeliveryStore,
    peloton::{
        PelotonClassSource, PelotonHoldingRides, PelotonProgrammes, PelotonRideDestination,
        catalogue::ClassCatalogue,
    },
};

use crate::store::{Spanned, Store};
use crate::{
    access, catalogue,
    config::{SourceAccess, source_access_for},
    telemetry::{self, Run, Staged},
    wiring::{self, Command, Outcome, SystemClock, Unreported, WiringError},
};

/// Why `next` could not be started, or could not answer.
#[derive(Debug, thiserror::Error)]
pub enum NextFailure {
    #[error("this build has no daily loop for {discipline}")]
    NoLoop { discipline: Discipline },
    #[error(transparent)]
    Destination(#[from] InvalidDelivery),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Wiring(#[from] WiringError),
    #[error(transparent)]
    Next(#[from] NextError),
}

/// Collect everything, say where the plan stands, and deliver what is next.
///
/// `skip` takes what is left of the current session's window first, for the
/// reason given (#391). Progress is reported as each step runs. What is
/// delivered is what `held` holds of what is next, where it holds it at what
/// the store then says (#830).
///
/// # Errors
///
/// [`NextFailure`] if another run of `next` is going, if the store is
/// unavailable, if no week has been recorded, or if a skip cannot be taken. A
/// source that cannot be reached is a failed step in the report and nothing
/// more (§ 36).
pub async fn run(
    held: &impl Holds,
    credentials: &infrastructure::Credentials,
    now: DayPart,
    skip: Option<&str>,
    run: Run,
    progress: &(impl Progress + Sync),
) -> Result<Report, NextFailure> {
    let (store, zone) = (held.store(), held.zone());
    let if_going = run.if_going();
    let refetch = run.refetch();
    let spanned = telemetry::Spanned::new(progress, run.span);
    // **Boxed, because it holds every source's fetch at once** (#468).
    let answered = Box::pin(
        over(
            store,
            zone,
            credentials,
            refetch,
            Asked::Next {
                now,
                skip,
                if_going,
            },
            held,
            &spanned,
        )
        .instrument(spanned.run.clone()),
    )
    .await;
    if let Ok(Answered::Report(report)) = &answered {
        telemetry::delivered(&spanned.run, &report.next);
    }
    telemetry::run_ended(&spanned.run, &answered);
    match answered? {
        Answered::Report(report) => Ok(*report),
        Answered::Collected(_) | Answered::Wanted(_) => unreachable_answer(),
    }
}

/// The store a run of `next` reads and writes, and what of it the frontend
/// holds (#830).
pub trait Holds: HeldNodes + Sync {
    fn store(&self) -> &Store;
    fn zone(&self) -> &OperatorZone;
}

/// The store as the terminal runs over it, holding nothing: each run derives
/// what is next for itself.
pub struct Afresh<'a> {
    pub store: &'a Store,
    pub zone: &'a OperatorZone,
}

impl HeldNodes for Afresh<'_> {
    async fn walked<F>(
        &self,
        now: DayPart,
        walk: F,
    ) -> Result<application::next::Walked, StoreError>
    where
        F: Future<Output = Result<application::next::Walked, StoreError>> + Send,
    {
        Unheld.walked(now, walk).await
    }

    async fn upcoming<F>(&self, derive: F) -> std::sync::Arc<application::next::Upcoming>
    where
        F: Future<Output = application::next::Upcoming> + Send,
    {
        Unheld.upcoming(derive).await
    }
}

impl Holds for Afresh<'_> {
    fn store(&self) -> &Store {
        self.store
    }

    fn zone(&self) -> &OperatorZone {
        self.zone
    }
}

/// Collect and derive only `scope`, joining any run collecting part of it, and
/// deliver nothing (#559).
///
/// # Errors
///
/// [`NextFailure`] if the store or a lock is unavailable. A source that cannot
/// be reached is a failed step and nothing more (§ 36).
pub async fn collect(
    held: &impl Holds,
    credentials: &infrastructure::Credentials,
    now: DayPart,
    scope: &Scope,
    run: Run,
    progress: &(impl Progress + Sync),
) -> Result<Vec<Done>, NextFailure> {
    let (store, zone) = (held.store(), held.zone());
    let refetch = run.refetch();
    let spanned = telemetry::Spanned::new(progress, run.span);
    let answered = Box::pin(
        over(
            store,
            zone,
            credentials,
            refetch,
            Asked::Collect { scope, now },
            held,
            &spanned,
        )
        .instrument(spanned.run.clone()),
    )
    .await;
    telemetry::run_ended(&spanned.run, &answered);
    match answered? {
        Answered::Collected(run) => Ok(run),
        Answered::Wanted(_) | Answered::Report(_) => unreachable_answer(),
    }
}

/// Whether a page's run over `scope` would do anything (#612): fetch a
/// stream that could hold something new, bring a layer current, or deliver.
/// A page that would do nothing starts no run.
///
/// `None` is the whole of `next`, as the home page runs it (#830).
///
/// # Errors
///
/// [`NextFailure`] if the store is unavailable.
pub async fn wanted(
    held: &impl Holds,
    credentials: &infrastructure::Credentials,
    now: DayPart,
    scope: Option<&Scope>,
    frontend: telemetry::Frontend,
) -> Result<bool, NextFailure> {
    use tracing::Instrument as _;
    let (store, zone) = (held.store(), held.zone());
    match Box::pin(
        over(
            store,
            zone,
            credentials,
            frontend.refetch(),
            Asked::Wanted { scope, now },
            held,
            &Unheard,
        )
        .instrument(telemetry::checking()),
    )
    .await?
    {
        Answered::Wanted(wanted) => Ok(wanted),
        Answered::Collected(_) | Answered::Report(_) => unreachable_answer(),
    }
}

/// Nothing to report to: asking whether a run is wanted runs nothing.
struct Unheard;

impl Progress for Unheard {
    fn started(&self, _step: &application::next::Step) {}
    fn estimated(
        &self,
        _step: &application::next::Step,
        _outstanding: u64,
        _takes: std::time::Duration,
    ) {
    }
    fn finished(&self, _done: &Done) {}
    fn collected(&self, _parts: &[application::Part]) {}
}

/// Whether a run, started by either frontend, holds any part of `scope`
/// (#467): a page reading what one is collecting shows that rather than the
/// store mid-derivation.
///
/// # Errors
///
/// [`RunLockError::Unavailable`] if a lock cannot be tried.
pub fn collecting(store: &Store, scope: &Scope) -> Result<bool, RunLockError> {
    store
        .run_lock()
        .held(scope.parts())
        .map(|held| !held.is_empty())
}

/// Which of the use case's two acts is asked for.
enum Asked<'a> {
    Next {
        now: DayPart,
        skip: Option<&'a str>,
        if_going: IfGoing,
    },
    Collect {
        scope: &'a Scope,
        now: DayPart,
    },
    Wanted {
        scope: Option<&'a Scope>,
        now: DayPart,
    },
}

enum Answered {
    Report(Box<Report>),
    Collected(Vec<Done>),
    Wanted(bool),
}

/// An act answered as the other, which `over` never does.
fn unreachable_answer<T>() -> Result<T, NextFailure> {
    Err(NextFailure::Store(StoreError::Unavailable {
        detail: "next answered a different question from the one asked".to_owned(),
    }))
}

/// The use case over this build's adapters, asked `asked`.
async fn over(
    store: &Store,
    zone: &OperatorZone,
    credentials: &infrastructure::Credentials,
    refetch: Refetch,
    asked: Asked<'_>,
    held: &(impl HeldNodes + Sync),
    progress: &(impl Progress + Sync),
) -> Result<Answered, NextFailure> {
    // **This build collects the gym from Hevy and cycling from Peloton**, and
    // the catalogue says so: a second source for either is an entry there and
    // an arm in `wiring`.
    let gym = access_to(known(Discipline::Gym)?.collects(), credentials);
    let gym_records = wiring::hevy_records(gym, store)?;
    let cycling = access_to(known(Discipline::Cycling)?.collects(), credentials);
    let cycling_records = wiring::peloton_records(cycling, store)?;
    let weigh_in_records = wiring::withings_records(stream_access(WEIGH_INS, credentials), store)?;
    let (watch_records, watch_days) =
        wiring::garmin_records(stream_access(WATCH, credentials), store)?;

    // **A credential that is absent costs what needs it, and nothing else.**
    // The catalogue answers choosing a class and building a mesocycle without
    // Peloton; refreshing it and delivering to the stack are what it costs.
    let unreachable = |error: &access::AccessError| NoAccess {
        detail: error.to_string(),
    };
    let peloton = access::peloton(credentials);
    let stored = store.peloton_classes();
    let classes = peloton.as_ref().ok().map(|peloton| &peloton.classes);
    let catalogue = ClassCatalogue::over(&stored, classes);
    let class_source = peloton
        .as_ref()
        .map(|peloton| Spanned::new(PelotonClassSource::new(&peloton.classes, &stored)))
        .map_err(unreachable);
    let ride_destination = peloton
        .as_ref()
        .map(|peloton| Spanned::new(PelotonRideDestination::new(catalogue, &peloton.stack)))
        .map_err(unreachable);
    let gym_destination = access::hevy_routines(known(Discipline::Gym)?.delivers_to(), credentials)
        .map_err(|error| unreachable(&error));

    let plans = store.adapter_with(SqlitePlanStore::new, zone.clone());
    let parameters = store.adapter(SqliteGenerationParameterStore::new);
    let deliveries = store.adapter(SqlitePrescriptionDeliveryStore::new);
    let next = Next::new(NextPorts {
        gym_records,
        cycling_records,
        weigh_in_records,
        watch_records,
        watch_days,
        normalised: Layers {
            store: store.clone(),
            zone: zone.clone(),
            hevy: access::hevy_routines(known(Discipline::Gym)?.delivers_to(), credentials).ok(),
        },
        canonical: canonical(store),
        graph: crate::graph::graph().clone(),
        ledger: store.adapter(SqliteDerivationLedger::new),
        classes: class_source,
        holidays: crate::holidays::calendars(store),
        diary: store.adapter(SqliteDiaryStore::new),
        plans: plans.clone(),
        microcycle: Staged(Termed {
            store,
            plans: plans.clone(),
            deliveries: deliveries.clone(),
        }),
        committing: Staged(Committing::new(
            CommitPorts {
                plans: plans.clone(),
                parameters: parameters.clone(),
                holding: Spanned::new(PelotonHoldingRides::new(catalogue)),
                ridden: store.adapter(SqliteCanonicalCyclingSessionStore::new),
                published: store.kept(PelotonProgrammes::new(catalogue)),
            },
            zone.clone(),
        )),
        gym: Staged(GymPorts {
            reads: gym_reads(store, zone, plans, parameters, deliveries)?,
            destination: gym_destination,
        }),
        cycling: Staged(CyclingPorts {
            riding: riding(store, zone, catalogue)?,
            destination: ride_destination,
        }),
        // Beside the store, as extraction's are: a copy of the store elsewhere
        // is a separate system with its own lock.
        lock: store.run_lock(),
        fetches: Fetches(store.adapter(SqliteExtractionRunLog::new)),
        zone: zone.clone(),
        refetch,
        held,
    });

    // **Boxed, because it holds every source's fetch at once** (#468).
    Ok(match asked {
        Asked::Next {
            now,
            skip,
            if_going,
        } => Answered::Report(Box::new(
            Box::pin(next.run(now, skip, if_going, progress)).await?,
        )),
        Asked::Collect { scope, now } => {
            Answered::Collected(Box::pin(next.collect(scope, now, progress)).await?)
        }
        Asked::Wanted { scope, now } => {
            let everything = next.everything();
            Answered::Wanted(next.wanted(scope.unwrap_or(&everything), now).await?)
        }
    })
}

/// What the gym's next session is derived from, over this build's stores.
pub(crate) type GymDerivation = GymReads<
    Spanned<SqliteExerciseHistory>,
    Spanned<SqliteGymMesocycleStore>,
    Spanned<SqlitePlanStore>,
    Spanned<SqliteGenerationParameterStore>,
    Spanned<SqlitePrescribedWorkoutStore>,
    Spanned<SqlitePrescriptionDeliveryStore>,
    Spanned<SqlitePrescriptionDeliveryStore>,
>;

/// What the gym's next session is derived from, over `store`.
///
/// # Errors
///
/// [`NextFailure`] if the catalogue names no destination for the gym.
pub(crate) fn gym_reads(
    store: &Store,
    zone: &OperatorZone,
    plans: Spanned<SqlitePlanStore>,
    parameters: Spanned<SqliteGenerationParameterStore>,
    deliveries: Spanned<SqlitePrescriptionDeliveryStore>,
) -> Result<GymDerivation, NextFailure> {
    Ok(GymReads {
        history: store.adapter(SqliteExerciseHistory::new),
        mesocycles: store.adapter_with(SqliteGymMesocycleStore::new, zone.clone()),
        plans,
        parameters,
        prescriptions: store.adapter_with(SqlitePrescribedWorkoutStore::new, zone.id().to_owned()),
        lifecycle: deliveries.clone(),
        deliveries,
        destination: destination(Discipline::Gym)?,
    })
}

/// What is next, as the store says it where `walked` says the plan stands,
/// and the session derived for it, written nowhere (#830).
///
/// **Without a login**, as the plan reads it: the classes a ride is chosen
/// from are the ones stored.
///
/// # Errors
///
/// [`NextFailure`] if the catalogue names no destination for a discipline.
pub(crate) async fn upcoming(
    store: &Store,
    zone: &OperatorZone,
    walked: &crate::rescheduling::Walked,
) -> Result<application::next::Upcoming, NextFailure> {
    let classes = store.peloton_classes();
    let riding = riding(store, zone, ClassCatalogue::over(&classes, None))?;
    let gym = gym_reads(
        store,
        zone,
        store.adapter_with(SqlitePlanStore::new, zone.clone()),
        store.adapter(SqliteGenerationParameterStore::new),
        store.adapter(SqlitePrescriptionDeliveryStore::new),
    )?;
    Ok(application::next::upcoming(
        &gym,
        &riding,
        walked.now,
        &walked.standing,
        &walked.diary,
        &walked.reschedule,
    )
    .await)
}

/// What a discipline's next session is prescribed from (#666, #809): what its
/// prescriber reads, and everything upstream of that.
#[must_use]
pub fn prescribed_from(discipline: Discipline) -> Scope {
    match discipline {
        Discipline::Gym => crate::graph::collects::<crate::prescribing::Prescriber>(),
        Discipline::Cycling => crate::graph::collects::<crate::cycling::Prescriber<'static>>(),
    }
}

/// Each canonical layer, and the normalised layers it is built from.
pub(crate) fn canonical(store: &Store) -> crate::graph::Canonical {
    CanonicalPorts {
        normalised_gym: store.adapter(SqliteNormalisedGymSessionReader::new),
        canonical_gym: store.adapter(SqliteCanonicalGymSessionStore::new),
        normalised_cycling: store.adapter(SqliteNormalisedCyclingSessionReader::new),
        canonical_cycling: store.adapter(SqliteCanonicalCyclingSessionStore::new),
        normalised_weigh_ins: store.adapter(SqliteNormalisedWeighInReader::new),
        canonical_weigh_ins: store.adapter(SqliteCanonicalWeighInStore::new),
    }
}

/// The commit this build was made from, and that commit's date, from the
/// `FITNESS_BUILD` the flake's wrapper sets around each installed binary.
///
/// **Read when the binary runs, not when it compiles** (#658). It changes with
/// every commit, and read at compile time it compiled `cli` and `web` again
/// for the package, so what was installed was never the build the checks ran.
///
/// **`None` outside nix**, where nothing says which commit is running.
pub fn build() -> Option<&'static str> {
    static BUILD: OnceLock<Option<String>> = OnceLock::new();
    BUILD
        .get_or_init(|| std::env::var("FITNESS_BUILD").ok())
        .as_deref()
}

/// Where the plan stands, over this build's stores.
pub(crate) fn microcycle(
    store: &Store,
    plans: &Spanned<SqlitePlanStore>,
    deliveries: &Spanned<SqlitePrescriptionDeliveryStore>,
    term: Option<application::microcycle::Term>,
) -> Result<crate::rescheduling::Microcycle, NextFailure> {
    let walk = Microcycle::new(
        MicrocyclePorts {
            diary: store.adapter(SqliteDiaryStore::new),
            plans: plans.clone(),
            gym_deliveries: deliveries.clone(),
            cycling_deliveries: store.adapter(SqliteCyclingDeliveryStore::new),
            gym_performed: store.adapter(SqliteCanonicalGymSessionStore::new),
            cycling_performed: store.adapter(SqliteCanonicalCyclingSessionStore::new),
        },
        destination(Discipline::Gym)?,
        destination(Discipline::Cycling)?,
    );
    Ok(match term {
        Some(term) => walk.within(term),
        None => walk,
    })
}

/// The walk through the plan, within the term the calendars give it, read
/// only when the plan is walked rather than held (#830): asking whether a
/// run is wanted reads nothing of the calendars.
struct Termed<'a> {
    store: &'a Store,
    plans: Spanned<SqlitePlanStore>,
    deliveries: Spanned<SqlitePrescriptionDeliveryStore>,
}

impl Termed<'_> {
    async fn microcycle(&self) -> Result<crate::rescheduling::Microcycle, StoreError> {
        microcycle(
            self.store,
            &self.plans,
            &self.deliveries,
            crate::holidays::term(self.store).await,
        )
        .map_err(|error| StoreError::Unavailable {
            detail: error.to_string(),
        })
    }
}

impl application::next::StandingReader for Termed<'_> {
    async fn standing(
        &self,
        now: DayPart,
    ) -> Result<application::microcycle::Standing, StoreError> {
        self.microcycle().await?.standing(now).await
    }

    async fn standing_among(
        &self,
        now: DayPart,
        plans: &[domain::plan::Plan],
        diary: &domain::schedule::Diary,
    ) -> Result<application::microcycle::Standing, StoreError> {
        self.microcycle()
            .await?
            .standing_among(now, plans, diary)
            .await
    }
}

/// The extraction run log, read for when each stream was last fetched, and
/// the clock that says how long ago that was (#612).
struct Fetches(Spanned<SqliteExtractionRunLog>);

impl FetchLog for Fetches {
    async fn fetched(&self, stream: &LandingStream) -> Result<Fetched, StoreError> {
        self.0.fetched(stream).await
    }
}

impl Clock for Fetches {
    fn now(&self) -> FetchedAt {
        SystemClock.now()
    }
}

/// Every stream this build derives, each through its own arm of
/// [`wiring::run`], which is also how one is derived from the command line.
struct Layers {
    store: Store,
    zone: OperatorZone,
    /// Where Hevy's exercise catalogue is listed from, when a workout names a
    /// template nothing holds (#1008). `None` without a credential, and the
    /// derivation then stops on it as it always did.
    hevy: Option<infrastructure::HevyRoutines>,
}

impl Layers {
    fn known(stream: &LandingStream) -> Result<&'static catalogue::KnownStream, WiringError> {
        catalogue::lookup(&stream.to_string()).ok_or_else(|| WiringError::Unwired {
            stream: stream.to_string(),
        })
    }
}

/// A failure to read what a layer is derived from is the store's.
fn unavailable(error: &WiringError) -> StoreError {
    match error {
        WiringError::Store(error) => error.clone(),
        other => StoreError::Unavailable {
            detail: other.to_string(),
        },
    }
}

impl NormalisedLayers for Layers {
    fn streams(&self) -> Vec<LandingStream> {
        catalogue::KNOWN
            .iter()
            .filter(|known| wiring::derives(known))
            .filter_map(|known| known.landing_stream().ok())
            .collect()
    }

    async fn inputs(&self, stream: &LandingStream) -> Result<DerivedFrom, StoreError> {
        let known = Self::known(stream).map_err(|error| unavailable(&error))?;
        wiring::inputs(known, &self.store, &self.zone)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn normalise(
        &self,
        stream: &LandingStream,
    ) -> Result<NormalisationSummary, NormalisationError> {
        let failed = |error: &WiringError| match error {
            WiringError::Normalisation(error) => error.clone(),
            other => NormalisationError::Store(unavailable(other)),
        };
        let known = Self::known(stream).map_err(|error| failed(&error))?;
        let derive = || {
            wiring::run(
                Command::Normalise(self.zone.clone(), Rederivation::Incremental),
                known,
                &self.store,
                &Unreported,
            )
        };
        let mut derived = derive().await;
        // **A template nothing holds is listed for, once, and derived again**
        // (#1008): the derivation contacts no source, so the run does, and a
        // template the fresh listing does not hold either is refused rather
        // than stopping the run a second time.
        if let (
            Err(WiringError::Normalisation(NormalisationError::UnmappedExercise { .. })),
            Some(hevy),
        ) = (&derived, &self.hevy)
        {
            wiring::list_hevy_exercises(hevy, &self.store)
                .await
                .map_err(|error| failed(&error))?;
            derived = derive().await;
        }
        match derived {
            Ok(Outcome::Derived(summary)) => Ok(*summary),
            Ok(_) => Err(NormalisationError::Store(StoreError::Unavailable {
                detail: format!("deriving {stream} answered something other than a derivation"),
            })),
            Err(error) => Err(failed(&error)),
        }
    }
}

/// How a stream `next` collects is reached: its system's credential and root.
///
/// **No access is a step that fails, not a run that does** (§ 36): a stream
/// read from a folder, or a source with no credential, is reported and passed.
fn access_to(
    stream: &catalogue::KnownStream,
    credentials: &infrastructure::Credentials,
) -> Result<SourceAccess, NoAccess> {
    let system = stream.system().ok_or_else(|| NoAccess {
        detail: format!("{} is read from a folder, not a system", stream.name()),
    })?;
    source_access_for(system, None, credentials).map_err(|error| NoAccess {
        detail: error.to_string(),
    })
}

/// How an entry `next` collects that no discipline does is reached, by its
/// name: body weight, and what the watch records.
fn stream_access(
    name: &str,
    credentials: &infrastructure::Credentials,
) -> Result<SourceAccess, NoAccess> {
    let stream = catalogue::lookup(name).ok_or_else(|| NoAccess {
        detail: format!("this build does not collect {name}"),
    })?;
    access_to(stream, credentials)
}

/// Where body weight comes from.
pub const WEIGH_INS: &str = "withings.measurements";

/// What the watch records is collected under (#432): its activities while a
/// gym session could have been performed (#612), and its days and nights until
/// yesterday is whole.
pub const WATCH: &str = "garmin.activities";

/// The cycling use case, over this build's stores and catalogue.
pub type Riding<'a> = application::cycling::Riding<
    Spanned<SqliteCyclingMesocycleStore>,
    Spanned<SqlitePlanStore>,
    Spanned<PelotonHoldingRides<'a>>,
    Spanned<SqliteCanonicalCyclingSessionStore>,
    Spanned<SqliteFtpHistory>,
    Spanned<SqliteCyclingDeliveryStore>,
>;

/// The cycling use case, over this build's stores and catalogue.
///
/// # Errors
///
/// [`NextFailure`] if the catalogue names no destination for cycling.
pub fn riding<'a>(
    store: &Store,
    zone: &OperatorZone,
    catalogue: ClassCatalogue<'a>,
) -> Result<Riding<'a>, NextFailure> {
    Ok(Riding::new(
        RidingPorts {
            mesocycles: store.adapter(SqliteCyclingMesocycleStore::new),
            plans: store.adapter_with(SqlitePlanStore::new, zone.clone()),
            holding: Spanned::new(PelotonHoldingRides::new(catalogue)),
            ridden: store.adapter(SqliteCanonicalCyclingSessionStore::new),
            ftp: store.adapter(SqliteFtpHistory::new),
            deliveries: store.adapter(SqliteCyclingDeliveryStore::new),
        },
        destination(Discipline::Cycling)?,
    ))
}

/// Where a discipline's sessions are put, as the catalogue names it.
///
/// # Errors
///
/// [`NextFailure`] if this build has no loop for the discipline, or its
/// destination's name is not one.
pub fn destination(discipline: Discipline) -> Result<DestinationName, NextFailure> {
    Ok(DestinationName::try_from(
        known(discipline)?.delivers_to().name().to_owned(),
    )?)
}

fn known(discipline: Discipline) -> Result<&'static catalogue::KnownDiscipline, NextFailure> {
    catalogue::discipline(discipline.as_str()).ok_or(NextFailure::NoLoop { discipline })
}

#[cfg(test)]
mod tests {
    use application::{CanonicalLayer, Part, next::Scope};
    use domain::{landing::LandingStream, planner::Discipline};

    use crate::{
        analyses::{
            BodyWeight, Composition, OvernightHrv, Plans, RestingHeartRate, RideHeartRates,
            Strength, StressResponse,
        },
        held::Of,
        history, macrocycle,
    };

    fn named(scope: &Scope) -> Vec<String> {
        scope
            .parts()
            .iter()
            .map(|part| match part {
                Part::Fetching(stream) => format!("fetching {stream}"),
                Part::Normalising(stream) => format!("normalising {stream}"),
                Part::Canonicalising(layer) => format!("canonicalising {}", layer.as_str()),
                Part::FetchingCalendar(calendar) => format!("calendar {}", calendar.as_str()),
                Part::Delivering => "delivering".to_owned(),
            })
            .collect()
    }

    fn stream(name: &str) -> LandingStream {
        LandingStream::try_from(name).expect("a stream")
    }

    /// What the walk through the plan reads (#809): the sessions performed,
    /// from every source of them, and the calendars its term comes from.
    const WALKED: [&str; 16] = [
        "fetching garmin.activities",
        "fetching garmin.activity_files",
        "fetching garmin.exercise_sets",
        "fetching hevy.workouts",
        "fetching peloton.account",
        "fetching peloton.ride_samples",
        "fetching peloton.rides",
        "normalising btwb.exports",
        "normalising garmin.activities",
        "normalising hevy.workouts",
        "normalising peloton.rides",
        "normalising spreadsheets.files",
        "canonicalising gym",
        "canonicalising cycling",
        "calendar school",
        "calendar public",
    ];

    /// **Plan collects what it reads, as every page does** (#809): the walk,
    /// and never a delivery. Prescribing either discipline reads where the
    /// plan stands, and so the same.
    #[test]
    fn plan_and_the_prescriptions_collect_the_walk() {
        for scope in [
            macrocycle::collects(),
            super::prescribed_from(Discipline::Gym),
            super::prescribed_from(Discipline::Cycling),
        ] {
            assert_eq!(named(&scope), WALKED);
        }
    }

    /// What the HRV chart reads: the nights, and the plans its ranges are.
    fn hrv_chart() -> Scope {
        crate::graph::collects::<(Of<OvernightHrv>, Of<Plans>)>()
    }

    fn resting_chart() -> Scope {
        crate::graph::collects::<(Of<RestingHeartRate>, Of<Plans>)>()
    }

    fn heart_rate_chart() -> Scope {
        crate::graph::collects::<(Of<RideHeartRates>, Of<Plans>)>()
    }

    /// **Each chart's page collects what its chart reads and nothing else**
    /// (#559): the HRV chart its nights, the sleep records naming each night's
    /// watch and Garmin's recordings naming the watch (#569), and the walk its
    /// ranges are read from (#809); never Withings, and never a delivery.
    #[test]
    fn each_chart_collects_what_it_reads() {
        let mut expected: Vec<String> = WALKED
            .iter()
            .chain(&[
                "fetching garmin.daily_heart_rate",
                "fetching garmin.hrv",
                "fetching garmin.sleep",
                "normalising garmin.daily_heart_rate",
                "normalising garmin.hrv",
            ])
            .map(|part| (*part).to_owned())
            .collect();
        expected.sort();
        let mut hrv = named(&hrv_chart());
        hrv.sort();
        assert_eq!(hrv, expected);

        for scope in [resting_chart(), heart_rate_chart(), hrv_chart()] {
            assert!(!scope.has(&Part::Delivering));
            assert!(!scope.has(&Part::Fetching(stream("withings.measurements"))));
        }
        // #569: a ride's monitor is Peloton's account's, and a day's watch
        // Garmin's own records'; the register is Garmin's, for history.
        assert!(heart_rate_chart().has(&Part::Fetching(stream("peloton.account"))));
        let resting = resting_chart();
        assert!(!resting.has(&Part::Normalising(stream("garmin.hrv"))));
        for part in [
            Part::Fetching(stream("garmin.sleep")),
            Part::Normalising(stream("garmin.daily_heart_rate")),
            Part::Normalising(stream("garmin.activities")),
        ] {
            assert!(resting.has(&part), "{part:?}");
        }
        // Body weight is canonical, and composition every normalised weigh-in.
        let body = crate::graph::collects::<(Of<Composition>, Of<BodyWeight>, Of<Plans>)>();
        for part in [
            Part::Canonicalising(CanonicalLayer::WeighIns),
            Part::Normalising(stream("myfitnesspal.exports")),
        ] {
            assert!(body.has(&part), "{part:?}");
        }
        assert!(
            crate::graph::collects::<Of<Strength>>()
                .has(&Part::Canonicalising(CanonicalLayer::WeighIns))
        );
        assert!(
            crate::graph::collects::<Of<StressResponse>>()
                .has(&Part::Normalising(stream("garmin.daily_summary")))
        );
    }

    /// **History reads no plan**, so it asks no calendar (#809).
    #[test]
    fn history_reads_the_sessions_and_not_the_plan() {
        let history = history::collects();
        assert!(history.has(&Part::Canonicalising(CanonicalLayer::Gym)));
        assert!(!history.has(&Part::FetchingCalendar(application::Calendar::School)));
    }

    /// **A run the terminal started is seen by its locks** (#467): the
    /// estimated 1RM page is collecting while a run holds the canonical
    /// weigh-ins, and History, which does not read them, is not.
    #[test]
    fn a_run_holding_a_part_a_page_reads_is_collecting_it() {
        use application::{NextLock as _, Taken};

        let directory = tempfile::TempDir::new().expect("a temporary directory");
        let store = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime")
            .block_on(crate::store::Store::open(
                &directory.path().join("fitness.db"),
            ))
            .expect("a store");
        let one_rep_max = crate::graph::collects::<Of<Strength>>();
        let history = history::collects();
        assert!(!super::collecting(&store, &one_rep_max).expect("tried"));

        let Ok(Taken::All(_running)) =
            store
                .run_lock()
                .try_acquire(&std::collections::BTreeSet::from([Part::Canonicalising(
                    CanonicalLayer::WeighIns,
                )]))
        else {
            panic!("the run takes its part");
        };
        assert!(super::collecting(&store, &one_rep_max).expect("tried"));
        assert!(!super::collecting(&store, &history).expect("tried"));
    }
}
