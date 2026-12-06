//! A published cycling programme, as a provider of mesocycles.
//!
//! **Whole, in the domain** (#794). Its grid of zone profiles was here and its
//! rides were not, so which of its weeks it tests or recovers in could only be
//! decided above the domain, and the choice of Build's fifth week as a test
//! week ended up in the Peloton adapter as a programme of its own. What the
//! adapter hands over now is data: the grid, each cell's ride, which classes
//! measure FTP, and the publisher's FTP test.

use std::collections::BTreeMap;

use crate::{
    cycling::{
        CyclingSession, RideVenue,
        shape::{Answer, PublishedProgramme},
    },
    provider::{ExternalProgramme, MesocycleProvider},
    sequence::NonEmpty,
};

/// A cell whose classes do not make a ride, and why.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct UnreadableSession(pub String);

/// One session of a published programme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedCell {
    /// The session it prescribes and where it is ridden, or why the classes
    /// placed there do not make one.
    ///
    /// **Per cell, not per programme.** A programme is read whole and authored in
    /// part, so a cell nobody takes must not stop the rest being authored.
    pub ride: Result<(CyclingSession, NonEmpty<RideVenue>), UnreadableSession>,
    /// Whether a class placed here measures FTP. The class says so, not the
    /// programme.
    pub measures_ftp: bool,
}

/// One published cycling programme, read in full.
#[derive(Debug, Clone)]
pub struct CyclingProgramme {
    /// Who published it, and under what name.
    pub from: ExternalProgramme,
    /// What it trains, as the grid of zone profiles a mesocycle is asked for.
    pub grid: PublishedProgramme,
    /// Each `(microcycle, session)` it places, as a ride that can be authored.
    pub cells: BTreeMap<(u32, u32), PublishedCell>,
    /// The publisher's FTP test, for a programme that places none of its own:
    /// Peloton's warm-up and test pair. `None` where the publisher has none.
    pub ftp_test: Option<PublishedCell>,
}

/// One mesocycle of a programme, and what it answers when asked for a smaller
/// shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Offered {
    /// Which of the programme's mesocycles, from zero.
    pub index: usize,
    /// How many microcycles it publishes.
    pub own: usize,
    pub answer: Option<Answer>,
}

/// A week a programme gives a plan whole: its rides, in published order.
///
/// **No published coordinates** (#336, #794): a test or a recovery week is
/// recorded as that kind of week of the programme, never as a microcycle of it.
pub type ProvidedWeek = Vec<PublishedCell>;

impl CyclingProgramme {
    /// Whether any of `sessions` ridden in `microcycle` measures FTP.
    ///
    /// **The class says so, not the programme.** Peloton marks the test rides
    /// themselves, which is what makes this answerable for a microcycle chosen
    /// out of the middle of a programme.
    #[must_use]
    pub fn measures(&self, microcycle: u32, sessions: &[u32]) -> bool {
        sessions.iter().any(|session| {
            self.cells
                .get(&(microcycle, *session))
                .is_some_and(|cell| cell.measures_ftp)
        })
    }

    /// `weeks` of the whole programme, as one answer (#732, #970).
    ///
    /// **Chosen across the programme's own mesocycles**, where
    /// [`MesocycleProvider::mesocycles`] asks each separately: after a lost week
    /// starts it again, the weeks left in the term are not what one of its
    /// halves holds. Its deloads fall where the closest composition puts them:
    /// the operator, 2026-12-06, *"9 weeks from 8 is really 4 weeks from 4 plus
    /// 5 weeks from 4. I don't think we necessarily have to drop the deload."*
    ///
    /// **No mesocycle changed twice before each is changed once**, then the
    /// closest composition. The operator, the same day: *"Ideally, we make no
    /// changes, if we have to, we make 1 change from 1 mesocycle, then 1 change
    /// from each mesocycle."* So ten weeks of Peak double a week of each half,
    /// where composition alone doubled two of Peak 2.
    #[must_use]
    pub fn selection(&self, weeks: usize, sessions: usize) -> Option<Answer> {
        let whole = self.grid.microcycles();
        let mesocycles = self.grid.mesocycles();
        self.grid
            .answer(&whole, weeks, sessions)
            .into_iter()
            .filter(|answer| self.tests_once(&whole, answer))
            .min_by_key(|answer| changes(&mesocycles, answer))
    }

    /// Whether an answer rides each week of `fitted` holding an FTP test once,
    /// with the test in it (#970): a programme that tests ends in its test
    /// however it is fitted, and never tests twice running.
    fn tests_once(&self, fitted: &[u32], answer: &Answer) -> bool {
        let sessions = self.grid.sessions();
        let testing: Vec<u32> = fitted
            .iter()
            .copied()
            .filter(|microcycle| self.measures(*microcycle, &sessions))
            .collect();
        testing.iter().all(|microcycle| {
            let ridden: Vec<&super::shape::Week> = answer
                .weeks
                .iter()
                .filter(|week| week.microcycle == *microcycle)
                .collect();
            matches!(ridden.as_slice(), [once] if self.measures(*microcycle, &once.sessions))
        })
    }

    /// Its first deload, as [`partition`](super::shape::partition) finds its mesocycles: the last
    /// microcycle of the first.
    fn first_deload(&self) -> Option<u32> {
        self.grid.mesocycles().first()?.last().copied()
    }

    /// The first `sessions` cells of `microcycle`, in published order, that
    /// `keep` keeps: `None` where it holds too few.
    fn cells_of(
        &self,
        microcycle: u32,
        sessions: usize,
        keep: impl Fn(u32) -> bool,
    ) -> Option<ProvidedWeek> {
        let week: ProvidedWeek = self
            .grid
            .sessions()
            .into_iter()
            .filter(|session| keep(*session))
            .filter_map(|session| self.cells.get(&(microcycle, session)).cloned())
            .take(sessions)
            .collect();
        (week.len() == sessions).then_some(week)
    }
}

/// How many weeks an answer drops or doubles in each of `mesocycles`, most
/// first: compared in order, the least is the most even spread (#970).
fn changes(mesocycles: &[Vec<u32>], answer: &Answer) -> Vec<usize> {
    let mut each: Vec<usize> = mesocycles
        .iter()
        .map(|mesocycle| {
            mesocycle
                .iter()
                .map(|microcycle| {
                    answer
                        .weeks
                        .iter()
                        .filter(|week| week.microcycle == *microcycle)
                        .count()
                        .abs_diff(1)
                })
                .sum()
        })
        .collect();
    each.sort_unstable_by(|a, b| b.cmp(a));
    each
}

impl MesocycleProvider for CyclingProgramme {
    type Week = ProvidedWeek;
    type Mesocycle = Offered;

    fn programme(&self) -> &ExternalProgramme {
        &self.from
    }

    /// Each of its mesocycles, as [`partition`](super::shape::partition) splits it, and what each
    /// answers when asked for `weeks` of `sessions`.
    fn mesocycles(&self, weeks: usize, sessions: usize) -> Vec<Offered> {
        self.grid
            .mesocycles()
            .into_iter()
            .enumerate()
            .map(|(index, mesocycle)| Offered {
                index,
                own: mesocycle.len(),
                answer: self
                    .grid
                    .answer(&mesocycle, weeks, sessions)
                    .into_iter()
                    .find(|answer| self.tests_once(&mesocycle, answer)),
            })
            .collect()
    }

    /// **Its first week holding an FTP test**, the test taken and the week
    /// filled up around it in published order: Build's fifth and Peak's eighth.
    /// A test week that dropped the session measuring FTP would be a week of
    /// ordinary riding wearing the name.
    ///
    /// **A programme placing no test of its own gives its recovery week with
    /// the shorter ride replaced by the publisher's FTP test** (operator,
    /// 2026-12-01): Base, whose first deload is its fourth week. The shorter
    /// ride is the harder session, and the test is what replaces it, as it is
    /// at the end of our Base 2.
    fn test_week(&self, sessions: usize) -> Option<ProvidedWeek> {
        let testing = self
            .grid
            .microcycles()
            .into_iter()
            .find(|microcycle| self.measures(*microcycle, &self.grid.sessions()));
        if let Some(microcycle) = testing {
            let tests: Vec<u32> = self
                .grid
                .sessions()
                .into_iter()
                .filter(|session| self.measures(microcycle, &[*session]))
                .collect();
            let others = sessions.checked_sub(tests.len())?;
            let mut taken: Vec<u32> = self
                .grid
                .sessions()
                .into_iter()
                .filter(|session| {
                    !tests.contains(session) && self.cells.contains_key(&(microcycle, *session))
                })
                .take(others)
                .collect();
            taken.extend(tests);
            taken.sort_unstable();
            return self.cells_of(microcycle, sessions, |session| taken.contains(&session));
        }

        let mut week = self.recovery_week(sessions)?;
        let test = self.ftp_test.clone()?;
        let shorter = week
            .iter()
            .enumerate()
            .filter_map(|(at, cell)| {
                cell.ride
                    .as_ref()
                    .ok()
                    .map(|(session, _)| (session.total(), at))
            })
            .min()
            .map(|(_, at)| at)?;
        *week.get_mut(shorter)? = test;
        Some(week)
    }

    /// **Its first deload, with any FTP test dropped** (#336). The operator,
    /// 2026-11-12: *"For Peak that's the deload in the middle of the published
    /// programme."* So Peak and Base give their fourth week and Build, which is
    /// one mesocycle, its fifth. Recovery tests nothing, and the next
    /// macrocycle opens with its own test.
    fn recovery_week(&self, sessions: usize) -> Option<ProvidedWeek> {
        let deload = self.first_deload()?;
        self.cells_of(deload, sessions, |session| {
            !self.measures(deload, &[session])
        })
    }
}
