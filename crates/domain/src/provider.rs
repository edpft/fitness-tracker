//! Who provides what, and which part of it we took.
//!
//! **Provider is a relation, not a rung.** The operator, 2026-09-06:
//!
//! > "Peloton and SBS *are* **providers** of **programmes** in the world outside
//! > of this tool. However, within our tool, those same **programmes** are
//! > **providers** of **mesocycles**."
//!
//! So the same word is true twice, at two levels, and neither use is a mistake:
//!
//! ```text
//! Stronger By Science  provides  Squat 2x Int            → provides mesocycles
//! Peloton              provides  Build Your Power Zones  → provides mesocycles
//! ```
//!
//! What this module holds is the upper relation — an external programme and who
//! published it — together with which of its microcycles a mesocycle took. The
//! lower one is not a stored fact but an act, and [`MesocycleProvider`] is its
//! contract: what a programme gives a plan when asked (#794).
//!
//! **Not `cycling`'s, though that is where it started.** A `PublishedMicrocycle`
//! carried "which microcycle of which programme" from the day the cycling side
//! was authored, and the gym side carried nothing at all — it stored
//! `template = "sbs"`, which names the publisher of one chart and not the
//! programme. Both disciplines take mesocycles from external programmes, so the
//! record of that sits above both.

use std::fmt;

use crate::{
    newtype::string_name,
    sequence::{NonEmpty, TooShort},
};

/// The longest a published programme's name may be.
///
/// A terminal line, not a rule about naming: the name is printed beside a date
/// and a microcycle selection, and something longer than this wraps. Nothing
/// downstream depends on the value.
pub const MAX_PROGRAMME: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidProgrammeName {
    #[error("a programme's name must not be empty")]
    Empty,
    #[error("a programme's name must be at most {MAX_PROGRAMME} characters, and this is {length}")]
    TooLong { length: usize },
    #[error("a programme's name must be one line of printable text")]
    NotPrintable,
}

/// What a published programme is called: *Squat 2x Int*, *Peak Your Power
/// Zones*.
///
/// **The publisher's word, not ours.** It was this tool's own identity for an
/// authored programme until 2026-09-06, when identity moved up to the plan
/// ([`PlanName`](crate::plan::PlanName)) and the only names left below it were
/// the ones somebody else chose. *Power Zone Build* being wrong here was a
/// transcription error rather than a naming decision, which is the difference.
///
/// **Free text, deliberately.** There is no catalogue of published programmes to
/// validate against, and inventing one would refuse the next programme the
/// operator wants to run. The rules that do exist are the ones a label has to
/// satisfy to be comparable at all: surrounding whitespace is trimmed rather
/// than rejected, so that two transcriptions of one title cannot become two
/// programmes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProgrammeName(String);

impl TryFrom<String> for ProgrammeName {
    type Error = InvalidProgrammeName;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(InvalidProgrammeName::Empty);
        }
        let length = trimmed.chars().count();
        if length > MAX_PROGRAMME {
            return Err(InvalidProgrammeName::TooLong { length });
        }
        if trimmed.chars().any(char::is_control) {
            return Err(InvalidProgrammeName::NotPrintable);
        }
        Ok(Self(trimmed.to_owned()))
    }
}

string_name!(ProgrammeName, InvalidProgrammeName);

impl ProgrammeName {
    /// A name this build holds, as a literal. Every caller passes one that
    /// [`TryFrom`] accepts, which `published_sbs_names_are_valid` in `prescription::sbs` checks.
    pub(crate) fn held(name: &'static str) -> Self {
        Self(name.to_owned())
    }
}

/// The longest a provider's name may be.
///
/// A terminal line rather than a rule about naming, as [`ProgrammeName`]'s is.
pub const MAX_PROVIDER: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidProvider {
    #[error("a provider's name must not be empty")]
    Empty,
    #[error("a provider's name must be at most {MAX_PROVIDER} characters, and this is {length}")]
    TooLong { length: usize },
    #[error("a provider's name must be one line of printable text")]
    NotPrintable,
}

/// Who published a programme: *Stronger By Science*, *Peloton*.
///
/// **Free text, as [`ProgrammeName`] is.** There is no list of publishers to
/// validate against and inventing one would refuse the next programme the
/// operator wants to run.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Provider(String);

impl Provider {
    /// A publisher this build holds, as a literal; see [`ProgrammeName::held`].
    pub(crate) fn held(name: &'static str) -> Self {
        Self(name.to_owned())
    }
}

impl TryFrom<String> for Provider {
    type Error = InvalidProvider;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(InvalidProvider::Empty);
        }
        let length = trimmed.chars().count();
        if length > MAX_PROVIDER {
            return Err(InvalidProvider::TooLong { length });
        }
        if trimmed.chars().any(char::is_control) {
            return Err(InvalidProvider::NotPrintable);
        }
        Ok(Self(trimmed.to_owned()))
    }
}

string_name!(Provider, InvalidProvider);

/// A programme published outside this tool: *Squat 2x Int*, *Build Your Power
/// Zones*.
///
/// **The provider travels with it**, because "Build Your Power Zones" alone does
/// not say who published it and two providers may one day use one title. It is
/// not on the plan or on the discipline: a plan's cycling side could take one
/// mesocycle from Peloton and the next from somewhere else, and nothing in the
/// model should have to be rewritten when it does.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExternalProgramme {
    provider: Provider,
    name: ProgrammeName,
}

impl ExternalProgramme {
    pub const fn new(provider: Provider, name: ProgrammeName) -> Self {
        Self { provider, name }
    }

    pub const fn provider(&self) -> &Provider {
        &self.provider
    }

    pub const fn name(&self) -> &ProgrammeName {
        &self.name
    }
}

impl fmt::Display for ExternalProgramme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name)
    }
}

/// Where in a published programme one session came from.
///
/// **One coordinate, not two fields.** "µ5 session 3" locates a session in a
/// published programme, and the two numbers are meaningless apart: a session
/// ordinal with no microcycle names nothing. Carrying them separately made
/// each of them independently optional, and a ride that knew its session but
/// not its week was a state nothing refused (§ 24).
///
/// **The published numbering, never ours.** An answer of µ1-2-4-5 keeps the
/// numbers the programme itself uses, so the third microcycle here says 5. It
/// is the way back to what was not chosen: a re-authoring that wants the week's
/// third session knows which microcycle of which programme to ask for.
///
/// **Absent for a mesocycle nobody published.** A holding week (#180) is
/// assembled from classes chosen one at a time, and there is no programme to
/// be the fifth microcycle of. That is why this is carried as an `Option` on a
/// ride rather than as a number every ride must invent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PublishedAt {
    microcycle: u32,
    session: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvalidPublishedAt {
    #[error("a published programme's microcycles count from one, so there is no microcycle 0")]
    ZeroMicrocycle,
    #[error("a published microcycle's sessions count from one, so there is no session 0")]
    ZeroSession,
}

impl PublishedAt {
    /// # Errors
    ///
    /// [`InvalidPublishedAt`] where either number counts from zero. A
    /// publisher numbering from one is not an assumption: it is what every
    /// programme this build reads does, and a zero here would be a
    /// transcription error rather than an unusual programme.
    pub const fn new(microcycle: u32, session: u32) -> Result<Self, InvalidPublishedAt> {
        if microcycle == 0 {
            return Err(InvalidPublishedAt::ZeroMicrocycle);
        }
        if session == 0 {
            return Err(InvalidPublishedAt::ZeroSession);
        }
        Ok(Self {
            microcycle,
            session,
        })
    }

    /// Which microcycle of the published programme.
    pub const fn microcycle(self) -> u32 {
        self.microcycle
    }

    /// Which session of that microcycle.
    pub const fn session(self) -> u32 {
        self.session
    }
}

impl fmt::Display for PublishedAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "µ{} session {}", self.microcycle, self.session)
    }
}

/// Which microcycles of which external programme a mesocycle is.
///
/// **The published numbering, never ours.** An answer of µ1-2-4-5 keeps the four
/// numbers the programme itself uses, so the third microcycle here says 4. That
/// is the way back to what was not chosen: a re-authoring that wants the week's
/// third session knows which microcycle of which programme to ask for.
///
/// **A week may be taken more than once.** The operator, 2026-11-09, on six
/// weeks of the gym taken from two cycles of a four-week chart (#732): *"One of
/// the key points of what we're trying to do is take published programmes and
/// adapt them to my preferences and circumstances."* So 1-2-3-2-3-4 is a
/// selection as much as 1-2-4-5 is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvidedFrom {
    programme: ExternalProgramme,
    microcycles: NonEmpty<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidProvision {
    #[error("a mesocycle is at least one microcycle of the programme it came from")]
    NoMicrocycles,
    #[error("a published programme's microcycles count from one, so there is no microcycle 0")]
    ZeroMicrocycle,
}

impl From<TooShort> for InvalidProvision {
    fn from(_: TooShort) -> Self {
        Self::NoMicrocycles
    }
}

impl ProvidedFrom {
    /// # Errors
    ///
    /// [`InvalidProvision`] for no microcycles, or a microcycle numbered zero.
    pub fn new(
        programme: ExternalProgramme,
        microcycles: Vec<u32>,
    ) -> Result<Self, InvalidProvision> {
        if microcycles.contains(&0) {
            return Err(InvalidProvision::ZeroMicrocycle);
        }
        Ok(Self {
            programme,
            microcycles: NonEmpty::new(microcycles)?,
        })
    }

    pub const fn programme(&self) -> &ExternalProgramme {
        &self.programme
    }

    pub fn microcycles(&self) -> impl Iterator<Item = u32> + '_ {
        self.microcycles.iter().copied()
    }

    /// The same microcycles of another programme: a secondary lift's, run in
    /// step with the primary's (#973).
    #[must_use]
    pub fn of(&self, programme: ExternalProgramme) -> Self {
        Self {
            programme,
            microcycles: self.microcycles.clone(),
        }
    }
}

impl fmt::Display for ProvidedFrom {
    /// `micros 1-2-4-5`, and `micro 5` for one.
    ///
    /// The programme is not printed here: it is a column of its own everywhere
    /// this appears, and repeating it would print *Build Your Power Zones* twice
    /// on one line.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let numbers: Vec<String> = self.microcycles.iter().map(ToString::to_string).collect();
        if numbers.len() == 1 {
            write!(f, "micro {}", numbers.join("-"))
        } else {
            write!(f, "micros {}", numbers.join("-"))
        }
    }
}

/// A programme, as a provider of mesocycles: what it gives a plan.
///
/// **The lower relation of the module doc, as a contract.** The operator,
/// 2026-12-01: *"a mesocycle provider, be that a Peloton programme, an SBS
/// chart, or something we build provides a test week in the same way that it
/// needs to provide a mesocycle. This is the sort of thing that should be part
/// of the trait contract."* So a programme that cannot say all three does not
/// compile as one.
///
/// **One implementation per programme, never per publisher.** *Squat 2x Int* is
/// one and *Build Your Power Zones* another; Stronger By Science and Peloton
/// are names in the record (operator, 2026-12-01: *"SBS is to Squat 2x Int as
/// Peloton is to Build, Peak, and Base"*).
///
/// **The two standalone weeks are the programme's to choose** (operator,
/// 2026-11-12): which of its weeks is a test or a recovery week is its
/// business, and the record names the kind of week and the programme rather
/// than a microcycle of it.
pub trait MesocycleProvider {
    /// One week of its sessions.
    type Week;
    /// One mesocycle of it, in the shape asked for.
    type Mesocycle;

    /// Which programme this is, and who published it.
    fn programme(&self) -> &ExternalProgramme;

    /// Its mesocycles, each asked for `weeks` microcycles of `sessions`: in the
    /// programme's order, and only those that can answer.
    fn mesocycles(&self, weeks: usize, sessions: usize) -> Vec<Self::Mesocycle>;

    /// The week it gives a plan to test in: `None` where it cannot make one of
    /// `sessions`.
    fn test_week(&self, sessions: usize) -> Option<Self::Week>;

    /// The week it gives a plan to recover in (#336): `None` where it cannot
    /// make one of `sessions`.
    fn recovery_week(&self, sessions: usize) -> Option<Self::Week>;
}
