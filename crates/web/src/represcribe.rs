//! Re-prescribing a trained day (#980).
//!
//! The operator, 2026-12-03, after the mix-up #960 fixed issued week 2's 5RM
//! day for a Monday he trained as its percentage day: *"re-prescribe Monday
//! and link the performance to that. What I did was attempt to do what I
//! thought should have been prescribed on Monday, so this is closest to
//! that."*
//!
//! **Opened from the session, and shown before it is made**: what the day
//! answered beside what this build prescribes it, then one button.

use std::sync::Arc;

use application::{
    PrescriptionError,
    history::Number,
    prescribe::{Represcription, ReprescriptionProposal},
};
use axum::{
    extract::{Path, State},
    response::{IntoResponse as _, Redirect, Response},
};
use domain::{planner::Relative, prescription::PrescribedWorkout};
use jiff::civil::Date;
use maud::{Markup, html};

use crate::{history, input, page::Place, run::Runs};

/// Where an opened gym session's day is re-prescribed.
pub const ROUTE: &str = "/history/{on}/{number}/represcribe";

const TITLE: &str = "Re-prescribe the day";

/// Where the session at `session` has its day re-prescribed.
pub fn address(session: &str) -> String {
    format!("{session}/represcribe")
}

/// The session, from the path.
fn at(on: &str, number: &str) -> Option<(Date, String)> {
    let on: Date = on.parse().ok()?;
    let number = number
        .parse::<usize>()
        .ok()
        .and_then(|number| Number::try_from(number).ok())?;
    Some((on, history::address(on, number)))
}

/// A workout as the page names it: its week and which of the week's sessions.
fn named(workout: &PrescribedWorkout) -> String {
    let session = match workout.session_role().intensity() {
        Relative::Higher => "heavy",
        Relative::Lower => "light",
    };
    format!(
        "{}, the {session} session",
        input::title(&workout.week().to_string())
    )
}

/// The day beside what this build prescribes it, with the button.
fn page(here: &str, on: Date, proposal: &ReprescriptionProposal) -> Markup {
    let day = on.strftime("%A %-d %B").to_string();
    input::page(
        here,
        TITLE,
        &html! {
            section.card {
                h2 { "What " (day) " answers" }
                p.sub { (named(&proposal.answered)) }
                (crate::report::gym_summary(&proposal.answered, &[], proposal.primary))
            }
            section.card {
                h2 { "What this build prescribes it" }
                p.sub { (named(&proposal.derived)) }
                (crate::report::gym_summary(&proposal.derived, &proposal.underivable, proposal.primary))
            }
            @if proposal.unchanged() {
                p { "This build prescribes " (day) " what it already answers, so there is nothing to re-prescribe." }
            } @else {
                p {
                    "Re-prescribing has the session you trained answer this build's prescription. "
                    "The one it answers now is kept, and what Hevy recorded is not changed."
                }
                form method="post" action=(address(here)) {
                    button { "Re-prescribe " (day) }
                }
            }
            p { a href=(here) { "Back to the session" } }
        },
    )
}

/// Why the day could not be offered or re-prescribed, in the page's words.
fn refused(here: &str, error: &str) -> Markup {
    input::page(
        here,
        TITLE,
        &html! {
            p.failed { (error) }
            p { a href=(here) { "Back to the session" } }
        },
    )
}

fn reason(error: &PrescriptionError) -> String {
    match error {
        PrescriptionError::NotTrained { .. } => {
            "Nothing trained on this day answers a prescription, so there is nothing to re-prescribe."
                .to_owned()
        }
        other => other.to_string(),
    }
}

/// The day beside what this build prescribes it.
pub async fn shown(
    State(runs): State<Arc<Runs>>,
    Path((on, number)): Path<(String, String)>,
) -> Response {
    let Some((on, here)) = at(&on, &number) else {
        return Redirect::to(Place::History.path()).into_response();
    };
    let setting = runs.setting();
    let prescriber =
        match configurator::prescribing::prescriber(&setting.store, &setting.zone).await {
            Ok(prescriber) => prescriber,
            Err(error) => return refused(&here, &error.to_string()).into_response(),
        };
    match prescriber.represcription(on).await {
        Ok(proposal) => page(&here, on, &proposal).into_response(),
        Err(error) => refused(&here, &reason(&error)).into_response(),
    }
}

/// Re-prescribe the day, then go back to the session.
pub async fn posted(
    State(runs): State<Arc<Runs>>,
    Path((on, number)): Path<(String, String)>,
) -> Response {
    let Some((on, here)) = at(&on, &number) else {
        return Redirect::to(Place::History.path()).into_response();
    };
    let setting = runs.setting();
    let prescriber =
        match configurator::prescribing::prescriber(&setting.store, &setting.zone).await {
            Ok(prescriber) => prescriber,
            Err(error) => return refused(&here, &error.to_string()).into_response(),
        };
    match prescriber.represcribe(on).await {
        Ok(Represcription::Unchanged(_) | Represcription::Represcribed { .. }) => {
            Redirect::to(&here).into_response()
        }
        Err(error) => refused(&here, &reason(&error)).into_response(),
    }
}
