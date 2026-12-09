//! The SQLite store: raw landing, run history, and resumption points.
//!
//! SQLite because this is a single-operator system whose whole history is a
//! few thousand records — a server-based store buys nothing and costs an
//! operational dependency. It also keeps the primary test suite hermetic:
//! integration tests at the port boundaries run against a temporary file
//! inside the nix sandbox, with no service to start and no network.

pub mod authoring;
pub mod btwb_export_landing;
pub mod btwb_normalised;
pub mod calendar;
pub mod canonical_changes;
pub mod canonical_cycling;
pub mod canonical_gym;
pub mod canonical_gym_edits;
pub mod canonical_weigh_in;
pub mod composition;
pub mod cycling_delivery;
pub mod cycling_mesocycle;
pub mod delivery;
pub mod derivation_ledger;
pub mod devices;
pub mod drawings;
pub mod drinking;
pub mod equipment;
pub mod garmin_activity_file_landing;
pub mod garmin_activity_landing;
pub mod garmin_daily_heart_rate_landing;
pub mod garmin_exercise_set_landing;
pub mod garmin_gym;
pub mod garmin_landing;
pub mod garmin_metric_landing;
pub mod garmin_normalised;
pub mod gym_mesocycle;
pub mod hevy_exercise;
pub mod history;
pub mod landing;
mod manual_session;
mod marks;
pub mod myfitnesspal_export_landing;
pub mod myfitnesspal_normalised;
pub mod normalisation_run_log;
pub mod normalised;
pub mod normalised_gym;
pub mod padel_session;
pub mod parameters;
pub mod peloton_account_landing;
pub mod peloton_class;
pub mod peloton_detail_landing;
pub mod peloton_landing;
pub mod peloton_normalised;
pub mod peloton_samples_landing;
pub mod plan;
pub mod pool;
pub mod prescription;
pub mod pulse_wave_velocity;
pub mod refusals;
pub mod resting_heart_rate;
pub mod resumption;
pub mod run_log;
pub mod schedule;
pub mod settings;
pub mod sleep;
pub mod spreadsheet_file_landing;
pub mod spreadsheet_normalised;
pub mod stress;
pub mod training_done;
pub mod wahoo_file_landing;
pub mod weigh_in;
pub mod withings_landing;
pub mod withings_normalised;

use application::{Node, Reads, StoreError};
use domain::{
    landing::{EventProvenance, PayloadDigest, Provenance, RunId},
    normalised::NormalisationRunId,
};

pub use authoring::{Authoring, Reading, SqliteRevisions, Writing};
pub use btwb_export_landing::BtwbExportLandingStore;
pub use btwb_normalised::{BtwbExportAccountReader, SqliteBtwbStore};
pub use calendar::SqliteCalendarStore;
pub use canonical_cycling::{
    SqliteCanonicalCyclingSessionStore, SqliteNormalisedCyclingSessionReader,
};
pub use canonical_gym::{CanonicalGymReading, SqliteCanonicalGymSessionStore};
pub use canonical_gym_edits::HeldExercise;
pub use canonical_weigh_in::{SqliteCanonicalWeighInStore, SqliteNormalisedWeighInReader};
pub use composition::SqliteCompositionHistory;
pub use cycling_delivery::SqliteCyclingDeliveryStore;
pub use cycling_mesocycle::SqliteCyclingMesocycleStore;
pub use delivery::SqlitePrescriptionDeliveryStore;
pub use derivation_ledger::SqliteDerivationLedger;
pub use devices::{GarminRecordedDevices, GarminWear, SqliteGarminActivityStore};
pub use drawings::{KeptDrawing, SqliteKeptDrawings};
pub use drinking::SqliteDrinkingStore;
pub use equipment::SqliteEquipmentStore;
pub use garmin_activity_file_landing::GarminActivityFileLandingStore;
pub use garmin_activity_landing::GarminActivityLandingStore;
pub use garmin_daily_heart_rate_landing::GarminDailyHeartRateLandingStore;
pub use garmin_exercise_set_landing::GarminExerciseSetLandingStore;
pub use garmin_gym::{GarminGymAccountReader, GarminGymRawExtent, SqliteMeasuredGymSessionStore};
pub use garmin_landing::GarminHrvLandingStore;
pub use garmin_metric_landing::{
    GarminBodyBatteryEventLandingStore, GarminBodyBatteryLandingStore,
    GarminDailySummaryLandingStore, GarminDetectedMoveLandingStore, GarminFitnessAgeLandingStore,
    GarminFloorsLandingStore, GarminHealthSnapshotLandingStore, GarminIntensityMinutesLandingStore,
    GarminPersonalRecordLandingStore, GarminRacePredictionLandingStore,
    GarminRespirationLandingStore, GarminSleepLandingStore, GarminSpo2LandingStore,
    GarminStepsLandingStore, GarminStressLandingStore, GarminVo2MaxLandingStore,
};
pub use garmin_normalised::{GarminHrvAccountReader, SqliteOvernightHrvStore};
pub use gym_mesocycle::SqliteGymMesocycleStore;
pub use hevy_exercise::SqliteHevyExerciseStore;
pub use history::{SqliteExerciseHistory, SqlitePerformances};
pub use landing::HevyWorkoutLandingStore;
pub use myfitnesspal_export_landing::MyFitnessPalExportLandingStore;
pub use myfitnesspal_normalised::{MyFitnessPalExportAccountReader, SqliteMyFitnessPalStore};
pub use normalisation_run_log::SqliteNormalisationRunLog;
pub use normalised::{HevySessionAccountReader, SqliteGymSessionStore};
pub use normalised_gym::SqliteNormalisedGymSessionReader;
pub use padel_session::SqlitePadelSessions;
pub use parameters::SqliteGenerationParameterStore;
pub use peloton_account_landing::PelotonAccountLandingStore;
pub use peloton_class::{Held, SqlitePelotonClassStore};
pub use peloton_detail_landing::PelotonRideDetailLandingStore;
pub use peloton_landing::PelotonRideLandingStore;
pub use peloton_normalised::{
    PelotonRawExtent, PelotonSessionAccountReader, SqliteCyclingSessionStore, SqliteFtpHistory,
};
pub use peloton_samples_landing::PelotonRideSampleLandingStore;
pub use plan::SqlitePlanStore;
pub use pool::{Commits, connect, connect_counting, moving};
pub use prescription::SqlitePrescribedWorkoutStore;
pub use pulse_wave_velocity::SqlitePulseWaveVelocityHistory;
pub use refusals::SqliteRefusalStore;
pub use resting_heart_rate::{
    GarminDailyHeartRateAccountReader, SqliteDailyHeartRateStore, SqliteOvernightHrvHistory,
    SqliteRestingHeartRateHistory, SqliteRestingHeartRateStore,
};
pub use resumption::SqliteResumptionPointStore;
pub use run_log::SqliteExtractionRunLog;
pub use schedule::SqliteDiaryStore;
pub use settings::SqliteOperatorSettingsStore;
pub use sleep::{GarminSleepAccountReader, SqliteSleepHistory, SqliteSleepStore};
pub use spreadsheet_file_landing::SpreadsheetFileLandingStore;
pub use spreadsheet_normalised::SqliteSpreadsheetStore;
pub use stress::{GarminDailySummaryAccountReader, SqliteStressHistory, SqliteStressStore};
pub use training_done::SqliteTrainingDone;
pub use wahoo_file_landing::WahooFileLandingStore;
pub use weigh_in::SpreadsheetFileAccountReader;
pub use withings_landing::{
    WithingsEcgLandingStore, WithingsEcgSignalLandingStore, WithingsMeasurementLandingStore,
};
pub use withings_normalised::{SqliteWeighInStore, WithingsWeighInAccountReader};

/// A transaction that will write, holding the store's write lock from its
/// first statement (#608).
///
/// **Not `pool.begin()`.** That opens deferred: the transaction reads, and asks
/// for the lock only at its first write. A run fetches its sources side by
/// side, so another source often holds the lock by then, and SQLite refuses the
/// upgrade outright rather than waiting out the busy timeout. `BEGIN IMMEDIATE`
/// asks at the start, where it does wait.
///
/// # Errors
///
/// [`sqlx::Error`] if no connection is free or the lock is not given up within
/// the busy timeout.
pub(crate) async fn writing(
    pool: &sqlx::SqlitePool,
) -> Result<sqlx::Transaction<'static, sqlx::Sqlite>, sqlx::Error> {
    pool.begin_with("BEGIN IMMEDIATE").await
}

/// A transaction that only reads: every query in it sees the store as it stood
/// at the first, and it takes no lock (#467).
///
/// # Errors
///
/// [`sqlx::Error`] if no connection is free.
#[expect(
    clippy::disallowed_methods,
    reason = "the one place a read snapshot is opened"
)]
pub(crate) async fn reading(
    pool: &sqlx::SqlitePool,
) -> Result<sqlx::Transaction<'static, sqlx::Sqlite>, sqlx::Error> {
    pool.begin().await
}

/// Translate a store failure into the application's view of one.
///
/// This is the boundary: no `sqlx::Error` and no SQLite result code exists
/// above this function.
pub(crate) fn store_error(error: &sqlx::Error) -> StoreError {
    match error {
        // A row that will not decode is not a transient fault — something is in
        // the file that this program did not put there, or could not have.
        sqlx::Error::ColumnDecode { .. }
        | sqlx::Error::Decode(_)
        | sqlx::Error::TypeNotFound { .. } => StoreError::Corrupt {
            detail: error.to_string(),
        },
        _ => StoreError::Unavailable {
            detail: error.to_string(),
        },
    }
}

/// The feed's account of a record, where only a feed could have served it.
///
/// Every table but one holds what an HTTP feed served, and records reach them
/// only through that feed's adapter. A record read from a folder arriving at
/// one of them is something this program could not have put there.
pub(crate) fn served_by_a_feed(provenance: &Provenance) -> Result<&EventProvenance, StoreError> {
    provenance.as_event().ok_or_else(|| StoreError::Corrupt {
        detail: format!("{provenance} was read from a folder, where a feed was expected"),
    })
}

/// SQLite counts rows in `i64` and a run id does not go negative, so the two
/// representations meet here and nowhere else.
/// Row ids as the JSON array a statement reads them from with `json_each`, so a
/// list of any length is one bound parameter (#571).
fn ids_json(ids: impl IntoIterator<Item = i64>) -> String {
    let ids: Vec<String> = ids.into_iter().map(|id| id.to_string()).collect();
    format!("[{}]", ids.join(","))
}

fn run_id_for_storage(run: RunId) -> Result<i64, StoreError> {
    i64::try_from(run.as_u64()).map_err(|_| StoreError::Corrupt {
        detail: format!("run id {run} is larger than the store can hold"),
    })
}

/// A negative id is not a run this program started.
fn run_id_from_row(id: i64) -> Result<RunId, StoreError> {
    RunId::try_from(id).map_err(|error| StoreError::Corrupt {
        detail: error.to_string(),
    })
}

/// The same narrowing for a derivation's run id.
fn normalisation_run_for_storage(run: NormalisationRunId) -> Result<i64, StoreError> {
    i64::try_from(run.as_u64()).map_err(|_| StoreError::Corrupt {
        detail: format!("run id {run} is larger than the store can hold"),
    })
}

/// Something in the file that this program did not put there, or could not
/// have. Written once here because every reader needs it and none of them needs
/// to phrase it differently.
/// A stored UTC instant as the wall clock read in the zone it was recorded
/// against.
///
/// The zone is on the row, so this resolves through it rather than assuming the
/// stored instant's UTC date is the day trained (§ II.3). An evening session in
/// British Summer Time is the case that breaks the naive reading.
pub(crate) fn moment_of(
    started_at_utc: &str,
    zone: &str,
) -> Result<jiff::civil::DateTime, StoreError> {
    let instant: jiff::Timestamp = started_at_utc.parse().map_err(|_| StoreError::Corrupt {
        detail: format!("{started_at_utc:?} is not an instant"),
    })?;
    let tz = jiff::tz::TimeZone::get(zone).map_err(|_| StoreError::Corrupt {
        detail: format!("{zone:?} is not a zone this build knows"),
    })?;
    Ok(instant.to_zoned_datetime(tz).datetime())
}

fn corrupt(error: &dyn std::fmt::Display) -> StoreError {
    StoreError::Corrupt {
        detail: error.to_string(),
    }
}

/// A count on its way into the store.
///
/// SQLite holds signed 64-bit integers and a count does not go negative, so the
/// two representations meet here. It returns an error rather than saturating:
/// a count that will not fit is a bug worth hearing about, and a silent
/// `i64::MAX` would be a wrong number recorded as if it were right.
fn count_for_storage(count: usize) -> Result<i64, StoreError> {
    i64::try_from(count).map_err(|_| StoreError::Corrupt {
        detail: format!("a count of {count} is larger than the store can hold"),
    })
}

/// A count read back out of the store. Negative means the file holds something
/// this program did not write.
/// A stored digest is 32 bytes. Anything else means the file holds something
/// this program did not write.
///
/// Shared by every landing table: the rule is the digest's, not one table's.
fn digest_from_row(bytes: &[u8]) -> Result<PayloadDigest, StoreError> {
    PayloadDigest::try_from(bytes).map_err(|error| StoreError::Corrupt {
        detail: error.to_string(),
    })
}

fn count_from_storage(value: Option<i64>) -> Result<usize, StoreError> {
    let value = value.unwrap_or_default();
    usize::try_from(value).map_err(|_| StoreError::Corrupt {
        detail: format!("a stored count of {value} is not a count"),
    })
}

/// What a port reading these streams' landing tables reads (#809).
///
/// **Named beside the SQL that reads them**, which is what a port's
/// declaration is: each stream's constant is the one its own landing store is
/// opened with, so it is a stream.
pub(crate) fn landed(streams: &[&str]) -> Reads {
    streams
        .iter()
        .filter_map(|stream| domain::landing::LandingStream::try_from(*stream).ok())
        .map(Node::Landing)
        .collect()
}

/// What a port reading these normalised tables reads (#809): whatever writes
/// them, which the graph knows and the reader does not.
pub(crate) fn tables(tables: &[application::Table]) -> Reads {
    tables.iter().copied().map(Node::Table).collect()
}

/// The tables a writer writes (#809).
pub(crate) fn writes(
    tables: &[application::Table],
) -> std::collections::BTreeSet<application::Table> {
    tables.iter().copied().collect()
}

/// The tables of the normalised layer, each named as its SQL names it and by
/// the table its family hangs off (#809). A writer of `gym_workout` or
/// `performed_set` writes [`table::GYM_SESSION`].
pub(crate) mod table {
    use application::Table;

    /// A gym session, its workouts, items, exercises and sets, and what a
    /// watch measured of it.
    pub const GYM_SESSION: Table = Table::named("gym_session");
    /// A ride, and the Bike+'s record of it.
    pub const CYCLING_SESSION: Table = Table::named("cycling_session");
    pub const FTP: Table = Table::named("ftp");
    /// A weigh-in, and which account's it is.
    pub const WEIGH_IN: Table = Table::named("weigh_in");
    pub const BODY_COMPOSITION: Table = Table::named("body_composition");
    /// The Body Scan's readings beyond the weigh-in.
    pub const BODY_SCAN: Table = Table::named("body_scan_weigh_in");
    pub const OVERNIGHT_HRV: Table = Table::named("overnight_hrv");
    pub const RESTING_HEART_RATE: Table = Table::named("resting_heart_rate");
    pub const WEAR_DAY: Table = Table::named("wear_day");
    pub const SLEEP: Table = Table::named("sleep");
    pub const STRESS: Table = Table::named("stress");
    pub const PADEL_SESSION: Table = Table::named("padel_session");
    pub const DEVICE_SIGHTING: Table = Table::named("device_sighting");
}

/// An exercise as the two columns that hold it: our key, or the source's
/// identifier beside the source's name (#1008).
///
/// **The name is what says which.** A row with no `source_name` holds one of
/// ours; a row with one holds the source's identifier, which is never parsed
/// as a key of ours.
pub(crate) fn named_columns<E: std::fmt::Display>(
    exercise: &domain::gym::Named<E>,
) -> (String, Option<String>) {
    match exercise {
        domain::gym::Named::Ours(exercise) => (exercise.to_string(), None),
        domain::gym::Named::Source(exercise) => (
            exercise.id.as_str().to_owned(),
            Some(exercise.name.as_str().to_owned()),
        ),
    }
}

/// The exercise two columns hold, as [`named_columns`] wrote it.
pub(crate) fn named_of<E>(
    exercise: String,
    source_name: Option<String>,
) -> Result<domain::gym::Named<E>, StoreError>
where
    E: TryFrom<String>,
    E::Error: std::fmt::Display,
{
    match source_name {
        None => E::try_from(exercise)
            .map(domain::gym::Named::Ours)
            .map_err(|error| corrupt(&error)),
        Some(name) => Ok(domain::gym::Named::Source(domain::gym::SourceExercise {
            id: domain::gym::SourceExerciseId::try_from(exercise)
                .map_err(|error| corrupt(&error))?,
            name: domain::gym::SourceExerciseName::try_from(name)
                .map_err(|error| corrupt(&error))?,
        })),
    }
}
