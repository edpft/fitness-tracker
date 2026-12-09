//! Driven (outbound) adapters: the implementations of the ports that
//! `application` declared.
//!
//! This is where a technology choice is allowed to show — sqlx, reqwest, a
//! filesystem. Swap this crate out and the domain and use cases do not move.
//! Nothing here leaks upward: every vendor error is translated at the boundary
//! into the application's own view of failure.

pub mod btwb;
pub mod calendar;
pub mod credentials;
pub mod folder;
pub mod garmin;
pub mod hevy;
mod http;
pub mod lock;
pub mod myfitnesspal;
pub mod peloton;
pub mod private_file;
mod revision;
pub mod scribe;
pub mod spreadsheets;
pub mod store;
pub mod token;
pub mod withings;

pub use btwb::{BtwbTranslator, Exports};
pub use calendar::{BankHolidays, GOV_UK_BANK_HOLIDAYS, SchoolCalendar};
pub use credentials::{Credential, CredentialError, Credentials};
pub use folder::FolderFiles;
pub use garmin::{
    GarminActivityTranslator, GarminAuth, GarminCredentials, GarminDailyHeartRateTranslator,
    GarminGymTranslator, GarminHrv, GarminHrvTranslator, GarminRestingHeartRateTranslator,
    GarminSleepTranslator, GarminStressTranslator,
};
pub use hevy::{
    HevyExercise, HevyExercises, HevyRoutinePreview, HevyRoutines, HevySessionTranslator,
    HevyWorkoutEvents, PageCount, PageNumber, RetryPolicy,
};
pub use lock::FileRunLock;
pub use myfitnesspal::{MyFitnessPalExports, MyFitnessPalWeighInTranslator};
pub use peloton::{MappedSession, PelotonClass, PelotonWorkoutSamples, PelotonWorkouts};
pub use spreadsheets::{
    SpreadsheetEntity, SpreadsheetSessionTranslator, SpreadsheetTranslator,
    SpreadsheetWeighInTranslator, Workbook,
};
pub use store::{
    Authoring, CanonicalGymReading, Held, HeldExercise, Reading, SqliteRevisions, Writing,
};
pub use store::{
    BtwbExportAccountReader, BtwbExportLandingStore, Commits, GarminActivityFileLandingStore,
    GarminActivityLandingStore, GarminDailyHeartRateAccountReader,
    GarminDailyHeartRateLandingStore, GarminExerciseSetLandingStore, GarminGymAccountReader,
    GarminGymRawExtent, GarminHrvAccountReader, GarminHrvLandingStore, GarminRecordedDevices,
    GarminSleepAccountReader, GarminWear, HevySessionAccountReader, HevyWorkoutLandingStore,
    KeptDrawing, MyFitnessPalExportAccountReader, MyFitnessPalExportLandingStore,
    PelotonAccountLandingStore, PelotonRawExtent, PelotonRideDetailLandingStore,
    PelotonRideLandingStore, PelotonRideSampleLandingStore, PelotonSessionAccountReader,
    SpreadsheetFileAccountReader, SpreadsheetFileLandingStore, SqliteBtwbStore,
    SqliteCalendarStore, SqliteCanonicalCyclingSessionStore, SqliteCanonicalGymSessionStore,
    SqliteCanonicalWeighInStore, SqliteCompositionHistory, SqliteCyclingDeliveryStore,
    SqliteCyclingMesocycleStore, SqliteCyclingSessionStore, SqliteDailyHeartRateStore,
    SqliteDerivationLedger, SqliteDiaryStore, SqliteDrinkingStore, SqliteEquipmentStore,
    SqliteExerciseHistory, SqliteExtractionRunLog, SqliteFtpHistory, SqliteGarminActivityStore,
    SqliteGenerationParameterStore, SqliteGymMesocycleStore, SqliteGymSessionStore,
    SqliteHevyExerciseStore, SqliteKeptDrawings, SqliteMeasuredGymSessionStore,
    SqliteMyFitnessPalStore, SqliteNormalisationRunLog, SqliteNormalisedCyclingSessionReader,
    SqliteNormalisedGymSessionReader, SqliteNormalisedWeighInReader, SqliteOperatorSettingsStore,
    SqliteOvernightHrvHistory, SqliteOvernightHrvStore, SqlitePelotonClassStore,
    SqlitePerformances, SqlitePlanStore, SqlitePrescribedWorkoutStore,
    SqlitePrescriptionDeliveryStore, SqlitePulseWaveVelocityHistory, SqliteRefusalStore,
    SqliteRestingHeartRateHistory, SqliteRestingHeartRateStore, SqliteResumptionPointStore,
    SqliteSleepHistory, SqliteSleepStore, SqliteSpreadsheetStore, SqliteWeighInStore,
    WahooFileLandingStore, WithingsMeasurementLandingStore, WithingsWeighInAccountReader, connect,
    connect_counting, moving,
};
pub use store::{
    GarminBodyBatteryEventLandingStore, GarminBodyBatteryLandingStore,
    GarminDailySummaryLandingStore, GarminDetectedMoveLandingStore, GarminFitnessAgeLandingStore,
    GarminFloorsLandingStore, GarminHealthSnapshotLandingStore, GarminIntensityMinutesLandingStore,
    GarminPersonalRecordLandingStore, GarminRacePredictionLandingStore,
    GarminRespirationLandingStore, GarminSleepLandingStore, GarminSpo2LandingStore,
    GarminStepsLandingStore, GarminStressLandingStore, GarminVo2MaxLandingStore,
};
pub use store::{
    GarminDailySummaryAccountReader, SqlitePadelSessions, SqliteStressHistory, SqliteStressStore,
    SqliteTrainingDone,
};
pub use store::{WithingsEcgLandingStore, WithingsEcgSignalLandingStore};
pub use token::{CredentialDigest, Token, TokenFile};
pub use withings::{
    WithingsAuth, WithingsClient, WithingsEcgSignals, WithingsEcgs, WithingsMeasurements,
    WithingsWeighInTranslator,
};

/// The pool every store is built on, so a composition root can open one and
/// hand it to several without depending on `sqlx` itself.
pub use sqlx::SqlitePool;
