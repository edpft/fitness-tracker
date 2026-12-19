//! Planning the next macrocycle (#231), from Plan.
//!
//! **Two steps**, because the lifts decide which slots are asked: the
//! programmes, the lifts and the chain, then the slots and what each entry
//! test aims at. Nothing asks for a name or a date: the plan is named for its
//! macrocycle, which opens on its own first Monday.

use application::{
    offer::Offer,
    planning::{self, Answer, Stated},
};
use configurator::planning::Asked;
use domain::{
    gym::exercise::{Exercise, RepsExercise},
    macrocycle::{Chain, Macrocycle},
    measure::{Kg, RepCount},
    planner::Relative,
    prescription::{Fill, PublishedSbs, Section, SlotId, candidates::SlotQuestion},
};
use maud::{Markup, html};

use crate::input::{self, Refusal};

pub const HERE: &str = "/plan/next";

/// The page's name, for the macrocycle it plans.
fn title(macrocycle: &Macrocycle) -> String {
    format!("Plan {macrocycle}")
}

/// The fields as posted or asked for.
pub struct Fields<'a>(pub &'a [(String, String)]);

impl Fields<'_> {
    fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
            .filter(|value| !value.is_empty())
    }

    /// Whether the first step has been answered.
    pub fn stated(&self) -> bool {
        self.get("programme").is_some()
    }
}

/// The first step's answers, or the field that refused.
///
/// # Errors
///
/// [`Refusal`] naming the field that does not parse, or the whole form if
/// the lifts and programmes do not go together.
pub fn stated(fields: &Fields<'_>, macrocycle: Macrocycle) -> Result<Stated, Refusal> {
    let programme = |name: &'static str| {
        fields
            .get(name)
            .map(|typed| {
                PublishedSbs::ALL
                    .into_iter()
                    .find(|one| one.name() == typed)
                    .ok_or_else(|| Refusal::of(name, format!("{typed:?} is not a programme")))
            })
            .transpose()
    };
    let lift = |name: &'static str| {
        let typed = fields
            .get(name)
            .ok_or_else(|| Refusal::of(name, "choose a lift".to_owned()))?;
        RepsExercise::try_from(typed.to_owned())
            .map_err(|_| Refusal::of(name, format!("{typed:?} is not a lift")))
    };
    let primary =
        programme("programme")?.ok_or_else(|| Refusal::of("programme", "choose one".to_owned()))?;
    let secondary = match programme("secondary")? {
        Some(other) => Some((other, lift("secondary-lift")?)),
        None => None,
    };
    let chain = fields
        .get("chain")
        .ok_or_else(|| Refusal::of("chain", "choose one".to_owned()))?
        .parse::<Chain>()
        .map_err(|error| Refusal::of("chain", error.to_string()))?;
    Stated::new(macrocycle, chain, primary, lift("lift")?, secondary)
        .map_err(|error| Refusal::whole(error.to_string()))
}

/// What was posted for one slot.
pub fn answer(fields: &Fields<'_>, slot: SlotId) -> Answer {
    let key = slot.as_str();
    let exercise = |name: &str| fields.get(name).and_then(Exercise::named);
    let count = |name: &str| {
        fields
            .get(name)
            .and_then(|typed| typed.parse::<u32>().ok())
            .and_then(|count| RepCount::new(count).ok())
    };
    Answer {
        exercise: exercise(key),
        other: exercise(&format!("{key}-other")),
        sets: count(&format!("{key}-sets")),
        reps: count(&format!("{key}-reps")),
    }
}

/// A target typed for an entry test, under `name`; `None` where none was.
///
/// # Errors
///
/// [`Refusal`] of the field if what was typed is not a load.
pub fn target(fields: &Fields<'_>, name: &'static str) -> Result<Option<Kg>, Refusal> {
    fields
        .get(name)
        .map(|typed| {
            Kg::try_from(typed.trim_end_matches("kg").trim().to_owned())
                .map_err(|error| Refusal::of(name, error.to_string()))
        })
        .transpose()
}

/// The page when there is nothing to plan.
pub fn nothing() -> Markup {
    input::page(
        HERE,
        "Plan",
        &html! { p.sub { "Every macrocycle the calendar reaches is planned." } },
    )
}

/// The first step: the programmes, their lifts and the chain.
pub fn first(macrocycle: &Macrocycle, fields: &Fields<'_>, refused: Option<&Refusal>) -> Markup {
    let selected = |name: &str, value: &str| fields.get(name) == Some(value);
    let programmes = |name: &str, none: bool| {
        html! {
            select id=(name) name=(name) {
                @if none { option value="" { "None" } }
                @for one in PublishedSbs::ALL {
                    option value=(one.name()) selected[selected(name, one.name())] {
                        (PublishedSbs::PROVIDER) ", " (one.name())
                    }
                }
            }
        }
    };
    let lifts = |name: &str| {
        html! {
            select id=(name) name=(name) {
                option value="" { "—" }
                @for one in PublishedSbs::ALL {
                    optgroup label=(one.name()) {
                        @for lift in planning::lifts(one) {
                            option value=(lift.as_str()) selected[selected(name, lift.as_str())] {
                                (lift.name())
                            }
                        }
                    }
                }
            }
        }
    };
    let chains = html! {
        select id="chain" name="chain" {
            @for chain in Chain::ALL {
                option value=(chain.as_str()) selected[selected("chain", chain.as_str())] {
                    (chain)
                }
            }
        }
    };
    input::page(
        HERE,
        &title(macrocycle),
        &html! {
            form.card method="get" action=(HERE) {
                (input::field("programme", "programme", "Gym programme", &programmes("programme", false), refused))
                (input::field("lift", "lift", "Lift", &lifts("lift"), refused))
                (input::field("secondary", "secondary", "Lighter session's programme", &programmes("secondary", true), refused))
                (input::field("secondary-lift", "secondary-lift", "Its lift", &lifts("secondary-lift"), refused))
                (input::field("chain", "chain", "Cycling chain", &chains, refused))
                (input::whole(refused))
                button type="submit" { "Next" }
            }
        },
    )
}

/// The second step: each slot, and what each entry test aims at.
pub fn second(
    stated: &Stated,
    asked: &Asked,
    fields: &Fields<'_>,
    refused: Option<&Refusal>,
) -> Markup {
    let hidden = html! {
        input type="hidden" name="programme" value=(stated.programme.name());
        input type="hidden" name="lift" value=(stated.lift.as_str());
        @if let Some((programme, lift)) = stated.secondary {
            input type="hidden" name="secondary" value=(programme.name());
            input type="hidden" name="secondary-lift" value=(lift.as_str());
        }
        input type="hidden" name="chain" value=(stated.chain.as_str());
    };
    let target = |name: &'static str, lift: RepsExercise, record: Option<Kg>| {
        let value = fields
            .get(name)
            .map(str::to_owned)
            .or_else(|| record.map(|load| load.to_string()));
        let label = format!("{} entry test, kg", lift.name());
        input::field(
            name,
            name,
            &label,
            &html! { input id=(name) name=(name) inputmode="decimal" value=[value]; },
            refused,
        )
    };
    input::page(
        HERE,
        &title(&stated.macrocycle),
        &html! {
            form.card method="post" action=(HERE) {
                (hidden)
                p.sub {
                    (PublishedSbs::PROVIDER) ", " (stated.programme.name()) " on the " (stated.lift.name())
                    @if let Some((programme, lift)) = stated.secondary {
                        "; " (programme.name()) " on the " (lift.name()) ", on the lighter session"
                    }
                    "; " (stated.chain) "."
                }
                (target("target", stated.lift, asked.primary.as_ref().map(|record| record.on_the_grid)))
                @if let Some((_, lift)) = stated.secondary {
                    (target("secondary-target", lift, asked.secondary.as_ref().map(|record| record.on_the_grid)))
                }
                @for (slot, question, offers) in &asked.slots {
                    (slot_field(*slot, question, offers, fields, refused))
                }
                (input::whole(refused))
                button type="submit" { "Plan " (stated.macrocycle) }
            }
        },
    )
}

/// One slot: what fills it where that is stated, otherwise what is offered.
fn slot_field(
    slot: SlotId,
    question: &SlotQuestion,
    offers: &[Offer],
    fields: &Fields<'_>,
    refused: Option<&Refusal>,
) -> Markup {
    let key = slot.as_str();
    let label = slot.name().to_owned();
    match question {
        SlotQuestion::Stated(Fill::Same(lift)) => html! {
            div.field { label { (label) } p { (lift.name()) } }
        },
        SlotQuestion::Stated(Fill::Alternating(lifts)) => html! {
            div.field {
                label { (label) }
                p { (lifts.higher.name()) " on the heavier session, " (lifts.lower.name()) " on the lighter" }
            }
        },
        SlotQuestion::Accessory { lift, lift_on } => {
            let (here, other) = match lift_on {
                Relative::Higher => ("heavier", "lighter"),
                Relative::Lower => ("lighter", "heavier"),
            };
            let label = format!(
                "{label}: {} on the {here} session; on the {other}",
                lift.name()
            );
            input::field(
                key,
                key,
                &label,
                &offered(key, offers, fields, false),
                refused,
            )
        }
        SlotQuestion::Choice { may_alternate } => {
            let statics = matches!(slot.section(), Section::Plyometric | Section::Power);
            let other = format!("{key}-other");
            let sets = format!("{key}-sets");
            let reps = format!("{key}-reps");
            html! {
                (input::field(key, key, &label, &offered(key, offers, fields, false), refused))
                @if *may_alternate && !statics {
                    (input::field(&other, &other, "On the heavier session", &offered(&other, offers, fields, true), refused))
                }
                @if statics {
                    div.field {
                        label for=(sets) { "Sets × reps" }
                        input id=(sets) name=(sets) inputmode="numeric" value=(fields.get(&sets).unwrap_or("3"));
                        input name=(reps) inputmode="numeric" value=[fields.get(&reps)];
                    }
                }
            }
        }
    }
}

/// A slot's offers, most performed first, the first chosen unless the last
/// post chose another; `same` offers keeping the other session's.
fn offered(name: &str, offers: &[Offer], fields: &Fields<'_>, same: bool) -> Markup {
    let chosen = fields.get(name);
    html! {
        select id=(name) name=(name) {
            @if same { option value="" { "The same" } }
            @for offer in offers {
                option value=(offer.exercise.as_str()) selected[chosen == Some(offer.exercise.as_str())] {
                    (offer.exercise.name())
                    @match offer.performed {
                        Some(0) | None => {}
                        Some(1) => { " · 1 session" }
                        Some(many) => { " · " (many) " sessions" }
                    }
                }
            }
        }
    }
}
