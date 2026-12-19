//! Plan: the macrocycle as planned to the end of term (#789), then the inputs
//! to planning (#770).
//!
//! The operator, 2026-11-10 (#749), on the pages under Plan: *"these are all
//! inputs to planning but not planning themselves."* Asked whether Plan should
//! open with the plan: *"Yes."* Drawn as the mock he approved then.

use application::macrocycle::{Macrocycle, Mesocycle};
use domain::{
    cycling::CyclingProvenance,
    macrocycle::{self, MesocycleState},
    prescription::{GymMesocycle, Progression},
};
use jiff::civil::Date;
use maud::{DOCTYPE, Markup, html};

use crate::page::{self, PAGES, Place};

/// What Plan shows: the macrocycle it is now in and the one after it, as
/// planned, and the one to plan next (#231).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub now: Option<Macrocycle>,
    pub after: Option<Macrocycle>,
    pub to_plan: Option<macrocycle::Macrocycle>,
}

/// The page, with the macrocycles as planned today or the reason they could
/// not be read, and where a run collecting what it reads has got to (#809).
pub fn page(shown: &Result<Shown, String>) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head { (page::head(Place::Plan.name(), &[])) }
            body hx-boost="true" {
                main.plan {
                    h1 { (Place::Plan.name()) }
                    @match shown {
                        Ok(shown) => {
                            @match &shown.now {
                                Some(macrocycle) => (card(macrocycle)),
                                None => p.sub { "No plan is in force today." },
                            }
                            @if let Some(after) = &shown.after { (card(after)) }
                            @if let Some(to_plan) = shown.to_plan {
                                // Loaded, as the inputs are: it is a form page.
                                p { a.button href=(crate::planning::HERE) hx-boost="false" { "Plan " (to_plan) } }
                            }
                        }
                        Err(error) => p.failed { "The plan could not be read: " (error) },
                    }
                    h2.group { "Inputs" }
                    // **Loaded, not swapped in** (#830): each input is a form
                    // page with scripts of its own, which a page swapped into
                    // this one would not run.
                    ul.pages {
                        @for page in PAGES.iter().filter(|page| page.place == Place::Plan) {
                            li { a href=(page.path) hx-boost="false" { (page.name) } }
                        }
                    }
                    (page::bar(Place::Plan.path()))
                }
            }
        }
    }
}

fn card(macrocycle: &Macrocycle) -> Markup {
    html! {
        section.card.macrocycle {
            p.label { "Macrocycle" }
            p.named { (macrocycle.name) }
            @for mesocycle in &macrocycle.mesocycles { (row(mesocycle)) }
        }
    }
}

fn row(mesocycle: &Mesocycle) -> Markup {
    let start = mesocycle.span.start();
    let last = mesocycle.span.end().yesterday().unwrap_or(start);
    html! {
        div.mesocycle.now[mesocycle.state == MesocycleState::InProgress]
            .planned[mesocycle.state == MesocycleState::Planned] {
            p.when {
                "Mesocycle " (mesocycle.ordinal) " · " (day(start)) " to " (day(last))
                " · " (state(mesocycle.state))
            }
            @if let Some(gym) = &mesocycle.gym {
                p { i.dot.gym {} (gym_programme(gym)) }
            }
            @if let Some(cycling) = &mesocycle.cycling {
                p { i.dot.cycling {} (cycling_programme(cycling)) }
            }
        }
    }
}

const fn state(state: MesocycleState) -> &'static str {
    match state {
        MesocycleState::Planned => "planned",
        MesocycleState::InProgress => "in progress",
        MesocycleState::Completed => "completed",
    }
}

fn day(on: Date) -> String {
    on.strftime("%-d %b").to_string()
}

/// What the gym runs: the programme it is provided from, or the kind of
/// mesocycle where nobody published it.
fn gym_programme(mesocycle: &GymMesocycle) -> String {
    match mesocycle {
        GymMesocycle::Test(_) => "Test week".to_owned(),
        GymMesocycle::Recovery(_) => "Recovery week".to_owned(),
        GymMesocycle::Progression(Progression::Provided { from, .. }) => format!(
            "{}, {}",
            from.programme().provider(),
            from.programme().name()
        ),
        GymMesocycle::Progression(Progression::Linear(_)) => "Linear progression".to_owned(),
        GymMesocycle::Progression(Progression::BlockPeriodisation(_)) => {
            "Block periodisation".to_owned()
        }
    }
}

fn cycling_programme(provenance: &CyclingProvenance) -> String {
    match provenance {
        CyclingProvenance::Provided(programme) => programme.name().to_string(),
        CyclingProvenance::Recovery(_) => "Recovery week".to_owned(),
        CyclingProvenance::Test(_) => "Test week".to_owned(),
        CyclingProvenance::Assembled => "Holding microcycle".to_owned(),
    }
}

/// Plan: the macrocycle in force, then the inputs to planning (#770, #809).
#[derive(Debug)]
pub struct Page;

impl crate::drawn::Drawn for Page {
    const ROUTE: &'static str = Place::Plan.path();
    type Read = Shown;

    fn reads() -> application::graph::Reads {
        configurator::macrocycle::reads()
    }

    fn asked(
        _path: &axum::extract::RawPathParams,
        _query: &std::collections::HashMap<String, String>,
    ) -> Result<Self, axum::response::Redirect> {
        Ok(Self)
    }

    fn here(&self) -> String {
        Place::Plan.path().to_owned()
    }

    async fn read(
        &self,
        store: &configurator::store::Store,
        zone: &domain::normalised::OperatorZone,
    ) -> Result<Self::Read, crate::drawn::Unreadable> {
        let now = configurator::clock::Now::new(zone.clone());
        let planned = configurator::macrocycle::planned(store, zone, &now).await?;
        Ok(Shown {
            now: planned.now.as_ref().map(Macrocycle::from),
            after: planned.after.as_ref().map(Macrocycle::from),
            to_plan: planned.to_plan,
        })
    }

    fn render(&self, read: Result<Self::Read, crate::drawn::Unreadable>) -> Markup {
        page(&read.map_err(|error| error.0))
    }
}

#[cfg(test)]
mod tests {
    use application::macrocycle::{Macrocycle, Mesocycle};
    use domain::{
        cycling::CyclingProvenance,
        macrocycle::MesocycleState,
        plan::{MesocycleOrdinal, PlanName, Span},
        provider::{ExternalProgramme, ProgrammeName, Provider},
    };
    use jiff::civil::date;

    use super::{Shown, page};

    fn ridden(
        number: u32,
        start: jiff::civil::Date,
        weeks: u32,
        programme: &str,
        state: MesocycleState,
    ) -> Mesocycle {
        Mesocycle {
            ordinal: MesocycleOrdinal::new(number).expect("numbered from one"),
            span: Span::new(start, weeks),
            gym: None,
            cycling: Some(CyclingProvenance::Provided(ExternalProgramme::new(
                Provider::try_from("Peloton").expect("a provider"),
                ProgrammeName::try_from(programme).expect("a programme"),
            ))),
            state,
        }
    }

    fn autumn() -> Macrocycle {
        Macrocycle {
            name: PlanName::try_from("2026-autumn").expect("a name"),
            mesocycles: vec![
                Mesocycle {
                    cycling: Some(CyclingProvenance::Test(ExternalProgramme::new(
                        Provider::try_from("Peloton").expect("a provider"),
                        ProgrammeName::try_from("Build Your Power Zones").expect("a programme"),
                    ))),
                    ..ridden(
                        1,
                        date(2026, 9, 14),
                        1,
                        "Build Your Power Zones",
                        MesocycleState::Completed,
                    )
                },
                ridden(
                    2,
                    date(2026, 9, 28),
                    4,
                    "Build Your Power Zones",
                    MesocycleState::Completed,
                ),
                ridden(
                    3,
                    date(2026, 10, 26),
                    4,
                    "Peak Your Power Zones",
                    MesocycleState::InProgress,
                ),
                ridden(
                    4,
                    date(2026, 11, 23),
                    4,
                    "Peak Your Power Zones",
                    MesocycleState::Planned,
                ),
            ],
        }
    }

    /// **The card comes first, each mesocycle of the term with its days,
    /// programme and state, the running one marked and the planned ones drawn
    /// as planned**, then the inputs (#770, #789).
    #[test]
    fn plan_opens_with_the_macrocycle() {
        let shown = page(&Ok(Shown {
            now: Some(autumn()),
            after: None,
            to_plan: None,
        }))
        .into_string();

        assert!(shown.contains("2026-autumn"), "{shown}");
        assert!(
            shown.contains("Mesocycle 1 · 14 Sep to 20 Sep · completed"),
            "{shown}"
        );
        assert!(shown.contains("Test week"), "{shown}");
        assert!(
            shown.contains(
                r#"<div class="mesocycle now"><p class="when">Mesocycle 3 · 26 Oct to 22 Nov · in progress"#
            ),
            "{shown}"
        );
        assert!(
            shown.contains(
                r#"<div class="mesocycle planned"><p class="when">Mesocycle 4 · 23 Nov to 20 Dec · planned"#
            ),
            "{shown}"
        );
        assert_eq!(
            shown.matches(r#"class="mesocycle now""#).count(),
            1,
            "{shown}"
        );
        assert!(shown.contains("Build Your Power Zones"), "{shown}");

        let card = shown.find("2026-autumn").expect("the card");
        let inputs = shown.find("Inputs").expect("the inputs");
        assert!(card < inputs, "{shown}");
        for path in ["/workout", "/schedule", "/equipment"] {
            assert!(shown.contains(&format!(r#"<a href="{path}""#)), "{path}");
        }
    }

    /// **The next macrocycle, once planned, is shown after this one**, and
    /// the one still to plan is offered by name (#231).
    #[test]
    fn plan_offers_the_next_macrocycle() {
        let holidays = domain::schedule::Holidays::from_school(
            vec![
                domain::schedule::SchoolHoliday::new(
                    date(2026, 12, 21),
                    std::num::NonZeroU8::new(14).expect("days"),
                ),
                domain::schedule::SchoolHoliday::new(
                    date(2027, 3, 22),
                    std::num::NonZeroU8::new(12).expect("days"),
                ),
            ],
            Some(date(2027, 4, 2)),
        )
        .and(domain::schedule::Holidays::from_public(
            vec![
                domain::schedule::PublicHoliday::new(
                    date(2026, 12, 25),
                    "Christmas Day".to_owned(),
                )
                .naming(domain::schedule::SchoolHolidayKind::Christmas),
                domain::schedule::PublicHoliday::new(date(2027, 3, 26), "Good Friday".to_owned())
                    .naming(domain::schedule::SchoolHolidayKind::Easter),
            ],
            Some(date(2027, 12, 31)),
        ));
        let spring =
            domain::macrocycle::Macrocycle::on(date(2027, 1, 4), &holidays).expect("spring 2027");

        let shown = page(&Ok(Shown {
            now: Some(autumn()),
            after: None,
            to_plan: Some(spring),
        }))
        .into_string();

        assert!(
            shown.contains(r#"href="/plan/next" hx-boost="false">Plan spring 2027</a>"#),
            "{shown}"
        );
        let autumn = shown.find("2026-autumn").expect("this macrocycle");
        let offer = shown.find("Plan spring 2027").expect("the offer");
        assert!(autumn < offer, "{shown}");
    }

    /// **No plan in force, and the inputs are still listed.**
    #[test]
    fn no_plan_in_force_still_lists_the_inputs() {
        let shown = page(&Ok(Shown {
            now: None,
            after: None,
            to_plan: None,
        }))
        .into_string();

        assert!(shown.contains("No plan is in force today."), "{shown}");
        assert!(shown.contains(r#"<a href="/schedule""#), "{shown}");
    }
}
