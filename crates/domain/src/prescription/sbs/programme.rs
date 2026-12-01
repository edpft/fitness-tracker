//! An SBS programme, as a provider of mesocycles.
//!
//! **The programme, not the publisher** (operator, 2026-12-01): Stronger By
//! Science publish *Squat 2x Int*, and *Squat 2x Int* is what gives a plan its
//! cycles, its test week and its recovery week. Its chart is what it
//! prescribes; its name is what the record says it was.

use crate::provider::{ExternalProgramme, MesocycleProvider, ProvidedFrom};

use super::chart::{SbsChart, SbsDay, SbsWeek, WEEKS};

/// How many sessions a week of the chart holds.
const SESSIONS: usize = 2;

/// One SBS programme: who published it, under what name, and its chart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbsProgramme {
    from: ExternalProgramme,
    chart: SbsChart,
}

impl SbsProgramme {
    pub const fn new(from: ExternalProgramme, chart: SbsChart) -> Self {
        Self { from, chart }
    }

    pub const fn chart(&self) -> &SbsChart {
        &self.chart
    }
}

impl MesocycleProvider for SbsProgramme {
    type Week = SbsWeek;
    type Mesocycle = ProvidedFrom;

    fn programme(&self) -> &ExternalProgramme {
        &self.from
    }

    /// One cycle of the chart, ending on its test: weeks 1–4 for four, and a
    /// shorter one cut from the front, 2-3-4 for three (#732). Two sessions a
    /// week is what the chart is, so `sessions` asks nothing of it.
    fn mesocycles(&self, weeks: usize, _sessions: usize) -> Vec<ProvidedFrom> {
        let Ok(weeks) = u32::try_from(weeks) else {
            return Vec::new();
        };
        let Some(first) = WEEKS.checked_sub(weeks).filter(|_| weeks > 0) else {
            return Vec::new();
        };
        ProvidedFrom::new(
            self.from.clone(),
            (first.saturating_add(1)..=WEEKS).collect(),
        )
        .into_iter()
        .collect()
    }

    /// **The chart week whose day sets the maximum**: week 4, the taper and
    /// the one-repetition maximum. Read off the chart, so nothing elsewhere
    /// names the week.
    fn test_week(&self, sessions: usize) -> Option<SbsWeek> {
        if sessions > SESSIONS {
            return None;
        }
        self.chart.test_week()
    }

    /// **Its easiest day, on both days of the week** (#336): the operator,
    /// 2026-11-12, *"For SBS it's the session before the test, because that's
    /// the easiest session in the programme."*
    fn recovery_week(&self, sessions: usize) -> Option<SbsWeek> {
        let day: SbsDay = self.chart.recovery()?;
        (sessions <= SESSIONS).then_some(SbsWeek {
            first: day,
            second: day,
        })
    }
}
