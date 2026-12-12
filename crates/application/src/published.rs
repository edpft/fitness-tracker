//! Turning a published cycling programme into mesocycles the plan can hold.
//!
//! **Shared by the `plan` wizard and by committing the next mesocycle** (#397).
//! Both read a programme through [`PublishedProgrammes`](crate::PublishedProgrammes)
//! and author part of it. Which part is the programme's to say, through
//! [`MesocycleProvider`](domain::provider::MesocycleProvider) (#794); this
//! builds what it says into rides and gives each its role, so the two cannot
//! disagree about it.

use std::collections::BTreeMap;

use domain::{
    cycling::{
        CyclingMesocycle, CyclingMicrocycle, CyclingProgramme, CyclingProvenance, PlannedRide,
        ProvidedWeek, PublishedCell, SessionPosition, UnreadableSession, Week,
    },
    macrocycle::{Chain, Cycling, Whole},
    planner::{Relative, SessionRole},
    provider::PublishedAt,
    sequence::NonEmpty,
};
use jiff::civil::{Date, Weekday};

use crate::{PublishedCycling, SourceError};

impl PublishedCycling {
    /// The published programme a cycling mesocycle is taken from, where it is
    /// one: a hold and a recovery mesocycle are given by whoever is in force.
    #[must_use]
    pub const fn of(cycling: Cycling) -> Option<Self> {
        match cycling {
            Cycling::Base1
            | Cycling::Base2
            | Cycling::Selection {
                of: Whole::Base, ..
            } => Some(Self::Base),
            Cycling::Build => Some(Self::Build),
            Cycling::Peak1
            | Cycling::Peak2
            | Cycling::Selection {
                of: Whole::Peak, ..
            } => Some(Self::Peak),
            Cycling::Hold { .. } | Cycling::Recovery => None,
        }
    }

    /// The programmes a chain reads, in the order it runs them: Base and
    /// Build for Base → Build, Build and Peak for Build → Peak.
    #[must_use]
    pub fn read_by(chain: Chain) -> Vec<Self> {
        let mut read: Vec<Self> = Vec::new();
        for programme in chain.mesocycles().into_iter().filter_map(Self::of) {
            if !read.contains(&programme) {
                read.push(programme);
            }
        }
        read
    }
}

/// The harder session of a week: the shorter one, and the one a test replaces.
pub const HARDER: SessionRole = SessionRole::new(Relative::Higher, Relative::Lower);
/// The easier one.
pub const EASIER: SessionRole = SessionRole::new(Relative::Lower, Relative::Higher);

/// Why a published programme would not make a mesocycle.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BuildError {
    /// The week has fewer riding days than the answer has rides.
    #[error(
        "the schedule gives cycling {days} day(s) a week and this answer rides {rides}; \
         record the week the block is trained in first"
    )]
    TooFewDays { days: usize, rides: usize },
    #[error(transparent)]
    Source(#[from] SourceError),
    /// What was built is not a mesocycle the domain accepts.
    #[error("{detail}")]
    Unbuildable { detail: String },
}

fn unbuildable(error: &impl std::fmt::Display) -> BuildError {
    BuildError::Unbuildable {
        detail: error.to_string(),
    }
}

/// Turn an answer into a mesocycle the plan can hold.
///
/// **Both axes are renumbered from one and both keep their provenance.** An
/// answer of µ1-2-4-5 by sessions 1+3 authors four microcycles of two rides, and
/// each says which published microcycle and which published session it came
/// from. A doubled week is two microcycles that say the same. The operator rides a first and a second session in the week; that they
/// are the published first and third is a fact about where they were taken from,
/// not what to call them.
///
/// **A ride's role is read off its length, not off its published order.** The
/// shorter of the week's rides is the higher-intensity one — that is what the
/// pairing means (issue #177) — and it is what places it in the week: the
/// harder, shorter slot rather than the longer one. Peloton puts the FTP test
/// second in Build's test week, which by published order would land it on
/// the Sunday; it is the shortest ride of that week, so it goes to the
/// Wednesday. The operator, 2026-09-19: *"it does make more sense for the
/// cycling test to keep the shorter / harder cycling slot on the Wednesday"*.
///
/// **A tie goes to the earlier session.** Two rides of exactly equal length
/// satisfy the rule whichever way round the roles go (the operator,
/// 2026-09-20), so the position break picks one and both are valid.
///
/// # Errors
///
/// [`BuildError`] if the week has too few riding days, if a cell asked for was
/// not read or does not make a ride, or if the result is not a mesocycle.
pub fn build(
    start: Date,
    read: &CyclingProgramme,
    chosen: &[Week],
    riding_days: &[Weekday],
) -> Result<CyclingMesocycle, BuildError> {
    let mut weeks = Vec::with_capacity(chosen.len());
    for Week {
        microcycle: number,
        sessions,
    } in chosen
    {
        let mut week = Vec::with_capacity(sessions.len());
        for session in sessions {
            let cell = read.cells.get(&(*number, *session)).ok_or_else(|| {
                BuildError::Source(SourceError::Malformed {
                    detail: format!(
                        "nothing was read for {} µ{number} session {session}",
                        read.from.name()
                    ),
                })
            })?;
            let at = PublishedAt::new(*number, *session).map_err(|error| unbuildable(&error))?;
            week.push((cell, Some(at)));
        }
        weeks.push(week);
    }
    built(
        CyclingProvenance::Provided(read.from.clone()),
        start,
        &weeks,
        riding_days,
    )
}

/// `weeks` of a week the programme gives whole, recorded as that kind of week
/// of it and not as microcycles of it (#336, #794): `provenance` says which
/// kind.
///
/// # Errors
///
/// [`BuildError`] as [`build`].
pub fn provided_week(
    provenance: CyclingProvenance,
    start: Date,
    week: &ProvidedWeek,
    weeks: usize,
    riding_days: &[Weekday],
) -> Result<CyclingMesocycle, BuildError> {
    let one: Vec<(&PublishedCell, Option<PublishedAt>)> =
        week.iter().map(|cell| (cell, None)).collect();
    built(provenance, start, &vec![one; weeks], riding_days)
}

/// The rides of `weeks`, under `provenance`: each cell with where it was
/// published, where the mesocycle is microcycles of the programme.
fn built(
    provenance: CyclingProvenance,
    start: Date,
    weeks: &[Vec<(&PublishedCell, Option<PublishedAt>)>],
    riding_days: &[Weekday],
) -> Result<CyclingMesocycle, BuildError> {
    let rides_a_week = weeks.first().map_or(0, Vec::len);
    if riding_days.len() < rides_a_week {
        return Err(BuildError::TooFewDays {
            days: riding_days.len(),
            rides: rides_a_week,
        });
    }

    let mut built = Vec::with_capacity(weeks.len());
    for week in weeks {
        let mut read_rides = Vec::with_capacity(week.len());
        for (ordinal, (cell, published)) in (1_usize..).zip(week) {
            // This programme's own numbering: the first ride of the week is
            // session one whichever published session it was taken from.
            let position = u8::try_from(ordinal)
                .ok()
                .and_then(|number| SessionPosition::new(number).ok())
                .ok_or_else(|| unbuildable(&"more rides than a week can hold"))?;
            let (ride, at) = cell.ride.clone().map_err(unreadable)?;
            read_rides.push((position, ride, at, *published));
        }

        let shortest = read_rides
            .iter()
            .min_by_key(|(position, ride, _, _)| (ride.total(), *position))
            .map(|(position, _, _, _)| *position);

        let mut rides = BTreeMap::new();
        for (position, ride, at, published) in read_rides {
            let role = if Some(position) == shortest {
                HARDER
            } else {
                EASIER
            };
            let planned = match published {
                Some(published) => PlannedRide::provided(ride, at, published, role),
                None => PlannedRide::assembled(ride, at, role),
            };
            rides.insert(position, planned);
        }
        built.push(CyclingMicrocycle::new(rides).map_err(|error| unbuildable(&error))?);
    }

    CyclingMesocycle::new(
        provenance,
        start,
        NonEmpty::new(built).map_err(|error| unbuildable(&error))?,
    )
    .map_err(|error| unbuildable(&error))
}

/// A cell whose classes did not make a ride, as the source's fault.
fn unreadable(error: UnreadableSession) -> BuildError {
    BuildError::Source(SourceError::Malformed { detail: error.0 })
}

/// A mesocycle whose last microcycle's harder ride is replaced by the FTP test.
///
/// Our Base 2 (the operator, 2026-09-25): published Base has no test of its
/// own, and Build opens from one.
///
/// **The replaced ride keeps its place in Base**: its published coordinate is
/// the session it stands in for, which is the way back to what was not ridden.
///
/// **The test is the publisher's** ([`CyclingProgramme::ftp_test`]), since
/// Base places none of its own.
///
/// # Errors
///
/// [`BuildError`] if the publisher has no FTP test, or the mesocycle has no
/// harder ride in its last week to replace.
pub fn ending_in_a_test(
    mesocycle: &CyclingMesocycle,
    programme: &CyclingProgramme,
) -> Result<CyclingMesocycle, BuildError> {
    let missing = |detail: &str| {
        BuildError::Source(SourceError::Malformed {
            detail: detail.to_owned(),
        })
    };
    let (ride, at) = programme
        .ftp_test
        .as_ref()
        .ok_or_else(|| missing(&format!("{} has no FTP test", programme.from.provider())))?
        .ride
        .clone()
        .map_err(unreadable)?;

    let count = mesocycle.duration_weeks();
    let mut weeks = Vec::with_capacity(count);
    for (index, week) in mesocycle.microcycles().iter().enumerate() {
        if index.saturating_add(1) < count {
            weeks.push(week.clone());
            continue;
        }
        let mut rides = week.rides().clone();
        let (position, replaced) = week
            .for_role(HARDER)
            .map(|(position, ride)| (position, ride.clone()))
            .ok_or_else(|| missing("Base's last week has no harder ride to replace"))?;
        let published = replaced
            .published()
            .ok_or_else(|| missing("Base's last week names no published session"))?;
        rides.insert(
            position,
            PlannedRide::provided(ride.clone(), at.clone(), published, HARDER),
        );
        weeks.push(CyclingMicrocycle::new(rides).map_err(|error| unbuildable(&error))?);
    }

    CyclingMesocycle::new(
        mesocycle.provenance().clone(),
        mesocycle.start(),
        NonEmpty::new(weeks).map_err(|error| unbuildable(&error))?,
    )
    .map_err(|error| unbuildable(&error))
}

#[cfg(test)]
mod tests {
    use domain::macrocycle::Chain;

    use crate::PublishedCycling;

    #[test]
    fn a_chain_reads_two_programmes_in_the_order_it_runs_them() {
        assert_eq!(
            PublishedCycling::read_by(Chain::BaseThenBuild),
            [PublishedCycling::Base, PublishedCycling::Build]
        );
        assert_eq!(
            PublishedCycling::read_by(Chain::BuildThenPeak),
            [PublishedCycling::Build, PublishedCycling::Peak]
        );
    }
}
