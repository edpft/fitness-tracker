//! Use cases, and the ports through which they talk to the outside world.
//!
//! Depends only on `domain`. The ports are defined *here*, in terms the
//! application understands, and are implemented out in `infrastructure`,
//! `cli` and `web` — that inversion is what keeps adapters swappable, and what
//! lets a use case be tested against fakes with no I/O anywhere near it.
//!
//! Note what this file re-exports and what it does not. The ports and the
//! errors are the crate's flat surface, because every ring above implements or
//! handles them. The use cases stay behind [`extract`] and [`status`], so
//! reaching one is spelled `application::extract::Extraction` — visible in a
//! diff, and greppable by the `use-case-isolation` check, which is what stops
//! a driven adapter from quietly calling the application it is supposed to be
//! driven by.

pub mod body_weight;
pub mod calendars;
pub mod canonicalise;
pub mod collected;
pub mod commit;
pub mod compare;
pub mod composition;
pub mod cycling;
pub mod deliver;
pub mod design;
pub mod devices;
pub mod drawing;
pub mod drinking;
pub mod equipment;
pub mod error;
pub mod extract;
pub mod fills;
pub mod ftp_tests;
pub mod graph;
pub mod heart_rate;
pub mod history;
pub mod holding;
pub mod macrocycle;
pub mod microcycle;
pub mod next;
pub mod normalise;
pub mod offer;
pub mod one_rep_max;
pub mod per_device;
pub mod planning;
pub mod ports;
pub mod prescribe;
pub mod published;
pub mod pulse_wave_velocity;
pub mod ranges;
pub mod reschedule;
pub mod schedule;
pub mod sleep;
pub mod status;
pub mod substitute;
pub mod working;

/// What a port reads is part of the port (#809).
pub use drawing::DrawnFrom;
pub use error::{
    ComparisonError, DeliveryError, DesignError, DrinkingError, EquipmentError, ExtractionError,
    FillChangeError, NormalisationError, PrescriptionError, RunLockError, ScheduleError,
    SourceError, StatusError, StoreError,
};
pub use graph::{
    Authors, Calendar, Edited, Generation, Input, Interpretive, Node, NotRaw, Output, Reads, Table,
};
pub use ports::{
    AccountReader, Activities, Activity, Authored, ByReason, CalendarPublisher, CalendarStore,
    CanonicalCyclingSessionStore, CanonicalGymSessionStore, CanonicalLayer, CanonicalWeighInStore,
    ClassSource, ClassesHeld, ClassesListed, ClassesRead, Clock, CompositionHistory,
    CyclingDeliveryStore, CyclingMesocycleStore, Deliverable, Delivered, Delivery, DeliveryAttempt,
    DeliveryReference, DerivationLedger, DerivationStatus, DerivationStatusReporter, DerivedFrom,
    DestinationName, DestinationReply, DiaryAuthor, DiaryStore, DrinkingAuthor, DrinkingStore,
    EquipmentStore, EventBatch, ExerciseHistory, ExtractionRunLog, ExtractionStatusReporter,
    FetchLog, Fetched, FillChangeStore, FtpHistory, FulfilledSession, GenerationParameterStore,
    HoldingRides, HolidayCalendar, Issuance, Kept, LadderStanding, LandingStore, LastPerformance,
    Mark, MesocycleInForce, MesocycleStore, NewestObservation, NextLock, NormalisationRunLog,
    NormalisationSummary, NormalisedCyclingSessionReader, NormalisedEntityStore,
    NormalisedGymSessionReader, NormalisedLayers, NormalisedWeighInReader, Occupant,
    OvernightHrvHistory, Part, Performances, PerformedCyclingSessions, PerformedGymSessions,
    PerformedSessionLog, Placed, PlanAuthor, PlanStore, PlannedWith, PlayedPadelSession,
    PlayedPadelSessions, PrescribedWorkoutId, PrescribedWorkoutStore, Prescription,
    PrescriptionDeliverer, PrescriptionDeliveryStore, PrescriptionDestination,
    PrescriptionLifecycle, ProgressionStore, PublishedCycling, PublishedProgrammes,
    PulseWaveVelocityHistory, RawExtent, Reached, ReadUpTo, Reading, RecordedDevices, Rederivation,
    RefusalReport, RefusalReporter, RefusalStore, RenderingDigest, ReplyStatus,
    RestingHeartRateHistory, ResumptionPointResetter, ResumptionPointStore, Revision, Revisions,
    RiddenSession, RiddenSessionLog, RiddenVenues, RideDelivery, RideDestination, RidesPlaced,
    RunLock, RunSummary, Served, SessionOrdinal, SleepHistory, SourceAccount, SourceEvent,
    Standalone, StandaloneClasses, StreamStatus, StressHistory, Taken, Terms, TrainingDone,
    Translation, Translator, UnderivableReason, UnderivableSlot, Unexpressed, WearRecord,
    WeighInHistory, WorkoutEventSource, WorkoutExtractor, WorkoutNormaliser, WorkoutPrescriber,
    WorkoutStore,
};
