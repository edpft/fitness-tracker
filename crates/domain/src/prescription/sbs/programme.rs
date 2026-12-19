//! An SBS programme, as a provider of mesocycles.
//!
//! **The programme, not the publisher** (operator, 2026-12-01): Stronger By
//! Science publish *Squat 2x Int*, and *Squat 2x Int* is what gives a plan its
//! cycles, its test week and its recovery week. Its chart is what it
//! prescribes; its name is what the record says it was.

use crate::{
    prescription::PrimaryPattern,
    provider::{ExternalProgramme, MesocycleProvider, ProgrammeName, ProvidedFrom, Provider},
    sequence::NonEmpty,
};

use super::chart::{InvalidSbs, SbsChart, SbsDay, SbsWeek, WEEKS};

/// The SBS programmes this build holds, by SBS's own names for them.
///
/// **The name is what the record holds**, so a mesocycle finds its chart by
/// [`which`](Self::which) rather than by carrying one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PublishedSbs {
    /// The two-day intermediate squat programme, run on the front squat.
    Squat2xInt,
    /// The one-day intermediate deadlift programme (#964).
    Dl1xInt,
    /// The one-day intermediate squat programme, run on the leg press (#972).
    Squat1xInt,
}

impl PublishedSbs {
    pub const ALL: [Self; 3] = [Self::Squat2xInt, Self::Dl1xInt, Self::Squat1xInt];

    /// Who publishes them.
    pub const PROVIDER: &'static str = "Stronger By Science";

    /// SBS's name for it, as its tab in their workbook spells it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Squat2xInt => "Squat 2x Int",
            Self::Dl1xInt => "DL 1x Int",
            Self::Squat1xInt => "Squat 1x Int",
        }
    }

    /// The programme as a plan records it: SBS's, under this name.
    #[must_use]
    pub fn programme(self) -> ExternalProgramme {
        ExternalProgramme::new(
            Provider::held(Self::PROVIDER),
            ProgrammeName::held(self.name()),
        )
    }

    /// The pattern it trains. Choosing the programme chooses the pattern
    /// (operator, 2026-09-07).
    #[must_use]
    pub const fn pattern(self) -> PrimaryPattern {
        match self {
            Self::Squat2xInt | Self::Squat1xInt => PrimaryPattern::KneeDominant,
            Self::Dl1xInt => PrimaryPattern::HipDominant,
        }
    }

    /// Its chart.
    ///
    /// # Errors
    ///
    /// [`InvalidSbs::Unbuildable`] for a defect in a transcribed chart.
    pub fn chart(self) -> Result<SbsChart, InvalidSbs> {
        match self {
            Self::Squat2xInt => SbsChart::squat_2x_int(),
            Self::Dl1xInt => SbsChart::dl_1x_int(),
            Self::Squat1xInt => SbsChart::squat_1x_int(),
        }
    }

    /// Which of these a recorded programme is, if it is one.
    #[must_use]
    pub fn which(programme: &ExternalProgramme) -> Option<Self> {
        (programme.provider().as_str() == Self::PROVIDER)
            .then(|| {
                Self::ALL
                    .into_iter()
                    .find(|published| programme.name().as_str() == published.name())
            })
            .flatten()
    }

    /// The chart a recorded programme prescribes.
    ///
    /// # Errors
    ///
    /// [`InvalidSbs::Unpublished`] for a programme this build does not hold,
    /// and [`InvalidSbs::Unbuildable`] for a defect in its chart.
    pub fn chart_of(programme: &ExternalProgramme) -> Result<SbsChart, InvalidSbs> {
        Self::which(programme)
            .ok_or_else(|| InvalidSbs::Unpublished {
                programme: programme.to_string(),
            })?
            .chart()
    }
}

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

    /// A recorded programme, with the chart it prescribes.
    ///
    /// # Errors
    ///
    /// As [`PublishedSbs::chart_of`].
    pub fn of(from: ExternalProgramme) -> Result<Self, InvalidSbs> {
        let chart = PublishedSbs::chart_of(&from)?;
        Ok(Self::new(from, chart))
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
    /// shorter one cut from the front, 2-3-4 for three (#732). How many sessions
    /// a week runs is what the chart is, so `sessions` asks nothing of it.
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
        if sessions > self.chart.sessions() {
            return None;
        }
        self.chart.test_week().cloned()
    }

    /// **Its easiest day, on every day of the week** (#336): the operator,
    /// 2026-11-12, *"For SBS it's the session before the test, because that's
    /// the easiest session in the programme."*
    fn recovery_week(&self, sessions: usize) -> Option<SbsWeek> {
        let day: SbsDay = self.chart.recovery()?;
        let others = self.chart.sessions().checked_sub(1)?;
        (sessions <= self.chart.sessions())
            .then(|| SbsWeek::new(NonEmpty::of(day.clone(), vec![day; others])))
    }
}

#[cfg(test)]
mod tests {
    use super::PublishedSbs;
    use crate::provider::{ProgrammeName, Provider};

    /// `programme` skips validation for its literals, so each one is checked
    /// against it here.
    #[test]
    fn published_sbs_names_are_valid() {
        for published in PublishedSbs::ALL {
            let programme = published.programme();
            assert_eq!(
                Provider::try_from(PublishedSbs::PROVIDER).ok().as_ref(),
                Some(programme.provider())
            );
            assert_eq!(
                ProgrammeName::try_from(published.name()).ok().as_ref(),
                Some(programme.name())
            );
            assert_eq!(PublishedSbs::which(&programme), Some(published));
        }
    }
}
