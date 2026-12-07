//! `fitness schedule` — when there is room to train, and what departs from it.
//!
//! **Operator-level, so no programme is consulted here.** The diary records the
//! times there is room to train; which of those the gym may use is allocation,
//! and allocation is planning rather than fact.
//!
//! ## Asked, not authored
//!
//! There is no document. A pattern is four or five slots, an alteration is a
//! date, a length and a reason, and an illness is a date — small enough that a file to hold them would be
//! a file to lose, and the store is where the object lives. So both are typed at
//! a prompt, and `show` reads them back.
//!
//! **Asked here, refused in `application`** (#670). What each question means
//! and which answers are refused belong to the use case, so this module only
//! asks, passes the answers on and prints what comes back.
//!
//! **Every prompt refuses rather than assumes when nobody is there.** The CLI is
//! meant to run under a scheduler, and a wizard that blocks on stdin in cron is
//! a hang rather than an error. `is_terminal` is checked once, up front, so the
//! refusal arrives before any question instead of halfway through.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::{IsTerminal, Write},
    num::NonZeroU8,
};

use application::{ScheduleError, schedule::weekdays};
use configurator::{scheduling, store::Store};
use domain::{
    normalised::OperatorZone,
    planner::Limits,
    schedule::{Fixture, FixtureName, PartOfDay, SlotLength, TrainingSlot},
};
use jiff::civil::{Date, Weekday};

use crate::{Failure, exit, output};

const WEEKDAYS: [(Weekday, &str); 7] = [
    (Weekday::Monday, "monday"),
    (Weekday::Tuesday, "tuesday"),
    (Weekday::Wednesday, "wednesday"),
    (Weekday::Thursday, "thursday"),
    (Weekday::Friday, "friday"),
    (Weekday::Saturday, "saturday"),
    (Weekday::Sunday, "sunday"),
];

fn usage(message: impl std::fmt::Display) -> Failure {
    Failure::message(message.to_string(), exit::USAGE)
}

/// A refusal is the operator's to correct; a store that failed is not.
fn refused(error: ScheduleError) -> Failure {
    match error {
        ScheduleError::Store(_) => Failure::message(error.to_string(), exit::STORE),
        refusal => usage(format!("{refusal}. Nothing was recorded")),
    }
}

/// Somebody has to be there to answer.
fn interactive() -> Result<(), Failure> {
    if std::io::stdin().is_terminal() {
        return Ok(());
    }
    Err(usage(
        "this asks questions and there is nobody to ask: run it from a terminal. \
         Nothing was recorded",
    ))
}

/// One line typed at a prompt, trimmed. Empty means "take the default".
fn ask(question: &str) -> Result<String, Failure> {
    print!("{question}");
    std::io::stdout().flush().map_err(usage)?;

    let mut typed = String::new();
    std::io::stdin().read_line(&mut typed).map_err(usage)?;
    Ok(typed.trim().to_owned())
}

/// Repeat a question until the answer parses.
///
/// A mistyped zone at question two should not throw away the four answers
/// already given, which is what returning an error from the middle of a wizard
/// would do.
fn ask_until<T>(question: &str, parse: impl Fn(&str) -> Result<T, String>) -> Result<T, Failure> {
    loop {
        let typed = ask(question)?;
        match parse(&typed) {
            Ok(value) => return Ok(value),
            Err(complaint) => println!("  {complaint}"),
        }
    }
}

fn parse_date(typed: &str) -> Result<Date, String> {
    typed
        .parse()
        .map_err(|_| format!("{typed:?} is not a date — try 2026-09-14"))
}

fn parse_zone(typed: &str) -> Result<OperatorZone, String> {
    OperatorZone::try_from(typed.to_owned()).map_err(|error| error.to_string())
}

/// The parts of one day, as `m`, `a`, `e` — or nothing at all.
///
/// Letters rather than words because this is asked seven times, and `-` for
/// none because an empty line is easy to produce by accident and this is the
/// answer that removes a day.
fn parse_parts(typed: &str) -> Result<BTreeSet<PartOfDay>, String> {
    let lowered = typed.to_lowercase();
    if lowered.is_empty() || lowered == "-" {
        return Ok(BTreeSet::new());
    }

    let mut parts = BTreeSet::new();
    for letter in lowered.chars().filter(|c| !c.is_whitespace() && *c != ',') {
        let part = match letter {
            'm' => PartOfDay::Morning,
            'a' => PartOfDay::Afternoon,
            'e' => PartOfDay::Evening,
            other => {
                return Err(format!(
                    "{other:?} is not m, a or e — type the parts you can train, \
                     or - for none"
                ));
            }
        };
        parts.insert(part);
    }
    Ok(parts)
}

fn parse_length(typed: &str) -> Result<SlotLength, String> {
    match typed.to_lowercase().as_str() {
        "" | "s" | "shorter" => Ok(SlotLength::Shorter),
        "l" | "longer" => Ok(SlotLength::Longer),
        other => Err(format!("{other:?} is not shorter or longer")),
    }
}

/// Ask for a week's worth of slots, a day at a time, and how long each is.
///
/// **Two passes rather than one prompt per slot.** Which parts of a day are
/// free is a different question from how long each is, and the second pass
/// asks only about the slots the first one found, so a four-slot week is
/// eleven short questions and four of them are a single keystroke.
///
/// **Which discipline and which session each slot takes is not asked**
/// (#673): it is worked out from the week, so a holiday that moves a Friday
/// evening to a Saturday evening is one changed slot rather than a week of
/// roles typed again.
///
/// A slot cannot be claimed twice, because it is asked about once.
fn ask_slots(
    preamble: &str,
    weekdays: &[(Weekday, &str)],
) -> Result<BTreeMap<TrainingSlot, SlotLength>, Failure> {
    println!("{preamble}");
    println!("  m = morning, a = afternoon, e = evening; several is \"me\"; - is none");

    let mut found = Vec::new();
    for &(weekday, name) in weekdays {
        let parts = ask_until(&format!("  {name:<10}[-] "), parse_parts)?;
        for part in parts {
            found.push((name, TrainingSlot::new(weekday, part)));
        }
    }

    if found.is_empty() {
        return Ok(BTreeMap::new());
    }

    println!("And which of those are longer?");
    println!("  s = shorter, l = longer");

    let mut slots = BTreeMap::new();
    for (name, slot) in found {
        let asked = format!("  {:<20}[shorter] ", format!("{name} {}", slot.part));
        slots.insert(slot, ask_until(&asked, parse_length)?);
    }
    Ok(slots)
}

/// The week's fixtures (#996): padel on Sunday evening, and the like.
fn ask_fixtures() -> Result<Vec<Fixture>, Failure> {
    let mut fixtures = Vec::new();
    if !yes(&ask(
        "Is anything fixed in the week that tires you, such as padel? [no] ",
    )?) {
        return Ok(fixtures);
    }
    println!("  one at a time; an empty day finishes");
    loop {
        let weekday = ask_until("  which day? ", |typed| {
            if typed.is_empty() {
                return Ok(None);
            }
            WEEKDAYS
                .iter()
                .find(|(_, name)| name.eq_ignore_ascii_case(typed))
                .map(|(weekday, _)| Some(*weekday))
                .ok_or_else(|| format!("{typed:?} is not a day of the week"))
        })?;
        let Some(weekday) = weekday else {
            return Ok(fixtures);
        };
        let part = ask_until("  m, a or e? ", |typed| {
            let parts = parse_parts(typed)?;
            let mut parts = parts.into_iter();
            match (parts.next(), parts.next()) {
                (Some(part), None) => Ok(part),
                _ => Err("one part of the day: m, a or e".to_owned()),
            }
        })?;
        let name = ask_until("  what is it? ", |typed| {
            FixtureName::try_from(typed).map_err(|error| error.to_string())
        })?;
        fixtures.push(Fixture {
            weekday,
            part,
            name,
        });
    }
}

/// The weekdays the use case asks about for a run of days, named.
fn covered_weekdays(start: Date, days: NonZeroU8) -> Vec<(Weekday, &'static str)> {
    weekdays(start, days)
        .into_iter()
        .filter_map(|covered| WEEKDAYS.iter().find(|(weekday, _)| *weekday == covered))
        .copied()
        .collect()
}

fn yes(typed: &str) -> bool {
    matches!(typed.to_lowercase().as_str(), "y" | "yes")
}

/// Only an explicit no. An empty line takes the offered default, which for
/// "are you able to train" is yes — so a stray return cannot cancel a week.
fn no(typed: &str) -> bool {
    matches!(typed.to_lowercase().as_str(), "n" | "no")
}

/// Ask for the ordinary pattern and record it.
pub async fn add(store: &Store) -> Result<(), Failure> {
    interactive()?;

    println!("When do you ordinarily have room to train?");
    let from = ask_until("From which date? [today] ", |typed| {
        if typed.is_empty() {
            // Not a compiled-in default: it is what somebody at a prompt means
            // by pressing enter, and they can see what they are agreeing to.
            return Ok(jiff::ZonedDateTime::now().date());
        }
        parse_date(typed)
    })?;
    let zone = ask_until("Which IANA time zone? [Europe/London] ", |typed| {
        parse_zone(if typed.is_empty() {
            "Europe/London"
        } else {
            typed
        })
    })?;

    let slots = ask_slots(
        "Which parts of each day do you have room to train?",
        &WEEKDAYS,
    )?;
    let fixtures = ask_fixtures()?;
    let pattern = scheduling::add(store, from, zone, slots, fixtures)
        .await
        .map_err(refused)?;

    output::pattern_recorded(&pattern, Limits::STATED);
    Ok(())
}

/// Ask for an alteration and record it.
pub async fn alter(store: &Store) -> Result<(), Failure> {
    interactive()?;

    println!("When are you free for a run of days, and why?");

    let start = ask_until("From which date? ", parse_date)?;
    let days = ask_until("How many days? [1] ", |typed| {
        if typed.is_empty() {
            return NonZeroU8::new(1).ok_or_else(|| "one is not zero".to_owned());
        }
        typed
            .parse::<u8>()
            .ok()
            .and_then(NonZeroU8::new)
            .ok_or_else(|| format!("{typed:?} is not a number of days from 1 to 255"))
    })?;

    let zone = {
        let typed = ask("In a different time zone? [no] ")?;
        if typed.is_empty() || typed.eq_ignore_ascii_case("no") {
            None
        } else {
            Some(ask_until("Which IANA time zone? ", parse_zone)?)
        }
    };

    // **The three cases, asked so the commonest is one keystroke.** Training
    // as usual, having no room at all, and having different slots are three
    // different facts. Being unable to train is much the most common of them,
    // so it is asked first and answered outright, and the walk through the
    // days only happens for the case that actually needs it.
    let slots = if no(&ask("Are you able to train during this period? [yes] ")?) {
        Some(BTreeMap::new())
    } else if yes(&ask("Does this change when you can train? [no] ")?) {
        Some(ask_slots(
            "Which parts of each day, while it lasts?",
            &covered_weekdays(start, days),
        )?)
    } else {
        None
    };

    // **Asked again rather than thrown away**: a reason refused at the last
    // question should not cost every answer before it.
    let alteration = loop {
        let reason = ask("Why? ")?;
        match scheduling::alter(store, start, days, zone.clone(), slots.clone(), &reason).await {
            Err(ScheduleError::NoReason) => println!("  {}", ScheduleError::NoReason),
            recorded => break recorded.map_err(refused)?,
        }
    };

    output::alteration_recorded(&alteration);
    Ok(())
}

/// A date typed at a prompt, or today for an empty line.
fn date_or_today(typed: &str) -> Result<Date, String> {
    if typed.is_empty() {
        // What somebody at a prompt means by pressing enter, and they can see
        // what they are agreeing to.
        return Ok(jiff::ZonedDateTime::now().date());
    }
    parse_date(typed)
}

/// Ask from when the operator is ill, and record it open.
pub async fn ill(store: &Store) -> Result<(), Failure> {
    interactive()?;

    let from = ask_until("Ill from which date? [today] ", date_or_today)?;
    let illness = scheduling::ill(store, from).await.map_err(refused)?;

    output::illness_recorded(&illness);
    Ok(())
}

/// Ask from when the operator is better, and end the open illness there.
pub async fn better(store: &Store) -> Result<(), Failure> {
    interactive()?;

    // Refused before the question, so nobody types a date for nothing.
    scheduling::open_illness(store).await.map_err(refused)?;

    let illness = loop {
        let on = ask_until("Better from which date? [today] ", date_or_today)?;
        match scheduling::better(store, on).await {
            Err(early @ ScheduleError::Illness(_)) => println!("  {early}"),
            ended => break ended.map_err(refused)?,
        }
    };

    output::illness_recorded(&illness);
    Ok(())
}

/// Report the ordinary pattern and everything that departs from it.
pub async fn show(store: &Store) -> Result<(), Failure> {
    let diary = scheduling::diary(store).await.map_err(refused)?;

    output::schedule(&diary);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{no, parse_parts, yes};
    use domain::schedule::PartOfDay;

    /// **An empty line takes the offered default, and the defaults differ.**
    ///
    /// "Are you able to train" defaults to yes, so a stray return cannot
    /// cancel a week's training; "does this change when you can train"
    /// defaults to no, so it cannot rewrite it either.
    #[test]
    fn an_empty_answer_is_neither_a_yes_nor_a_no() {
        assert!(!yes(""), "an empty line does not agree");
        assert!(!no(""), "and does not refuse");

        assert!(yes("y") && yes("yes") && yes("YES"));
        assert!(no("n") && no("no") && no("No"));
    }

    /// `-` and an empty line both mean no part of this day.
    #[test]
    fn a_day_with_no_parts_is_written_two_ways() {
        let Ok(dash) = parse_parts("-") else {
            panic!("- parses")
        };
        let Ok(empty) = parse_parts("") else {
            panic!("an empty line parses")
        };
        assert!(dash.is_empty() && empty.is_empty());

        let Ok(several) = parse_parts("me") else {
            panic!("me parses")
        };
        assert_eq!(several.len(), 2);
        assert!(several.contains(&PartOfDay::Morning) && several.contains(&PartOfDay::Evening));
    }
}
