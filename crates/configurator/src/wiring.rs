//! Which adapters serve which stream.
//!
//! The composition root proper: the only module in this crate that names a
//! concrete adapter. Every stream gets exactly one arm of [`run`], because
//! choosing implementations is what a composition root is for and the choice
//! differs per stream — `hevy.workouts` has an HTTP feed and a landing table
//! shaped for one; a source that hands over a CSV export will have neither.
//!
//! A stream in the catalogue with no arm here is a build that can name
//! something it cannot do. That is a mistake rather than an invocation error,
//! and it says so.

use std::path::PathBuf;

use application::{
    DerivationStatus, DerivationStatusReporter, DerivedFrom, ExtractionError,
    ExtractionStatusReporter, LandingStore, NormalisationError, NormalisationSummary, Rederivation,
    RefusalReport, RefusalReporter, ResumptionPointResetter, ResumptionPointStore, RunSummary,
    StatusError, StreamStatus, Terms, WorkoutEventSource, WorkoutExtractor, WorkoutNormaliser,
    extract::{Extraction, ExtractionPorts},
    next::{Awaits, Daily, Expects, NoAccess, Records},
    normalise::{DerivationStanding, Normalisation, NormalisationPorts, Refusals},
    ports::Translator,
    status::ExtractionStatus,
};
use domain::{
    landing::{FetchedAt, LandingStream, RecordCount, Watermark},
    normalised::{OperatorZone, StatedZones},
    planner::Discipline,
};
use infrastructure::{
    BtwbExportAccountReader, BtwbExportLandingStore, BtwbTranslator, FolderFiles,
    GarminActivityFileLandingStore, GarminActivityLandingStore, GarminActivityTranslator,
    GarminAuth, GarminBodyBatteryEventLandingStore, GarminBodyBatteryLandingStore,
    GarminCredentials, GarminDailyHeartRateAccountReader, GarminDailyHeartRateLandingStore,
    GarminDailyHeartRateTranslator, GarminDailySummaryAccountReader,
    GarminDailySummaryLandingStore, GarminDetectedMoveLandingStore, GarminExerciseSetLandingStore,
    GarminFitnessAgeLandingStore, GarminFloorsLandingStore, GarminGymAccountReader,
    GarminGymRawExtent, GarminGymTranslator, GarminHealthSnapshotLandingStore, GarminHrv,
    GarminHrvAccountReader, GarminHrvLandingStore, GarminHrvTranslator,
    GarminIntensityMinutesLandingStore, GarminPersonalRecordLandingStore,
    GarminRacePredictionLandingStore, GarminRespirationLandingStore, GarminSleepAccountReader,
    GarminSleepLandingStore, GarminSleepTranslator, GarminSpo2LandingStore,
    GarminStepsLandingStore, GarminStressLandingStore, GarminStressTranslator,
    GarminVo2MaxLandingStore, HevyExercises, HevySessionAccountReader, HevySessionTranslator,
    HevyWorkoutEvents, HevyWorkoutLandingStore, MyFitnessPalExportAccountReader,
    MyFitnessPalExportLandingStore, MyFitnessPalWeighInTranslator, PelotonAccountLandingStore,
    PelotonRawExtent, PelotonRideDetailLandingStore, PelotonRideLandingStore,
    PelotonRideSampleLandingStore, PelotonSessionAccountReader, PelotonWorkoutSamples,
    PelotonWorkouts, SpreadsheetFileAccountReader, SpreadsheetFileLandingStore,
    SpreadsheetTranslator, SqliteBtwbStore, SqliteCyclingSessionStore, SqliteDailyHeartRateStore,
    SqliteExtractionRunLog, SqliteGarminActivityStore, SqliteGymSessionStore,
    SqliteHevyExerciseStore, SqliteMeasuredGymSessionStore, SqliteMyFitnessPalStore,
    SqliteNormalisationRunLog, SqliteOvernightHrvStore, SqliteRefusalStore,
    SqliteRestingHeartRateStore, SqliteResumptionPointStore, SqliteSleepStore,
    SqliteSpreadsheetStore, SqliteStressStore, SqliteWeighInStore, TokenFile,
    WahooFileLandingStore, WithingsAuth, WithingsClient, WithingsEcgLandingStore,
    WithingsEcgSignalLandingStore, WithingsEcgSignals, WithingsEcgs,
    WithingsMeasurementLandingStore, WithingsMeasurements, WithingsWeighInAccountReader,
    WithingsWeighInTranslator, garmin,
    garmin::{days::GarminDay, latest::GarminLatest, months::GarminMonth},
    peloton::{
        PelotonSessionTranslator, PelotonWorkoutDetails,
        auth::{PelotonAuth, PelotonCredentials},
        paired::PelotonAccount,
    },
};

use crate::store::Spanned;
use crate::store::Store;
use crate::{catalogue::KnownStream, config::SourceAccess, graph};

/// What the operator asked for.
///
/// `Extract` carries what it takes to reach the source, because it is the only
/// one of the three that contacts it. `status` and `reset` read what previous
/// runs left behind and must keep working with no credential and no network.
pub enum Command {
    Extract(SourceAccess),
    /// Land every file in a folder the operator named. What `extract` means for
    /// a stream served by a folder rather than a system.
    ExtractFolder(PathBuf),
    /// Derive the normalised layer from what raw already holds. Contacts no
    /// source, which is why it carries a zone rather than a credential — the
    /// zone this invocation declares, read only where none was ever stated.
    Normalise(OperatorZone, Rederivation),
    /// Read back what the last derivation would not accept. Takes no zone: it
    /// consults none to produce the list.
    Refusals,
    Status,
    Reset,
}

/// What happened, in terms the output module can print.
pub enum Outcome {
    Extracted(Box<RunSummary>),
    /// Several walks under one entry, reported one by one, because they are
    /// separate runs against separate endpoints and a single merged number would
    /// hide one of them failing to land anything (§ 38). In the order they ran.
    ///
    /// **A walk that failed is one of the entries, not the absence of them**
    /// (#367). This carried `RunSummary`, so the only way to report a failed
    /// walk was to propagate its error — which discarded the walks that had
    /// already run, and left the caller printing the catalogue entry's own name
    /// over a failure belonging to a walk behind it. On 2026-10-05 that told the
    /// operator `peloton.rides` was not collected, when `peloton.rides` had
    /// landed fifty rides and `peloton.ride_samples` was the walk refused.
    ExtractedEach(Vec<Walk>),
    Derived(Box<NormalisationSummary>),
    Refused(Box<RefusalReport>),
    Reported {
        extraction: Box<StreamStatus>,
        /// `None` for a stream that lands and does not yet derive. Optional
        /// rather than a zeroed report: "nothing normalises this" and "the
        /// normalised layer is empty" are different facts, and printing the
        /// second when the first is true would report a problem that does not
        /// exist.
        derivation: Option<Box<DerivationStatus>>,
    },
    Reset {
        previous: Option<Watermark>,
    },
}

/// One of several walks behind a single catalogue entry.
///
/// The stream is the walk's own, read off its landing store before the ports are
/// assembled — the one thing that can answer which stream a run is extracting
/// without being told ([`LandingStore::stream`]). The entry's name is the wrong
/// answer here: `peloton.rides` names two walks and is the stream of only one.
pub struct Walk {
    pub stream: LandingStream,
    pub result: Result<RunSummary, ExtractionError>,
}

/// Run one walk and label it with the stream it ran against.
///
/// **The failure is carried, not raised.** A `?` here is how #367 happened: it
/// is the one place where a walk's error can swallow the walks either side of
/// it, and the only way to keep that from coming back is for a walk's outcome to
/// have nowhere else to go.
async fn walk(
    stream: LandingStream,
    extraction: impl WorkoutExtractor,
    walks: &dyn WalkReporter,
) -> Walk {
    walks.started(&stream);
    let walk = Walk {
        stream,
        result: extraction.extract().await,
    };
    walks.finished(&walk);
    walk
}

/// Told as each walk behind an entry starts and as it finishes (#437).
///
/// **So a long collection says what it is doing while it does it.** The walks
/// behind one entry run in turn, and their outcomes used to reach the operator
/// only once every one had finished: on 2026-10-14 `extract garmin.activities`
/// had been silent for sixteen minutes, alive and waiting on Garmin, with
/// nothing on screen to say so. A frontend implements this to show each walk as
/// it starts and report it as soon as it ends.
///
/// The outcome still comes back in [`Outcome::ExtractedEach`], whole, so what a
/// part-collected entry costs remains the caller's to decide.
pub trait WalkReporter: Sync {
    fn started(&self, stream: &LandingStream);
    fn finished(&self, walk: &Walk);
}

/// Reports nothing: for a caller with no one to tell.
pub struct Unreported;

impl WalkReporter for Unreported {
    fn started(&self, _stream: &LandingStream) {}
    fn finished(&self, _walk: &Walk) {}
}

/// The wall clock, which is the only thing a real run should take its timings
/// from — and emphatically not where the resumption point comes from.
pub(crate) struct SystemClock;

impl application::Clock for SystemClock {
    fn now(&self) -> FetchedAt {
        FetchedAt::from(jiff::Timestamp::now())
    }
}

/// Why a command could not be carried out here.
#[derive(Debug, thiserror::Error)]
pub enum WiringError {
    #[error(transparent)]
    Extraction(#[from] ExtractionError),
    #[error(transparent)]
    Normalisation(#[from] NormalisationError),
    #[error(transparent)]
    Status(#[from] StatusError),
    #[error(transparent)]
    Store(#[from] application::StoreError),
    #[error("this build knows the stream {stream} but has no adapters wired for it")]
    Unwired { stream: String },
    #[error("{stream} is reached with {wanted}, and {given} was resolved instead")]
    WrongCredential {
        stream: String,
        wanted: &'static str,
        given: &'static str,
    },
    #[error(transparent)]
    Stream(#[from] domain::landing::InvalidStream),
    #[error("{stream} is collected from its source, not a folder")]
    NotAFolder { stream: &'static str },
    #[error("{stream} lands, and nothing derives it yet")]
    NothingDerives { stream: &'static str },
    #[error("listing Hevy's exercise catalogue: {detail}")]
    Listing { detail: String },
}

/// Carry out `command` against `known`, with whatever adapters that stream
/// takes.
///
/// Note what is *not* passed on: the stream. Each arm builds adapters that are
/// already bound to one, and the use cases read it back out of them. The
/// catalogue's name selects the arm and nothing more, so a run's identity can
/// only ever come from the adapters actually doing the work.
///
/// # Errors
///
/// [`WiringError`] if the run fails, the store is unavailable, or the stream
/// has no adapters here.
pub async fn run(
    command: Command,
    known: &KnownStream,
    store: &Store,
    walks: &dyn WalkReporter,
) -> Result<Outcome, WiringError> {
    match known.name().as_str() {
        HevyWorkoutLandingStore::STREAM => hevy_workouts(command, store).await,
        PelotonRideLandingStore::STREAM => peloton_rides(command, store, walks).await,
        WithingsMeasurementLandingStore::STREAM => {
            withings_measurements(command, store, walks).await
        }
        GarminHrvLandingStore::STREAM => garmin_hrv(command, store).await,
        GarminActivityLandingStore::STREAM => garmin_activities(command, store, walks).await,
        GarminDailyHeartRateLandingStore::STREAM => garmin_daily_heart_rate(command, store).await,
        GarminSleepLandingStore::STREAM => garmin_sleep(command, store).await,
        GarminDailySummaryLandingStore::STREAM => garmin_daily_summary(command, store).await,
        SpreadsheetFileLandingStore::STREAM => spreadsheet_files(command, store).await,
        BtwbExportLandingStore::STREAM => btwb_exports(command, store).await,
        MyFitnessPalExportLandingStore::STREAM => myfitnesspal_exports(command, store).await,
        WahooFileLandingStore::STREAM => wahoo_files(command, store).await,
        other => Err(WiringError::Unwired {
            stream: other.to_owned(),
        }),
    }
}

/// Whether `known` has a normalised layer. A stream that only lands is
/// collected and reported like any other, and left out of every derivation.
pub fn derives(known: &KnownStream) -> bool {
    known.name() != WahooFileLandingStore::STREAM
}

/// What `known`'s normalised layer would be derived from now (#468): the
/// version of its translation (#606), how many landing records its derivation
/// reads, and the zone.
///
/// **A count is the whole of raw's extent**, because raw is append-only
/// (§ II.1): a record is never removed or rewritten, so the same count is the
/// same records. The landing tables are the ones the stream's arm of [`run`]
/// derives from.
///
/// # Errors
///
/// [`WiringError`] if the store is unavailable, or the stream has no
/// derivation here.
pub async fn inputs(
    known: &KnownStream,
    store: &Store,
    zone: &OperatorZone,
) -> Result<DerivedFrom, WiringError> {
    let stream = known.landing_stream()?;
    // **Held as long as nothing the layer is derived from moves** (#830):
    // its landing tables and the zones, as the graph says.
    match crate::graph::graph().reads(&application::graph::Node::Normalised(stream.clone())) {
        Some(on) => {
            store
                .held(
                    "wiring::inputs",
                    format!("{stream} {zone:?}"),
                    on,
                    inputs_now(known, store, zone),
                )
                .await
        }
        None => inputs_now(known, store, zone).await,
    }
}

/// What the stream's layer would be derived from now, read from the store.
async fn inputs_now(
    known: &KnownStream,
    store: &Store,
    zone: &OperatorZone,
) -> Result<DerivedFrom, WiringError> {
    use application::RawExtent as _;
    let (records, version) = match known.name().as_str() {
        HevyWorkoutLandingStore::STREAM => (
            records(store, HevyWorkoutLandingStore::new).await?,
            HevySessionTranslator::VERSION,
        ),
        PelotonRideLandingStore::STREAM => (
            peloton_rides_read(store).await?,
            PelotonSessionTranslator::VERSION,
        ),
        WithingsMeasurementLandingStore::STREAM => (
            records(store, WithingsMeasurementLandingStore::new).await?,
            WithingsWeighInTranslator::VERSION,
        ),
        // The sleep record as well, which names each night's watch (#569).
        GarminHrvLandingStore::STREAM => (
            with_sleep(&store.try_adapter(GarminHrvLandingStore::new)?, store).await?,
            GarminHrvTranslator::VERSION,
        ),
        GarminActivityLandingStore::STREAM => (
            GarminGymRawExtent::new(
                store.try_adapter(GarminActivityLandingStore::new)?,
                store.try_adapter(GarminExerciseSetLandingStore::new)?,
                store.try_adapter(GarminActivityFileLandingStore::new)?,
            )
            .records()
            .await?,
            GarminActivityTranslator::VERSION,
        ),
        GarminDailyHeartRateLandingStore::STREAM => (
            with_sleep(
                &store.try_adapter(GarminDailyHeartRateLandingStore::new)?,
                store,
            )
            .await?,
            GarminDailyHeartRateTranslator::VERSION,
        ),
        GarminSleepLandingStore::STREAM => (
            records(store, GarminSleepLandingStore::new).await?,
            GarminSleepTranslator::VERSION,
        ),
        // The sleep record as well, which names each day's watch (#569).
        GarminDailySummaryLandingStore::STREAM => (
            with_sleep(
                &store.try_adapter(GarminDailySummaryLandingStore::new)?,
                store,
            )
            .await?,
            GarminStressTranslator::VERSION,
        ),
        SpreadsheetFileLandingStore::STREAM => (
            records(store, SpreadsheetFileLandingStore::new).await?,
            SpreadsheetTranslator::VERSION,
        ),
        BtwbExportLandingStore::STREAM => (
            records(store, BtwbExportLandingStore::new).await?,
            BtwbTranslator::VERSION,
        ),
        MyFitnessPalExportLandingStore::STREAM => (
            records(store, MyFitnessPalExportLandingStore::new).await?,
            MyFitnessPalWeighInTranslator::VERSION,
        ),
        WahooFileLandingStore::STREAM => {
            return Err(WiringError::NothingDerives {
                stream: WahooFileLandingStore::STREAM,
            });
        }
        other => {
            return Err(WiringError::Unwired {
                stream: other.to_owned(),
            });
        }
    };
    let zones = stated_zones(store, zone).await?;
    // Hevy's sessions read its exercise catalogue too (#1008), so a listing
    // that changes what a template passes through as moves the layer.
    let catalogue = if known.name().as_str() == HevyWorkoutLandingStore::STREAM {
        format!("{}; ", hevy_exercises(store).await?.terms())
    } else {
        String::new()
    };
    Ok(DerivedFrom::from(format!(
        "version {version}; records {records}; {catalogue}zone {zones}"
    )))
}

/// What the landing table `new` stores holds.
async fn records<L: application::RawExtent>(
    store: &Store,
    new: fn(infrastructure::SqlitePool) -> Result<L, domain::landing::InvalidStream>,
) -> Result<RecordCount, WiringError> {
    use application::RawExtent as _;

    Ok(store.try_adapter(new)?.records().await?)
}

/// What a derivation interprets raw under (#571): the translation's version
/// (#606) and the zone. A derivation picks up where the last one stopped only
/// where these read the same.
fn terms(zones: &StatedZones, version: u32) -> Terms {
    Terms::from(format!("version {version}; zone {zones}"))
}

/// The zones a derivation reads (#66): every zone the operator stated, each
/// from when, or the zone `declared` for this invocation where none was ever
/// stated.
///
/// **A stated zone beats a declared one here**, the reverse of everywhere else.
/// A flag or a variable carries no date, so letting it win would put every past
/// session in today's zone — and the variable is set on every invocation, so
/// the zones stated would never be read at all (operator, 2026-10-26).
pub(crate) async fn stated_zones(
    store: &Store,
    declared: &OperatorZone,
) -> Result<StatedZones, application::StoreError> {
    Ok(store
        .adapter(infrastructure::SqliteOperatorSettingsStore::new)
        .held(
            "SqliteOperatorSettingsStore::zones",
            String::new(),
            &application::graph::Reads::of([application::graph::Node::Interpretive(
                application::graph::Interpretive::Zones,
            )]),
            infrastructure::SqliteOperatorSettingsStore::zones,
        )
        .await?
        .unwrap_or_else(|| StatedZones::throughout(declared.clone())))
}

/// What Peloton's rides derive from: the rides and their graphs, and the
/// account each ride reads for its monitor (#569).
async fn peloton_rides_read(store: &Store) -> Result<RecordCount, WiringError> {
    use application::RawExtent as _;

    let rides = PelotonRawExtent::new(
        store.try_adapter(PelotonRideLandingStore::new)?,
        store.try_adapter(PelotonRideSampleLandingStore::new)?,
    )
    .records()
    .await?;
    let account =
        application::LandingStore::count(&store.try_adapter(PelotonAccountLandingStore::new)?)
            .await?;
    Ok(RecordCount::from(
        rides.as_usize().saturating_add(account.as_usize()),
    ))
}

/// `landing`'s records and Garmin's sleep records, counted as one.
async fn with_sleep(
    landing: &(impl application::RawExtent + Sync),
    store: &Store,
) -> Result<RecordCount, WiringError> {
    use application::RawExtent as _;

    let records = landing.records().await?;
    let sleep = store
        .try_adapter(GarminSleepLandingStore::new)?
        .records()
        .await?;
    Ok(RecordCount::from(
        records.as_usize().saturating_add(sleep.as_usize()),
    ))
}

/// Garmin's daily heart rate, of which the resting heart rate is derived (#254).
///
/// **Collected two ways**: with the activities, because it says which days a
/// watch was worn (#427), and here on its own, on the token every Garmin entry
/// caches (#377). Both walks keep one resumption point, so whichever runs
/// second asks only for the day the first left off at.
async fn garmin_daily_heart_rate(command: Command, store: &Store) -> Result<Outcome, WiringError> {
    let landing = store.try_adapter(GarminDailyHeartRateLandingStore::new)?;
    let resumption = store.adapter(SqliteResumptionPointStore::new);
    let runs = store.adapter(SqliteExtractionRunLog::new);
    let stream = GarminDailyHeartRateLandingStore::STREAM;

    match command {
        Command::ExtractFolder(_) => Err(WiringError::NotAFolder { stream }),
        Command::Extract(access) => {
            let walk = Garmin::signed_in(access, stream, store)?.day(GarminDay::HeartRate, landing);
            Ok(Outcome::Extracted(Box::new(
                walk.extraction.extract().await?,
            )))
        }
        Command::Normalise(declared, rederivation) => {
            let zones = stated_zones(store, &declared).await?;
            let terms = terms(&zones, GarminDailyHeartRateTranslator::VERSION);
            let normalisation: graph::GarminDailyHeartRate = Normalisation::new(
                NormalisationPorts {
                    raw: store.try_adapter(GarminDailyHeartRateAccountReader::new)?,
                    translator: GarminDailyHeartRateTranslator,
                    workouts: store.try_adapter(SqliteDailyHeartRateStore::new)?,
                    refusals: store.try_adapter_with(SqliteRefusalStore::new, stream)?,
                    runs: store.adapter(SqliteNormalisationRunLog::new),
                    clock: SystemClock,
                },
                zones,
            )
            .under(terms);
            Ok(Outcome::Derived(Box::new(
                normalisation.normalise(rederivation).await?,
            )))
        }
        Command::Refusals => {
            let reporter = Refusals::new(
                store.try_adapter_with(SqliteRefusalStore::new, stream)?,
                store.adapter(SqliteNormalisationRunLog::new),
            );
            Ok(Outcome::Refused(Box::new(reporter.refusals().await?)))
        }
        Command::Status => {
            let derivation = DerivationStanding::new(
                store.try_adapter(GarminDailyHeartRateLandingStore::new)?,
                store.try_adapter(SqliteRestingHeartRateStore::new)?,
                store.try_adapter_with(SqliteRefusalStore::new, stream)?,
                store.adapter(SqliteNormalisationRunLog::new),
            )
            .derivation_status()
            .await?;

            let reader = ExtractionStatus::new(landing, resumption, runs);
            Ok(Outcome::Reported {
                extraction: Box::new(reader.status().await?),
                derivation: Some(Box::new(derivation)),
            })
        }
        Command::Reset => {
            let previous = resumption.read(landing.stream()).await?;
            let reader = ExtractionStatus::new(landing, resumption, runs);
            reader.reset().await?;
            Ok(Outcome::Reset { previous })
        }
    }
}

/// Garmin's sleep record, of which a night's sleep is derived (#255).
///
/// **Collected two ways**, for the reason the wrist's day is: with the
/// activities, and here on its own. Both walks keep one resumption point.
async fn garmin_sleep(command: Command, store: &Store) -> Result<Outcome, WiringError> {
    let landing = store.try_adapter(GarminSleepLandingStore::new)?;
    let resumption = store.adapter(SqliteResumptionPointStore::new);
    let runs = store.adapter(SqliteExtractionRunLog::new);
    let stream = GarminSleepLandingStore::STREAM;

    match command {
        Command::ExtractFolder(_) => Err(WiringError::NotAFolder { stream }),
        Command::Extract(access) => {
            let walk = Garmin::signed_in(access, stream, store)?.day(GarminDay::Sleep, landing);
            Ok(Outcome::Extracted(Box::new(
                walk.extraction.extract().await?,
            )))
        }
        Command::Normalise(declared, rederivation) => {
            let zones = stated_zones(store, &declared).await?;
            let terms = terms(&zones, GarminSleepTranslator::VERSION);
            let normalisation: graph::GarminSleep = Normalisation::new(
                NormalisationPorts {
                    raw: store.try_adapter(GarminSleepAccountReader::new)?,
                    translator: GarminSleepTranslator,
                    workouts: store.try_adapter(SqliteSleepStore::new)?,
                    refusals: store.try_adapter_with(SqliteRefusalStore::new, stream)?,
                    runs: store.adapter(SqliteNormalisationRunLog::new),
                    clock: SystemClock,
                },
                zones,
            )
            .under(terms);
            Ok(Outcome::Derived(Box::new(
                normalisation.normalise(rederivation).await?,
            )))
        }
        Command::Refusals => {
            let reporter = Refusals::new(
                store.try_adapter_with(SqliteRefusalStore::new, stream)?,
                store.adapter(SqliteNormalisationRunLog::new),
            );
            Ok(Outcome::Refused(Box::new(reporter.refusals().await?)))
        }
        Command::Status => {
            let derivation = DerivationStanding::new(
                store.try_adapter(GarminSleepLandingStore::new)?,
                store.try_adapter(SqliteSleepStore::new)?,
                store.try_adapter_with(SqliteRefusalStore::new, stream)?,
                store.adapter(SqliteNormalisationRunLog::new),
            )
            .derivation_status()
            .await?;

            let reader = ExtractionStatus::new(landing, resumption, runs);
            Ok(Outcome::Reported {
                extraction: Box::new(reader.status().await?),
                derivation: Some(Box::new(derivation)),
            })
        }
        Command::Reset => {
            let previous = resumption.read(landing.stream()).await?;
            let reader = ExtractionStatus::new(landing, resumption, runs);
            reader.reset().await?;
            Ok(Outcome::Reset { previous })
        }
    }
}

/// Garmin's summary of a day, of which a day's stress is derived (#517).
///
/// **Collected two ways**, for the reason the wrist's day is: with the
/// activities, and here on its own. Both walks keep one resumption point.
async fn garmin_daily_summary(command: Command, store: &Store) -> Result<Outcome, WiringError> {
    let landing = store.try_adapter(GarminDailySummaryLandingStore::new)?;
    let resumption = store.adapter(SqliteResumptionPointStore::new);
    let runs = store.adapter(SqliteExtractionRunLog::new);
    let stream = GarminDailySummaryLandingStore::STREAM;

    match command {
        Command::ExtractFolder(_) => Err(WiringError::NotAFolder { stream }),
        Command::Extract(access) => {
            let walk =
                Garmin::signed_in(access, stream, store)?.day(GarminDay::DailySummary, landing);
            Ok(Outcome::Extracted(Box::new(
                walk.extraction.extract().await?,
            )))
        }
        Command::Normalise(declared, rederivation) => {
            let zones = stated_zones(store, &declared).await?;
            let terms = terms(&zones, GarminStressTranslator::VERSION);
            let normalisation: graph::GarminDailySummary = Normalisation::new(
                NormalisationPorts {
                    raw: store.try_adapter(GarminDailySummaryAccountReader::new)?,
                    translator: GarminStressTranslator,
                    workouts: store.try_adapter(SqliteStressStore::new)?,
                    refusals: store.try_adapter_with(SqliteRefusalStore::new, stream)?,
                    runs: store.adapter(SqliteNormalisationRunLog::new),
                    clock: SystemClock,
                },
                zones,
            )
            .under(terms);
            Ok(Outcome::Derived(Box::new(
                normalisation.normalise(rederivation).await?,
            )))
        }
        Command::Refusals => {
            let reporter = Refusals::new(
                store.try_adapter_with(SqliteRefusalStore::new, stream)?,
                store.adapter(SqliteNormalisationRunLog::new),
            );
            Ok(Outcome::Refused(Box::new(reporter.refusals().await?)))
        }
        Command::Status => {
            let derivation = DerivationStanding::new(
                store.try_adapter(GarminDailySummaryLandingStore::new)?,
                store.try_adapter(SqliteStressStore::new)?,
                store.try_adapter_with(SqliteRefusalStore::new, stream)?,
                store.adapter(SqliteNormalisationRunLog::new),
            )
            .derivation_status()
            .await?;

            let reader = ExtractionStatus::new(landing, resumption, runs);
            Ok(Outcome::Reported {
                extraction: Box::new(reader.status().await?),
                derivation: Some(Box::new(derivation)),
            })
        }
        Command::Reset => {
            let previous = resumption.read(landing.stream()).await?;
            let reader = ExtractionStatus::new(landing, resumption, runs);
            reader.reset().await?;
            Ok(Outcome::Reset { previous })
        }
    }
}

/// Peloton's rides: both walks, one entity, one command.
///
/// **Two walks behind one entry.** The ride list gives a ride's start, duration
/// and device; the performance graph gives its samples, one request per ride
/// against a different endpoint. Neither is an entity on its own and neither is
/// useful without the other, so the operator can no longer ask for one:
/// *"if one command needs to be run before another, those commands aren't
/// meaningfully separate and it shouldn't be possible to run them in the wrong
/// order"*.
///
/// They stay two landing tables and two resumption points. A landing record
/// holds one response as served (§ II.1), and the graph walk is minutes where
/// the list walk is seconds — so a graph walk that fails part-way must not cost
/// the list its watermark. What went is the choice, not the separation.
///
/// The list is walked first, and that is the one ordering that still matters:
/// the graph walk enumerates rides itself, so running it second means the
/// graphs it fetches are for rides this same command has just landed.
async fn peloton_rides(
    command: Command,
    store: &Store,
    walks: &dyn WalkReporter,
) -> Result<Outcome, WiringError> {
    let landing = store.try_adapter(PelotonRideLandingStore::new)?;
    let samples_landing = store.try_adapter(PelotonRideSampleLandingStore::new)?;
    let resumption = store.adapter(SqliteResumptionPointStore::new);
    let runs = store.adapter(SqliteExtractionRunLog::new);

    match command {
        Command::ExtractFolder(_) => Err(WiringError::NotAFolder {
            stream: PelotonRideLandingStore::STREAM,
        }),
        Command::Extract(access) => {
            collect_rides(
                access,
                PelotonLandings {
                    rides: landing,
                    samples: samples_landing,
                    details: store.try_adapter(PelotonRideDetailLandingStore::new)?,
                    account: store.try_adapter(PelotonAccountLandingStore::new)?,
                },
                resumption,
                runs,
                store,
                walks,
            )
            .await
        }
        Command::Normalise(declared, rederivation) => {
            let zones = stated_zones(store, &declared).await?;
            let terms = terms(&zones, PelotonSessionTranslator::VERSION);
            let summary = peloton_normalisation(store, zones, terms)?
                .normalise(rederivation)
                .await?;
            Ok(Outcome::Derived(Box::new(summary)))
        }
        Command::Refusals => {
            let reporter = Refusals::new(
                store.try_adapter_with(SqliteRefusalStore::new, PelotonRideLandingStore::STREAM)?,
                store.adapter(SqliteNormalisationRunLog::new),
            );
            Ok(Outcome::Refused(Box::new(reporter.refusals().await?)))
        }
        Command::Status => {
            let derivation = DerivationStanding::new(
                PelotonRawExtent::new(
                    store.try_adapter(PelotonRideLandingStore::new)?,
                    store.try_adapter(PelotonRideSampleLandingStore::new)?,
                ),
                store.try_adapter(SqliteCyclingSessionStore::new)?,
                store.try_adapter_with(SqliteRefusalStore::new, PelotonRideLandingStore::STREAM)?,
                store.adapter(SqliteNormalisationRunLog::new),
            )
            .derivation_status()
            .await?;

            let reader = ExtractionStatus::new(landing, resumption, runs);
            Ok(Outcome::Reported {
                extraction: Box::new(reader.status().await?),
                derivation: Some(Box::new(derivation)),
            })
        }
        Command::Reset => {
            // Every walk that resumes, because all are behind one entry:
            // resetting one and not the others would leave them at different
            // points in history, which is the state this entry exists to
            // prevent. The account has no resumption point.
            let previous = resumption.read(landing.stream()).await?;
            ExtractionStatus::new(
                samples_landing,
                store.adapter(SqliteResumptionPointStore::new),
                store.adapter(SqliteExtractionRunLog::new),
            )
            .reset()
            .await?;
            ExtractionStatus::new(
                store.try_adapter(PelotonRideDetailLandingStore::new)?,
                store.adapter(SqliteResumptionPointStore::new),
                store.adapter(SqliteExtractionRunLog::new),
            )
            .reset()
            .await?;
            let reader = ExtractionStatus::new(landing, resumption, runs);
            reader.reset().await?;
            Ok(Outcome::Reset { previous })
        }
    }
}

/// The one way a resolved Peloton login becomes an authenticator.
///
/// **Whether the token is cached is not a per-call-site decision** (#366). It
/// was: `PelotonAuth::caching_in` was called in `plan` and nowhere else, so
/// every `fitness next` that collected cycling performed two complete Auth0
/// password logins seconds apart, and extraction neither read nor wrote the
/// token file. The second of the two was refused on 2026-10-05 and the graph
/// walk landed nothing, while the catalogue refresh — which went through `plan`
/// — succeeded on a cached token in the same invocation.
///
/// **A machine with neither `XDG_STATE_HOME` nor `HOME` gets no cache** rather
/// than an error: logging in again costs a few seconds, and refusing to run
/// costs the session.
pub fn peloton_auth(auth_base_url: String, credentials: PelotonCredentials) -> PelotonAuth {
    let cache = crate::paths::token(&crate::paths::SystemEnvironment, crate::catalogue::PELOTON)
        .ok()
        .map(|path| TokenFile::new(path, credentials.digest()));
    PelotonAuth::new(auth_base_url, credentials, cache)
}

/// The one way a resolved Garmin login becomes an authenticator (#377).
///
/// **The token is cached, for Peloton's reason** (#366). Each entry built its
/// own authenticator with no cache, so a run collecting `garmin.hrv` and
/// `garmin.activities` signed in twice through the SSO widget — and Garmin's
/// sign-in sits behind Cloudflare, which a client signing in over and over is
/// the thing most likely to make it decide we are not a browser. Within an
/// entry the walks still share one authenticator; across entries, and across
/// runs, they share the file.
///
/// **Bound to the credential that obtained it** (#197), as Peloton's is: a
/// token another password earned reads as absent.
///
/// **A machine with neither `XDG_STATE_HOME` nor `HOME` gets no cache** rather
/// than an error, for the reason Peloton's does.
pub fn garmin_auth(auth_base_url: &str, credentials: GarminCredentials) -> GarminAuth {
    let cache = crate::paths::token(&crate::paths::SystemEnvironment, crate::catalogue::GARMIN)
        .ok()
        .map(|path| TokenFile::new(path, credentials.digest()));
    GarminAuth::new(
        auth_base_url,
        garmin::token_base_for(auth_base_url),
        credentials,
        cache,
    )
}

/// Both Peloton walks, in the one order that matters.
///
/// The list is walked first: the graph walk enumerates rides itself, so running
/// it second means the graphs it fetches are for rides this same command has
/// just landed.
///
/// Two `PelotonAuth`s rather than one shared, because each reads the token the
/// other cached — so the second walk costs no login and neither holds the
/// other's state.
///
/// **The second walk runs whatever the first did.** The graph walk enumerates
/// rides from the source rather than from the list walk's table, so it has no
/// premise the first walk could break — and a walk skipped because of another's
/// failure is a walk with no outcome to report, which is the shape #367 was.
async fn collect_rides(
    access: SourceAccess,
    landings: PelotonLandings,
    resumption: Spanned<SqliteResumptionPointStore>,
    runs: Spanned<SqliteExtractionRunLog>,
    store: &Store,
    walks: &dyn WalkReporter,
) -> Result<Outcome, WiringError> {
    let (((rides, graphs), details), account) =
        peloton_walks(access, landings, resumption, runs, store)?;
    let ridden = walk(rides.stream, rides.extraction, walks).await;
    let sampled = walk(graphs.stream, graphs.extraction, walks).await;
    let detailed = walk(details.stream, details.extraction, walks).await;
    let paired = walk(account.stream, account.extraction, walks).await;
    Ok(Outcome::ExtractedEach(vec![
        ridden, sampled, detailed, paired,
    ]))
}

/// Peloton's landing tables: the rides, their graphs and their detail, the
/// and the account that says what the bike is paired with (#427).
struct PelotonLandings {
    rides: Spanned<PelotonRideLandingStore>,
    samples: Spanned<PelotonRideSampleLandingStore>,
    details: Spanned<PelotonRideDetailLandingStore>,
    account: Spanned<PelotonAccountLandingStore>,
}

/// The walks over the rides, each resuming, and the account, which does not.
type PelotonWalks<A, B, C, D> = (
    (
        (application::next::Walk<A>, application::next::Walk<B>),
        application::next::Walk<C>,
    ),
    application::next::Walk<D>,
);

/// Peloton's walks, the list first: the graph and detail walks enumerate
/// rides themselves, so running them after it means what they fetch is for
/// rides this same run has just landed. The account depends on none of them.
fn peloton_walks(
    access: SourceAccess,
    landings: PelotonLandings,
    resumption: Spanned<SqliteResumptionPointStore>,
    runs: Spanned<SqliteExtractionRunLog>,
    store: &Store,
) -> Result<
    PelotonWalks<
        impl WorkoutExtractor + Sync + use<>,
        impl WorkoutExtractor + Sync + use<>,
        impl WorkoutExtractor + Sync + use<>,
        impl WorkoutExtractor + Sync + use<>,
    >,
    WiringError,
> {
    let PelotonLandings {
        rides: landing,
        samples: samples_landing,
        details: details_landing,
        account: account_landing,
    } = landings;
    let SourceAccess::EmailPassword {
        base_url,
        auth_base_url,
        email,
        password,
        ..
    } = access
    else {
        return Err(WiringError::WrongCredential {
            stream: PelotonRideLandingStore::STREAM.to_owned(),
            wanted: "a login",
            given: "something else",
        });
    };

    let credentials = PelotonCredentials::new(email, password);
    let rides = application::next::Walk {
        stream: landing.stream().clone(),
        expects: expects(landing.stream()),
        extraction: Extraction::new(ExtractionPorts {
            source: PelotonWorkouts::new(
                base_url.clone(),
                peloton_auth(auth_base_url.clone(), credentials.clone()),
            ),
            landing,
            resumption: resumption.clone(),
            runs: runs.clone(),
            lock: store.run_lock(),
            clock: SystemClock,
        }),
    };
    let graphs = application::next::Walk {
        stream: samples_landing.stream().clone(),
        expects: expects(samples_landing.stream()),
        extraction: Extraction::new(ExtractionPorts {
            source: PelotonWorkoutSamples::new(
                base_url.clone(),
                peloton_auth(auth_base_url.clone(), credentials.clone()),
            ),
            landing: samples_landing,
            resumption: resumption.clone(),
            runs: runs.clone(),
            lock: store.run_lock(),
            clock: SystemClock,
        }),
    };
    let details = application::next::Walk {
        stream: details_landing.stream().clone(),
        expects: expects(details_landing.stream()),
        extraction: Extraction::new(ExtractionPorts {
            source: PelotonWorkoutDetails::new(
                base_url.clone(),
                peloton_auth(auth_base_url.clone(), credentials.clone()),
            ),
            landing: details_landing,
            resumption: resumption.clone(),
            runs: runs.clone(),
            lock: store.run_lock(),
            clock: SystemClock,
        }),
    };
    let account = application::next::Walk {
        stream: account_landing.stream().clone(),
        expects: expects(account_landing.stream()),
        extraction: Extraction::new(ExtractionPorts {
            source: PelotonAccount::new(base_url, peloton_auth(auth_base_url, credentials)),
            landing: account_landing,
            resumption,
            runs,
            lock: store.run_lock(),
            clock: SystemClock,
        }),
    };
    Ok((((rides, graphs), details), account))
}

/// Peloton's sessions, derived from both walks.
///
/// No lock, as on the gym side: a derivation reads raw and writes only its own
/// tables.
fn peloton_normalisation(
    store: &Store,
    zones: StatedZones,
    terms: Terms,
) -> Result<graph::PelotonRides, WiringError> {
    Ok(Normalisation::new(
        NormalisationPorts {
            raw: store.try_adapter(PelotonSessionAccountReader::new)?,
            translator: PelotonSessionTranslator,
            workouts: store.try_adapter(SqliteCyclingSessionStore::new)?,
            refusals: store
                .try_adapter_with(SqliteRefusalStore::new, PelotonRideLandingStore::STREAM)?,
            runs: store.adapter(SqliteNormalisationRunLog::new),
            clock: SystemClock,
        },
        zones,
    )
    .under(terms))
}

/// Peloton's rides as `next` collects them: every walk behind the entry.
///
/// # Errors
///
/// [`WiringError`] if the store is unavailable. A login that is absent or of
/// the wrong kind is [`NoAccess`], which `next` reports and steps past.
pub fn peloton_records(
    access: Result<SourceAccess, NoAccess>,
    store: &Store,
) -> Result<
    Records<
        PelotonWalks<
            impl WorkoutExtractor + Sync + use<>,
            impl WorkoutExtractor + Sync + use<>,
            impl WorkoutExtractor + Sync + use<>,
            impl WorkoutExtractor + Sync + use<>,
        >,
    >,
    WiringError,
> {
    let entry = LandingStream::try_from(PelotonRideLandingStore::STREAM)?;
    let walks = match access {
        Err(why) => Err(why),
        Ok(access) => accessible(peloton_walks(
            access,
            PelotonLandings {
                rides: store.try_adapter(PelotonRideLandingStore::new)?,
                samples: store.try_adapter(PelotonRideSampleLandingStore::new)?,
                details: store.try_adapter(PelotonRideDetailLandingStore::new)?,
                account: store.try_adapter(PelotonAccountLandingStore::new)?,
            },
            store.adapter(SqliteResumptionPointStore::new),
            store.adapter(SqliteExtractionRunLog::new),
            store,
        ))?,
    };
    Ok(Records { entry, walks })
}

/// Garmin's overnight HRV, landed and derived into nights.
///
/// **The entity was settled against payloads that had landed** rather than
/// against a guess (#161): the first run brought back 634 nights, and what they
/// say — which figures Garmin states, which it omits, and what its status is
/// actually a classification of — is in [`domain::body::hrv`].
///
/// **On the token every Garmin entry caches** (#377), so a run that collects
/// this and the activities signs in once rather than once each. `next`
/// collects it behind the activities, on their authenticator (#432).
async fn garmin_hrv(command: Command, store: &Store) -> Result<Outcome, WiringError> {
    let landing = store.try_adapter(GarminHrvLandingStore::new)?;
    let resumption = store.adapter(SqliteResumptionPointStore::new);
    let runs = store.adapter(SqliteExtractionRunLog::new);

    match command {
        Command::ExtractFolder(_) => Err(WiringError::NotAFolder {
            stream: GarminHrvLandingStore::STREAM,
        }),
        Command::Extract(access) => {
            let nights =
                Garmin::signed_in(access, GarminHrvLandingStore::STREAM, store)?.nights()?;
            let summary = nights.extraction.extract().await?;
            Ok(Outcome::Extracted(Box::new(summary)))
        }
        Command::Normalise(declared, rederivation) => {
            let zones = stated_zones(store, &declared).await?;
            let terms = terms(&zones, GarminHrvTranslator::VERSION);
            let normalisation: graph::GarminHrv = Normalisation::new(
                NormalisationPorts {
                    raw: store.try_adapter(GarminHrvAccountReader::new)?,
                    translator: GarminHrvTranslator,
                    workouts: store.try_adapter(SqliteOvernightHrvStore::new)?,
                    refusals: store
                        .try_adapter_with(SqliteRefusalStore::new, GarminHrvLandingStore::STREAM)?,
                    runs: store.adapter(SqliteNormalisationRunLog::new),
                    clock: SystemClock,
                },
                zones,
            )
            .under(terms);

            let summary = normalisation.normalise(rederivation).await?;
            Ok(Outcome::Derived(Box::new(summary)))
        }
        Command::Refusals => {
            let reporter = Refusals::new(
                store.try_adapter_with(SqliteRefusalStore::new, GarminHrvLandingStore::STREAM)?,
                store.adapter(SqliteNormalisationRunLog::new),
            );
            Ok(Outcome::Refused(Box::new(reporter.refusals().await?)))
        }
        Command::Status => {
            let derivation = DerivationStanding::new(
                store.try_adapter(GarminHrvLandingStore::new)?,
                store.try_adapter(SqliteOvernightHrvStore::new)?,
                store.try_adapter_with(SqliteRefusalStore::new, GarminHrvLandingStore::STREAM)?,
                store.adapter(SqliteNormalisationRunLog::new),
            )
            .derivation_status()
            .await?;

            let reader = ExtractionStatus::new(landing, resumption, runs);
            Ok(Outcome::Reported {
                extraction: Box::new(reader.status().await?),
                derivation: Some(Box::new(derivation)),
            })
        }
        Command::Reset => {
            let previous = resumption.read(landing.stream()).await?;
            let reader = ExtractionStatus::new(landing, resumption, runs);
            reader.reset().await?;
            Ok(Outcome::Reset { previous })
        }
    }
}

/// Garmin's activities, their exercise sets and their files, landed and
/// nothing more.
///
/// **Every activity, because that is what Garmin serves.** The type is a field
/// on each record rather than an endpoint, so this walk takes the whole list and
/// separating gym sessions from rides is left to whatever derives them. The
/// operator settled that, 2026-09-18, on #166.
///
/// **Two walks behind one entry**, as Peloton's graphs are behind its rides: the
/// list summarises a gym session per movement, and the sets are a request per
/// activity against a different endpoint (#173). Neither is a gym session
/// without the other, so the operator cannot ask for one alone.
///
/// **And a third, for the recordings** (#175): each activity's FIT file, which
/// holds the samples the list only summarises. Every activity, on the
/// operator's word — they are his files.
///
/// **Nothing derives them yet, and that is the deliverable.** What the sets hold
/// — whether they are the sets performed, and whether one the watch guessed is
/// marked as such — is read off payloads that have landed, the way the HRV
/// entity was. So `normalise` and `refusals` refuse here rather than standing up
/// a translator against a guess.
async fn garmin_activities(
    command: Command,
    store: &Store,
    walks: &dyn WalkReporter,
) -> Result<Outcome, WiringError> {
    let landing = store.try_adapter(GarminActivityLandingStore::new)?;
    let sets_landing = store.try_adapter(GarminExerciseSetLandingStore::new)?;
    let files_landing = store.try_adapter(GarminActivityFileLandingStore::new)?;
    let resumption = store.adapter(SqliteResumptionPointStore::new);
    let runs = store.adapter(SqliteExtractionRunLog::new);

    match command {
        Command::ExtractFolder(_) => Err(WiringError::NotAFolder {
            stream: GarminActivityLandingStore::STREAM,
        }),
        Command::Extract(access) => collect_activities(access, store, walks).await,
        Command::Normalise(declared, rederivation) => {
            let zones = stated_zones(store, &declared).await?;
            let terms = terms(&zones, GarminActivityTranslator::VERSION);

            let normalisation: graph::GarminActivities = Normalisation::new(
                NormalisationPorts {
                    raw: store.try_adapter(GarminGymAccountReader::new)?,
                    translator: GarminActivityTranslator::new(GarminGymTranslator),
                    workouts: store.try_adapter(SqliteGarminActivityStore::new)?,
                    refusals: store.try_adapter_with(
                        SqliteRefusalStore::new,
                        GarminActivityLandingStore::STREAM,
                    )?,
                    runs: store.adapter(SqliteNormalisationRunLog::new),
                    clock: SystemClock,
                },
                zones,
            )
            .under(terms);
            Ok(Outcome::Derived(Box::new(
                normalisation.normalise(rederivation).await?,
            )))
        }
        Command::Refusals => {
            let reporter = Refusals::new(
                store.try_adapter_with(
                    SqliteRefusalStore::new,
                    GarminActivityLandingStore::STREAM,
                )?,
                store.adapter(SqliteNormalisationRunLog::new),
            );
            Ok(Outcome::Refused(Box::new(reporter.refusals().await?)))
        }
        Command::Status => {
            let derivation = DerivationStanding::new(
                GarminGymRawExtent::new(
                    store.try_adapter(GarminActivityLandingStore::new)?,
                    store.try_adapter(GarminExerciseSetLandingStore::new)?,
                    store.try_adapter(GarminActivityFileLandingStore::new)?,
                ),
                store.try_adapter(SqliteMeasuredGymSessionStore::new)?,
                store.try_adapter_with(
                    SqliteRefusalStore::new,
                    GarminActivityLandingStore::STREAM,
                )?,
                store.adapter(SqliteNormalisationRunLog::new),
            )
            .derivation_status()
            .await?;

            let reader = ExtractionStatus::new(landing, resumption, runs);
            Ok(Outcome::Reported {
                extraction: Box::new(reader.status().await?),
                derivation: Some(Box::new(derivation)),
            })
        }
        Command::Reset => {
            // All three, for the reason Peloton's two are: resetting one and
            // not the others leaves the walks at different points in history.
            let previous = resumption.read(landing.stream()).await?;
            ExtractionStatus::new(
                sets_landing,
                store.adapter(SqliteResumptionPointStore::new),
                store.adapter(SqliteExtractionRunLog::new),
            )
            .reset()
            .await?;
            ExtractionStatus::new(
                files_landing,
                store.adapter(SqliteResumptionPointStore::new),
                store.adapter(SqliteExtractionRunLog::new),
            )
            .reset()
            .await?;
            let reader = ExtractionStatus::new(landing, resumption, runs);
            reader.reset().await?;
            Ok(Outcome::Reset { previous })
        }
    }
}

/// Every walk behind `garmin.activities`, run one after another.
///
/// **Each walk reports its own outcome**, as Peloton's do (#367): they all
/// run, and one that could not is named rather than standing in for the
/// entry.
async fn collect_activities(
    access: SourceAccess,
    store: &Store,
    walks: &dyn WalkReporter,
) -> Result<Outcome, WiringError> {
    let listed =
        Garmin::signed_in(access, GarminActivityLandingStore::STREAM, store)?.activities()?;
    let mut each = Vec::with_capacity(listed.len());
    for application::next::Walk {
        stream, extraction, ..
    } in listed
    {
        each.push(walk(stream, extraction, walks).await);
    }
    Ok(Outcome::ExtractedEach(each))
}

/// What every Garmin walk shares: the API root, one authenticator, and the
/// books each keeps.
///
/// **One place builds Garmin's walks**, so `extract` and `next` (#432) run the
/// same ones in the same order and cannot drift apart.
///
/// **One `GarminAuth`, shared**, unlike Peloton's: Garmin rate-limits its
/// sign-in page, and a run that signed in once per walk was refused by it on
/// the operator's account. The token is held behind a lock, so the walks share
/// it without sharing anything else, and it is cached for the next entry and
/// the next run to read (#377).
struct Garmin<'a> {
    base_url: String,
    auth: std::sync::Arc<GarminAuth>,
    store: &'a Store,
}

impl<'a> Garmin<'a> {
    /// Signed in as the login `access` resolved, for walks keeping their books
    /// in `store`.
    ///
    /// # Errors
    ///
    /// [`WiringError::WrongCredential`] if `access` is not a login.
    fn signed_in(
        access: SourceAccess,
        stream: &str,
        store: &'a Store,
    ) -> Result<Self, WiringError> {
        let SourceAccess::EmailPassword {
            base_url,
            auth_base_url,
            email,
            password,
            ..
        } = access
        else {
            return Err(WiringError::WrongCredential {
                stream: stream.to_owned(),
                wanted: "a login",
                given: "something else",
            });
        };
        Ok(Self {
            base_url,
            auth: std::sync::Arc::new(garmin_auth(
                &auth_base_url,
                GarminCredentials::new(email, password),
            )),
            store,
        })
    }

    /// Every walk behind `garmin.activities`, in the one order that matters:
    /// the recordings, then the days, then the summaries.
    fn activities(&self) -> Result<Vec<application::next::Walk<Erased>>, WiringError> {
        let mut walks = self.recordings()?;
        walks.extend(self.days()?);
        walks.extend(self.summaries()?);
        Ok(walks)
    }

    /// The activities and what was recorded in each: the list, then each
    /// activity's sets and its FIT file.
    ///
    /// The list first: the sets and the files enumerate it themselves, so
    /// running them after it means what they ask for is for activities this
    /// same run has just listed.
    fn recordings(&self) -> Result<Vec<application::next::Walk<Erased>>, WiringError> {
        let store = self.store;
        Ok(vec![
            self.walk(
                garmin::GarminActivities::new(
                    self.base_url.clone(),
                    std::sync::Arc::clone(&self.auth),
                ),
                store.try_adapter(GarminActivityLandingStore::new)?,
            ),
            self.walk(
                garmin::GarminExerciseSets::new(
                    self.base_url.clone(),
                    std::sync::Arc::clone(&self.auth),
                ),
                store.try_adapter(GarminExerciseSetLandingStore::new)?,
            ),
            // **And a third, for the recordings** (#175): each activity's FIT
            // file, which holds the samples the list only summarises.
            self.walk(
                garmin::GarminActivityFiles::new(
                    self.base_url.clone(),
                    std::sync::Arc::clone(&self.auth),
                ),
                store.try_adapter(GarminActivityFileLandingStore::new)?,
            ),
        ])
    }

    /// **Everything the watch records of a day** (#269), each its own stream
    /// walked a day at a time. Most derive nothing yet, so they land behind
    /// the entry that already walks Garmin day by day.
    fn days(&self) -> Result<Vec<application::next::Walk<Erased>>, WiringError> {
        let store = self.store;
        Ok(vec![
            // The wrist's all-day heart rate, which says which days a watch
            // was worn and, for about four months, what it read during a ride
            // (#427).
            self.day(
                GarminDay::HeartRate,
                store.try_adapter(GarminDailyHeartRateLandingStore::new)?,
            ),
            self.day(
                GarminDay::Sleep,
                store.try_adapter(GarminSleepLandingStore::new)?,
            ),
            self.day(
                GarminDay::Stress,
                store.try_adapter(GarminStressLandingStore::new)?,
            ),
            self.day(
                GarminDay::BodyBattery,
                store.try_adapter(GarminBodyBatteryLandingStore::new)?,
            ),
            self.day(
                GarminDay::BodyBatteryEvents,
                store.try_adapter(GarminBodyBatteryEventLandingStore::new)?,
            ),
            self.day(
                GarminDay::Respiration,
                store.try_adapter(GarminRespirationLandingStore::new)?,
            ),
            self.day(
                GarminDay::Spo2,
                store.try_adapter(GarminSpo2LandingStore::new)?,
            ),
            self.day(
                GarminDay::IntensityMinutes,
                store.try_adapter(GarminIntensityMinutesLandingStore::new)?,
            ),
            self.day(
                GarminDay::Floors,
                store.try_adapter(GarminFloorsLandingStore::new)?,
            ),
            self.day(
                GarminDay::DailySummary,
                store.try_adapter(GarminDailySummaryLandingStore::new)?,
            ),
            self.day(
                GarminDay::Steps,
                store.try_adapter(GarminStepsLandingStore::new)?,
            ),
            self.day(
                GarminDay::DetectedMoves,
                store.try_adapter(GarminDetectedMoveLandingStore::new)?,
            ),
        ])
    }

    /// The figures Garmin keeps of the record: VO2 max and health snapshots
    /// a month at a time, and fitness age, race predictions and personal
    /// records as they stand.
    fn summaries(&self) -> Result<Vec<application::next::Walk<Erased>>, WiringError> {
        let store = self.store;
        Ok(vec![
            self.month(
                GarminMonth::Vo2Max,
                store.try_adapter(GarminVo2MaxLandingStore::new)?,
            ),
            self.month(
                GarminMonth::HealthSnapshots,
                store.try_adapter(GarminHealthSnapshotLandingStore::new)?,
            ),
            self.latest(
                GarminLatest::FitnessAge,
                store.try_adapter(GarminFitnessAgeLandingStore::new)?,
            ),
            self.latest(
                GarminLatest::RacePredictions,
                store.try_adapter(GarminRacePredictionLandingStore::new)?,
            ),
            self.latest(
                GarminLatest::PersonalRecords,
                store.try_adapter(GarminPersonalRecordLandingStore::new)?,
            ),
        ])
    }

    /// The nights' HRV, its own entry, on the same authenticator.
    fn nights(&self) -> Result<application::next::Walk<Erased>, WiringError> {
        Ok(self.walk(
            GarminHrv::new(
                self.base_url.clone(),
                std::sync::Arc::clone(&self.auth),
                today(),
            ),
            self.store.try_adapter(GarminHrvLandingStore::new)?,
        ))
    }

    /// One daily metric, walked into its own table.
    fn day(
        &self,
        day: GarminDay,
        landing: impl LandingStore + Send + Sync + 'static,
    ) -> application::next::Walk<Erased> {
        self.walk(
            garmin::days::GarminDays::new(
                day,
                self.base_url.clone(),
                std::sync::Arc::clone(&self.auth),
                today(),
            ),
            landing,
        )
    }

    /// One metric served over a span of dates, a month to a record.
    fn month(
        &self,
        month: GarminMonth,
        landing: impl LandingStore + Send + Sync + 'static,
    ) -> application::next::Walk<Erased> {
        self.walk(
            garmin::months::GarminMonths::new(
                month,
                self.base_url.clone(),
                std::sync::Arc::clone(&self.auth),
                today(),
            ),
            landing,
        )
    }

    /// One metric served only as it stands now.
    fn latest(
        &self,
        latest: GarminLatest,
        landing: impl LandingStore + Send + Sync + 'static,
    ) -> application::next::Walk<Erased> {
        self.walk(
            garmin::latest::GarminLatestOf::new(
                latest,
                self.base_url.clone(),
                std::sync::Arc::clone(&self.auth),
                today(),
            ),
            landing,
        )
    }

    fn walk<S>(
        &self,
        source: S,
        landing: impl LandingStore + Send + Sync + 'static,
    ) -> application::next::Walk<Erased>
    where
        S: WorkoutEventSource + Send + Sync + 'static,
        S::Resume: Send + Sync,
    {
        erased_walk(source, landing, self.store)
    }
}

/// What the watch records, as `next` collects it (#432): its activities, and
/// its days and nights, on one sign-in.
///
/// **The activities while a gym session could have been performed**, as
/// Hevy's are, and their files and sets once the list has landed something
/// ([`expects`]).
///
/// **The days until yesterday is whole, then not until tomorrow.** The
/// operator, 2026-10-22: *"we don't need to fetch daily data if we've already
/// got data for today, in the case of Withings, or yesterday, in the case of
/// daily Garmin metrics."* A day is whole once the watch has synced past it
/// (#528), so until then the days are still due, and every walk that keeps a
/// day at a time has to have reached it. The nights' HRV and the figures
/// Garmin keeps of the record go with the days: none of them is lost by
/// waiting a day, and fetching them every run would make every run wait for
/// them.
///
/// # Errors
///
/// [`WiringError`] if the store is unavailable. A login that is absent or of
/// the wrong kind is [`NoAccess`] for both, which `next` reports and steps
/// past.
pub fn garmin_records(
    access: Result<SourceAccess, NoAccess>,
    store: &Store,
) -> Result<
    (
        Records<impl application::next::Walks + Sync + use<>>,
        Records<impl application::next::Walks + Sync + use<>>,
    ),
    WiringError,
> {
    let activities = LandingStream::try_from(GarminActivityLandingStore::STREAM)?;
    let days = LandingStream::try_from(GarminDailyHeartRateLandingStore::STREAM)?;
    let built = match access {
        Err(why) => Err(why),
        Ok(access) => accessible(
            Garmin::signed_in(access, GarminActivityLandingStore::STREAM, store).and_then(
                |garmin| {
                    let recordings = garmin.recordings()?;
                    let mut days = garmin.days()?;
                    let whole = WholeDays {
                        resumption: store.adapter(SqliteResumptionPointStore::new),
                        streams: days.iter().map(|walk| walk.stream.clone()).collect(),
                    };
                    days.extend(garmin.summaries()?);
                    days.push(garmin.nights()?);
                    Ok((recordings, days, whole))
                },
            ),
        )?,
    };
    let (recorded, daily) = match built {
        Err(why) => (Err(why.clone()), Err(why)),
        Ok((recordings, days, whole)) => (
            Ok(WalkList(recordings)),
            Ok(Daily {
                walks: WalkList(days),
                newest: whole,
                awaits: Awaits::Yesterday,
            }),
        ),
    };
    Ok((
        Records {
            entry: activities,
            walks: recorded,
        },
        Records {
            entry: days,
            walks: daily,
        },
    ))
}

/// The newest day every one of Garmin's day walks has landed whole (#432).
///
/// **The least of them**, because a walk that fell behind — a failed request,
/// a stream added since — is owed its days, and the days stay due until it has
/// them. Each walk's own reach says how far it is whole
/// ([`garmin::days::whole_through`]), and one that has never run has none.
struct WholeDays {
    resumption: Spanned<SqliteResumptionPointStore>,
    streams: Vec<LandingStream>,
}

impl application::NewestObservation for WholeDays {
    async fn newest_day(&self) -> Result<Option<jiff::civil::Date>, application::StoreError> {
        let mut newest: Option<jiff::civil::Date> = None;
        for stream in &self.streams {
            let Some(whole) = self
                .resumption
                .read(stream)
                .await?
                .and_then(garmin::days::whole_through)
            else {
                return Ok(None);
            };
            newest = Some(newest.map_or(whole, |so_far| so_far.min(whole)));
        }
        Ok(newest)
    }
}

/// One walk, its extraction's type erased so that walks over different
/// endpoints and tables can stand in one list (#432).
///
/// **Boxed, because Garmin has twenty of them.** Peloton's four are a nested
/// tuple of their concrete types, which is cheaper and was bearable at four;
/// at twenty, each with its own source and table, the type would be the
/// longest thing in the file and say nothing.
struct Erased(Box<dyn Extracting>);

/// An extraction running, as [`Erased`] hands it back.
type Running<'a> = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<RunSummary, ExtractionError>> + Send + 'a>,
>;

/// What [`Erased`] keeps of an extraction: the one thing a walk does.
trait Extracting: Send + Sync {
    fn run(&self) -> Running<'_>;
}

impl<E: WorkoutExtractor + Send + Sync> Extracting for E {
    fn run(&self) -> Running<'_> {
        Box::pin(self.extract())
    }
}

impl Erased {
    fn new(extraction: impl WorkoutExtractor + Send + Sync + 'static) -> Self {
        Self(Box::new(extraction))
    }
}

impl WorkoutExtractor for Erased {
    fn extract(
        &self,
    ) -> impl std::future::Future<Output = Result<RunSummary, ExtractionError>> + Send {
        self.0.run()
    }
}

/// Why each stream `next` fetches could hold something new, and so when a run
/// fetches it (#612). The operator, 2026-10-30, on the issue.
///
/// - **Peloton's account**, once a day: what it holds changes rarely.
/// - **A ride's details and samples**, after `peloton.rides` has landed
///   something: each is fetched per ride the list names.
/// - **The watch's activity files and exercise sets**, likewise after
///   `garmin.activities`.
/// - **Hevy's workouts and the watch's activities**, while a gym session could
///   have been performed; **Peloton's rides**, while a cycling one could.
/// - **Anything else** (a weigh-in, the watch's days) at any moment, until it
///   holds the day it waits for.
pub(crate) fn expects(stream: &LandingStream) -> Expects {
    let after =
        |parent: &str| LandingStream::try_from(parent).map_or(Expects::Anytime, Expects::After);
    match stream.to_string().as_str() {
        PelotonAccountLandingStore::STREAM => Expects::OnceADay,
        PelotonRideDetailLandingStore::STREAM | PelotonRideSampleLandingStore::STREAM => {
            after(PelotonRideLandingStore::STREAM)
        }
        GarminActivityFileLandingStore::STREAM | GarminExerciseSetLandingStore::STREAM => {
            after(GarminActivityLandingStore::STREAM)
        }
        HevyWorkoutLandingStore::STREAM | GarminActivityLandingStore::STREAM => {
            Expects::Sessions(Discipline::Gym)
        }
        PelotonRideLandingStore::STREAM => Expects::Sessions(Discipline::Cycling),
        _ => Expects::Anytime,
    }
}

/// The walks behind one entry, in the order they run.
struct WalkList(Vec<application::next::Walk<Erased>>);

impl application::next::Walks for WalkList {
    fn count(&self) -> usize {
        self.0.len()
    }

    fn stream(&self, at: usize) -> Option<&LandingStream> {
        self.0.get(at).map(|walk| &walk.stream)
    }

    async fn walk(&self, at: usize) -> Option<Result<RunSummary, ExtractionError>> {
        Some(self.0.get(at)?.extraction.extract().await)
    }

    fn expects(&self, at: usize) -> Expects {
        self.0
            .get(at)
            .map_or(Expects::Anytime, |walk| walk.expects.clone())
    }
}

/// The last night worth asking Garmin about.
///
/// UTC, because a night's event time is its calendar date at midnight UTC and
/// the walk must not run past what it can place.
fn today() -> jiff::civil::Date {
    jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .date()
}

/// Withings' measure groups, landed and derived into Body Scan weigh-ins, and
/// the Body Scan's ECGs landed beside them (#270).
async fn withings_measurements(
    command: Command,
    store: &Store,
    walks: &dyn WalkReporter,
) -> Result<Outcome, WiringError> {
    let landing = store.try_adapter(WithingsMeasurementLandingStore::new)?;
    let resumption = store.adapter(SqliteResumptionPointStore::new);
    let runs = store.adapter(SqliteExtractionRunLog::new);

    match command {
        Command::ExtractFolder(_) => Err(WiringError::NotAFolder {
            stream: WithingsMeasurementLandingStore::STREAM,
        }),
        Command::Extract(access) => {
            let listed = withings_walks(access, store)?;
            let mut each = Vec::with_capacity(listed.len());
            for application::next::Walk {
                stream, extraction, ..
            } in listed
            {
                each.push(walk(stream, extraction, walks).await);
            }
            Ok(Outcome::ExtractedEach(each))
        }
        Command::Normalise(declared, rederivation) => {
            let zones = stated_zones(store, &declared).await?;
            let terms = terms(&zones, WithingsWeighInTranslator::VERSION);
            let summary = withings_normalisation(store, zones, terms)?
                .normalise(rederivation)
                .await?;
            Ok(Outcome::Derived(Box::new(summary)))
        }
        Command::Refusals => {
            let reporter = Refusals::new(
                store.try_adapter_with(
                    SqliteRefusalStore::new,
                    WithingsMeasurementLandingStore::STREAM,
                )?,
                store.adapter(SqliteNormalisationRunLog::new),
            );
            Ok(Outcome::Refused(Box::new(reporter.refusals().await?)))
        }
        Command::Status => {
            let derivation = DerivationStanding::new(
                store.try_adapter(WithingsMeasurementLandingStore::new)?,
                store.try_adapter(SqliteWeighInStore::new)?,
                store.try_adapter_with(
                    SqliteRefusalStore::new,
                    WithingsMeasurementLandingStore::STREAM,
                )?,
                store.adapter(SqliteNormalisationRunLog::new),
            )
            .derivation_status()
            .await?;

            let reader = ExtractionStatus::new(landing, resumption, runs);
            Ok(Outcome::Reported {
                extraction: Box::new(reader.status().await?),
                derivation: Some(Box::new(derivation)),
            })
        }
        Command::Reset => {
            // The ECGs too, for the reason Garmin's walks give: resetting one
            // and not the others leaves them at different points in history.
            let previous = resumption.read(landing.stream()).await?;
            ExtractionStatus::new(
                store.try_adapter(WithingsEcgLandingStore::new)?,
                store.adapter(SqliteResumptionPointStore::new),
                store.adapter(SqliteExtractionRunLog::new),
            )
            .reset()
            .await?;
            ExtractionStatus::new(
                store.try_adapter(WithingsEcgSignalLandingStore::new)?,
                store.adapter(SqliteResumptionPointStore::new),
                store.adapter(SqliteExtractionRunLog::new),
            )
            .reset()
            .await?;
            let reader = ExtractionStatus::new(landing, resumption, runs);
            reader.reset().await?;
            Ok(Outcome::Reset { previous })
        }
    }
}

/// Every Withings walk, in the one order that matters: the measurements, then
/// the ECG list, then the signals the list names.
///
/// **One place builds them**, so `extract` and `next` run the same walks and
/// cannot drift apart: until #761 `next` walked the measurements alone, and no
/// ECG the scale took reached the store unless `extract` was run by hand.
///
/// **One `WithingsAuth`, shared.** The refresh token rotates on every use, so
/// three walks each refreshing for itself would each spend the one before's.
///
/// **Nothing derives the ECGs yet**, so they land behind the entry that already
/// walks Withings, as Garmin's metrics do behind its activities (#269).
fn withings_walks(
    access: SourceAccess,
    store: &Store,
) -> Result<Vec<application::next::Walk<Erased>>, WiringError> {
    let (base_url, auth) = withings_auth(access)?;
    Ok(vec![
        erased_walk(
            WithingsMeasurements::new(base_url.clone(), std::sync::Arc::clone(&auth)),
            store.try_adapter(WithingsMeasurementLandingStore::new)?,
            store,
        ),
        erased_walk(
            WithingsEcgs::new(base_url.clone(), std::sync::Arc::clone(&auth)),
            store.try_adapter(WithingsEcgLandingStore::new)?,
            store,
        ),
        erased_walk(
            WithingsEcgSignals::new(base_url, auth),
            store.try_adapter(WithingsEcgSignalLandingStore::new)?,
            store,
        ),
    ])
}

/// A walk from `source` into `landing`, keeping its books in `store`, its
/// extraction erased so it can stand in a list beside walks of other types.
fn erased_walk<S>(
    source: S,
    landing: impl LandingStore + Send + Sync + 'static,
    store: &Store,
) -> application::next::Walk<Erased>
where
    S: WorkoutEventSource + Send + Sync + 'static,
    S::Resume: Send + Sync,
{
    application::next::Walk {
        stream: landing.stream().clone(),
        expects: expects(landing.stream()),
        extraction: Erased::new(Extraction::new(ExtractionPorts {
            source,
            landing,
            resumption: store.adapter(SqliteResumptionPointStore::new),
            runs: store.adapter(SqliteExtractionRunLog::new),
            lock: store.run_lock(),
            clock: SystemClock,
        })),
    }
}

/// Hevy's workout events, as one walk.
fn hevy_walk(
    access: SourceAccess,
    landing: Spanned<HevyWorkoutLandingStore>,
    resumption: Spanned<SqliteResumptionPointStore>,
    runs: Spanned<SqliteExtractionRunLog>,
    store: &Store,
) -> Result<application::next::Walk<impl WorkoutExtractor + Sync + use<>>, WiringError> {
    let SourceAccess::ApiKey {
        base_url, api_key, ..
    } = access
    else {
        return Err(WiringError::WrongCredential {
            stream: HevyWorkoutLandingStore::STREAM.to_owned(),
            wanted: "a key",
            given: "something else",
        });
    };
    Ok(application::next::Walk {
        stream: landing.stream().clone(),
        expects: expects(landing.stream()),
        extraction: Extraction::new(ExtractionPorts {
            source: HevyWorkoutEvents::new(base_url, api_key),
            landing,
            resumption,
            runs,
            lock: store.run_lock(),
            clock: SystemClock,
        }),
    })
}

/// Hevy's sessions, derived from what raw holds.
///
/// No lock. A derivation reads raw and writes only its own tables, so it
/// neither takes the extraction lock nor advances the resumption point — the
/// two commands can run at once.
fn hevy_normalisation(
    store: &Store,
    zones: StatedZones,
    terms: Terms,
    exercises: HevyExercises,
) -> Result<graph::HevyWorkouts, WiringError> {
    Ok(Normalisation::new(
        NormalisationPorts {
            raw: store.try_adapter(HevySessionAccountReader::new)?,
            translator: HevySessionTranslator::new(exercises),
            workouts: store.try_adapter(SqliteGymSessionStore::new)?,
            refusals: store
                .try_adapter_with(SqliteRefusalStore::new, HevyWorkoutLandingStore::STREAM)?,
            runs: store.adapter(SqliteNormalisationRunLog::new),
            clock: SystemClock,
        },
        zones,
    )
    .under(terms))
}

/// Hevy's exercise catalogue as it was last listed (#1008).
pub(crate) async fn hevy_exercises(store: &Store) -> Result<HevyExercises, WiringError> {
    Ok(store
        .adapter(SqliteHevyExerciseStore::new)
        .held(
            "SqliteHevyExerciseStore::catalogue",
            String::new(),
            &application::graph::Reads::of([application::graph::Node::Interpretive(
                application::graph::Interpretive::HevyExercises,
            )]),
            SqliteHevyExerciseStore::catalogue,
        )
        .await?)
}

/// What Hevy's sessions are derived under: the zones, the translation, and the
/// catalogue a template none of ours is mapped to passes through from (#1008).
fn hevy_terms(zones: &StatedZones, exercises: &HevyExercises) -> Terms {
    Terms::from(format!(
        "version {}; zone {zones}; {}",
        HevySessionTranslator::VERSION,
        exercises.terms()
    ))
}

/// List Hevy's exercise catalogue and keep it, so a template a workout named
/// that neither the mapping nor the kept catalogue holds can pass through
/// (#1008).
///
/// **The one place a derivation's run reaches the source**, and only after the
/// derivation stopped on such a template: `normalise` itself contacts no
/// source, and this is called by the run that drives it.
///
/// # Errors
///
/// [`WiringError`] if Hevy cannot be reached or the store will not keep it.
pub async fn list_hevy_exercises(
    routines: &infrastructure::HevyRoutines,
    store: &Store,
) -> Result<usize, WiringError> {
    let listed = routines
        .exercises()
        .await
        .map_err(|error| WiringError::Listing {
            detail: error.to_string(),
        })?;
    // **It moves the catalogue, whatever step it runs in.** It is called from
    // inside a derivation's step, which declares that it writes the derived
    // layer and nothing else, so a commit there would leave the catalogue
    // read before it held, and the derivation run again would read the
    // catalogue it had already found wanting (#830).
    let catalogue = [application::graph::Node::Interpretive(
        application::graph::Interpretive::HevyExercises,
    )];
    let exercises = store.adapter(SqliteHevyExerciseStore::new);
    infrastructure::moving(
        catalogue.into(),
        exercises.call("SqliteHevyExerciseStore::record", |exercises| {
            exercises.record(&listed, jiff::Timestamp::now())
        }),
    )
    .await?;
    Ok(listed.len())
}

/// The API root and a sign-in for it, from the application's own credential.
fn withings_auth(
    access: SourceAccess,
) -> Result<(String, std::sync::Arc<WithingsAuth>), WiringError> {
    let SourceAccess::OAuthClient {
        base_url,
        auth_base_url,
        client,
        token,
        ..
    } = access
    else {
        return Err(WiringError::WrongCredential {
            stream: WithingsMeasurementLandingStore::STREAM.to_owned(),
            wanted: "an application",
            given: "something else",
        });
    };

    let registration =
        WithingsClient::new(client.client_id, client.client_secret, client.redirect_uri);
    let auth = WithingsAuth::new(
        base_url.clone(),
        auth_base_url,
        registration.clone(),
        TokenFile::new(token, registration.digest()),
    );
    Ok((base_url, std::sync::Arc::new(auth)))
}

/// Body Scan weigh-ins, derived from what raw holds.
fn withings_normalisation(
    store: &Store,
    zones: StatedZones,
    terms: Terms,
) -> Result<graph::WithingsMeasurements, WiringError> {
    Ok(Normalisation::new(
        NormalisationPorts {
            raw: store.try_adapter(WithingsWeighInAccountReader::new)?,
            translator: WithingsWeighInTranslator,
            workouts: store.try_adapter(SqliteWeighInStore::new)?,
            refusals: store.try_adapter_with(
                SqliteRefusalStore::new,
                WithingsMeasurementLandingStore::STREAM,
            )?,
            runs: store.adapter(SqliteNormalisationRunLog::new),
            clock: SystemClock,
        },
        zones,
    )
    .under(terms))
}

/// Withings' weigh-ins as `next` collects them (#409, #357): **once a day**.
///
/// The operator, 2026-10-16: *"Once a daily Withings weigh in has been
/// collected, we don't need to collect another one until the next day."*
///
/// # Errors
///
/// [`WiringError`] if the store is unavailable. A credential that is absent or
/// of the wrong kind is [`NoAccess`], which `next` reports and steps past.
pub fn withings_records(
    access: Result<SourceAccess, NoAccess>,
    store: &Store,
) -> Result<Records<impl application::next::Walks + Sync + use<>>, WiringError> {
    let entry = LandingStream::try_from(WithingsMeasurementLandingStore::STREAM)?;
    let newest = store.try_adapter(SqliteWeighInStore::new)?;
    let walks = match access {
        Err(why) => Err(why),
        Ok(access) => accessible(withings_walks(access, store))?.map(|walks| Daily {
            walks: WalkList(walks),
            newest,
            awaits: Awaits::Today,
        }),
    };
    Ok(Records { entry, walks })
}

/// Hevy's workouts as `next` collects them: one walk.
///
/// # Errors
///
/// [`WiringError`] if the store is unavailable. A key that is absent or of the
/// wrong kind is [`NoAccess`], which `next` reports and steps past.
pub fn hevy_records(
    access: Result<SourceAccess, NoAccess>,
    store: &Store,
) -> Result<Records<application::next::Walk<impl WorkoutExtractor + Sync + use<>>>, WiringError> {
    let entry = LandingStream::try_from(HevyWorkoutLandingStore::STREAM)?;
    let walks = match access {
        Err(why) => Err(why),
        Ok(access) => accessible(hevy_walk(
            access,
            store.try_adapter(HevyWorkoutLandingStore::new)?,
            store.adapter(SqliteResumptionPointStore::new),
            store.adapter(SqliteExtractionRunLog::new),
            store,
        ))?,
    };
    Ok(Records { entry, walks })
}

/// A credential of the wrong kind is no access, like an absent one; anything
/// else is a failure to build the walks at all.
fn accessible<W>(built: Result<W, WiringError>) -> Result<Result<W, NoAccess>, WiringError> {
    match built {
        Ok(walks) => Ok(Ok(walks)),
        Err(error @ WiringError::WrongCredential { .. }) => Ok(Err(NoAccess {
            detail: error.to_string(),
        })),
        Err(other) => Err(other),
    }
}

/// Hevy's workout events feed, landed into the table shaped for it.
async fn hevy_workouts(command: Command, store: &Store) -> Result<Outcome, WiringError> {
    let landing = store.try_adapter(HevyWorkoutLandingStore::new)?;
    let resumption = store.adapter(SqliteResumptionPointStore::new);
    let runs = store.adapter(SqliteExtractionRunLog::new);

    match command {
        Command::ExtractFolder(_) => Err(WiringError::NotAFolder {
            stream: HevyWorkoutLandingStore::STREAM,
        }),
        Command::Extract(access) => {
            let summary = hevy_walk(access, landing, resumption, runs, store)?
                .extraction
                .extract()
                .await?;
            Ok(Outcome::Extracted(Box::new(summary)))
        }
        Command::Normalise(declared, rederivation) => {
            let zones = stated_zones(store, &declared).await?;
            let exercises = hevy_exercises(store).await?;
            let terms = hevy_terms(&zones, &exercises);
            let summary = hevy_normalisation(store, zones, terms, exercises)?
                .normalise(rederivation)
                .await?;
            Ok(Outcome::Derived(Box::new(summary)))
        }
        Command::Refusals => {
            let reporter = Refusals::new(
                store.try_adapter_with(SqliteRefusalStore::new, HevyWorkoutLandingStore::STREAM)?,
                store.adapter(SqliteNormalisationRunLog::new),
            );
            Ok(Outcome::Refused(Box::new(reporter.refusals().await?)))
        }
        Command::Status => {
            // Both halves, because § 38 is about the whole chain: an
            // extraction that is up to date and a derivation that is eight
            // records behind is a system with a silent problem.
            let derivation = DerivationStanding::new(
                store.try_adapter(HevyWorkoutLandingStore::new)?,
                store.try_adapter(SqliteGymSessionStore::new)?,
                store.try_adapter_with(SqliteRefusalStore::new, HevyWorkoutLandingStore::STREAM)?,
                store.adapter(SqliteNormalisationRunLog::new),
            )
            .derivation_status()
            .await?;

            let reader = ExtractionStatus::new(landing, resumption, runs);
            Ok(Outcome::Reported {
                extraction: Box::new(reader.status().await?),
                derivation: Some(Box::new(derivation)),
            })
        }
        Command::Reset => {
            // Read first, so the operator is told what was discarded rather
            // than only that something was.
            let previous = resumption.read(landing.stream()).await?;
            let reader = ExtractionStatus::new(landing, resumption, runs);
            reader.reset().await?;
            Ok(Outcome::Reset { previous })
        }
    }
}

/// The operator's historical spreadsheets: every file in the folder named, once
/// per distinct content (#263), and derived into manual weigh-ins (#273) and
/// manual gym sessions (#274).
async fn spreadsheet_files(command: Command, store: &Store) -> Result<Outcome, WiringError> {
    let landing = store.try_adapter(SpreadsheetFileLandingStore::new)?;
    let resumption = store.adapter(SqliteResumptionPointStore::new);
    let runs = store.adapter(SqliteExtractionRunLog::new);

    match command {
        Command::ExtractFolder(folder) => {
            let extraction = Extraction::new(ExtractionPorts {
                source: FolderFiles::new(folder),
                landing,
                resumption,
                runs,
                lock: store.run_lock(),
                clock: SystemClock,
            });
            Ok(Outcome::Extracted(Box::new(extraction.extract().await?)))
        }
        Command::Extract(_) => Err(WiringError::WrongCredential {
            stream: SpreadsheetFileLandingStore::STREAM.to_owned(),
            wanted: "a folder",
            given: "a credential",
        }),
        Command::Normalise(declared, rederivation) => {
            let zones = stated_zones(store, &declared).await?;
            let terms = terms(&zones, SpreadsheetTranslator::VERSION);
            let normalisation: graph::Spreadsheets = Normalisation::new(
                NormalisationPorts {
                    raw: store.try_adapter(SpreadsheetFileAccountReader::new)?,
                    translator: SpreadsheetTranslator,
                    workouts: store.try_adapter(SqliteSpreadsheetStore::new)?,
                    refusals: store.try_adapter_with(
                        SqliteRefusalStore::new,
                        SpreadsheetFileLandingStore::STREAM,
                    )?,
                    runs: store.adapter(SqliteNormalisationRunLog::new),
                    clock: SystemClock,
                },
                zones,
            )
            .under(terms);
            Ok(Outcome::Derived(Box::new(
                normalisation.normalise(rederivation).await?,
            )))
        }
        Command::Refusals => {
            let reporter = Refusals::new(
                store.try_adapter_with(
                    SqliteRefusalStore::new,
                    SpreadsheetFileLandingStore::STREAM,
                )?,
                store.adapter(SqliteNormalisationRunLog::new),
            );
            Ok(Outcome::Refused(Box::new(reporter.refusals().await?)))
        }
        Command::Status => {
            let derivation = DerivationStanding::new(
                store.try_adapter(SpreadsheetFileLandingStore::new)?,
                store.try_adapter(SqliteSpreadsheetStore::new)?,
                store.try_adapter_with(
                    SqliteRefusalStore::new,
                    SpreadsheetFileLandingStore::STREAM,
                )?,
                store.adapter(SqliteNormalisationRunLog::new),
            )
            .derivation_status()
            .await?;

            let reader = ExtractionStatus::new(landing, resumption, runs);
            Ok(Outcome::Reported {
                extraction: Box::new(reader.status().await?),
                derivation: Some(Box::new(derivation)),
            })
        }
        Command::Reset => {
            let previous = resumption.read(landing.stream()).await?;
            ExtractionStatus::new(landing, resumption, runs)
                .reset()
                .await?;
            Ok(Outcome::Reset { previous })
        }
    }
}

/// Beyond The White Board's export: the file it sent, landed whole (#265), and
/// derived as the gym sessions it records (#285).
async fn btwb_exports(command: Command, store: &Store) -> Result<Outcome, WiringError> {
    let landing = store.try_adapter(BtwbExportLandingStore::new)?;
    let resumption = store.adapter(SqliteResumptionPointStore::new);
    let runs = store.adapter(SqliteExtractionRunLog::new);

    match command {
        Command::ExtractFolder(folder) => {
            let extraction = Extraction::new(ExtractionPorts {
                source: FolderFiles::new(folder),
                landing,
                resumption,
                runs,
                lock: store.run_lock(),
                clock: SystemClock,
            });
            Ok(Outcome::Extracted(Box::new(extraction.extract().await?)))
        }
        Command::Extract(_) => Err(WiringError::WrongCredential {
            stream: BtwbExportLandingStore::STREAM.to_owned(),
            wanted: "a folder",
            given: "a credential",
        }),
        Command::Normalise(declared, rederivation) => {
            let zones = stated_zones(store, &declared).await?;
            let terms = terms(&zones, BtwbTranslator::VERSION);
            let normalisation: graph::Btwb = Normalisation::new(
                NormalisationPorts {
                    raw: store.try_adapter(BtwbExportAccountReader::new)?,
                    translator: BtwbTranslator,
                    workouts: store.try_adapter(SqliteBtwbStore::new)?,
                    refusals: store.try_adapter_with(
                        SqliteRefusalStore::new,
                        BtwbExportLandingStore::STREAM,
                    )?,
                    runs: store.adapter(SqliteNormalisationRunLog::new),
                    clock: SystemClock,
                },
                zones,
            )
            .under(terms);
            Ok(Outcome::Derived(Box::new(
                normalisation.normalise(rederivation).await?,
            )))
        }
        Command::Refusals => {
            let reporter = Refusals::new(
                store.try_adapter_with(SqliteRefusalStore::new, BtwbExportLandingStore::STREAM)?,
                store.adapter(SqliteNormalisationRunLog::new),
            );
            Ok(Outcome::Refused(Box::new(reporter.refusals().await?)))
        }
        Command::Status => {
            let derivation = DerivationStanding::new(
                store.try_adapter(BtwbExportLandingStore::new)?,
                store.try_adapter(SqliteBtwbStore::new)?,
                store.try_adapter_with(SqliteRefusalStore::new, BtwbExportLandingStore::STREAM)?,
                store.adapter(SqliteNormalisationRunLog::new),
            )
            .derivation_status()
            .await?;

            let reader = ExtractionStatus::new(landing, resumption, runs);
            Ok(Outcome::Reported {
                extraction: Box::new(reader.status().await?),
                derivation: Some(Box::new(derivation)),
            })
        }
        Command::Reset => {
            let previous = resumption.read(landing.stream()).await?;
            ExtractionStatus::new(landing, resumption, runs)
                .reset()
                .await?;
            Ok(Outcome::Reset { previous })
        }
    }
}

/// MyFitnessPal's export: the file the operator decrypted, landed whole, and
/// derived as the weights he logged in it (#242).
async fn myfitnesspal_exports(command: Command, store: &Store) -> Result<Outcome, WiringError> {
    let landing = store.try_adapter(MyFitnessPalExportLandingStore::new)?;
    let resumption = store.adapter(SqliteResumptionPointStore::new);
    let runs = store.adapter(SqliteExtractionRunLog::new);

    match command {
        Command::ExtractFolder(folder) => {
            let extraction = Extraction::new(ExtractionPorts {
                source: FolderFiles::new(folder),
                landing,
                resumption,
                runs,
                lock: store.run_lock(),
                clock: SystemClock,
            });
            Ok(Outcome::Extracted(Box::new(extraction.extract().await?)))
        }
        Command::Extract(_) => Err(WiringError::WrongCredential {
            stream: MyFitnessPalExportLandingStore::STREAM.to_owned(),
            wanted: "a folder",
            given: "a credential",
        }),
        Command::Normalise(declared, rederivation) => {
            let zones = stated_zones(store, &declared).await?;
            let terms = terms(&zones, MyFitnessPalWeighInTranslator::VERSION);
            let normalisation: graph::MyFitnessPal = Normalisation::new(
                NormalisationPorts {
                    raw: store.try_adapter(MyFitnessPalExportAccountReader::new)?,
                    translator: MyFitnessPalWeighInTranslator,
                    workouts: store.try_adapter(SqliteMyFitnessPalStore::new)?,
                    refusals: store.try_adapter_with(
                        SqliteRefusalStore::new,
                        MyFitnessPalExportLandingStore::STREAM,
                    )?,
                    runs: store.adapter(SqliteNormalisationRunLog::new),
                    clock: SystemClock,
                },
                zones,
            )
            .under(terms);
            Ok(Outcome::Derived(Box::new(
                normalisation.normalise(rederivation).await?,
            )))
        }
        Command::Refusals => {
            let reporter = Refusals::new(
                store.try_adapter_with(
                    SqliteRefusalStore::new,
                    MyFitnessPalExportLandingStore::STREAM,
                )?,
                store.adapter(SqliteNormalisationRunLog::new),
            );
            Ok(Outcome::Refused(Box::new(reporter.refusals().await?)))
        }
        Command::Status => {
            let derivation = DerivationStanding::new(
                store.try_adapter(MyFitnessPalExportLandingStore::new)?,
                store.try_adapter(SqliteMyFitnessPalStore::new)?,
                store.try_adapter_with(
                    SqliteRefusalStore::new,
                    MyFitnessPalExportLandingStore::STREAM,
                )?,
                store.adapter(SqliteNormalisationRunLog::new),
            )
            .derivation_status()
            .await?;

            let reader = ExtractionStatus::new(landing, resumption, runs);
            Ok(Outcome::Reported {
                extraction: Box::new(reader.status().await?),
                derivation: Some(Box::new(derivation)),
            })
        }
        Command::Reset => {
            let previous = resumption.read(landing.stream()).await?;
            ExtractionStatus::new(landing, resumption, runs)
                .reset()
                .await?;
            Ok(Outcome::Reset { previous })
        }
    }
}

/// The Wahoo app's recordings: every FIT file it shared to Dropbox, landed
/// whole (#421). Nothing derives them yet.
async fn wahoo_files(command: Command, store: &Store) -> Result<Outcome, WiringError> {
    let landing = store.try_adapter(WahooFileLandingStore::new)?;
    let resumption = store.adapter(SqliteResumptionPointStore::new);
    let runs = store.adapter(SqliteExtractionRunLog::new);

    match command {
        Command::ExtractFolder(folder) => {
            let extraction = Extraction::new(ExtractionPorts {
                source: FolderFiles::new(folder),
                landing,
                resumption,
                runs,
                lock: store.run_lock(),
                clock: SystemClock,
            });
            Ok(Outcome::Extracted(Box::new(extraction.extract().await?)))
        }
        Command::Extract(_) => Err(WiringError::WrongCredential {
            stream: WahooFileLandingStore::STREAM.to_owned(),
            wanted: "a folder",
            given: "a credential",
        }),
        Command::Normalise(..) | Command::Refusals => Err(WiringError::NothingDerives {
            stream: WahooFileLandingStore::STREAM,
        }),
        Command::Status => {
            let reader = ExtractionStatus::new(landing, resumption, runs);
            Ok(Outcome::Reported {
                extraction: Box::new(reader.status().await?),
                derivation: None,
            })
        }
        Command::Reset => {
            let previous = resumption.read(landing.stream()).await?;
            ExtractionStatus::new(landing, resumption, runs)
                .reset()
                .await?;
            Ok(Outcome::Reset { previous })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BtwbExportLandingStore, GarminActivityFileLandingStore, GarminActivityLandingStore,
        GarminBodyBatteryEventLandingStore, GarminBodyBatteryLandingStore,
        GarminDailyHeartRateLandingStore, GarminDailySummaryLandingStore,
        GarminDetectedMoveLandingStore, GarminExerciseSetLandingStore,
        GarminFitnessAgeLandingStore, GarminFloorsLandingStore, GarminHealthSnapshotLandingStore,
        GarminHrvLandingStore, GarminIntensityMinutesLandingStore,
        GarminPersonalRecordLandingStore, GarminRacePredictionLandingStore,
        GarminRespirationLandingStore, GarminSleepLandingStore, GarminSpo2LandingStore,
        GarminStepsLandingStore, GarminStressLandingStore, GarminVo2MaxLandingStore,
        HevyWorkoutLandingStore, MyFitnessPalExportLandingStore, PelotonRideLandingStore,
        PelotonRideSampleLandingStore, SpreadsheetFileLandingStore, WahooFileLandingStore,
        WithingsMeasurementLandingStore,
    };
    use crate::catalogue::{KNOWN, lookup};

    /// Every catalogue entry must be reachable, and must name the same stream
    /// its adapters do.
    ///
    /// This is the one seam the compiler cannot close. `run` dispatches on the
    /// catalogue's name and the adapters declare their own, so the two agreeing
    /// is what makes the whole chain hold: disagree, and an operator asking for
    /// `hevy.workouts` either gets "no adapters wired" for a stream this build
    /// plainly has, or — worse — reaches adapters keeping a different stream's
    /// books. Adding a stream without adding its arm fails here rather than in
    /// front of an operator.
    #[test]
    fn every_catalogue_entry_is_wired_to_adapters_that_name_it() {
        let wired = [
            HevyWorkoutLandingStore::STREAM,
            PelotonRideLandingStore::STREAM,
            PelotonRideSampleLandingStore::STREAM,
            WithingsMeasurementLandingStore::STREAM,
            GarminHrvLandingStore::STREAM,
            GarminActivityLandingStore::STREAM,
            GarminExerciseSetLandingStore::STREAM,
            GarminActivityFileLandingStore::STREAM,
            GarminDailyHeartRateLandingStore::STREAM,
            GarminSleepLandingStore::STREAM,
            GarminStressLandingStore::STREAM,
            GarminBodyBatteryLandingStore::STREAM,
            GarminBodyBatteryEventLandingStore::STREAM,
            GarminRespirationLandingStore::STREAM,
            GarminSpo2LandingStore::STREAM,
            GarminIntensityMinutesLandingStore::STREAM,
            GarminFloorsLandingStore::STREAM,
            GarminDailySummaryLandingStore::STREAM,
            GarminStepsLandingStore::STREAM,
            GarminDetectedMoveLandingStore::STREAM,
            GarminVo2MaxLandingStore::STREAM,
            GarminHealthSnapshotLandingStore::STREAM,
            GarminFitnessAgeLandingStore::STREAM,
            GarminRacePredictionLandingStore::STREAM,
            GarminPersonalRecordLandingStore::STREAM,
            SpreadsheetFileLandingStore::STREAM,
            BtwbExportLandingStore::STREAM,
            MyFitnessPalExportLandingStore::STREAM,
            WahooFileLandingStore::STREAM,
        ];

        for known in &KNOWN {
            assert!(
                wired.contains(&known.name().as_str()),
                "{} is in the catalogue but no adapter declares it",
                known.name()
            );
        }

        // **Streams that land behind another entry rather than under their own
        // name.** Peloton's graphs are collected by the same command that
        // collects its rides, and Garmin's exercise sets and files by the one
        // that collects its activities, because neither derives anything without the
        // other — so these are wired, land, resume and lock, and cannot be
        // asked for. Anything else wired but uncollectable is a mistake.
        let landed_behind_another = [
            PelotonRideSampleLandingStore::STREAM,
            GarminExerciseSetLandingStore::STREAM,
            GarminActivityFileLandingStore::STREAM,
            GarminStressLandingStore::STREAM,
            GarminBodyBatteryLandingStore::STREAM,
            GarminBodyBatteryEventLandingStore::STREAM,
            GarminRespirationLandingStore::STREAM,
            GarminSpo2LandingStore::STREAM,
            GarminIntensityMinutesLandingStore::STREAM,
            GarminFloorsLandingStore::STREAM,
            GarminStepsLandingStore::STREAM,
            GarminDetectedMoveLandingStore::STREAM,
            GarminVo2MaxLandingStore::STREAM,
            GarminHealthSnapshotLandingStore::STREAM,
            GarminFitnessAgeLandingStore::STREAM,
            GarminRacePredictionLandingStore::STREAM,
            GarminPersonalRecordLandingStore::STREAM,
        ];
        assert_eq!(
            wired.len(),
            KNOWN.len() + landed_behind_another.len(),
            "an adapter is wired but uncollectable"
        );
        for hidden in landed_behind_another {
            assert!(
                lookup(hidden).is_none(),
                "{hidden} lands behind another entry and must not be nameable"
            );
        }
    }

    /// A store, and Garmin signed in over it with a login that reaches
    /// nothing: building walks does no I/O.
    fn with_garmin<T>(test: impl AsyncFnOnce(&super::Garmin<'_>, &super::Store) -> T) -> T {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        let directory = tempfile::tempdir().expect("a temporary directory");
        let database = directory.path().join("store.db");
        runtime.block_on(async {
            let store = super::Store::open(&database).await.expect("a store");
            let garmin = super::Garmin::signed_in(
                crate::config::SourceAccess::EmailPassword {
                    base_url: "http://127.0.0.1:9".to_owned(),
                    auth_base_url: "http://127.0.0.1:9".to_owned(),
                    email: "rider@example.com".to_owned(),
                    password: "not-a-real-password".to_owned(),
                    origin: crate::config::Origin::Stored,
                },
                GarminActivityLandingStore::STREAM,
                &store,
            )
            .expect("a login");
            test(&garmin, &store).await
        })
    }

    fn streams(walks: &[application::next::Walk<super::Erased>]) -> Vec<String> {
        walks.iter().map(|walk| walk.stream.to_string()).collect()
    }

    /// Every stream a day walk keeps.
    const DAYS: [&str; 12] = [
        GarminDailyHeartRateLandingStore::STREAM,
        GarminSleepLandingStore::STREAM,
        GarminStressLandingStore::STREAM,
        GarminBodyBatteryLandingStore::STREAM,
        GarminBodyBatteryEventLandingStore::STREAM,
        GarminRespirationLandingStore::STREAM,
        GarminSpo2LandingStore::STREAM,
        GarminIntensityMinutesLandingStore::STREAM,
        GarminFloorsLandingStore::STREAM,
        GarminDailySummaryLandingStore::STREAM,
        GarminStepsLandingStore::STREAM,
        GarminDetectedMoveLandingStore::STREAM,
    ];

    /// The figures Garmin keeps of the record.
    const SUMMARIES: [&str; 5] = [
        GarminVo2MaxLandingStore::STREAM,
        GarminHealthSnapshotLandingStore::STREAM,
        GarminFitnessAgeLandingStore::STREAM,
        GarminRacePredictionLandingStore::STREAM,
        GarminPersonalRecordLandingStore::STREAM,
    ];

    /// **The list first, then each activity's sets and file**: the walks
    /// `next` runs every run (#432).
    const RECORDINGS: [&str; 3] = [
        GarminActivityLandingStore::STREAM,
        GarminExerciseSetLandingStore::STREAM,
        GarminActivityFileLandingStore::STREAM,
    ];

    /// **`extract garmin.activities` walks every Garmin stream behind the
    /// entry, the list first**, as it did before `next` collected any of them.
    #[test]
    fn extract_walks_every_stream_behind_the_entry_the_list_first() {
        let walked =
            with_garmin(async |garmin, _| streams(&garmin.activities().expect("the walks build")));
        let expected: Vec<&str> = RECORDINGS
            .iter()
            .chain(DAYS.iter())
            .chain(SUMMARIES.iter())
            .copied()
            .collect();
        assert_eq!(walked, expected);
    }

    /// **`next` walks the recordings every run, and every day walk, summary
    /// and night once yesterday is due** (#432), all on one authenticator.
    #[test]
    fn next_walks_the_recordings_apart_from_the_days() {
        let (recordings, days) = with_garmin(async |garmin, _| {
            let mut days = garmin.days().expect("the days build");
            days.extend(garmin.summaries().expect("the summaries build"));
            days.push(garmin.nights().expect("the nights build"));
            (
                streams(&garmin.recordings().expect("the recordings build")),
                streams(&days),
            )
        });
        assert_eq!(recordings, RECORDINGS);
        let expected: Vec<&str> = DAYS
            .iter()
            .chain(SUMMARIES.iter())
            .chain(std::iter::once(&GarminHrvLandingStore::STREAM))
            .copied()
            .collect();
        assert_eq!(days, expected);
    }

    /// **Each walk `next` is handed expects what its stream does** (#810):
    /// the list while a gym session could have been performed, its sets and
    /// files only once the list has landed something.
    #[test]
    fn next_is_told_what_each_garmin_walk_expects() {
        use application::next::{Expects, Walks as _};
        use domain::landing::LandingStream;

        let told = with_garmin(async |_, store| {
            let access = crate::config::SourceAccess::EmailPassword {
                base_url: "http://127.0.0.1:9".to_owned(),
                auth_base_url: "http://127.0.0.1:9".to_owned(),
                email: "rider@example.com".to_owned(),
                password: "not-a-real-password".to_owned(),
                origin: crate::config::Origin::Stored,
            };
            let (recorded, daily) = super::garmin_records(Ok(access), store).expect("the records");
            let recorded = recorded.walks.expect("access");
            let daily = daily.walks.expect("access");
            let mut told = Vec::new();
            for at in 0..recorded.count() {
                let stream = recorded.stream(at).expect("a stream").clone();
                told.push((stream, recorded.expects(at)));
            }
            for at in 0..daily.count() {
                let stream = daily.stream(at).expect("a stream").clone();
                told.push((stream, daily.expects(at)));
            }
            told
        });
        for (stream, expects) in &told {
            assert_eq!(expects, &super::expects(stream), "{stream}");
        }
        let activities =
            LandingStream::try_from(GarminActivityLandingStore::STREAM).expect("a stream");
        let after: Vec<String> = told
            .iter()
            .filter(|(_, expects)| expects == &Expects::After(activities.clone()))
            .map(|(stream, _)| stream.to_string())
            .collect();
        assert_eq!(
            after,
            [
                GarminExerciseSetLandingStore::STREAM,
                GarminActivityFileLandingStore::STREAM
            ]
        );
    }

    /// **The days are whole through the day before the least of their walks'
    /// resumption points** (#432): one walk behind holds them all back, and a
    /// walk that has never run leaves none whole.
    #[test]
    fn the_days_are_whole_only_as_far_as_every_walk_has_reached() {
        use application::{NewestObservation as _, ResumptionPointStore as _};
        use domain::landing::{EventTime, FetchedAt, LandingStream, Watermark};

        let newest = |reached: &[(&str, &str)]| {
            with_garmin(async |_, store| {
                let resumption = store.adapter(super::SqliteResumptionPointStore::new);
                for (stream, at) in reached {
                    let stream = LandingStream::try_from(*stream).expect("a stream");
                    let at = at.parse::<jiff::Timestamp>().expect("a time");
                    resumption
                        .advance(
                            &stream,
                            Watermark::from(EventTime::from(at)),
                            FetchedAt::from(at),
                        )
                        .await
                        .expect("a resumption point");
                }
                super::WholeDays {
                    resumption,
                    streams: DAYS
                        .iter()
                        .map(|stream| LandingStream::try_from(*stream).expect("a stream"))
                        .collect(),
                }
                .newest_day()
                .await
                .expect("a read")
            })
        };
        let synced = |at: &'static str| DAYS.map(|stream| (stream, at));

        assert_eq!(
            newest(&synced("2026-10-22T08:16:00Z")),
            Some(jiff::civil::date(2026, 10, 21)),
            "synced this morning: yesterday is whole"
        );

        let mut one_behind = synced("2026-10-22T08:16:00Z");
        one_behind[3].1 = "2026-10-21T22:40:00Z";
        assert_eq!(
            newest(&one_behind),
            Some(jiff::civil::date(2026, 10, 20)),
            "a walk last synced before midnight holds the days back"
        );

        assert_eq!(
            newest(&synced("2026-10-22T08:16:00Z")[1..]),
            None,
            "a walk that has never run leaves no day whole"
        );
    }

    /// `next` derives every stream but the one that only lands, so a stream
    /// added without a derivation is a decision here rather than a failed run.
    #[test]
    fn only_the_wahoo_files_land_without_deriving() {
        let landed_only: Vec<String> = KNOWN
            .iter()
            .filter(|known| !super::derives(known))
            .map(crate::catalogue::KnownStream::name)
            .collect();
        assert_eq!(landed_only, vec![WahooFileLandingStore::STREAM.to_owned()]);
    }

    /// A walk that cannot run: enough to see what is reported, and when.
    struct Refused;

    impl application::WorkoutExtractor for Refused {
        async fn extract(&self) -> Result<application::RunSummary, application::ExtractionError> {
            Err(application::ExtractionError::AlreadyRunning)
        }
    }

    /// Writes down what it was told, in order.
    #[derive(Default)]
    struct Recorded(std::sync::Mutex<Vec<String>>);

    impl super::WalkReporter for Recorded {
        fn started(&self, stream: &domain::landing::LandingStream) {
            if let Ok(mut told) = self.0.lock() {
                told.push(format!("started {stream}"));
            }
        }

        fn finished(&self, walk: &super::Walk) {
            if let Ok(mut told) = self.0.lock() {
                let how = if walk.result.is_ok() { "ok" } else { "refused" };
                told.push(format!("finished {} {how}", walk.stream));
            }
        }
    }

    /// **Each walk is told as it starts and as it ends, before the next begins**
    /// (#437), so a frontend can say which walk is under way and report each
    /// as soon as it is done rather than all of them at the end.
    #[test]
    fn each_walk_is_reported_as_it_starts_and_as_it_ends() {
        let stream = |name: &str| {
            domain::landing::LandingStream::try_from(name).expect("a well-formed stream name")
        };
        let recorded = Recorded::default();
        let both = async {
            super::walk(stream("garmin.activities"), Refused, &recorded).await;
            super::walk(stream("garmin.exercise_sets"), Refused, &recorded).await;
        };
        // Nothing here waits on anything, so one poll finishes it and no
        // runtime is needed.
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(
            std::future::Future::poll(std::pin::pin!(both), &mut context).is_ready(),
            "two walks that cannot run finish at once"
        );

        let told = recorded.0.lock().expect("the record is readable").clone();
        assert_eq!(
            told,
            vec![
                "started garmin.activities",
                "finished garmin.activities refused",
                "started garmin.exercise_sets",
                "finished garmin.exercise_sets refused",
            ]
        );
    }

    /// **`next` walks the ECGs and their signals behind the weigh-ins** (#761),
    /// the same walks as `extract withings.measurements` in the same order.
    /// Until then it walked the measurements alone, and the store held no ECG
    /// the scale had taken.
    #[test]
    fn next_walks_every_withings_stream_extract_does() {
        use application::next::Walks as _;

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        let directory = tempfile::tempdir().expect("a temporary directory");
        let database = directory.path().join("store.db");
        let token = directory.path().join("withings.token");
        let walked = runtime.block_on(async {
            let store = super::Store::open(&database).await.expect("a store");
            let access = crate::config::SourceAccess::OAuthClient {
                base_url: "http://127.0.0.1:9".to_owned(),
                auth_base_url: "http://127.0.0.1:9".to_owned(),
                client: crate::config::OAuthClient {
                    client_id: "client".to_owned(),
                    client_secret: "not-a-real-secret".to_owned(),
                    redirect_uri: "http://127.0.0.1:9/callback".to_owned(),
                },
                token,
                origin: crate::config::Origin::Stored,
            };
            let records = super::withings_records(Ok(access), &store).expect("the walks build");
            let walks = records.walks.expect("access to Withings");
            (0..walks.count())
                .map(|at| walks.stream(at).expect("a stream").to_string())
                .collect::<Vec<_>>()
        });
        assert_eq!(
            walked,
            [
                WithingsMeasurementLandingStore::STREAM,
                super::WithingsEcgLandingStore::STREAM,
                super::WithingsEcgSignalLandingStore::STREAM,
            ]
        );
    }
}
