//! The interfaces the application declares and the outer rings implement.
//!
//! Declared here, in the application's own vocabulary, so that a change of
//! HTTP client or store engine cannot ripple inwards. No `reqwest`, `sqlx`,
//! `serde` or `jiff` type appears in a signature.
//!
//! Every asynchronous method spells out `impl Future<…> + Send` rather than
//! using `async fn`. A bare `async fn` in a trait produces a future with no
//! `Send` bound, which cannot be held across an `await` on a multi-threaded
//! runtime or inside an HTTP handler. One line per method now is cheaper than
//! re-declaring every port when the `web` ring gains a surface.

use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
};

use jiff::{
    Timestamp,
    civil::{Date, DateTime},
};

use domain::analytical::Weighed;
use domain::body::{CanonicalWeighIn, WeighInAccount, WeighInCount};
use domain::canonical::{Occurred, Reach, SessionCount};
use domain::cycling::{
    CanonicalBikePlusRide, CanonicalCyclingSession, CyclingMesocycle, CyclingMesocycleId,
    CyclingProgramme, CyclingSession, DeliveredRide, Ftp, RideVenue, Watts,
};
use domain::drinking::{Day, OwnDrink};
use domain::gym::edit::{Edit, Edits};
use domain::gym::{CanonicalGymSession, NormalisedGymSession, Performance, exercise::RepsExercise};
use domain::landing::{
    EventCount, ExtractionRun, FetchedAt, LandedRecord, LandingRecord, LandingRecordId,
    LandingStream, PayloadDigest, Provenance, RawPayload, RecordCount, RunId, RunOutcome,
    SourceRecordId, Watermark,
};
use domain::measure::{BeatsPerMinute, Duration, PositiveDuration};
use domain::normalised::{
    NormalisationOutcome, NormalisationRun, NormalisationRunId, Refusal, RefusalCount, RefusalKind,
    RefusalReason, StartedAt, StatedZones, WorkoutCount,
};
use domain::plan::{MesocycleOrdinal, Plan, PlanId, PlanName, PlanWindow};
use domain::planner::{Completed, RerunOrdinal};
use domain::planner::{Relative, SessionRole};
use domain::prescription::{
    Anchor, ByIntensity, GymMesocycle, LinearProgression, MesocycleId, PrescribedWorkout,
    PrescriptionState, Progress, SbsProgression, Scales, SlotId, WeekIndex, Workout,
};
use domain::provider::ExternalProgramme;
use domain::schedule::{Alteration, Diary, Holidays, Illness, Skip, TrainingPattern};
use domain::sequence::NonEmpty;

use crate::error::{
    DeliveryError, ExtractionError, NormalisationError, PrescriptionError, RunLockError,
    SourceError, StatusError, StoreError,
};
use crate::graph::Calendar;

// --- Driven ports -----------------------------------------------------------

/// One record as the source served it, carrying its bytes intact.
///
/// The three things a landing record needs that only the source can supply.
/// How the source was asked, and what it called the shape it answered in, is
/// in the [`Provenance`] — which the adapter builds, because the adapter is
/// the only thing that knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceEvent {
    pub source_record_id: SourceRecordId,
    pub provenance: Provenance,
    pub payload: RawPayload,
    /// What decides whether this is a new serving of the record.
    ///
    /// **Usually the payload's own digest, and the adapter says when it is
    /// not.** A source that serves parts belonging to somebody else — Peloton
    /// hands back the class a workout was ridden to, and that class counts how
    /// many strangers are riding it right now — would otherwise append a record
    /// every time one of those counters ticked. Only the adapter knows which
    /// parts those are, so only the adapter can answer this.
    ///
    /// The payload is still landed verbatim; this changes what "changed" means,
    /// not what is stored. Build it with [`SourceEvent::new`] unless the source
    /// has volatile parts.
    pub revision: PayloadDigest,
}

impl SourceEvent {
    /// An event whose whole payload is about us, so any change of bytes is a
    /// change of record.
    pub fn new(
        source_record_id: SourceRecordId,
        provenance: Provenance,
        payload: RawPayload,
    ) -> Self {
        let revision = payload.digest();
        Self {
            source_record_id,
            provenance,
            payload,
            revision,
        }
    }
}

/// One instalment of a source's answer, in the order the source served it.
///
/// A source hands back what it is willing to hand back in one go; `resume`
/// says whether there is more and, if so, carries whatever the adapter needs
/// to pick up where it stopped. `None` means that was everything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventBatch<R> {
    pub events: Vec<SourceEvent>,
    pub resume: Option<R>,
}

/// Where observations come from.
pub trait WorkoutEventSource {
    /// Whatever the adapter needs to continue a walk it has already started.
    ///
    /// Opaque here on purpose. A page number, a cursor, an offset into a file
    /// and a continuation token are all the same thing to a run — the source's
    /// own way of saying "not finished" — and pagination is a fact about how a
    /// particular source answers, not about the data. The application counts
    /// records and stops when told to stop.
    type Resume: Send;

    /// The next instalment of everything served since `since`.
    ///
    /// `since` is inclusive at the source, so a caller passes its stored
    /// watermark unmodified: the boundary event is served again and
    /// deduplicated, which costs nothing and cannot skip a sibling sharing
    /// that timestamp. It is passed on every call rather than remembered, so
    /// the adapter holds no state between them.
    ///
    /// # Errors
    ///
    /// [`SourceError`] if the source is unreachable, rejects our credential,
    /// or serves something unreadable.
    fn fetch(
        &self,
        since: Option<Watermark>,
        resume: Option<Self::Resume>,
    ) -> impl Future<Output = Result<EventBatch<Self::Resume>, SourceError>> + Send;
}

/// Raw landing for **one** stream.
///
/// Each landing table has its own instance, bound at construction, so there is
/// no stream argument to pass wrongly and a store for `hevy.workouts` cannot
/// read another stream's records.
pub trait LandingStore {
    /// Which stream this store holds.
    ///
    /// Asked rather than told, and this is the whole of how a run knows what
    /// it is extracting. Being bound to one table makes this store the only
    /// thing that can answer without being informed — so it is the single
    /// source of truth, and every other use of the stream in a run derives
    /// from it. A stream supplied alongside the ports could disagree with
    /// them; one read out of them cannot.
    fn stream(&self) -> &LandingStream;

    /// The **revision** of the most recent record for this source record, if
    /// there is one — what the next serving is compared against, which is the
    /// payload's own digest for every source that has no volatile parts.
    ///
    /// Most recent, not any: a record edited to X, then Y, then back to X is
    /// the source serving three payloads, and all three are landed.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something
    /// unreadable.
    fn latest_digest(
        &self,
        id: &SourceRecordId,
    ) -> impl Future<Output = Result<Option<PayloadDigest>, StoreError>> + Send;

    /// Append records. Never updates, never deletes.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn append(
        &self,
        run: RunId,
        records: Vec<LandingRecord>,
    ) -> impl Future<Output = Result<RecordCount, StoreError>> + Send;

    /// How many records this stream holds in total. Reported by `status`.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn count(&self) -> impl Future<Output = Result<RecordCount, StoreError>> + Send;
}

/// Where a stream resumes from.
///
/// Reconstructible state: losing it costs a re-fetch, never a fact, which is
/// why `clear` is a supported operation rather than a repair.
pub trait ResumptionPointStore {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn read(
        &self,
        stream: &LandingStream,
    ) -> impl Future<Output = Result<Option<Watermark>, StoreError>> + Send;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn advance(
        &self,
        stream: &LandingStream,
        to: Watermark,
        at: FetchedAt,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Discard the position, so the next run collects the full history.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn clear(&self, stream: &LandingStream) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// What happened on each invocation.
pub trait ExtractionRunLog {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn begin(
        &self,
        stream: &LandingStream,
        at: FetchedAt,
    ) -> impl Future<Output = Result<RunId, StoreError>> + Send;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn finish(
        &self,
        run: RunId,
        outcome: RunOutcome,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// The most recent run that succeeded, so a silently broken extraction is
    /// visible rather than merely absent.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn latest_success(
        &self,
        stream: &LandingStream,
    ) -> impl Future<Output = Result<Option<ExtractionRun>, StoreError>> + Send;
}

/// When each stream was last fetched, as the extraction run log records it
/// (#612).
pub trait FetchLog {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn fetched(
        &self,
        stream: &LandingStream,
    ) -> impl Future<Output = Result<Fetched, StoreError>> + Send;
}

/// When a stream's walk last succeeded, and last landed anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fetched {
    pub succeeded: Option<FetchedAt>,
    pub landed: Option<FetchedAt>,
}

/// Single-flight.
///
/// The guard releases on drop, and the kernel drops it if the process dies, so
/// a crashed run leaves nothing to unstick. State recorded in the store would
/// survive the crash and need a manual repair — a worse failure for a single
/// operator than a lock that simply lets go.
pub trait RunLock {
    /// `Send` because a run holds the guard across every await it makes: the
    /// lock covers the whole run, not just its opening. Requiring it here says
    /// so once, rather than at every use site.
    type Guard: Send;

    /// # Errors
    ///
    /// [`RunLockError::Held`] if another run has it. Fails immediately rather
    /// than waiting: two runs sharing a resumption point can advance it past
    /// records neither landed.
    fn try_acquire(&self, stream: &LandingStream) -> Result<Self::Guard, RunLockError>;
}

/// One thing a run of `next` collects or derives, which no two runs do at once.
///
/// **Parts rather than the run** (#559): a page collects only what its charts
/// read, so two runs over different streams go at the same time, and a run
/// whose part another has joins that run rather than doing it twice.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    /// One walk's landing stream.
    Fetching(LandingStream),
    /// One normalised layer.
    Normalising(LandingStream),
    Canonicalising(CanonicalLayer),
    /// Asking one calendar's publisher whether it has changed (#809).
    FetchingCalendar(Calendar),
    /// Refreshing the classes, committing and delivering, which only a run of
    /// the whole of `next` does.
    Delivering,
}

impl Part {
    /// The nodes this part writes (#830): delivering refreshes the classes,
    /// commits the plan and issues and records each delivery.
    pub fn writes(&self) -> std::collections::BTreeSet<crate::graph::Node> {
        use crate::graph::{Generation, Node};
        match self {
            Self::Fetching(stream) => [Node::Landing(stream.clone())].into(),
            Self::Normalising(stream) => [Node::Normalised(stream.clone())].into(),
            Self::Canonicalising(layer) => [Node::Canonical(*layer)].into(),
            Self::FetchingCalendar(calendar) => {
                [Node::Generation(Generation::Calendar(*calendar))].into()
            }
            Self::Delivering => [
                Node::Generation(Generation::Classes),
                Node::PLAN,
                Node::PRESCRIPTIONS,
            ]
            .into(),
        }
    }
}

/// Whether a run took its parts.
#[derive(Debug)]
pub enum Taken<G> {
    /// Every one of them, held until the guard drops.
    All(G),
    /// None, because other runs hold these.
    Held(std::collections::BTreeSet<Part>),
}

/// Single-flight for each part of `next`, whichever frontend starts it.
///
/// **Not [`RunLock`] again**: a run of `next` walks several streams, and each
/// walk still takes its own stream's lock. This one says which run collects a
/// part before any of it starts, so a second run waits for the first rather
/// than failing at every fetch.
pub trait NextLock {
    type Guard: Send;

    /// Take every part, or none of them. Never waits.
    ///
    /// # Errors
    ///
    /// [`RunLockError::Unavailable`] if a lock cannot be taken or refused.
    fn try_acquire(
        &self,
        parts: &std::collections::BTreeSet<Part>,
    ) -> Result<Taken<Self::Guard>, RunLockError>;

    /// Wait until no run holds any of `parts`.
    ///
    /// # Errors
    ///
    /// [`RunLockError::Unavailable`] if a lock cannot be waited on.
    fn released(
        &self,
        parts: &std::collections::BTreeSet<Part>,
    ) -> impl Future<Output = Result<(), RunLockError>> + Send;
}

/// The current instant.
///
/// A port so that a run's timings are injectable and its behaviour testable
/// without sleeping. It is emphatically *not* how the resumption point is
/// set — that comes from event times a run observed.
pub trait Clock {
    fn now(&self) -> FetchedAt;
}

// --- Driving ports ----------------------------------------------------------
//
// Named for the thing that does the work rather than the work itself: a trait
// describes what an implementer *is*, and every implementer of these is a
// noun. The act is the method.

/// What a completed run is worth reporting.
///
/// `events_seen` and `records_landed` are both present and both reported: the
/// difference between them is what distinguishes a run that found nothing new
/// from one that found nothing at all, and neither from a failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSummary {
    pub run_id: RunId,
    pub events_seen: EventCount,
    pub records_landed: RecordCount,
    pub resumption_point: Option<Watermark>,
    pub resumption_point_moved: bool,
}

/// Where a stream stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamStatus {
    pub stream: LandingStream,
    pub last_success: Option<ExtractionRun>,
    pub records_held: RecordCount,
    pub resumption_point: Option<Watermark>,
}

// None of the three takes a stream. Each is built from ports that are already
// bound to one, and asks them which — see [`LandingStore::stream`]. A stream
// passed in here would be a second answer to a question that already has one,
// and two answers can disagree: a run whose lock, run log and resumption point
// name one stream while its records are tagged with another advances a
// watermark past events it never collected.

/// Collects everything the source has served since the resumption point.
pub trait WorkoutExtractor {
    /// # Errors
    ///
    /// [`ExtractionError`] if another run holds the lock, the source will not
    /// serve us, or the store will not take what it served.
    fn extract(&self) -> impl Future<Output = Result<RunSummary, ExtractionError>> + Send;
}

/// Reports where a stream stands.
pub trait ExtractionStatusReporter {
    /// # Errors
    ///
    /// [`StatusError`] if the store is unavailable.
    fn status(&self) -> impl Future<Output = Result<StreamStatus, StatusError>> + Send;
}

/// Discards a stream's resumption point.
pub trait ResumptionPointResetter {
    /// # Errors
    ///
    /// [`StatusError`] if the store is unavailable.
    fn reset(&self) -> impl Future<Output = Result<(), StatusError>> + Send;
}

// --- Normalisation ----------------------------------------------------------
//
// The second derivation's ports. They follow the same rules as the ones above:
// each store is bound to one stream and asked which, no vendor type appears in
// a signature, and nothing takes an overlay — § 9 forbids consulting one, and
// the strongest form of that is a port that could not be handed one.

/// What one source's account of one thing became.
///
/// The three outcomes an account can have, as a sum. One that produced no
/// entity and no reason does not compile, and a retraction cannot carry
/// refusals — the two mistakes most worth making impossible, since either would
/// let an account go silently missing.
///
/// Generic over the entity because the normalised layer holds more than one and
/// the derivation is indifferent to which: it counts, retracts and writes
/// without ever looking inside. A concrete `Box<GymWorkout>` here was the one
/// place the whole pipeline knew what a normalised entity was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Translation<E> {
    /// An entity, with whatever the domain would not accept listed beside it. A
    /// refusal inside an account does not stop the rest of it translating, so
    /// both travel together.
    Entity {
        entity: Box<E>,
        refusals: Vec<Refusal>,
    },
    /// Several entities from one account, where the source filed many things
    /// in one record.
    ///
    /// A spreadsheet is one landed file, and one of the operator's holds 365
    /// weigh-ins. Each is an entity of its own (§ 3.1), so the account yields
    /// all of them. Non-empty for [`Self::Refused`]'s reason: an account that
    /// yields nothing says why.
    Entities {
        entities: NonEmpty<E>,
        refusals: Vec<Refusal>,
    },
    /// The source withdrew a record it previously served. Carries no refusals,
    /// because nothing was rejected.
    Retraction { of: SourceRecordId },
    /// Nothing translated, and here is why. Non-empty, so "no entity and no
    /// reason" is not a state that exists.
    Refused(NonEmpty<Refusal>),
}

/// How much raw there is for a derivation to read.
///
/// **Narrower than [`LandingStore`] on purpose.** Reporting how far behind the
/// normalised layer is needs one number and no ability to write, and since
/// § 3.1 a derivation may read more than one landing table — Peloton's rides
/// and their graphs are two — so the thing being counted is no longer a store.
/// A port that is exactly the question keeps `status` from being handed an
/// `append` it must not use, and lets two tables answer as one.
pub trait RawExtent {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn records(&self) -> impl Future<Output = Result<RecordCount, StoreError>> + Send;
}

/// How many landing records an account is composed from.
///
/// **So a run's numbers stay about records while its work is about sessions.**
/// § 38 wants a lost record visible, and `NormalisationSummary::reconciles`
/// checks that every record read had exactly one outcome — which stops meaning
/// anything if `records_read` silently becomes a count of sessions. One session
/// of three rides reads six records and, refused, refuses six.
pub trait SourceAccount {
    fn records(&self) -> usize;

    /// Every landing record it reads, counted or not: what makes it the account
    /// it is (#571).
    ///
    /// **Two accounts with the same records translate the same**, because
    /// translation is a function of the account and nothing else. So an
    /// account whose records are unchanged since the last derivation needs no
    /// translating again, and one whose records are not is translated whole.
    /// A record read only for what it says about this account — a sleep record
    /// naming a night's watch, the account answers either side of a ride — is
    /// in here too, for that reason.
    fn landed(&self) -> Vec<&LandedRecord>;

    /// How many of those records a later serving replaced.
    ///
    /// **§ 10, applied where composition made it matter.** Two records sharing
    /// a source identity are one source contradicting itself, and § 3.1 is
    /// explicit that they do not compose — so an account built from several
    /// records must set the earlier serving aside rather than treat it as a
    /// second part. The operator's store holds 51 such records, every one of
    /// them a workout landed twice before the revision digest learned to ignore
    /// a class's public counters; composing them would have made one ride into
    /// a session of two.
    ///
    /// They are counted rather than dropped. A record with no outcome is what
    /// § 38's reconciliation exists to catch.
    fn superseded(&self) -> usize {
        0
    }
}

impl SourceAccount for LandedRecord {
    /// One. A source that says it all in one record is the degenerate case, not
    /// a different kind of thing.
    fn records(&self) -> usize {
        1
    }

    fn landed(&self) -> Vec<&LandedRecord> {
        vec![self]
    }
}

/// How far a derivation has read raw: the last landing record of each table it
/// reads (#571).
///
/// **Opaque to the use case**, as an extraction's resume token is to it: what
/// it records and how is the reader's, because only the reader knows which
/// tables it reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadUpTo(String);

impl From<String> for ReadUpTo {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl ReadUpTo {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What a derivation interprets raw under, besides raw: the translation's
/// version, the declared zone and the corrections in force (#571, #606).
///
/// **A derivation can pick up where the last one stopped only under the same
/// terms.** A new translation reads a past record differently, a zone places
/// every session's times on a different date, and a correction rewrites a past
/// session; each reinterprets what was already derived, so a change in any of
/// them derives the whole layer again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terms(String);

impl From<String> for Terms {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl Terms {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Where the last derivation of a stream stopped, and under what terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub terms: Terms,
    pub up_to: ReadUpTo,
}

/// How much of raw a derivation reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    /// Every account: the full re-derivation.
    Whole,
    /// Every account, and what raw held up to this mark grouped the same way,
    /// so the accounts a record landed since has changed can be told apart.
    Since(ReadUpTo),
}

/// What a reader read.
#[derive(Debug)]
pub struct Reached<A> {
    /// Every account raw holds now.
    pub now: Vec<A>,
    /// The accounts raw held up to the mark, grouped by the same rule; `None`
    /// for a whole reading.
    ///
    /// **Grouped again rather than remembered**, because raw is append-only and
    /// grouping is deterministic: what raw held up to the mark, grouped now, is
    /// what the last derivation grouped. A record landed since can change an
    /// account it is not part of — a Hevy deletion leaves the workout beside it
    /// in a session of its own — and comparing the two groupings finds that
    /// without any reader having to know it can happen.
    pub previously: Option<Vec<A>>,
    /// How far raw reached when this was read.
    pub up_to: ReadUpTo,
}

/// Whether to derive the whole layer, or only what landed since the last
/// derivation (#571).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rederivation {
    /// Every account, whatever the last derivation did.
    Whole,
    /// Only the accounts a record landed since has changed, where the last
    /// derivation left a mark under the same terms; the whole layer where it
    /// did not.
    Incremental,
}

/// Raw, read-only, for one stream.
///
/// A separate trait from [`LandingStore`] rather than a widening of it. That is
/// what makes "a derivation never writes to raw" a fact about the type rather
/// than a promise about the code: this reader has no `append`, so a derivation
/// holding one could not mutate an input if it tried.
///
/// **An account, not a record**, and the constitution's word for the same
/// reason it needed one. § 3.1: a normalised entity is a *session*, and
/// composes what one source says about it — several records from one endpoint,
/// complementary responses across endpoints, or both. Peloton files a cycling
/// session as two or three workouts and serves each one's samples from a second
/// endpoint, so five landing records can be one session and none of them is an
/// entity alone.
///
/// Assembling an account is this adapter's work rather than the translator's,
/// because it is the only thing here that can reach a store. What the
/// translator gets is already whole, and cannot go back for more. Where
/// assembling it needs to know what the source's records *mean* — which of them
/// are parts of one session — that knowledge belongs to that source's adapter,
/// and this port is what it implements.
pub trait AccountReader {
    /// Everything one source says about one session. `LandedRecord` where a
    /// source says it all in one record.
    ///
    /// `Send + Sync` because a derivation holds the whole corpus while it
    /// awaits the write: these are read-only values, so the bound costs an
    /// adapter nothing.
    type Account: SourceAccount + Send + Sync;

    fn stream(&self) -> &LandingStream;

    /// Every account for this stream, oldest first, in the order the source
    /// served them.
    ///
    /// The order is defined so that a derivation is reproducible, not because
    /// the use case depends on it — retraction is absorbing and
    /// order-independent — and defining it is what lets that independence be
    /// tested by reversing the sequence.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable, holds something unreadable,
    /// or the mark is not one this reader wrote.
    fn accounts(
        &self,
        reading: &Reading,
    ) -> impl Future<Output = Result<Reached<Self::Account>, StoreError>> + Send;
}

/// Turns one source's payload into our entity.
///
/// The one port that knows a source's format, and the only place a vendor's
/// shape is allowed to be understood. Synchronous and total: it makes no
/// request, reads no clock and consults no overlay, which is what
/// "deterministic translation" means and is visible here as a signature with
/// nothing to be non-deterministic with.
pub trait Translator {
    /// What this source says about one thing. Matches the reader that feeds it.
    type Account;
    /// The normalised entity it produces.
    type Entity;

    /// Which translation this is, raised whenever what it produces from the
    /// same account changes (#606).
    ///
    /// **A layer is derived again when this changes, and not when the build
    /// does.** A new build that leaves every translation alone, which is most
    /// of them, re-derives nothing. The version is stated rather than worked
    /// out from the code, and `translation_versions` fails where a translator's
    /// output moved and its version did not.
    const VERSION: u32;

    /// # Errors
    ///
    /// [`NormalisationError::UnmappedExercise`] and nothing else. A gap in our
    /// vocabulary is a defect in our code, so it stops the run — where every
    /// problem with the *data* becomes a `Refusal` inside a successful
    /// translation.
    fn translate(
        &self,
        account: &Self::Account,
        zones: &StatedZones,
    ) -> Result<Translation<Self::Entity>, NormalisationError>;
}

/// The normalised layer for one stream.
pub trait NormalisedEntityStore {
    /// What this stream derives. One store holds one entity, because a table
    /// holds one shape.
    type Entity;

    fn stream(&self) -> &LandingStream;

    /// Replace this stream's normalised layer entirely.
    ///
    /// One transaction, and a replacement rather than an update: § II says a
    /// derivation is never mutated in place, and doing the full re-derivation
    /// every time is the cheapest way to be sure of it. There is no
    /// append-only trigger here as there is on raw — those guard an *input*,
    /// and applying them to a derivation would prevent the rebuild the
    /// constitution requires.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn replace(
        &self,
        run: NormalisationRunId,
        entities: Vec<Self::Entity>,
    ) -> impl Future<Output = Result<WorkoutCount, StoreError>> + Send;

    /// Remove whatever these landing records derived, write these entities,
    /// and leave every other entity standing, in one transaction (#571).
    ///
    /// `removed` are records of this stream's own table, and every one of the
    /// accounts that changed: each entity is stored under one of its records,
    /// so naming all of them removes it wherever it was filed. Still never an
    /// update in place: what changed is removed and written again whole.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn revise(
        &self,
        run: NormalisationRunId,
        removed: Vec<LandingRecordId>,
        entities: Vec<Self::Entity>,
    ) -> impl Future<Output = Result<WorkoutCount, StoreError>> + Send;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn count(&self) -> impl Future<Output = Result<WorkoutCount, StoreError>> + Send;
}

/// Every normalised gym session the store holds, whatever source recorded it.
///
/// **One port over four streams, where [`NormalisedEntityStore`] is one per
/// stream.** A store that writes is bound to a table because a table holds one
/// shape; matching reads *across* the sources by definition, and a reader per
/// stream would make the use case enumerate its sources — which is the thing
/// `cli::catalogue` exists to stop (§ II.4: "whatever number of sources
/// recorded it"). A fifth source adds an arm to the adapter's query and nothing
/// to the use case.
///
/// **It stops at what the canonical layer records.** What comes back is a
/// projection — each session already in the canonical shape, every field of it
/// attributed to itself — and not the normalised entity. Rebuilding a watch
/// session's three landing records, a sheet session's file paths and per-set
/// cells or a Hevy session's event provenance in order to drop them again
/// would be work with no reader, which is the call [`WeighInHistory`] already
/// made.
///
/// **It reads the whole layer.** Matching cannot be done a day at a time: a
/// session a sheet dated 6 March is matched to a watch's activity on the 7th,
/// so the candidates for any one visit are not confined to its own day. The
/// layer is 772 sessions across eleven years, which is one pass over a few
/// megabytes, and the canonical layer is replaced entire for the reason
/// [`NormalisedEntityStore::replace`] gives.
pub trait NormalisedGymSessionReader {
    /// Every normalised gym session, oldest first.
    ///
    /// **Ordered, because matching must be deterministic** (§ 9). Where two
    /// accounts of one field are equally corroborated the merge has to settle
    /// it somehow, and settling it on the order the store returned rows in is
    /// a rule that holds only until SQLite changes its mind. Oldest first, ties
    /// broken by id.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn all(&self) -> impl Future<Output = Result<Vec<NormalisedGymSession>, StoreError>> + Send;

    /// Every normalised gym session on one of these days, oldest first and
    /// ordered as [`Self::all`] orders them (#610).
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn on(
        &self,
        days: &BTreeSet<Date>,
    ) -> impl Future<Output = Result<Vec<NormalisedGymSession>, StoreError>> + Send;

    /// Which derivations wrote what this reads: what a canonical layer built
    /// from it is derived from (#468). Every row a derivation writes names its
    /// run, and a derivation replaces its stream's rows whole, so the runs
    /// change exactly when the rows do.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn written_by(&self) -> impl Future<Output = Result<DerivedFrom, StoreError>> + Send;
}

/// The canonical layer for gym sessions: one entry per visit to a gym, whatever
/// number of sources recorded it (§ II.4).
///
/// **No stream, where [`NormalisedEntityStore`] has one.** A normalised store
/// holds what one source said and replaces only that source's rows; this one
/// holds the sessions themselves, and a session merged from Hevy, Beyond The
/// White Board and a watch belongs to no stream.
///
/// **No run either, yet.** Every derivation from raw carries a
/// [`NormalisationRunId`] because § 38 wants a broken one visible rather than
/// merely absent. Nothing builds these yet — #247 is the matching — so there is
/// no run to log, and a run table with no writer would be a fifth place to look
/// for state that is not there.
pub trait CanonicalGymSessionStore {
    /// Replace the canonical layer entirely.
    ///
    /// One transaction, and a replacement rather than an update, for the reason
    /// [`NormalisedEntityStore::replace`] gives: § II says a derivation is never
    /// mutated in place.
    ///
    /// **The operator's edits are applied as each session is written**, to
    /// the ids it keeps (§ II.2): an edit is anchored to a canonical id, and
    /// which id a rebuilt session keeps is only known as it is written.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable, or if a session names a
    /// normalised session the store does not hold.
    fn replace(
        &self,
        sessions: Vec<CanonicalGymSession>,
        edits: &Edits,
    ) -> impl Future<Output = Result<SessionCount, StoreError>> + Send;

    /// What the normalised layer's changes since this layer was last derived
    /// reach (#610): the days a writer recorded, and what they reach.
    ///
    /// **Only meaningful over a layer that was derived whole once**, since a
    /// writer records the days it changed and nothing about a layer that was
    /// never built. Re-deriving a normalised stream whole empties this layer
    /// and forgets its derivation, so the next one is whole again.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn reach(&self) -> impl Future<Output = Result<Reach, StoreError>> + Send;

    /// Replace the sessions on the days `reach` rebuilds with these, in one
    /// transaction, and forget the days it was reached from. Returns how many
    /// sessions the whole layer then holds.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable, or if a session names a
    /// normalised session the store does not hold.
    fn replace_within(
        &self,
        reach: &Reach,
        sessions: Vec<CanonicalGymSession>,
        edits: &Edits,
    ) -> impl Future<Output = Result<SessionCount, StoreError>> + Send;

    /// Every edit the operator has made to the layer, in the order asserted
    /// (§ II.2).
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn edits(&self) -> impl Future<Output = Result<Vec<Edit>, StoreError>> + Send;

    /// Every canonical session, oldest first.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn all(&self) -> impl Future<Output = Result<Vec<CanonicalGymSession>, StoreError>> + Send;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn count(&self) -> impl Future<Output = Result<SessionCount, StoreError>> + Send;
}

/// Every normalised cycling session the store holds, as the canonical layer
/// reads it (#408).
///
/// **A projection, for [`NormalisedGymSessionReader`]'s reason**: each session
/// comes back in the canonical shape with every field attributed to itself, and
/// not as the normalised entity with its landing records and provenance, which
/// the canonical layer would only drop again.
pub trait NormalisedCyclingSessionReader {
    /// Every normalised cycling session, oldest first.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn all(&self) -> impl Future<Output = Result<Vec<CanonicalCyclingSession>, StoreError>> + Send;

    /// Every normalised cycling session on one of these days, ordered as [`Self::all`]
    /// orders them (#610).
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn on(
        &self,
        days: &BTreeSet<Date>,
    ) -> impl Future<Output = Result<Vec<CanonicalCyclingSession>, StoreError>> + Send;

    /// Which derivations wrote what this reads: what a canonical layer built
    /// from it is derived from (#468). Every row a derivation writes names its
    /// run, and a derivation replaces its stream's rows whole, so the runs
    /// change exactly when the rows do.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn written_by(&self) -> impl Future<Output = Result<DerivedFrom, StoreError>> + Send;
}

/// The canonical layer for cycling sessions: one entry per session ridden,
/// whatever number of sources recorded it (§ II.4).
///
/// No stream and no run, for [`CanonicalGymSessionStore`]'s reasons.
pub trait CanonicalCyclingSessionStore {
    /// Replace the canonical layer entirely, in one transaction.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable, or if a session names a
    /// normalised session the store does not hold.
    fn replace(
        &self,
        sessions: Vec<CanonicalCyclingSession>,
    ) -> impl Future<Output = Result<SessionCount, StoreError>> + Send;

    /// What the normalised layer's changes since this layer was last derived
    /// reach (#610), as [`CanonicalGymSessionStore::reach`] says for the gym.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn reach(&self) -> impl Future<Output = Result<Reach, StoreError>> + Send;

    /// Replace the entries on the days `reach` rebuilds with these, in one
    /// transaction, and forget the days it was reached from. Returns how many
    /// the whole layer then holds.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable, or if an entry names a
    /// normalised one the store does not hold.
    fn replace_within(
        &self,
        reach: &Reach,
        entries: Vec<CanonicalCyclingSession>,
    ) -> impl Future<Output = Result<SessionCount, StoreError>> + Send;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn count(&self) -> impl Future<Output = Result<SessionCount, StoreError>> + Send;
}

/// The cycling sessions the canonical layer holds, as the analytical layer
/// reads them (§ II.4).
///
/// **No read of every session whole** (#817). Each read is of what a page
/// draws: a day's sessions, the rides a chart compares, or when each test
/// was. The operator, 2026-11-14, on a compile check over a list or a test:
/// *"less likely for future agents to ignore them"*.
pub trait PerformedCyclingSessions {
    /// Every session's main ride, its series with it, oldest first: no
    /// warm-up, effort or cool-down.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn main_rides(
        &self,
    ) -> impl Future<Output = Result<Vec<CanonicalBikePlusRide>, StoreError>> + Send;

    /// Every FTP test's effort, its series with it, oldest first.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn efforts(
        &self,
    ) -> impl Future<Output = Result<Vec<CanonicalBikePlusRide>, StoreError>> + Send;

    /// When each FTP test session started, oldest first, and nothing else.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn tested(&self) -> impl Future<Output = Result<Vec<StartedAt>, StoreError>> + Send;

    /// Each canonical cycling session that started between the two days,
    /// both included, in the zone it was ridden in, oldest first.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn between(
        &self,
        from: Date,
        to: Date,
    ) -> impl Future<Output = Result<Vec<CanonicalCyclingSession>, StoreError>> + Send;
}

/// What the domain would not accept, for one stream.
pub trait RefusalStore {
    fn stream(&self) -> &LandingStream;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn replace(
        &self,
        run: NormalisationRunId,
        refusals: Vec<Refusal>,
    ) -> impl Future<Output = Result<RefusalCount, StoreError>> + Send;

    /// Remove the refusals of these source records and record these, leaving
    /// every other refusal standing (#571).
    ///
    /// **By source record, not landing record**: a refusal can name a record of
    /// any table its account read, and only the source's identifier is common
    /// to all of them.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn revise(
        &self,
        run: NormalisationRunId,
        removed: Vec<SourceRecordId>,
        refusals: Vec<Refusal>,
    ) -> impl Future<Output = Result<RefusalCount, StoreError>> + Send;

    /// Read back after a derivation, so what the domain will not accept is
    /// visible rather than surfacing only in a log.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something
    /// unreadable.
    fn all(&self) -> impl Future<Output = Result<Vec<Refusal>, StoreError>> + Send;
}

/// What happened on each derivation.
///
/// Mirrors [`ExtractionRunLog`] exactly, for the same reason: § 38 wants a
/// broken derivation visible rather than merely absent, and a derivation that
/// found nothing must be distinguishable from one that failed.
pub trait NormalisationRunLog {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn begin(
        &self,
        stream: &LandingStream,
        at: FetchedAt,
    ) -> impl Future<Output = Result<NormalisationRunId, StoreError>> + Send;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn finish(
        &self,
        run: NormalisationRunId,
        outcome: NormalisationOutcome,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn latest_success(
        &self,
        stream: &LandingStream,
    ) -> impl Future<Output = Result<Option<NormalisationRun>, StoreError>> + Send;

    /// Where the latest success stopped, where it recorded one (#571).
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn mark(
        &self,
        stream: &LandingStream,
    ) -> impl Future<Output = Result<Option<Mark>, StoreError>> + Send;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn record_mark(
        &self,
        run: NormalisationRunId,
        mark: &Mark,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// What a derivation did.
///
/// Numbers that must add up: `records_read` equals `records_composed` plus
/// `records_superseded` plus `retractions_read` plus `records_refused`, so a
/// record going missing is visible without reading a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NormalisationSummary {
    pub run_id: NormalisationRunId,
    pub records_read: RecordCount,
    /// How many entities the derivation wrote. **Entities, not records** — one
    /// cycling session is written from up to six of them.
    pub workouts_written: WorkoutCount,
    /// How many landing records those entities were composed from, including
    /// the ones a retraction then withdrew.
    ///
    /// **Only here so the arithmetic stays about records.** Since § 3.1 made
    /// the session the unit, `workouts_written` counts a different thing from
    /// the numbers beside it, and without this the reconciliation in
    /// [`NormalisationSummary::reconciles`] would compare 149 sessions against
    /// 477 records and fail on every healthy run. Grouping records into
    /// sessions is precisely where one could go missing unnoticed, so the check
    /// is worth keeping rather than dropping.
    pub records_composed: RecordCount,
    /// How many records a later serving of the same thing replaced.
    pub records_superseded: RecordCount,
    /// How many workouts the retractions actually removed. Distinct from
    /// `retractions_read`, which is how many withdrawal events were served: one
    /// naming a record that was never landed removes nothing.
    pub workouts_retracted: WorkoutCount,
    pub retractions_read: RecordCount,
    pub records_refused: RecordCount,
    pub refusals_recorded: RefusalCount,
    /// How many records the layer stands on once this derivation is written:
    /// every record of every account raw holds, whether or not this one read
    /// it (#571). What `records_read` was before a derivation could read only
    /// part of raw, and what how far behind a layer is is counted against.
    pub records_covered: RecordCount,
}

/// What the last derivation would not accept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusalReport {
    /// When the derivation that produced these ran, so a stale list reads as
    /// stale rather than as current.
    pub derived_at: Option<FetchedAt>,
    /// In the order they were produced: record order, then position within a
    /// record. Grouping is [`Self::by_reason`]'s job, not the store's.
    pub refusals: Vec<Refusal>,
}

impl RefusalReport {
    /// The refusals, one entry per reason, so a reason given thousands of times
    /// is read once (#296).
    ///
    /// Ordered by kind — wrong data, declared limitation, unmodelled — and
    /// within a kind by how often the reason was given, most first; a tie keeps
    /// the order the reasons were first given in. Every refusal is kept in its
    /// entry, in the order it was produced: the operator, 2026-10-16, *"a
    /// refusal carries enough information to debug it"*, so counting a reason
    /// never drops the records that gave it.
    ///
    /// Reasons are compared whole, detail included: two movements the
    /// vocabulary has no member for are two reasons, because what to add for
    /// each is different.
    pub fn by_reason(&self) -> Vec<ByReason<'_>> {
        let mut grouped: Vec<ByReason<'_>> = Vec::new();
        for refusal in &self.refusals {
            match grouped
                .iter_mut()
                .find(|entry| *entry.reason() == refusal.reason)
            {
                Some(entry) => entry.rest.push(refusal),
                None => grouped.push(ByReason {
                    first: refusal,
                    rest: Vec::new(),
                }),
            }
        }
        // Stable, so equal counts keep first-given order.
        grouped.sort_by(|left, right| {
            left.kind()
                .cmp(&right.kind())
                .then_with(|| right.count().cmp(&left.count()))
        });
        grouped
    }
}

/// Every refusal in a [`RefusalReport`] that gave one reason.
///
/// The first is held apart so that an entry with no refusals cannot be built:
/// it exists because a refusal gave its reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ByReason<'a> {
    first: &'a Refusal,
    rest: Vec<&'a Refusal>,
}

impl<'a> ByReason<'a> {
    pub const fn reason(&self) -> &'a RefusalReason {
        &self.first.reason
    }

    pub const fn kind(&self) -> RefusalKind {
        self.first.reason.kind()
    }

    /// How many times the reason was given.
    pub const fn count(&self) -> usize {
        self.rest.len() + 1
    }

    /// Every refusal that gave it, in the order they were produced.
    pub fn refusals(&self) -> impl Iterator<Item = &'a Refusal> + '_ {
        std::iter::once(self.first).chain(self.rest.iter().copied())
    }
}

// --- Driving ports ----------------------------------------------------------

/// Derives the normalised layer for a stream.
///
/// A driving port rather than something `cli` owns: `cli` implements nothing,
/// it constructs the use case and calls this, and a `web` handler will do the
/// same against the same signature. A capability only one transport can invoke
/// has been built into that transport.
pub trait WorkoutNormaliser {
    /// # Errors
    ///
    /// [`NormalisationError`] if the store is unavailable or the vocabulary
    /// has a gap. Never for a record the domain refused.
    fn normalise(
        &self,
        rederivation: Rederivation,
    ) -> impl Future<Output = Result<NormalisationSummary, NormalisationError>> + Send;
}

/// Where a stream's derivation stands.
///
/// `records_behind` is what makes a forgotten `normalise` visible rather than
/// silent: raw's record count minus what the last successful derivation read.
/// Non-zero means raw has moved since and the normalised layer is stale, which
/// is § 38 applied to a derivation rather than only to an extraction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivationStatus {
    pub last_success: Option<NormalisationRun>,
    pub workouts_held: WorkoutCount,
    pub refusals_held: RefusalCount,
    pub records_behind: RecordCount,
}

/// Reports where a stream's derivation stands.
pub trait DerivationStatusReporter {
    /// # Errors
    ///
    /// [`NormalisationError`] if the store is unavailable.
    fn derivation_status(
        &self,
    ) -> impl Future<Output = Result<DerivationStatus, NormalisationError>> + Send;
}

/// Reports what the domain would not accept.
pub trait RefusalReporter {
    /// # Errors
    ///
    /// [`NormalisationError`] if the store is unavailable.
    fn refusals(&self) -> impl Future<Output = Result<RefusalReport, NormalisationError>> + Send;
}

// ---------------------------------------------------------------------------
// Prescription (003)
//
// The one place § 11's permitted direction is exercised. A prescription may be
// derived by reading the performed record; nothing reads the other way, and no
// port below returns both kinds of value.
// ---------------------------------------------------------------------------

/// The prescription a performance was performed against.
///
/// Two facts, because two is what reading a performance's role needs: whose
/// session it was, and which of that programme's sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FulfilledSession {
    /// The plan that prescribed it, **by name**.
    ///
    /// The name is a plan's identity across re-authorings and a row id is not:
    /// re-authoring writes new rows, so a `MesocycleId` held here would stop
    /// matching every session prescribed before the last correction. The store
    /// picks the latest authoring by name for the same reason.
    pub plan: PlanName,
    pub role: SessionRole,
}

/// What the projection knows about an exercise.
///
/// **Not `Option`.** Three states matter and they are different: performed
/// before, never performed, and performed but unusable. An `Option` collapses
/// the first two at the call site, and that is exactly the shape that invites a
/// `None` to become a default load.
///
/// **And a fourth, since the canonical layer.** A set whose exercise only a
/// watch's classifier placed is `Identified::Guessed`, and a guess is not the
/// operator's word on what was performed — so it may not set a load. Collapsing
/// that into [`Self::NeverPerformed`] would tell him his history had been lost
/// when what happened is that the only account of it is a guess (§ 37).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LastPerformance {
    Performed(Performance),
    /// Performed, as far as the record goes, but only a watch's classifier ever
    /// said it was this exercise.
    OnlyGuessed,
    NeverPerformed,
}

/// A slot the generator could not derive, and why.
///
/// A value rather than an error: FR-011 wants the system to say which slot and
/// why without substituting a guess, and the rest of the workout is still worth
/// issuing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnderivableSlot {
    pub slot: SlotId,
    pub exercise: domain::gym::Exercise,
    pub reason: UnderivableReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum UnderivableReason {
    #[error("never performed, and the mesocycle sets no starting load")]
    NeverPerformed,
    /// Performed only where a watch's classifier named it.
    ///
    /// Reported rather than progressed from: a guess is what a device made of
    /// what was done, and a load derived from one would be a prescription built
    /// on a classification nobody confirmed.
    #[error("only a watch's classifier has named it, which cannot set a load")]
    OnlyGuessed,
    #[error("its last performance recorded no working set to progress from")]
    NoWorkingSet,
    /// A mobility slot filled with something that is not counted in time.
    #[error("a hold is counted in time, and this exercise is not")]
    NotAHold,
    /// The primary slot's fill is not counted in repetitions.
    #[error("a top set is a number of repetitions, and this exercise is not counted in them")]
    NotCountedInReps,
    /// Derivable in itself, but grouped with a slot that was not.
    #[error("the item it is supersetted with could not be derived")]
    GroupWithheld,
    /// The programme's span and duration do not make a ladder.
    #[error("the mesocycle's span and duration do not make a ladder")]
    NoLadder,
    /// A provided cycle opening from the one before it, resolved to nothing.
    ///
    /// The predecessor measured no maximum, so there is no number for the
    /// chart's percentages to be shares of.
    #[error("the cycle before this one has not measured the maximum this opens from")]
    NoOpeningMaximum,
    /// No scale has been authored for the implement this exercise is loaded on.
    ///
    /// Reported rather than defaulted to the barbell's steps: a prescription
    /// derived from an invented grid looks exactly like one derived from the
    /// gym's real equipment.
    #[error("no load scale has been authored for the implement this is loaded on")]
    NoLoadScale,
    /// A test whose target is inherited, with no programme before it to inherit
    /// from — or one whose predecessor trained a different lift, whose maximum
    /// says nothing about this one (decision 0013).
    #[error(
        "this test takes its target from the mesocycle before it, and there is          none to take it from"
    )]
    NoTarget,
    /// The light session of a test week runs the predecessor's session, and
    /// there is no predecessor whose progression could say at what load.
    #[error(
        "the other session of a test week is the previous mesocycle's, and          there is no previous mesocycle"
    )]
    NoPredecessor,
    /// A block's entry-test week states no load for its other session, which is
    /// how the operator says they do not run it.
    #[error(
        "this block's entry-test week states no load for its other session, so \
         it runs only the test"
    )]
    NoEntryTestLightLoad,
    /// A chart day of more than one line, or of sets on the minute, which
    /// *DL 1x Int* states and nothing prescribes yet (#974).
    #[error(
        "the chart's day runs several lines or sets on the minute, which is not prescribed yet"
    )]
    SeveralLines,
}

/// The projection of the performed record that prescription reads.
///
/// **Typed to the repetitions vocabulary.** Double progression is a rule about
/// repetitions, and the outcome it reads is a `Performed<RepCount>` — so a
/// duration or distance exercise has no business reaching it. Narrowing the
/// signature is what makes that structural: asking for a hold's history is a
/// compile error rather than a row the adapter cannot decode.
///
/// **Over the canonical layer** (§ 5), so the whole record answers rather than
/// one source of four. Two consequences follow from what a merged session
/// holds, and both are rules about what may set a load.
///
/// **A guess never names the exercise.** A canonical exercise is
/// `Identified::Recorded` where a source that records what was done named it
/// and `Identified::Guessed` where only a watch's classifier placed it. Only
/// the first answers here, and an exercise the record holds no recorded account
/// of is [`LastPerformance::OnlyGuessed`] rather than performed or never
/// performed.
///
/// **A set with nothing to say about itself is not returned.** A set is here
/// only where the record states its load, its count and whether it was a warm-up
/// or a working set: each is a field a canonical set may simply not hold, and
/// none of the three has a defensible default — a missing load is not zero, and
/// a missing kind filed as working is a warm-up counted as volume. A performance
/// left with no such set reads as [`UnderivableReason::NoWorkingSet`], which is
/// what it is.
pub trait ExerciseHistory {
    /// The most recent performance of each exercise asked about.
    ///
    /// Unbounded in time: an alternating slot's exercise was last performed two
    /// sessions ago, not one. Batched rather than one call per slot, because
    /// eleven round trips to answer one question is the shape that becomes an
    /// N+1 the first time a programme grows.
    ///
    /// Where two landing records share a source record id, the later-served one
    /// is read (§ 10). Every set the record holds is returned, warm-ups
    /// included, each carrying its kind.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn last_performances(
        &self,
        exercises: &[RepsExercise],
    ) -> impl Future<Output = Result<BTreeMap<RepsExercise, LastPerformance>, StoreError>> + Send;

    /// Every performance of one exercise, oldest first.
    ///
    /// The ladder position needs this and `last_performances` cannot supply it:
    /// deciding whether the ladder advances, holds or suspends means asking of
    /// each gating session in turn whether its top set completed or failed, and
    /// whether a failed load had already been failed once. That is a series, not
    /// a latest value.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn performances(
        &self,
        exercise: RepsExercise,
    ) -> impl Future<Output = Result<Vec<(Performance, Option<FulfilledSession>)>, StoreError>> + Send;

    /// The newest performance in the record, whatever exercise it was of.
    ///
    /// § 38: a prescription derived from history that stops four days before the
    /// last session is visibly stale rather than quietly wrong.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn newest_performance(&self) -> impl Future<Output = Result<Option<Date>, StoreError>> + Send;
}

/// The performances of some lifts over some days, as a chart reads them (#817).
///
/// **What a chart draws, asked for in one query.** A page reading a lift's
/// estimate draws that lift's sets, so it asks for them rather than for whole
/// sessions to search; the store answers with the sets [`Performance`] admits.
/// No method here reads more than the lifts and the days asked for.
///
/// **Over the canonical layer** (§ 5), and only exercises a record named, for
/// [`ExerciseHistory`]'s reasons.
pub trait Performances {
    /// Each performance of any of `exercises` between the two days, both
    /// included, oldest first.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn of(
        &self,
        exercises: &[RepsExercise],
        from: Date,
        to: Date,
    ) -> impl Future<Output = Result<Vec<Performance>, StoreError>> + Send;
}

/// Whole gym sessions the record holds, as the canonical layer holds them.
///
/// Separate from [`ExerciseHistory`] because it answers a different question at
/// a different grain, and merging them would give one port two reasons to
/// change. It returns the domain entity untouched, because both its readers
/// operate on the session entire — its items, its groupings, its ordering.
///
/// **Canonical, not one source's** (§ 5). A visit is one session here however
/// many sources recorded it.
///
/// **Named for what it holds rather than for Hevy's word.** This was
/// `PerformedWorkoutReader` and returned one source's workouts; § 3.1 made the
/// entity a session in 2026-09 and the canonical layer makes it a visit, so
/// "workout" named nothing it still returns.
pub trait PerformedGymSessions {
    /// Every canonical session that happened between the two days, both
    /// included, oldest first.
    ///
    /// **By the day it happened on**, which for a session no clocked source
    /// recorded is the day its sources dated it to and for every other is the
    /// day its instant falls on in the zone it was performed in (§ II.3).
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn between(
        &self,
        from: Date,
        to: Date,
    ) -> impl Future<Output = Result<Vec<CanonicalGymSession>, StoreError>> + Send;

    /// The session performed against a prescription, and the reference it named.
    ///
    /// **The reference is one normalised session's and the session is the
    /// visit.** Only the source the prescription was delivered to records what a
    /// workout was performed against, and a visit may hold several of its
    /// records — so this finds the record naming the prescription and returns
    /// the canonical session standing on it. That the link survives
    /// canonicalisation is § II.4's provenance clause earning its keep: every
    /// field of a canonical session names the normalised session it came from.
    ///
    /// **Keyed on the prescription rather than on a date**, which is the whole
    /// point: a session prescribed for Friday and performed on Saturday morning
    /// is found by this and not by [`Self::between`]. The link is the published
    /// id — the prescription was delivered, the destination named it, and the
    /// performance carries that name — so this resolves through the delivery
    /// rather than asking which destination to look in. Any of them will do; a
    /// reference a performance names is a reference that was delivered.
    ///
    /// `None` where the prescription is drafted, or published and not yet
    /// performed. Both are ordinary states (§ 12.1), not faults.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn fulfilling(
        &self,
        prescription: PrescribedWorkoutId,
    ) -> impl Future<Output = Result<Option<(DeliveryReference, CanonicalGymSession)>, StoreError>> + Send;
}

/// When a discipline's sessions were performed, and nothing else about them.
///
/// **What `fitness next` asks of the gym's record** (#137): whether the slot the
/// schedule says came last has a session to account for it. When a session
/// happened is all that question needs, and the gym's record cannot answer more
/// than that — which session of the microcycle it *was* is only knowable where it
/// was performed against a prescription.
///
/// **The gym's alone.** It was written as one port with an adapter per
/// discipline, and cycling then needed [`RiddenSessionLog`] instead, because a
/// ride names the classes it was ridden to and that is what places it in the
/// week. The cycling adapter's implementation of this went unused from that day
/// and is gone (#350).
///
/// **A moment, not a day** (#281). A microcycle ends when its final session is
/// performed or that session's window closes, and the window closes at a part
/// of a day: a Sunday ride ridden that Sunday evening is still the Sunday's,
/// and one on the Monday morning is the next microcycle's (#463).
///
/// A session's moment is the wall-clock time it started, in the zone it was
/// performed in.
///
/// **And some sessions have no moment**, which is why this answers in
/// [`Occurred`] rather than in instants. The canonical layer dates a visit to
/// the finest grain any of its sources knew, and the operator's spreadsheets
/// know a day: 61 of his 389 gym visits are dated to a day and no finer. A
/// midday substituted for the missing clock would be a reading nothing observed,
/// so the grain travels with the answer and the caller decides what a day can
/// settle.
pub trait PerformedSessionLog {
    /// When each session performed between the two days happened, both days
    /// included, oldest first.
    ///
    /// Ordered by day, and within a day by instant, a session with no instant
    /// first.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn performed_between(
        &self,
        from: Date,
        to: Date,
    ) -> impl Future<Output = Result<Vec<Occurred>, StoreError>> + Send;
}

/// One padel session, as History shows it (#772): the watch's account, with
/// the operator's change of when it started and ended over it (#894).
pub use domain::padel::PlayedPadelSession;

/// The padel sessions the normalised layer holds, which only the watch
/// records, each with the operator's change in force over it.
pub trait PlayedPadelSessions {
    /// Each session played between the two days, both included, by the day it
    /// started on in the zone it was played in, oldest first.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn between(
        &self,
        from: Date,
        to: Date,
    ) -> impl Future<Output = Result<Vec<PlayedPadelSession>, StoreError>> + Send;
}

/// One activity, as the list shows it: enough of it to recognise it by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Activity {
    /// A gym session, and the lifts whose 1RM it tested.
    ///
    /// **No length where no source stated one**: a session only his
    /// spreadsheets recorded is dated to a day, and nothing says when it began
    /// or ended.
    Gym {
        length: Option<PositiveDuration>,
        exercises: usize,
        sets: usize,
        heart_rate: Option<BeatsPerMinute>,
        tested: Vec<RepsExercise>,
    },
    /// A cycling session: every ride of it, and its working ride's power.
    Cycling {
        length: Duration,
        power: Watts,
        test: bool,
    },
    Padel {
        length: PositiveDuration,
        heart_rate: Option<BeatsPerMinute>,
    },
}

impl Activity {
    /// Whether it was a test: an FTP test, or a gym session that tested a
    /// lift's 1RM.
    pub const fn is_test(&self) -> bool {
        match self {
            Self::Gym { tested, .. } => !tested.is_empty(),
            Self::Cycling { test, .. } => *test,
            Self::Padel { .. } => false,
        }
    }
}

/// The activities of one kind, each as History lists it (#817).
///
/// **What the list shows, asked for in one query**: a gym session's counts
/// and averages rather than its sets, and a ride's length and power rather than
/// its samples. Opening an activity reads the whole of it, through its own
/// port, for one day.
pub trait Activities {
    /// Each activity between the two days, both included, by the day it
    /// happened on in the zone it happened in, oldest first.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn between(
        &self,
        from: Date,
        to: Date,
    ) -> impl Future<Output = Result<Vec<(Occurred, Activity)>, StoreError>> + Send;

    /// The day of the first activity the record holds, `None` where it holds
    /// none.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn first(&self) -> impl Future<Output = Result<Option<Date>, StoreError>> + Send;
}

/// One cycling session the record holds, and the classes it was ridden to.
///
/// **The join § 11 exists for.** A [`RideVenue`] names a place a ride is *to
/// be* done and a place one *was* done, deliberately in one vocabulary — so
/// "which planned session was this?" is a comparison rather than a translation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RiddenSession {
    /// The wall-clock time it started, in the zone it was ridden in.
    pub started: DateTime,
    /// Every class it was ridden to. More than one because a session is not a
    /// class: an FTP test is a warm-up and an effort, and both are here.
    pub at: BTreeSet<RideVenue>,
}

/// What was ridden in a span, and where.
///
/// **A second port beside [`PerformedSessionLog`] rather than a widening of
/// it.** The gym's record cannot answer this: a Hevy workout names the day it
/// was done, and what session of the microcycle it *was* is only knowable where
/// it was performed against a prescription. Widening the shared port would have
/// made every gym adapter answer a question about classes with an empty set,
/// which is a shape saying the gym has no venues rather than that the question
/// does not arise (§ 37).
pub trait RiddenSessionLog {
    /// One entry per session ridden between the two days, both included,
    /// oldest first.
    ///
    /// **Silent about rows that predate the column**, as [`RiddenVenues`] is: a
    /// ride normalised before 2026-09-20 names no class and comes back with an
    /// empty set, which reads downstream as a session the record cannot name.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn ridden_between(
        &self,
        from: Date,
        to: Date,
    ) -> impl Future<Output = Result<Vec<RiddenSession>, StoreError>> + Send;
}

/// Weigh-ins, as the analytical layer reads them.
///
/// **A mass and a moment, not the whole weigh-in.** Relative strength needs
/// nothing else, and rebuilding every part of a weigh-in to throw most of it
/// away would be work with no reader.
///
/// **Canonical ones** (#409), so a day written into six spreadsheets is one
/// weigh-in here and not six.
pub trait WeighInHistory {
    /// Every canonical weigh-in, oldest first.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn weigh_ins(&self) -> impl Future<Output = Result<Vec<Weighed>, StoreError>> + Send;
}

/// Every night's overnight HRV: last night's average, by the morning it is
/// reported under (#254).
///
/// **Normalised, not canonical** (§ 4): a night's HRV is a figure only the
/// watch that took it can state, so there is no second account to merge.
pub trait OvernightHrvHistory {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn nights(
        &self,
    ) -> impl Future<
        Output = Result<
            Vec<domain::analytical::per_device::Recorded<domain::measure::HeartRateVariability>>,
            StoreError,
        >,
    > + Send;
}

/// Every day's resting heart rate (#254), normalised for
/// [`OvernightHrvHistory`]'s reason.
pub trait RestingHeartRateHistory {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn days(
        &self,
    ) -> impl Future<
        Output = Result<
            Vec<domain::analytical::per_device::Recorded<domain::measure::BeatsPerMinute>>,
            StoreError,
        >,
    > + Send;
}

/// Every day's stress (#517), normalised for [`OvernightHrvHistory`]'s reason.
pub trait StressHistory {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn days(
        &self,
    ) -> impl Future<
        Output = Result<
            Vec<domain::analytical::per_device::Recorded<domain::analytical::stress::Measured>>,
            StoreError,
        >,
    > + Send;
}

/// Every session of training done (#517): the gym and cycling sessions the
/// canonical layers hold and the padel sessions the normalised does, each as the
/// day it was performed on and how long it took.
pub trait TrainingDone {
    /// Oldest first.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn sessions(
        &self,
    ) -> impl Future<Output = Result<Vec<domain::analytical::training_done::Session>, StoreError>> + Send;
}

/// Every night's sleep (#255), by the morning it is reported under, normalised
/// for [`OvernightHrvHistory`]'s reason.
pub trait SleepHistory {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn nights(
        &self,
    ) -> impl Future<
        Output = Result<
            Vec<domain::analytical::per_device::Recorded<domain::analytical::sleep::Night>>,
            StoreError,
        >,
    > + Send;
}

/// Every pulse wave velocity the scale took (#471), and the algorithm that took
/// it, normalised for [`OvernightHrvHistory`]'s reason.
pub trait PulseWaveVelocityHistory {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn measured(
        &self,
    ) -> impl Future<
        Output = Result<Vec<domain::analytical::pulse_wave_velocity::Measured>, StoreError>,
    > + Send;
}

/// Every body composition figure, beside the mass its weigh-in weighed (#256),
/// normalised for [`OvernightHrvHistory`]'s reason.
pub trait CompositionHistory {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn measured(
        &self,
    ) -> impl Future<Output = Result<Vec<domain::analytical::composition::Measured>, StoreError>> + Send;
}

/// Every normalised weigh-in the store holds, whatever source recorded it
/// (#409).
///
/// **One port over every source**, for the reason [`NormalisedGymSessionReader`]
/// is one: matching reads across the sources by definition. What comes back is
/// what the merge needs of each account — when, how much, and what it states
/// about when it was entered — and not the entity.
pub trait NormalisedWeighInReader {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn all(&self) -> impl Future<Output = Result<Vec<WeighInAccount>, StoreError>> + Send;

    /// Every normalised weigh-in on one of these days, ordered as [`Self::all`]
    /// orders them (#610).
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn on(
        &self,
        days: &BTreeSet<Date>,
    ) -> impl Future<Output = Result<Vec<WeighInAccount>, StoreError>> + Send;

    /// Which derivations wrote what this reads: what a canonical layer built
    /// from it is derived from (#468). Every row a derivation writes names its
    /// run, and a derivation replaces its stream's rows whole, so the runs
    /// change exactly when the rows do.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn written_by(&self) -> impl Future<Output = Result<DerivedFrom, StoreError>> + Send;
}

/// The canonical weigh-in layer (#409).
pub trait CanonicalWeighInStore {
    /// Replace the layer entirely, in one transaction.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable, or if a weigh-in names a
    /// normalised one the store does not hold.
    fn replace(
        &self,
        weigh_ins: Vec<CanonicalWeighIn>,
    ) -> impl Future<Output = Result<WeighInCount, StoreError>> + Send;

    /// What the normalised layer's changes since this layer was last derived
    /// reach (#610), as [`CanonicalGymSessionStore::reach`] says for the gym.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn reach(&self) -> impl Future<Output = Result<Reach, StoreError>> + Send;

    /// Replace the entries on the days `reach` rebuilds with these, in one
    /// transaction, and forget the days it was reached from. Returns how many
    /// the whole layer then holds.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable, or if an entry names a
    /// normalised one the store does not hold.
    fn replace_within(
        &self,
        reach: &Reach,
        entries: Vec<CanonicalWeighIn>,
    ) -> impl Future<Output = Result<WeighInCount, StoreError>> + Send;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn count(&self) -> impl Future<Output = Result<WeighInCount, StoreError>> + Send;
}

/// The versions of each workout and of each primary progression a plan is
/// planned with (#192).
///
/// **What a derivation reads, in one place.** A plan takes the latest version of
/// each authored on or before it was planned, so a later version reaches only
/// the plans made after it (§ 14.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedWith {
    /// One for each gym session of the microcycle, by its intensity.
    pub workouts: ByIntensity<Workout>,
    pub linear: LinearProgression,
    pub sbs: SbsProgression,
}

/// The versions of each workout, each in force from when it was authored
/// (#192).
///
/// **Superseded by date, never overwritten** (§ 12). Which version a plan uses
/// is the latest authored on or before the plan, a `WHERE` clause rather than a
/// reference stored on the plan. **Each workout has its own**, keyed by the
/// intensity of the session it fills, because each is edited on its own
/// (operator, 2026-10-27).
pub trait WorkoutStore {
    /// The latest version of the workout for sessions of `intensity` authored
    /// at or before `at`, with when it was.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn workout_at(
        &self,
        intensity: Relative,
        at: Timestamp,
    ) -> impl Future<Output = Result<Option<(Timestamp, Workout)>, StoreError>> + Send;

    /// Author a version, in force from `at`.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn author_workout(
        &self,
        intensity: Relative,
        at: Timestamp,
        workout: &Workout,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// The versions of each primary progression, each in force from when it was
/// authored (#192).
///
/// Separate from the workouts because the operator designs them separately: the
/// primary runs one of them, and a workout says nothing about how.
pub trait ProgressionStore {
    /// The latest version of linear progression authored at or before `at`.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn linear_at(
        &self,
        at: Timestamp,
    ) -> impl Future<Output = Result<Option<(Timestamp, LinearProgression)>, StoreError>> + Send;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn author_linear(
        &self,
        at: Timestamp,
        linear: &LinearProgression,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// The latest version of SBS authored at or before `at`.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn sbs_at(
        &self,
        at: Timestamp,
    ) -> impl Future<Output = Result<Option<(Timestamp, SbsProgression)>, StoreError>> + Send;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn author_sbs(
        &self,
        at: Timestamp,
        sbs: &SbsProgression,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// The § 14 generation parameters: what the gym's equipment can hold, as of a
/// date (#450).
pub trait GenerationParameterStore {
    /// Every kind's increments as now known to have been true on a date
    /// (issue #450).
    ///
    /// **Not part of a parameter version.** The increments are equipment
    /// facts, true over periods of real-world time, and a prescription is
    /// generated against the ones true on its own date.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn scales_on(
        &self,
        date: jiff::civil::Date,
    ) -> impl Future<Output = Result<Scales, StoreError>> + Send;

    /// A range of bands as now known to have been on a date: what a fill
    /// assisted by it is prescribed against (#454).
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn bands_on(
        &self,
        specific: &domain::gym::equipment::Specific,
        date: jiff::civil::Date,
    ) -> impl Future<Output = Result<Option<domain::gym::equipment::BandRange>, StoreError>> + Send;
}

/// The equipment the operator trains on, as bitemporal facts (issue #450).
///
/// Every fact is kept. A correction is a fact naming the one it supersedes, and
/// [`Self::facts`] answers with what no correction has superseded — what is
/// *now* known.
pub trait EquipmentStore {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn facts(
        &self,
    ) -> impl Future<Output = Result<domain::gym::equipment::EquipmentFacts, StoreError>> + Send;

    /// Record a fact, true from a date, superseding `corrects` if it names one.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable, or if `corrects` has already
    /// been superseded.
    fn record(
        &self,
        statement: &domain::gym::equipment::Statement,
        from: Option<jiff::civil::Date>,
        recorded_at: Timestamp,
        corrects: Option<domain::gym::equipment::FactId>,
    ) -> impl Future<Output = Result<domain::gym::equipment::FactId, StoreError>> + Send;
}

/// A gym mesocycle as the store answered for it: what it is, and where it sits.
///
/// **A struct because the fourth field broke the tuple** (#312). Three of these
/// travelled together from the beginning; the ordinal joined them when a
/// routine's note came to name the session's place in the hierarchy, and
/// `(MesocycleId, MesocycleOrdinal, PlanName, GymMesocycle)` is a shape whose
/// two numbers are told apart by their position.
#[derive(Debug, Clone)]
pub struct MesocycleInForce {
    /// The identity the store gave it. A surrogate key: never printed.
    pub id: MesocycleId,
    /// Which mesocycle of the plan this is, as the plan numbers them.
    pub ordinal: MesocycleOrdinal,
    pub plan: PlanName,
    /// When the plan holding it was made, which decides the versions of the
    /// programme and its progressions it is derived from (#192).
    pub planned_at: Timestamp,
    pub mesocycle: GymMesocycle,
    /// Its fills as changed since it was written, each from a date (#454).
    pub changes: domain::prescription::FillChanges,
}

/// Where a mesocycle's fill changes are kept (#454).
pub trait FillChangeStore {
    /// Record a change to one mesocycle's fills. Nothing is updated: a later
    /// change from the same date stands over an earlier one.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn record_change(
        &self,
        mesocycle: domain::prescription::MesocycleId,
        change: &domain::prescription::FillChange,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// A gym mesocycle, read out of the plan that holds it.
///
/// **The plan's name travels with it.** A mesocycle has no name of its own since
/// #86 — identity is the plan's — and everything downstream that used to hold a
/// programme name for matching or reporting holds the plan's now.
pub trait MesocycleStore {
    /// The mesocycle that answers for a date, with the identity the store gave
    /// it and the plan it belongs to.
    ///
    /// **By date rather than by recency** (decision 0012). Mesocycles succeed one
    /// another, so "the latest authored" is the wrong question: it would answer a
    /// September date from the block authored for October. Two mesocycles of one
    /// plan never cover one day, and two plans never overlap, so at most one can
    /// match.
    ///
    /// `None` is a date no plan covers — between two mesocycles, before the
    /// first, or in a week nothing was authored for. A real state, not a fault.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn on(
        &self,
        date: Date,
    ) -> impl Future<Output = Result<Option<MesocycleInForce>, StoreError>> + Send;

    /// The mesocycle immediately before a date, if there is one.
    ///
    /// **What a standalone test inherits from** (decision 0013). A test's target
    /// is where the predecessor's progression stands, so deriving a test week
    /// needs the mesocycle that finished before it, which [`Self::on`] by
    /// definition does not return.
    ///
    /// **Usually the previous element of a list rather than a query.** Inside a
    /// plan `Mesocycles::preceding` answers it without a store at all; this is for
    /// the mesocycle at the very start of a plan, whose predecessor belongs to
    /// the plan before.
    ///
    /// The latest one to have *finished* by the date, so a mesocycle still
    /// running is not it. `None` is a test with nothing before it, which is the
    /// case the test's own asserted anchor exists for.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn preceding(
        &self,
        date: Date,
    ) -> impl Future<Output = Result<Option<MesocycleInForce>, StoreError>> + Send;

    /// The first mesocycle to begin after a date, if there is one.
    ///
    /// **What makes the next session findable across a mesocycle boundary**
    /// (#122). A test week whose one session is on the Friday has nothing left
    /// on the Saturday, and the answer to "what is next" is the Monday the
    /// mesocycle after it opens — which [`Self::on`] by definition does not
    /// return.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn following(
        &self,
        date: Date,
    ) -> impl Future<Output = Result<Option<MesocycleInForce>, StoreError>> + Send;

    /// Which re-run of its microcycle the week containing a date is (#313).
    ///
    /// **A question about the plan as it now stands, which is why it is here and
    /// not on the calendar.** A re-run is a microcycle that was attempted and not
    /// completed, so it is a fact about the record; the calendar it produces
    /// cannot tell a lost week from a week the operator was away, because both
    /// arrive in it as a seven-day interruption.
    ///
    /// `None` is a week running for the first time — which is what the plan as
    /// *authored* says of every week, since nothing has been attempted yet.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn rerun_on(
        &self,
        date: Date,
    ) -> impl Future<Output = Result<Option<RerunOrdinal>, StoreError>> + Send;

    /// The role the gym's slot rides on a date, where it is not the one the
    /// operator's week gives it (#392): a skipped essential session moved into
    /// it, or the session displaced into the skipped slot.
    ///
    /// **Here for the reason [`Self::rerun_on`] is**: it is a fact about what
    /// happened, which the diary records and the calendar does not. `None`
    /// where the calendar's own role stands.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn role_on(
        &self,
        date: Date,
    ) -> impl Future<Output = Result<Option<SessionRole>, StoreError>> + Send;

    /// The date of the test the gym's slot on `date` holds, where a missed test
    /// was carried there (#732): the slot is prescribed from that week of the
    /// plan, not its own.
    ///
    /// **Here for the reason [`Self::rerun_on`] is.** `None` where the slot
    /// holds its own session, which is all a store that knows nothing of what
    /// happened can say.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn carried_to(
        &self,
        date: Date,
    ) -> impl Future<Output = Result<Option<Date>, StoreError>> + Send {
        let _ = date;
        std::future::ready(Ok(None))
    }

    /// Whether the store holds the mesocycle of this identity, in any
    /// authoring of its plan.
    ///
    /// **What tells a lost week from a corrupt store** (#316). A prescription
    /// whose date no mesocycle covers names one the store still holds when its
    /// week was lost or moved, which is ordinary; one it does not hold could
    /// only have been removed by something this program did not do.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn holds(&self, id: MesocycleId) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

/// The authored plan: what is written, and what the overlap rule reads.
pub trait PlanStore {
    /// Every plan's name and the days it occupies, oldest first.
    ///
    /// What the overlap rule reads. It is here rather than inside
    /// [`Self::author`] because refusing an overlapping plan is a rule about
    /// authored data and the core owns it — the store only reports what it holds.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn windows(&self) -> impl Future<Output = Result<Vec<PlanWindow>, StoreError>> + Send;

    /// Every plan in force, oldest first, in one read (#817): what a reader
    /// of every plan asks for, rather than each [`Self::named`] in turn.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn plans(&self) -> impl Future<Output = Result<Vec<Plan>, StoreError>> + Send;

    /// The plan in force under a name, if there is one.
    ///
    /// **What makes a plan authorable in pieces while still being written
    /// whole.** `fitness plan` writes the cycling side and `fitness programme
    /// add` the gym side; each reads what is already there under the name, puts
    /// its own discipline's programme into it, and re-authors the lot. Without
    /// this the second command would supersede the first's work.
    ///
    /// `None` is a name nothing has been authored under — the ordinary
    /// first-run case, not a fault.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn named(
        &self,
        name: &PlanName,
    ) -> impl Future<Output = Result<Option<Plan>, StoreError>> + Send;

    /// Write a plan whole: both programmes and every mesocycle in them.
    ///
    /// **One authoring, not eight.** A plan is what the operator authors, so a
    /// half-written one is not a state the store should be able to hold.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn author(&self, plan: &Plan) -> impl Future<Output = Result<PlanId, StoreError>> + Send;

    /// Add one concurrent mesocycle to the plan in force under a name (#222).
    ///
    /// **Appended, never re-authored.** What is already in the plan keeps its
    /// identity, so a prescription issued against it still belongs to it. The
    /// side of each discipline is one mesocycle or two, since a hold is its
    /// holding weeks and then a test week.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable, or nothing is authored under
    /// the name.
    fn commit(
        &self,
        plan: &PlanName,
        gym: &[GymMesocycle],
        cycling: &[CyclingMesocycle],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// What the plan in force under a name has completed (#801).
    ///
    /// `None` where none of its mesocycles has.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn completed(
        &self,
        plan: &PlanName,
    ) -> impl Future<Output = Result<Option<Completed>, StoreError>> + Send;

    /// Write what the plan in force under a name has completed, in place of
    /// what it held.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable, or nothing is authored under
    /// the name.
    fn complete(
        &self,
        plan: &PlanName,
        completed: &Completed,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// The FTP series, read by the date a value was in force.
///
/// **§ 13's effect-dating, as a port rather than as a flag.** The value that
/// applies to a session is the one in force on that session's date, and a later
/// test supersedes without touching what came before. The operator, 2026-09-08,
/// on why the series exists at all rather than only today's number: *"the main
/// reason we need it is to interpret historical data, to know what zone 2 was
/// when a specific ride was ridden."*
///
/// A reader and nothing more. What writes the series is the cycling derivation,
/// because every value in it is a function of a test that was ridden.
pub trait FtpHistory {
    /// The value in force on a date, or [`None`] where no test precedes it.
    ///
    /// **In force, not nearest.** A test on the day itself counts; one the week
    /// after does not, however much closer it is — a session prescribed in
    /// September was a share of what was known in September, and § 13 is
    /// explicit that the value in force at the time is the one that applies.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something
    /// unreadable.
    fn in_force_on(
        &self,
        date: Date,
    ) -> impl Future<Output = Result<Option<Ftp>, StoreError>> + Send;

    /// Every value, oldest first, in one read (#817): for a reader that
    /// looks up many dates, which [`Ftp::in_force_on`] then reads.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something
    /// unreadable.
    fn series(&self) -> impl Future<Output = Result<Vec<Ftp>, StoreError>> + Send;
}

/// The classes a holding microcycle could be built from.
///
/// **It asks in roles and answers in venues**, so no source identifier crosses
/// it (§ 16). What makes a class the higher-intensity holding ride is a fact
/// about Peloton's catalogue — a series id and a length — and it lives in
/// Peloton's adapter beside the exercise mapping's equivalent, keyed on the
/// vocabulary this crate owns.
///
/// **Newest first, and nothing excluded.** Which of these has been ridden is a
/// question about the operator's record rather than about the catalogue, so
/// this hands back the source's order and [`choose`](crate::holding::choose)
/// does the skipping.
pub trait HoldingRides {
    /// Every class that could fill one role of a holding week, newest first.
    ///
    /// An empty list is a real answer, not an error: it says the catalogue
    /// holds no class of that shape.
    ///
    /// # Errors
    ///
    /// [`SourceError`] if the source is unreachable, refuses the credential,
    /// or answers something the adapter cannot read.
    fn candidates(
        &self,
        role: SessionRole,
    ) -> impl Future<Output = Result<Vec<RideVenue>, SourceError>> + Send;

    /// What one class prescribes: its warm-up, its zone plan and its cool-down.
    ///
    /// **A second call on purpose.** Candidates come back by the hundred from
    /// one listing and each one's content is a request of its own, so fetching
    /// them all to choose one would be a hundred requests to discard
    /// ninety-nine. This asks only about the class actually taken.
    ///
    /// # Errors
    ///
    /// [`SourceError`] if the source is unreachable, refuses the credential, or
    /// describes a class this adapter cannot read as a session.
    fn session_at(
        &self,
        venue: &RideVenue,
    ) -> impl Future<Output = Result<CyclingSession, SourceError>> + Send;
}

/// Which classes have already been ridden.
///
/// **The question a holding microcycle asks before it chooses** (#180). The
/// operator: the holding rides are *"the newest that hasn't already been
/// taken"*, and taken means ridden — not merely prescribed. So this reads the
/// performed side (§ 11) and nothing else.
///
/// **References, not rides.** What the caller needs is a set to exclude a
/// candidate from; handing back whole [`BikePlusRide`](domain::cycling::BikePlusRide)s
/// would be a great deal of series data to answer a question about identity.
///
/// A reader and nothing more. What writes them is the Peloton derivation.
pub trait RiddenVenues {
    /// Every class the record says was ridden, in no particular order.
    ///
    /// **Silent about rows that predate the column.** A ride normalised before
    /// 2026-09-20 names no class, because nothing read one; those rides are
    /// absent here rather than represented by a placeholder (§ 37). The cost is
    /// that a class ridden only before a re-normalisation may be offered again,
    /// which is why re-normalising is part of what #180 asks for.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something
    /// unreadable.
    fn ridden(&self) -> impl Future<Output = Result<BTreeSet<RideVenue>, StoreError>> + Send;
}

/// A class no published programme places, offered in place of one that does
/// (#436).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standalone {
    pub at: RideVenue,
    pub session: CyclingSession,
}

/// The classes a published programme's ride can be swapped for.
///
/// **The same length as the class it stands in for, and in no programme.** A
/// length is what the source states a class runs for, so the adapter is what
/// can answer it; and a programme's own classes are kept out so that the next
/// cycle can open on them again.
///
/// **Nothing excluded for having been ridden.** That is the record's question,
/// as it is for [`HoldingRides`], and the substitution asks it.
pub trait StandaloneClasses {
    /// Every standalone class the same length as the one at `venue`, each with
    /// what it prescribes.
    ///
    /// Empty where the catalogue does not hold the class at `venue`, which
    /// leaves that ride as published.
    ///
    /// # Errors
    ///
    /// [`SourceError`] if the catalogue cannot be read, or holds a class that
    /// will not read as a session.
    fn like(
        &self,
        venue: &RideVenue,
    ) -> impl Future<Output = Result<Vec<Standalone>, SourceError>> + Send;
}

/// What one listing of the class catalogue's source found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClassesListed {
    /// Classes listed this time.
    pub listed: u64,
    /// Of those, the ones the catalogue had never held.
    pub added: u64,
    /// Classes the catalogue lists and has not read the detail of.
    pub outstanding: u64,
    /// Roughly how long reading those will take, which is worth saying
    /// before it starts: the first refresh is a thousand of them.
    pub reading_takes: std::time::Duration,
}

/// Where the class catalogue stands, as the store holds it: what says whether
/// it is due a refresh (#612).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClassesHeld {
    /// When the source last listed its classes into it.
    pub listed: Option<FetchedAt>,
    /// Classes it lists and has not read the detail of.
    pub outstanding: u64,
}

/// What reading the outstanding class details did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassesRead {
    /// Classes the catalogue holds.
    pub held: u64,
    /// Classes whose detail was read this time.
    pub read: u64,
    /// Classes the source has no detail for, which are not asked about again.
    pub not_served: u64,
    /// Classes still to read.
    pub outstanding: u64,
    /// Why the reading stopped early, where it did. What was read before it
    /// stopped is kept.
    pub stopped: Option<SourceError>,
}

/// Where the local class catalogue is refreshed from (#246).
///
/// **Two calls, and the gap between them is where an estimate goes** (#369):
/// listing is cheap and says how much reading there is; reading is what takes
/// the time.
pub trait ClassSource {
    /// List the source's classes into the catalogue.
    ///
    /// # Errors
    ///
    /// [`SourceError`] if the source is unreachable, refuses the credential, or
    /// the catalogue will not take what it served.
    fn list(&self) -> impl Future<Output = Result<ClassesListed, SourceError>> + Send;

    /// Read every class detail the catalogue does not hold.
    ///
    /// # Errors
    ///
    /// [`SourceError::Malformed`] if the catalogue will not take what was
    /// served. The source stopping part-way is [`ClassesRead::stopped`].
    fn read(&self) -> impl Future<Output = Result<ClassesRead, SourceError>> + Send;

    /// Where the catalogue stands, without asking the source.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the catalogue cannot be read.
    fn held(&self) -> impl Future<Output = Result<ClassesHeld, StoreError>> + Send;
}

/// What a ride destination did with a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RidesPlaced {
    /// The cool-down it chose to end the session with, which no authored
    /// record holds.
    pub cool_down: RideVenue,
    /// Who teaches the cool-down, where the destination said.
    pub taught_by: Option<String>,
    /// How many rides it holds now.
    pub holds: usize,
    /// How long they run in all, where the destination gives a total.
    pub total: Option<PositiveDuration>,
}

/// What delivering a cycling session did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RideDelivery {
    /// Sent, and what the destination did with it.
    Sent(RidesPlaced),
    /// The record says these rides went already, so nothing was sent.
    Unchanged(DeliveredRide),
}

/// Where a cycling session is put to be ridden.
///
/// **One place for the rider, not one per date**, and shared with whatever
/// else they queue: delivering replaces all of it, which is why
/// [`holding`](Self::holding) is asked first by anything that would rather not.
///
/// **The cool-down is the destination's to choose**: the most recent one by
/// the session's instructor, resolved at the moment of delivery, which is a
/// fact about the destination's catalogue rather than the programme.
pub trait RideDestination {
    /// How many rides it holds now.
    ///
    /// # Errors
    ///
    /// [`SourceError`] if it cannot be reached or refuses the credential.
    fn holding(&self) -> impl Future<Output = Result<usize, SourceError>> + Send;

    /// Replace whatever it holds with these rides and a cool-down after them.
    ///
    /// # Errors
    ///
    /// [`SourceError`] if it cannot be reached, refuses the credential, or
    /// answers something unreadable.
    fn deliver(
        &self,
        rides: &NonEmpty<RideVenue>,
    ) -> impl Future<Output = Result<RidesPlaced, SourceError>> + Send;
}

/// The published cycling programmes a plan is built from.
///
/// **The macrocycle's names for them**, so nothing above the port spells the
/// publisher's: Base, Build and Peak are what `domain::macrocycle::Cycling`
/// chooses between. Each gives its own test and recovery weeks (#794), so
/// there is no test programme among them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PublishedCycling {
    Base,
    Build,
    Peak,
}

/// Where published cycling programmes are read from.
///
/// **Both directions**, because committing a mesocycle has to say which one
/// the plan is already on: [`which`](Self::which) reads a mesocycle's
/// provenance back into the name it was read under.
pub trait PublishedProgrammes {
    /// Read every class a programme places.
    ///
    /// # Errors
    ///
    /// [`SourceError`] from the first class that cannot be read. A programme
    /// scored from fourteen of sixteen classes looks exactly like one scored
    /// from all of them, so it fails rather than answering with a hole.
    fn read(
        &self,
        which: PublishedCycling,
    ) -> impl Future<Output = Result<CyclingProgramme, SourceError>> + Send;

    /// Which programme a provenance names, if it is one of these.
    fn which(&self, programme: &ExternalProgramme) -> Option<PublishedCycling>;
}

/// A cycling mesocycle, read out of the plan that holds it.
///
/// **A second store rather than a second template**, and not for the schema's
/// sake. The overlap rule refuses two *plans* competing for a day; inside a plan
/// the gym and the bike compete for every day on purpose, which is the whole
/// point of the tool. Sharing a table would mean either refusing the arrangement
/// it exists to produce, or growing a discipline column and no longer being one
/// rule.
///
/// The methods are [`MesocycleStore`]'s, minus the ones that ask about a lift,
/// plus the one that looks forward across a mesocycle boundary.
pub trait CyclingMesocycleStore {
    /// The cycling mesocycle that answers for a date, and the plan holding it.
    ///
    /// `None` is a date no cycling mesocycle covers — between two of them, or
    /// before the first. A real state, not a fault.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn on(
        &self,
        date: Date,
    ) -> impl Future<
        Output = Result<Option<(CyclingMesocycleId, PlanName, CyclingMesocycle)>, StoreError>,
    > + Send;

    /// The first cycling mesocycle to begin after a date, if there is one.
    ///
    /// **What makes the next ride findable across a mesocycle boundary.** The
    /// autumn's cycling programme is four mesocycles back to back, and a question
    /// asked in the last days of one has its answer in the next.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn following(
        &self,
        date: Date,
    ) -> impl Future<
        Output = Result<Option<(CyclingMesocycleId, PlanName, CyclingMesocycle)>, StoreError>,
    > + Send;
}

/// What cycling sessions have been written to a destination.
///
/// **A record of an outward act, and the whole of what cycling has.** The gym
/// keeps a prescription and a delivery apart, because a gym session is derived
/// before it is sent and the derivation is worth keeping (§ 12). A cycling
/// session is authored in full when the plan is, so there is nothing to draft
/// and nothing to store until it is published (§ 12.1) — and until 2026-09-20
/// nothing was stored at any point, which left *prescribed* and *to be
/// prescribed* indistinguishable for a ride.
///
/// One table across destinations, as [`PrescriptionDeliveryStore`] is, and for
/// the same reason: what is recorded is the same few columns whoever received
/// it.
pub trait CyclingDeliveryStore {
    /// What was delivered for a date, if anything was.
    ///
    /// **A date has at most one**, because a destination holds a place rather
    /// than a pile: Peloton's stack is one list shared across everything the
    /// operator queues, and delivering into it replaces what is there. So a
    /// second delivery for a date supersedes the first rather than joining it.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something
    /// unreadable.
    fn delivered_for(
        &self,
        date: Date,
        destination: &DestinationName,
    ) -> impl Future<Output = Result<Option<DeliveredRide>, StoreError>> + Send;

    /// Record what went, replacing whatever the date's place held.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn record(
        &self,
        delivered: &DeliveredRide,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// What was issued.
pub trait PrescribedWorkoutStore {
    /// Record a prescription, in full. Written once and never rewritten (§ 12).
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn issue(
        &self,
        workout: &PrescribedWorkout,
    ) -> impl Future<Output = Result<PrescribedWorkoutId, StoreError>> + Send;

    /// Record a prescription for a day already trained, and that whatever was
    /// performed against `performed` answered it rather than what was
    /// delivered (#980).
    ///
    /// **The performance's link is what moves, not the source's.** The workout
    /// keeps the reference it was performed against, and the delivery keeps
    /// the prescription it delivered; this says which prescription that
    /// reference now answers. A day re-prescribed again is answered by the
    /// latest.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn represcribe(
        &self,
        performed: &DeliveryReference,
        workout: &PrescribedWorkout,
    ) -> impl Future<Output = Result<PrescribedWorkoutId, StoreError>> + Send;

    /// What is in force for a date, if anything.
    ///
    /// **A performed issue, if there is one; otherwise the newest.** A reissue
    /// supersedes rather than replaces (§ 12), so a date may hold several rows
    /// and exactly one of them is the answer — and once one has been trained,
    /// that is the one, whatever was derived afterwards. Decision 0021 states
    /// the rule; it is enforced here rather than in each caller, because
    /// `prescribe`, `deliver` and `compare` would otherwise each have to
    /// remember it and any of them could forget.
    ///
    /// Read before issuing, so asking twice for one date returns what was
    /// already issued rather than a second prescription. The derived ladder
    /// position makes double-advance structurally impossible; this makes the
    /// *output* idempotent too.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn issued_for(
        &self,
        date: Date,
    ) -> impl Future<Output = Result<Option<(PrescribedWorkoutId, PrescribedWorkout)>, StoreError>> + Send;

    /// Which session of its macrocycle a date's prescription is (#312): how many
    /// days of the plan have had one issued for them, up to and including this
    /// one.
    ///
    /// **Days, not rows.** A reissue supersedes rather than replaces (§ 12), so
    /// a day may hold several prescriptions and they are one session of the
    /// macrocycle — the second replaces the first at the destination and takes
    /// its number with it.
    ///
    /// **By the plan's name, across every authoring of it.** The macrocycle is
    /// the name; re-authoring it supersedes the mesocycles a prescription points
    /// at but not the fact that the day was prescribed for, and counting only
    /// the current authoring would renumber the sessions that came before it.
    ///
    /// `None` where the plan has prescribed for no day at or before the date,
    /// which is a plan that has not started rather than a fault.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something unreadable.
    fn ordinal_in(
        &self,
        plan: &PlanName,
        date: Date,
    ) -> impl Future<Output = Result<Option<SessionOrdinal>, StoreError>> + Send;
}

/// The identity the store gives an issued prescription.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PrescribedWorkoutId(i64);

impl PrescribedWorkoutId {
    pub const fn new(id: i64) -> Self {
        Self(id)
    }

    pub const fn as_i64(self) -> i64 {
        self.0
    }
}

impl std::fmt::Display for PrescribedWorkoutId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// What asking for a date's prescription did.
///
/// **Four outcomes, not a flag.** `prescribe` used to answer "is this new?",
/// which was enough while asking twice could only ever return what was already
/// there. Now that the ordinary run derives again, the interesting question is
/// what the derivation *found* — and "unchanged" and "superseded" are the two
/// answers a boolean would collapse into one, while the very session the
/// operator is about to train from is the thing that differs between them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Issuance {
    /// Nothing was in force for the date. Derived and stored.
    Issued,
    /// Derived, and it produced the session already in force. Nothing was
    /// written: an identical derivation is the same workout, and a second row
    /// saying so would be a second prescription to deliver.
    Unchanged,
    /// Derived, it differed, and this supersedes what was in force. The
    /// superseded prescription is kept (§ 12) and stops being the one in force.
    Superseded {
        previous: PrescribedWorkoutId,
        /// Set when the superseded prescription had been delivered — so the
        /// session at that destination is now stale, and nothing here can
        /// withdraw it.
        stranded: Option<DeliveryReference>,
    },
    /// A performance names the session in force, so it stands and no derivation
    /// was attempted. § 12.1: what it records happened.
    Performed { reference: DeliveryReference },
}

/// A prescription, and enough to report it honestly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prescription {
    pub id: PrescribedWorkoutId,
    pub workout: PrescribedWorkout,
    /// What asking did: issued, unchanged, superseded, or standing because it
    /// has been performed.
    pub issuance: Issuance,
    /// § 38. The newest performance the derivation read.
    pub history_through: Option<Date>,
    /// What the session's loads are shares of, where that is not the anchor.
    ///
    /// **Reported rather than stored, because it moves week to week** — the
    /// same reason [`LadderStanding::anchor`] is. An SBS cycle's percentages
    /// are shares of a maximum the chart advances on every repetition-maximum
    /// day in the record, so the number is true of the moment it was asked for
    /// and of nothing else.
    ///
    /// `None` for every template whose loads are shares of the anchor itself,
    /// which already says the number, and for a session that stands because it
    /// was performed and so was never derived (#362).
    pub training_maximum: Option<domain::measure::Kg>,
    /// Slots that could not be derived (FR-011). Not an error.
    pub underivable: Vec<UnderivableSlot>,
}

/// Where a block's plan stands, for reporting rather than for prescribing.
///
/// **The whole of what a report needs and nothing a session needs.** § 38 asks
/// that staleness be observable, and on the prescribed side that means three
/// things at once: which programme is in force, where the ladder has got to, and
/// how current the record it was derived from is. A caller printing a ladder table
/// needs all three and needs no workout at all.
#[derive(Debug, Clone)]
pub struct LadderStanding {
    pub plan: PlanName,
    /// Which mesocycle of the plan this is, as the plan numbers them (#314):
    /// the number the operator reads. The store's row id counts across every
    /// plan, so the first mesocycle of a second plan would print as the third.
    pub ordinal: MesocycleOrdinal,
    pub mesocycle: GymMesocycle,
    /// The versions the plan was planned with.
    pub planned_with: PlannedWith,
    /// The load scales true on the date asked about.
    pub scales: Scales,
    /// Derived from the gating sessions before the date asked about.
    /// Where the record puts the programme, for the one template that has a
    /// position to be at. `None` for a block, whose loads are shares of its
    /// anchor, and for a test, which has no ladder at all.
    pub progress: Option<Progress>,
    /// What a standalone test in force is an attempt at, as the record stands.
    ///
    /// Reported rather than stored, because it moves: every rung the predecessor
    /// makes raises it (decision 0011), so the number here is true of the moment
    /// it was asked for and of nothing else. `None` for any programme that is not
    /// a test, and for a test whose predecessor cannot supply one.
    pub target: Option<domain::measure::Kg>,
    /// What this programme's loads are shares of, resolved as at the date asked
    /// about.
    ///
    /// **Reported rather than stored, because it moves week to week.** An anchor
    /// belongs to a microcycle: a week that measures something leaves a new one
    /// behind and the week after it programmes from that. `None` for a lift
    /// nothing has measured and no test has asserted.
    pub anchor: Option<Anchor>,
    /// What the programme's loads are shares of right now, where that is not
    /// the anchor.
    ///
    /// **Only an SBS cycle has one** (#362): its chart advances the maximum on
    /// every repetition-maximum day the record holds, so a report that named
    /// the anchor and stopped was describing the week the cycle opened rather
    /// than the week being asked about. `None` for every template whose loads
    /// are shares of the anchor itself.
    pub maximum: Option<domain::measure::Kg>,
    /// The newest performance the derivation could see. `None` for an empty
    /// record — which is not the same as a stale one.
    pub history_through: Option<Date>,
}

/// Issue the prescription for a date.
pub trait WorkoutPrescriber {
    /// Where the plan stands, without issuing anything.
    ///
    /// Separate from [`Self::prescribe`] because it writes nothing: asking where
    /// the ladder is should not put a prescription in the store, and a report that
    /// issued one would change the thing it was reporting on.
    ///
    /// # Errors
    ///
    /// [`PrescriptionError`] for no programme, no parameters, or an unavailable
    /// store. Not for a date the programme does not run: a standing is about the
    /// block rather than about a session.
    fn standing(
        &self,
        on: Date,
    ) -> impl Future<Output = Result<LadderStanding, PrescriptionError>> + Send;

    /// The date. Nothing else, because there is nothing else to decide.
    ///
    /// The session role, the week and the ladder position are all derived — the
    /// role from the programme's calendar, the position from the performed
    /// record. Passing any of them would be passing a derived value, which is
    /// the mistake `HevyWorkoutLandingStore::STREAM` exists to avoid on the
    /// extraction side, and would let a caller prescribe a heavy session on a
    /// light day.
    ///
    /// **Whether to derive again is derived too**, which is why the `Reissue`
    /// argument that used to sit here is gone. It asked the caller a question
    /// the record already answers: a session that has been performed stands,
    /// and every other session is worth deriving because deriving it is how we
    /// find out whether it changed. What the caller could not have known — and
    /// was therefore being asked to guess — is whether the record has moved
    /// since the session was issued.
    ///
    /// Asking twice is still a question rather than an instruction, and still
    /// answers with one prescription: an identical derivation writes nothing.
    /// See [`Issuance`].
    ///
    /// # Errors
    ///
    /// [`PrescriptionError`] for no programme, no parameters, a date the
    /// programme does not run, or an unavailable store.
    fn prescribe(
        &self,
        date: Date,
    ) -> impl Future<Output = Result<Prescription, PrescriptionError>> + Send;
}

/// Where a prescription has got to: drafted, published, or performed.
///
/// **Derived from the relations, not read from a column.** A prescription with
/// no delivery is drafted; one whose delivery reference no workout names is
/// published; one a workout names is performed. Asking the store rather than
/// storing the answer is what stops the two disagreeing.
pub trait PrescriptionLifecycle {
    /// The state of one issued prescription.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something
    /// unreadable.
    fn state_of(
        &self,
        prescription: PrescribedWorkoutId,
    ) -> impl Future<Output = Result<PrescriptionState, StoreError>> + Send;
}

/// Which of the two things authoring did (decision 0012).
///
/// Reported rather than inferred by the operator from a changed row count: a
/// typo in the name would otherwise create a phantom plan silently, and the
/// difference between correcting the autumn and starting a second one is exactly
/// what they need to see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authored {
    /// The name was not in the store. A new plan.
    Created,
    /// The name was, so this supersedes that plan's previous version.
    Modified,
}

/// Store an authored plan and the parameters it was generated against.
pub trait PlanAuthor {
    /// Takes `domain` types.
    ///
    /// What the operator answered is assembled by
    /// `domain::prescription::authored`, so nothing here knows how a plan was
    /// typed in. It was a TOML document converted in `infrastructure` until
    /// 2026-09-06, and this said so.
    ///
    /// # Errors
    ///
    /// [`PrescriptionError`] if the store is unavailable, if the plan competes
    /// for days another plan holds, or if a mesocycle claims a maximum that was
    /// never measured.
    ///
    /// **Authors no version of the programme or its progressions** (#192): those
    /// are designed on their own, and a plan takes the ones in force when it is
    /// made.
    fn author(
        &self,
        plan: &Plan,
    ) -> impl Future<Output = Result<(PlanId, Authored), PrescriptionError>> + Send;
}

// --- Delivery ---------------------------------------------------------------
//
// **A destination is a renderer that returns a receipt.** Printing a session to
// a terminal and putting it in the app the operator trains from are the same
// act; the only asymmetry is that the second keeps what it was given, under an
// identity of its own. That identity, and the answer it arrived in, are what
// crosses back over the port; everything else about how a session is rendered —
// titles, folders, which of the source's templates an exercise is written to,
// what its notes say — is the adapter's and appears nowhere here.

// Re-exported so that every ring above reaches them through the port surface,
// as it does the rest of the vocabulary a port speaks.
pub use domain::prescription::{
    DeliveryReference, DestinationName, DestinationReply, RenderingDigest, ReplyStatus,
    SessionOrdinal,
};

/// Everything a rendering needs that the prescription does not itself carry.
///
/// The prescription knows its date, role and week; it does not know where in the
/// macrocycle it sits, because that is a fact about the plan and the record
/// rather than about what was issued. Deriving it here and handing it over keeps
/// the destination from reading a store.
///
/// **Together, the last three fields are the session's address** — macrocycle,
/// mesocycle, microcycle — which is what the operator asked a delivered routine
/// to say about itself (#312). How that address is written is the destination's
/// business; that it is the address is the plan's.
#[derive(Debug, Clone)]
pub struct Deliverable {
    pub workout: PrescribedWorkout,
    /// The macrocycle. Named rather than numbered: a macrocycle is a term, and
    /// `2026-autumn` is what it is called.
    pub plan: PlanName,
    /// Which mesocycle of the macrocycle.
    pub mesocycle: MesocycleOrdinal,
    /// Which microcycle of that mesocycle, and `None` for a holding week, which
    /// is a microcycle of neither this mesocycle nor the next (#190).
    pub microcycle: Option<WeekIndex>,
    /// Which re-run of that microcycle, and `None` the first time it runs
    /// (#313).
    pub rerun: Option<RerunOrdinal>,
    /// Which session of the macrocycle this is. What an ordered list of them is
    /// ordered by; how it is rendered is the destination's business.
    pub ordinal: SessionOrdinal,
}

/// Something the destination has no way to state.
///
/// A value rather than an error, for the reason [`UnderivableSlot`] is one: the
/// rest of the session is still worth delivering, and the operator needs to know
/// which part of it did not arrive. What is *not* here is anything the
/// destination renders differently rather than loses — an effort target that
/// becomes a note is expressed, not omitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unexpressed {
    pub exercise: domain::gym::Exercise,
    pub reason: String,
}

/// What a destination did with a session.
#[derive(Debug, Clone)]
pub struct Delivered {
    /// What the destination called it. Opaque: see
    /// [`domain::prescription::delivery`].
    pub reference: DeliveryReference,
    /// What it was sent, fingerprinted — the same digest
    /// [`PrescriptionDestination::rendering`] would give for this session, so
    /// the next run can tell a current routine from a stale one (#343).
    pub rendering: RenderingDigest,
    pub unexpressed: Vec<Unexpressed>,
}

/// One act against a destination, and everything it left behind.
///
/// **Not a `Result`, because a failure and an answer are different questions**
/// (#124). A destination that refused the session still said something, and a
/// destination that accepted it can still answer in a shape we cannot read —
/// which is the case that cost two diagnoses in a day, and the case that used to
/// record least. Folding the reply into `Delivered` would keep it exactly where
/// it is least needed.
///
/// **The reply travels back through the port rather than being written by the
/// adapter.** A destination writing to a store would be one driven adapter
/// reaching for another, and what is worth recording is the use case's decision
/// rather than the adapter's.
#[derive(Debug)]
pub struct DeliveryAttempt {
    /// What the destination said, taken before anything interpreted it.
    ///
    /// `None` when there was nothing to take: a connection that never opened,
    /// or a request that failed before it was sent. Every other case has one,
    /// whether or not the status succeeded and whether or not the body parses.
    pub reply: Option<DestinationReply>,
    /// Whether the act itself worked out.
    pub outcome: Result<Delivered, DeliveryError>,
}

impl DeliveryAttempt {
    /// An act that never got as far as an answer.
    pub const fn unanswered(error: DeliveryError) -> Self {
        Self {
            reply: None,
            outcome: Err(error),
        }
    }

    /// An answer, and what we made of it.
    pub const fn answered(
        reply: DestinationReply,
        outcome: Result<Delivered, DeliveryError>,
    ) -> Self {
        Self {
            reply: Some(reply),
            outcome,
        }
    }
}

/// Where a prescription goes to be acted on.
///
/// The mirror of [`WorkoutEventSource`]: that one is where observations come
/// from, this is where intentions go. Named for the thing rather than the act,
/// so the adapter is a destination and `deliver` is what you do to it.
pub trait PrescriptionDestination {
    /// What this destination is called, bound at construction. The use case
    /// reads it from here rather than taking it as an argument, so a delivery
    /// cannot be recorded against a destination it did not go to.
    fn name(&self) -> &DestinationName;

    /// Put a session there that is not there yet.
    ///
    /// The [`DeliveryAttempt`] carries a [`DeliveryError`] if the destination is
    /// unreachable or refuses the session, and the destination's own answer
    /// beside it either way. An exercise it cannot state is not an error: it
    /// comes back in [`Delivered::unexpressed`].
    fn deliver(&self, session: &Deliverable) -> impl Future<Output = DeliveryAttempt> + Send;

    /// What this destination would make of the session, fingerprinted.
    ///
    /// **The question that tells a current routine from a stale one** (#343).
    /// Delivery used to treat the prescription in force holding the date's place
    /// as proof the destination was up to date, which holds only while the
    /// rendering never changes — and a rendering fix that lands after the
    /// session was sent left a broken routine on the operator's phone with
    /// nothing able to replace it.
    ///
    /// **Contacts nothing, so it can be asked on every run.** A destination
    /// that cannot render without resolving something remote leaves that part
    /// out of the digest rather than making a request: the digest answers what
    /// the routine *says*, and where it is filed is [`Delivered::reference`]'s
    /// business.
    ///
    /// # Errors
    ///
    /// [`DeliveryError`] if the session cannot be rendered at all, which is a
    /// defect in the rendering rather than anything the operator did.
    fn rendering(&self, session: &Deliverable) -> Result<RenderingDigest, DeliveryError>;

    /// Put a session in the place another one occupies, replacing it.
    ///
    /// **The second act, because a destination holds places and not just
    /// sessions** (decision 0022). A date's slot at a destination is occupied by
    /// whichever prescription was last delivered into it, and correcting a
    /// session replaces what is there rather than adding beside it — which is
    /// the whole difference between the operator finding one routine for Monday
    /// and finding two.
    ///
    /// The reference is returned rather than assumed unchanged. Every
    /// destination in prospect keeps it, but a destination that answers a
    /// replacement with a new identity is expressing something real, and
    /// discarding it here would leave the store pointing at a place that no
    /// longer exists.
    ///
    /// The attempt carries a [`DeliveryError`] as for
    /// [`PrescriptionDestination::deliver`], and additionally if the destination
    /// no longer holds `occupying` — which is not something to paper over by
    /// creating one, because the session the operator can see is the thing being
    /// reasoned about.
    fn replace(
        &self,
        session: &Deliverable,
        occupying: &DeliveryReference,
    ) -> impl Future<Output = DeliveryAttempt> + Send;
}

/// **Borrowed destinations are destinations.** A caller that needs to keep hold
/// of its destination — to ask a preview what it rendered — should not have to
/// choose between that and handing it to the use case.
impl<T: PrescriptionDestination + Sync> PrescriptionDestination for &T {
    fn name(&self) -> &DestinationName {
        (*self).name()
    }

    fn deliver(&self, session: &Deliverable) -> impl Future<Output = DeliveryAttempt> + Send {
        (*self).deliver(session)
    }

    fn rendering(&self, session: &Deliverable) -> Result<RenderingDigest, DeliveryError> {
        (*self).rendering(session)
    }

    fn replace(
        &self,
        session: &Deliverable,
        occupying: &DeliveryReference,
    ) -> impl Future<Output = DeliveryAttempt> + Send {
        (*self).replace(session, occupying)
    }
}

/// Who holds a date's place at a destination, and what is in it.
///
/// **A struct rather than a tuple, because the third fact is not like the other
/// two** (#343). Where the place is and who holds it are both identities; what
/// is in it is a fingerprint of contents, and a positional third element would
/// read as another name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occupant {
    /// Which prescription holds the place.
    pub prescription: PrescribedWorkoutId,
    /// What the destination calls the place.
    pub reference: DeliveryReference,
    /// What the destination was last told, where that is known.
    ///
    /// `None` for a delivery recorded before this build kept the digest, which
    /// is not the same as "nothing is there": the routine exists and what it
    /// says is simply not on record. Delivery treats it as stale, which is the
    /// safe reading — one `PUT` of a session that may already have been
    /// current, against a broken routine that would otherwise stay broken.
    pub rendering: Option<RenderingDigest>,
    /// Whether a workout names this place, which decides whether what is in it
    /// may be replaced (§ 12, decision 0021).
    ///
    /// **Answered here rather than by a second question to
    /// [`PrescriptionLifecycle::state_of`]**, for the reason `state_of` itself
    /// gives for asking both of its questions at once: two queries would let
    /// the answer change between them. The occupant and whether it has been
    /// performed are one fact about the place.
    ///
    /// Decision 0022 called this case unreachable, because the prescription in
    /// force holding the place meant the destination heard nothing. Comparing
    /// renderings makes it reachable, and the answer is the one 0022 assumed:
    /// a session the operator has done is not rewritten under them.
    pub performed: bool,
    /// When what is in the place was put there.
    pub delivered_at: Timestamp,
}

/// What has already been delivered, and where.
///
/// One table across destinations rather than one per destination — the opposite
/// of [`LandingStore`], and for a reason that is not an inconsistency: a landing
/// table is *shaped* by its stream, and a delivery record is the same three
/// columns whatever received it. So the destination is a key here rather than a
/// binding, and the use case supplies it from the destination it holds.
pub trait PrescriptionDeliveryStore {
    /// What this prescription was delivered as, if it has been.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn reference_for(
        &self,
        prescription: PrescribedWorkoutId,
        destination: &DestinationName,
    ) -> impl Future<Output = Result<Option<DeliveryReference>, StoreError>> + Send;

    /// Who holds a date's place at a destination, and what that place is called.
    ///
    /// **The question `deliver` actually asks** (decision 0022). "Has *this
    /// prescription* been delivered?" was the right question only while a date
    /// could have one prescription that mattered; once a correction supersedes
    /// a delivered session, the prescription in force has no record here while
    /// the destination is still holding its predecessor. Asking by prescription
    /// answers "no" and creates a second routine beside the first.
    ///
    /// A date has at most one occupant per destination, which is not an
    /// assumption but a consequence: a replacement moves the record rather than
    /// adding to it, so there is never a second row to choose between.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something
    /// unreadable.
    fn occupying(
        &self,
        date: Date,
        destination: &DestinationName,
    ) -> impl Future<Output = Result<Option<Occupant>, StoreError>> + Send;

    /// Record a delivery into a place nothing occupied.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn record(
        &self,
        prescription: PrescribedWorkoutId,
        destination: &DestinationName,
        reference: &DeliveryReference,
        rendering: &RenderingDigest,
        at: Timestamp,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Note that the place's occupant has been sent a different rendering.
    ///
    /// **The write the stale case needs, and not [`Self::record`]** (#343).
    /// `record` refuses to reconcile a second delivery of one prescription,
    /// because a silent overwrite there would leave an orphaned routine behind
    /// it. Nothing is orphaned here: the occupant does not change and the place
    /// is the one it already held, so what is restated is the rendering and
    /// when it was sent.
    ///
    /// The reference is taken rather than assumed, for the reason
    /// [`PrescriptionDestination::replace`] hands one back.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn record_rendering(
        &self,
        prescription: PrescribedWorkoutId,
        destination: &DestinationName,
        reference: &DeliveryReference,
        rendering: &RenderingDigest,
        at: Timestamp,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Hand a destination's place from the prescription that held it to the one
    /// that has replaced it.
    ///
    /// **The record moves rather than accumulating** (decision 0022). One row
    /// per place means every join on a reference stays unambiguous —
    /// `state_of`, `fulfilling` and the trigger that pins a performed session
    /// all keep working untouched, where two rows sharing a reference would
    /// make a single performed workout answer for both prescriptions.
    ///
    /// What is given up is the record that `from` was ever delivered. § 12.1
    /// permits it: a published prescription is cheap, and withdrawing it means
    /// removing the session at the destination — which is what the replacement
    /// has just done.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable, or refuses the hand-over
    /// because a workout names the reference — a performed session is not
    /// replaced, and the schema is where that is enforced.
    fn hand_over(
        &self,
        from: PrescribedWorkoutId,
        to: PrescribedWorkoutId,
        destination: &DestinationName,
        reference: &DeliveryReference,
        rendering: &RenderingDigest,
        at: Timestamp,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Keep what the destination answered, whatever it was.
    ///
    /// **Every attempt, not every delivery** (#124). A reply is recorded before
    /// anything decides whether the act succeeded, so a refusal and a success
    /// nobody could parse both leave one — and a prescription delivered, failed
    /// and delivered again leaves three. That is why this is append-only and
    /// keyed by nothing the delivery record is keyed by: a failed create has no
    /// delivery row to hang off, and it is precisely the case worth keeping.
    ///
    /// Called with the prescription and destination it was answering, which is
    /// what makes it retrievable afterwards.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn record_reply(
        &self,
        prescription: PrescribedWorkoutId,
        destination: &DestinationName,
        reply: &DestinationReply,
        at: Timestamp,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// What a delivery did to the destination's place for the date.
///
/// **Three acts rather than two flags** (#343). `freshly_delivered` and
/// `replaced` said this between them until a replacement that keeps the place's
/// occupant became possible, and that case is indistinguishable from a first
/// delivery in both of them — "sent, superseding nothing" — while being the
/// opposite thing to tell the operator. One created a routine; the other
/// rewrote the one already on their phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placed {
    /// Nothing held the place. A routine was created.
    Created,
    /// The place was held and what is in it has been replaced.
    ///
    /// `superseding` names the prescription that lost the place, and is `None`
    /// when the occupant did not change and only its rendering did — the same
    /// session, as this build renders it.
    ///
    /// Reported either way because the operator's phone changed under them:
    /// the routine they may already have opened now says something else, and
    /// that is worth a line whatever else the command prints.
    Replaced {
        superseding: Option<PrescribedWorkoutId>,
    },
    /// The place already held this session, rendered exactly this way, so the
    /// destination heard nothing. The output side of the same idempotence
    /// [`PrescribedWorkoutStore::issued_for`] gives issuing.
    Unchanged,
}

/// What a delivery amounted to.
#[derive(Debug, Clone)]
pub struct Delivery {
    pub reference: DeliveryReference,
    pub destination: DestinationName,
    pub ordinal: SessionOrdinal,
    /// Which of the three acts this was.
    pub placed: Placed,
    /// Empty on a session the destination could state in full.
    pub unexpressed: Vec<Unexpressed>,
}

/// Put the prescription for a date where the operator trains from.
pub trait PrescriptionDeliverer {
    /// Deliver what was issued for `date`.
    ///
    /// Takes no prescription: what is in force for a date is derived, exactly as
    /// it is for [`WorkoutPrescriber::prescribe`], and passing one would let a
    /// caller deliver a superseded session.
    ///
    /// # Errors
    ///
    /// [`DeliveryError`] if nothing is issued for the date, the destination is
    /// unreachable, or the store is unavailable.
    fn deliver(&self, date: Date) -> impl Future<Output = Result<Delivery, DeliveryError>> + Send;
}

// --- The operator's week ----------------------------------------------------
//
// **Operator-level, not programme-level.** A schedule is a fact about a life,
// and every discipline reads it while none owns it. Nothing here allocates a
// slot to anything: which of the operator's evenings the gym may use is
// planning, and planning waits.

/// Where the school and public holidays come from.
///
/// **Read as last served** (#809): both are facts about the world (#181), set
/// by the school and by the government, and only their current value is kept
/// (§ 14). A run asks whether either has changed; reading them asks nothing.
/// One source may know only one kind, and [`Holidays::and`] is where two meet.
pub trait HolidayCalendar {
    /// Every holiday the source currently publishes.
    ///
    /// # Errors
    ///
    /// [`SourceError`] if the source is unreachable or serves something this
    /// adapter cannot read.
    fn holidays(&self) -> impl Future<Output = Result<Holidays, SourceError>> + Send;
}

/// What a calendar's publisher served, and what to ask it with next time to
/// learn whether it has changed (#809).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served {
    pub body: String,
    /// The publisher's `ETag`, asked with `If-None-Match`.
    pub etag: Option<String>,
    /// The publisher's `Last-Modified`, asked with `If-Modified-Since`.
    pub last_modified: Option<String>,
}

/// A calendar as it was last served, and when its publisher was last asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub served: Served,
    pub asked: Timestamp,
}

/// The body that sets a calendar, asked whether it has changed (#809).
///
/// **The source declares a change** (`Changed::Declared`): it is asked with
/// what it last served, and a publisher that has nothing new says so.
pub trait CalendarPublisher {
    /// What it serves now, or `None` where it answers that nothing has changed
    /// since `kept`. A body it serves is one this adapter can read.
    ///
    /// # Errors
    ///
    /// [`SourceError`] if it is unreachable or serves something unreadable.
    fn served_since(
        &self,
        kept: Option<&Served>,
    ) -> impl Future<Output = Result<Option<Served>, SourceError>> + Send;
}

/// Each calendar as it was last served (§ 14: the current value, nothing
/// more).
pub trait CalendarStore {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn kept(
        &self,
        calendar: Calendar,
    ) -> impl Future<Output = Result<Option<Kept>, StoreError>> + Send;

    /// The last date what is kept of `calendar` publishes, or `None` where
    /// none is kept or what is kept publishes no date that can be read.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn published_to(
        &self,
        calendar: Calendar,
    ) -> impl Future<Output = Result<Option<Date>, StoreError>> + Send;

    /// Keep what `calendar`'s publisher served when asked at `asked`, in place
    /// of what it served before.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn keep(
        &self,
        calendar: Calendar,
        served: &Served,
        asked: Timestamp,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Its publisher was asked at `asked` and said nothing has changed.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn unchanged(
        &self,
        calendar: Calendar,
        asked: Timestamp,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// Everything the operator has said about their week.
pub trait DiaryStore {
    /// The whole diary: every ordinary pattern, and every alteration that
    /// departs from one.
    ///
    /// **Whole rather than by date**, unlike [`MesocycleStore::on`]. `Diary`
    /// owns the rule that resolves a date — the week in force, as amended by
    /// any alteration covering it — and answering a date here would put that rule in
    /// a second place, where the two could disagree.
    ///
    /// An empty diary is a real state: a machine on which nobody has said
    /// anything about their week yet.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something
    /// unreadable.
    fn diary(&self) -> impl Future<Output = Result<Diary, StoreError>> + Send;
}

/// Record what the operator has said about their week.
///
/// Split from [`DiaryStore`] for the reason the landing ports are split: a
/// reader is what almost everything needs, and a capability nothing but
/// authoring uses should not be reachable from everything that reads.
pub trait DiaryAuthor {
    /// Record an ordinary pattern, in force from its own date.
    ///
    /// Not an update: a pattern is superseded by a later one existing, so this
    /// only ever adds. Re-stating a pattern already in force from that date
    /// replaces it, which is a correction rather than a succession.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn record_pattern(
        &self,
        schedule: &TrainingPattern,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Record an alteration — a run of days that departs from the pattern.
    ///
    /// Keyed on the day it starts, so re-stating the one that begins on the
    /// 14th corrects it rather than recording a second.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn record_alteration(
        &self,
        alteration: &Alteration,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Record an illness, open or ended.
    ///
    /// Keyed on the day it began, so ending one is recording it again with
    /// the day he was better.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn record_illness(
        &self,
        illness: &Illness,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Record a skip — the rest of a window the operator will not train in.
    ///
    /// Only ever adds: a second skip of the same window is a correction, and
    /// [`Diary::skipped_until`] reads the latest.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn record_skip(&self, skip: &Skip) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// What the operator has reported drinking, and the drinks of his own he has
/// named (#873).
pub trait DrinkingStore {
    /// Every day with an entry, earliest first.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something
    /// unreadable.
    fn days(&self) -> impl Future<Output = Result<Vec<Day>, StoreError>> + Send;

    /// His own drinks, by name.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something
    /// unreadable.
    fn own_drinks(&self) -> impl Future<Output = Result<Vec<OwnDrink>, StoreError>> + Send;
}

/// Record what the operator reports drinking.
///
/// Split from [`DrinkingStore`] as [`DiaryAuthor`] is from [`DiaryStore`].
pub trait DrinkingAuthor {
    /// Record a day, replacing what was said about it before.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn record_day(&self, day: &Day) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Remove a day's entry, which leaves it a day with no alcohol.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn remove_day(&self, date: Date) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Record one of his own drinks, replacing one of the same name.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn record_own_drink(
        &self,
        drink: &OwnDrink,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// What a source's recordings say about the devices that made them (#427).
///
/// **A translation of what has landed, on demand.** Nothing is stored: the
/// baseline moves forward as recordings arrive, and re-derives from raw
/// exactly (§ 7).
pub trait RecordedDevices {
    /// Every device every recording names, once per recording.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something
    /// unreadable.
    fn sightings(
        &self,
    ) -> impl Future<Output = Result<Vec<domain::device::Sighting>, StoreError>> + Send;
}

/// Which days a wrist device was worn (#427).
pub trait WearRecord {
    /// Every day the account holds, and whether anything was worn on it.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable or holds something
    /// unreadable.
    fn wear(&self) -> impl Future<Output = Result<domain::device::Wear, StoreError>> + Send;
}

/// Two sources' records, read as one: Garmin's recordings and Peloton's
/// account.
impl<A, B> RecordedDevices for (A, B)
where
    A: RecordedDevices + Sync,
    B: RecordedDevices + Sync,
{
    async fn sightings(&self) -> Result<Vec<domain::device::Sighting>, StoreError> {
        let mut sightings = self.0.sightings().await?;
        sightings.extend(self.1.sightings().await?);
        Ok(sightings)
    }
}
// --- What each derived layer was derived from (#468) -----------------------

/// What a derived layer was a function of, as the store states it cheaply: how
/// far each input reaches, never the inputs themselves.
///
/// **Reconstructible state, which § II governs not at all.** Losing it costs a
/// derivation of every layer, never a fact, so it is compared and nothing else:
/// a layer whose inputs read the same as when it was derived is the layer a
/// derivation would write again (§ II, "identical to a full re-derivation").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedFrom(String);

impl From<String> for DerivedFrom {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl DerivedFrom {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One of the canonical layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CanonicalLayer {
    Gym,
    Cycling,
    WeighIns,
}

impl CanonicalLayer {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Gym => "gym",
            Self::Cycling => "cycling",
            Self::WeighIns => "weigh-ins",
        }
    }

    /// Which canonicalisation this is, raised whenever what it produces from
    /// the same normalised layer changes (#606), as [`Translator::VERSION`] is
    /// for a stream.
    pub const fn version(self) -> u32 {
        match self {
            Self::Gym | Self::Cycling | Self::WeighIns => 1,
        }
    }
}

/// What each layer standing in the store was derived from.
pub trait DerivationLedger {
    /// What the stream's normalised layer was derived from: the inputs of the
    /// derivation that wrote it, which is its latest success. `None` where that
    /// derivation recorded none, as one started by hand does.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn normalised(
        &self,
        stream: &LandingStream,
    ) -> impl Future<Output = Result<Option<DerivedFrom>, StoreError>> + Send;

    /// Whether the stream's normalised layer has ever been derived, by a run
    /// or by hand: one never derived is empty, which is a version (#830).
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn ever_normalised(
        &self,
        stream: &LandingStream,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn record_normalised(
        &self,
        run: NormalisationRunId,
        from: &DerivedFrom,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn canonical(
        &self,
        layer: CanonicalLayer,
    ) -> impl Future<Output = Result<Option<DerivedFrom>, StoreError>> + Send;

    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn record_canonical(
        &self,
        layer: CanonicalLayer,
        from: &DerivedFrom,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// How many times a node that nothing derives has been written (#805).
///
/// **Of an input, not a layer.** A derived layer is versioned by the
/// [`DerivationLedger`]; the plan, the diary and the rest are written by the
/// operator or kept as a source last served them, and this counts the writes.
/// A node never written is at revision zero.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Revision(u64);

impl From<u64> for Revision {
    fn from(count: u64) -> Self {
        Self(count)
    }
}

impl Revision {
    pub const fn value(self) -> u64 {
        self.0
    }
}

/// Where each node that nothing derives stands (#805).
pub trait Revisions {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn revision(
        &self,
        node: &crate::graph::Node,
    ) -> impl Future<Output = Result<Revision, StoreError>> + Send;
}

/// Every normalised layer this build derives, whichever streams a run fetches.
///
/// **All of them** (the operator, 2026-10-18: *"everything that's needed for
/// the metrics and prescribing"*), so a stream landed from the command line is
/// derived by the next run that sees it moved.
pub trait NormalisedLayers {
    /// Every stream with a normalised layer, in the order they are derived.
    fn streams(&self) -> Vec<LandingStream>;

    /// What the stream's layer would be derived from now: how far its raw
    /// reaches, the corrections in force, and the declared zone.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn inputs(
        &self,
        stream: &LandingStream,
    ) -> impl Future<Output = Result<DerivedFrom, StoreError>> + Send;

    /// # Errors
    ///
    /// [`NormalisationError`] if the derivation fails.
    fn normalise(
        &self,
        stream: &LandingStream,
    ) -> impl Future<Output = Result<NormalisationSummary, NormalisationError>> + Send;
}

/// The newest day a stream holds an observation for, in that observation's
/// own zone.
pub trait NewestObservation {
    /// # Errors
    ///
    /// [`StoreError`] if the store is unavailable.
    fn newest_day(&self) -> impl Future<Output = Result<Option<Date>, StoreError>> + Send;
}

#[cfg(test)]
mod tests {
    use domain::landing::{LandingRecordId, SourceRecordId};
    use domain::normalised::{Refusal, RefusalKind, RefusalLocus, RefusalReason};

    use super::RefusalReport;

    fn refused(record: &str, reason: RefusalReason) -> Refusal {
        Refusal {
            landed_as: LandingRecordId::FIRST,
            source_record_id: SourceRecordId::try_from(record).expect("a source record id"),
            locus: RefusalLocus::Record,
            exercise: None,
            reason,
        }
    }

    fn cycling() -> RefusalReason {
        RefusalReason::Unmodelled {
            detail: "cycling".to_owned(),
        }
    }

    fn movement(term: &str) -> RefusalReason {
        RefusalReason::UnguessableMovement {
            term: term.to_owned(),
        }
    }

    /// A reason given many times is one entry, counted, and keeps every record
    /// that gave it; kinds come in their order and, within one, the commonest
    /// reason first (#296).
    #[test]
    fn refusals_are_counted_by_reason_and_keep_their_records() {
        let report = RefusalReport {
            derived_at: None,
            refusals: vec![
                refused("ride-1", cycling()),
                refused("set-1", movement("EZ_BAR_PULLOVER")),
                refused("ride-2", cycling()),
                refused("gym-1", RefusalReason::NoSetsInEntry),
                refused("set-2", movement("PLANK_WITH_OBLIQUE_CRUNCH")),
                refused("ride-3", cycling()),
                refused("set-3", movement("PLANK_WITH_OBLIQUE_CRUNCH")),
            ],
        };

        let grouped: Vec<(RefusalKind, String, Vec<String>)> = report
            .by_reason()
            .iter()
            .map(|entry| {
                (
                    entry.kind(),
                    entry.reason().to_string(),
                    entry
                        .refusals()
                        .map(|refusal| refusal.source_record_id.to_string())
                        .collect(),
                )
            })
            .collect();

        let expected: Vec<(RefusalKind, String, Vec<String>)> = vec![
            (
                RefusalKind::WrongData,
                RefusalReason::NoSetsInEntry.to_string(),
                vec!["gym-1".to_owned()],
            ),
            (
                RefusalKind::Unmodelled,
                cycling().to_string(),
                vec![
                    "ride-1".to_owned(),
                    "ride-2".to_owned(),
                    "ride-3".to_owned(),
                ],
            ),
            (
                RefusalKind::Unmodelled,
                movement("PLANK_WITH_OBLIQUE_CRUNCH").to_string(),
                vec!["set-2".to_owned(), "set-3".to_owned()],
            ),
            (
                RefusalKind::Unmodelled,
                movement("EZ_BAR_PULLOVER").to_string(),
                vec!["set-1".to_owned()],
            ),
        ];
        assert_eq!(grouped, expected);

        let counted: usize = report.by_reason().iter().map(super::ByReason::count).sum();
        assert_eq!(counted, report.refusals.len(), "no refusal is dropped");
    }
}
