//! `fitness mesocycle add`, asked rather than typed.
//!
//! **Seventeen slots out of a hundred and thirty-five exercises.** A fresh
//! periodisation states every slot itself — there is no predecessor to inherit
//! from — and typing that by hand is the pain this exists to remove.
//!
//! ## It authors, and leaves no file behind
//!
//! Until 2026-09-06 it wrote a TOML document and then read it back, so that the
//! operator had something reviewable to keep. The document was also the only
//! other way in, and the two paths had to agree about everything: what a
//! template may state, where the interruptions come from, which fills a test
//! inherits. The answers now go to the store directly, and the questions are the
//! only authoring path there is.
//!
//! What is asked is typed as it is answered — a [`PrimaryPattern`] rather than
//! the word for one — so the assembly in [`domain::prescription::authored`] has
//! nothing left to validate that the questions did not already refuse.
//!
//! ## Ordered by the record, limited by nothing
//!
//! Each slot offers what `candidates` holds for it, sorted by how much of it
//! the record actually contains. The operator asked to see options he has not
//! done before, so the list is an offer and not a menu: any key in the
//! vocabulary is accepted, and the numbers are a shortcut rather than a fence.

use domain::planner::Arrangement as _;
use std::io::{IsTerminal, Write};

use application::{
    DiaryStore as _, ExerciseHistory, GenerationParameterStore, PlanAuthor as _, PlanStore as _,
    PlannedWith, ProgressionStore, WorkoutStore, prescribe::Authoring,
};
use configurator::store::Store;
use domain::{
    gym::{
        Load,
        exercise::{Exercise, RepsExercise},
    },
    measure::{Kg, RepCount},
    normalised::OperatorZone,
    plan::{Mesocycles, Plan, PlanName},
    planner::{Discipline, Relative, SessionRole, TrainingWeek},
    // The periodised block, named for what it holds: the plan a duration
    // divides into.
    prescription::{
        Anchor, AnchorProvenance, Authored, AuthoredSecondary, ByIntensity, Calendar, EntryTest,
        Fill, GymMesocycle, InvalidBlock, LoadSteps, PrimaryPattern, Scales, Secondary, Section,
        Skip, SlotFills, SlotId, StaticFill, authored::Shape, block::Block as BlockPlan, rep_max,
    },
    provider::{ExternalProgramme, ProgrammeName, ProvidedFrom, Provider},
    schedule::Diary,
};
use jiff::civil::Date;

use crate::{Failure, exit, output};

fn usage(message: impl std::fmt::Display) -> Failure {
    Failure::message(message.to_string(), exit::USAGE)
}

pub fn interactive() -> Result<(), Failure> {
    if std::io::stdin().is_terminal() {
        return Ok(());
    }
    Err(usage(
        "this asks questions and there is nobody to ask: run it from a terminal. \
         Nothing was written",
    ))
}

pub fn ask(question: &str) -> Result<String, Failure> {
    print!("{question}");
    std::io::stdout().flush().map_err(usage)?;
    let mut typed = String::new();
    std::io::stdin().read_line(&mut typed).map_err(usage)?;
    Ok(typed.trim().to_owned())
}

/// Repeat a question until the answer parses.
///
/// Thirty answers in, unwinding on a typo would throw away the twenty-nine
/// before it. So a bad answer is re-asked and nothing else is lost.
pub fn ask_until<T>(
    question: &str,
    parse: impl Fn(&str) -> Result<T, String>,
) -> Result<T, Failure> {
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

fn parse_count(what: &str, typed: &str) -> Result<u32, String> {
    typed
        .parse::<u32>()
        .ok()
        .filter(|count| *count > 0)
        .ok_or_else(|| format!("{typed:?} is not a number of {what}"))
}

/// A slot's candidates, most-performed first.
///
/// **The record decides the order and the operator decides the list.** Sorting
/// by what has been performed puts the answer he usually gives at the top; the
/// list itself is his, because which exercises belong in a slot is preference
/// rather than a fact about anybody.
async fn offered(
    history: &(impl ExerciseHistory + Sync),
    slot: SlotId,
) -> Result<Vec<(String, Option<usize>)>, Failure> {
    let mut offers = Vec::new();
    for key in domain::prescription::candidates::for_slot(slot) {
        // **Only repetitions have a count to show.** `ExerciseHistory` answers
        // for exercises counted in reps, because that is what progression
        // needs — so a hold has no number here. Printing "never performed"
        // beside a couch stretch done every session would be worse than
        // printing nothing, which is what `None` renders as.
        let performed = match Exercise::named(key) {
            Some(Exercise::Reps(exercise)) => Some(
                history
                    .performances(exercise)
                    .await
                    .map_err(|error| Failure::message(error.to_string(), exit::STORE))?
                    .len(),
            ),
            _ => None,
        };
        offers.push(((*key).to_owned(), performed));
    }

    // Stable: equal counts keep the operator's own order, which is the
    // tie-break he stated in `docs/slot-candidates.md`.
    offers.sort_by_key(|(_, performed)| std::cmp::Reverse(performed.unwrap_or(0)));
    Ok(offers)
}

/// What the operator reads for an offered key: its name where the vocabulary
/// has it, and the key itself where it does not.
///
/// **The fallback is not a second rendering.** Every key a candidate list
/// offers names an exercise, and `ask_exercise` refuses one that does not; this
/// only declines to hide a key behind a blank while the list is printed.
fn named(key: &str) -> &str {
    Exercise::named(key).map_or(key, |exercise| exercise.name())
}

/// Ask which exercise fills a slot.
///
/// A number picks from the list; anything else is read as a vocabulary key, so
/// an exercise nobody thought to offer is one word rather than an impossibility.
fn ask_exercise(slot: SlotId, offers: &[(String, Option<usize>)]) -> Result<Exercise, Failure> {
    ask_exercise_after(slot, &[], offers)
}

/// As [`ask_exercise`], with lines said under the slot before its offers.
fn ask_exercise_after(
    slot: SlotId,
    said: &[String],
    offers: &[(String, Option<usize>)],
) -> Result<Exercise, Failure> {
    println!("\n{slot}");
    for line in said {
        println!("  {line}");
    }
    for (at, (key, performed)) in offers.iter().enumerate() {
        let seen = match performed {
            None => String::new(),
            Some(0) => "never performed".to_owned(),
            Some(1) => "1 session".to_owned(),
            Some(many) => format!("{many} sessions"),
        };
        println!("  {:>2}. {:<48} {seen}", at + 1, named(key));
    }

    let question = format!(
        "  which? [{}] ",
        offers.first().map_or("", |(key, _)| named(key))
    );
    ask_until(&question, |typed| {
        // **The offer is a vocabulary key either way.** A number picks one off
        // the list and a word is looked up, and both end at the same
        // `Exercise` — so a key that no longer names an exercise is caught here
        // rather than several hundred lines later.
        let key = if typed.is_empty() {
            offers
                .first()
                .map(|(key, _)| key.clone())
                .ok_or_else(|| "nothing is offered; name an exercise".to_owned())?
        } else if let Ok(number) = typed.parse::<usize>() {
            offers
                .get(number.wrapping_sub(1))
                .map(|(key, _)| key.clone())
                .ok_or_else(|| format!("there is no {number} on the list"))?
        } else {
            typed.to_owned()
        };
        Exercise::named(&key).ok_or_else(|| {
            format!(
                "{key:?} is not an exercise — pick a number, or name one from \
                 the vocabulary"
            )
        })
    })
}

/// A count the operator typed, as the domain's.
///
/// The questions refuse zero already; this is the conversion, and it fails only
/// where the two disagree about what a count may be.
fn count(value: u32) -> Result<RepCount, Failure> {
    RepCount::new(value).map_err(usage)
}

/// What a plan is authored against: the versions in force now (#192), and
/// today's load scales.
pub struct Ready {
    pub planned_with: PlannedWith,
    pub scales: Scales,
}

/// Refuse before asking anything if the store cannot hold what the answers make.
///
/// **And hand back what it found.** The questions need it as well as the store:
/// what one step up the bar is, and so what "beat it" comes to, is the plate
/// grid in `scales` rather than anything to ask about.
pub async fn ready(
    store: &(impl GenerationParameterStore + WorkoutStore + ProgressionStore + Sync),
) -> Result<Ready, Failure> {
    let planned_with = application::prescribe::planned_with(store, jiff::Timestamp::now())
        .await
        .map_err(|error| {
            usage(format!(
                "{error}. Nothing authored here could prescribe anything, so nothing was \
                 asked and nothing was written"
            ))
        })?;
    let scales = store
        .scales_on(jiff::ZonedDateTime::now().date())
        .await
        .map_err(|error| Failure::message(error.to_string(), exit::STORE))?;
    Ok(Ready {
        planned_with,
        scales,
    })
}

/// Ask which exercise fills a slot that carries its own sets and reps.
///
/// The plyometric and power blocks are set at the start of a block and read no
/// history, so they state their whole prescription and never alternate.
async fn ask_static(
    history: &(impl ExerciseHistory + Sync),
    slot: SlotId,
) -> Result<Fill<StaticFill>, Failure> {
    let offers = offered(history, slot).await?;
    let exercise = ask_exercise(slot, &offers)?;
    let sets = ask_until("  sets? [3] ", |typed| {
        if typed.is_empty() {
            return Ok(3);
        }
        parse_count("sets", typed)
    })?;
    let reps = ask_until("  reps? ", |typed| parse_count("reps", typed))?;
    Ok(Fill::Same(StaticFill {
        exercise,
        sets: count(sets)?,
        reps: count(reps)?,
    }))
}

/// Ask which exercise fills a slot that takes its prescription from the
/// parameters.
async fn ask_single(
    history: &(impl ExerciseHistory + Sync),
    slot: SlotId,
    pattern: PrimaryPattern,
    primary: Exercise,
    secondary: Option<(PrimaryPattern, Exercise)>,
) -> Result<Fill<Exercise>, Failure> {
    // **Each lift fills its own slot on its own session** (#973): the primary
    // on the heavier, the secondary on the lighter. What is left of the two
    // lower slots is the other session's accessory, which is what is asked.
    if let Some((secondary_pattern, lift)) = secondary {
        let primary_here = slot == pattern.slot();
        let secondary_here = slot == secondary_pattern.slot();
        if primary_here || secondary_here {
            let (lower, higher) = match (primary_here, secondary_here) {
                (true, true) => {
                    println!("\n{slot}");
                    println!("  {} — the secondary, on the lighter session", lift.name());
                    println!("  {} — the primary, on the heavier", primary.name());
                    (lift, primary)
                }
                (true, false) => {
                    let said = [
                        format!("{} — the primary, on the heavier session", primary.name()),
                        "and on the lighter session, the accessory:".to_owned(),
                    ];
                    let offers = offered(history, slot).await?;
                    (ask_exercise_after(slot, &said, &offers)?, primary)
                }
                (false, _) => {
                    let said = [
                        format!("{} — the secondary, on the lighter session", lift.name()),
                        "and on the heavier session, the accessory:".to_owned(),
                    ];
                    let offers = offered(history, slot).await?;
                    (lift, ask_exercise_after(slot, &said, &offers)?)
                }
            };
            return Ok(Fill::Alternating(ByIntensity { lower, higher }));
        }
    }

    // **The primary pattern's slot is the primary lift.** Authoring refuses a
    // programme that names one exercise as its primary and fills that slot with
    // another, and rightly — the ladder and the slot would be climbing different
    // things. So it is stated rather than asked, and the operator cannot answer
    // his way into a programme that will not author.
    if slot == pattern.slot() {
        println!("\n{slot}");
        println!(
            "  {} — the primary, so it fills its own slot",
            primary.name()
        );
        return Ok(Fill::Same(primary));
    }

    let offers = offered(history, slot).await?;
    let exercise = ask_exercise(slot, &offers)?;

    // A hold is the authored duration on every session, so there is nothing to
    // alternate: asking would be offering a distinction that does not exist.
    if matches!(slot.section(), Section::Mobility) {
        return Ok(Fill::Same(exercise));
    }

    let alternates = ask("  a different one on the other session? [no] ")?;
    if matches!(alternates.to_lowercase().as_str(), "y" | "yes") {
        let other = ask_exercise(slot, &offers)?;
        return Ok(Fill::Alternating(ByIntensity {
            lower: exercise,
            higher: other,
        }));
    }

    Ok(Fill::Same(exercise))
}

/// Every slot, asked in [`SlotId::ALL`] order.
///
/// **A field per slot rather than a list of answers**, which is what
/// [`SlotFills`] is for: there is no assembly step that could leave one out, and
/// no lookup that could fail. Adding a slot to the template is a compile error
/// here until it is asked.
async fn ask_fills(
    history: &(impl ExerciseHistory + Sync),
    pattern: PrimaryPattern,
    primary: Exercise,
    secondary: Option<(PrimaryPattern, Exercise)>,
) -> Result<SlotFills, Failure> {
    Ok(SlotFills {
        plyometric: ask_static(history, SlotId::Plyometric).await?,
        power: ask_static(history, SlotId::Power).await?,
        knee_dominant: ask_single(history, SlotId::KneeDominant, pattern, primary, secondary)
            .await?,
        upper_push: ask_single(history, SlotId::UpperPush, pattern, primary, secondary).await?,
        upper_pull: ask_single(history, SlotId::UpperPull, pattern, primary, secondary).await?,
        hip_dominant: ask_single(history, SlotId::HipDominant, pattern, primary, secondary).await?,
        biceps: ask_single(history, SlotId::Biceps, pattern, primary, secondary).await?,
        triceps: ask_single(history, SlotId::Triceps, pattern, primary, secondary).await?,
        wrist_flexion: ask_single(history, SlotId::WristFlexion, pattern, primary, secondary)
            .await?,
        wrist_extension: ask_single(history, SlotId::WristExtension, pattern, primary, secondary)
            .await?,
        core: ask_single(history, SlotId::Core, pattern, primary, secondary).await?,
        handstand_hold: ask_single(history, SlotId::HandstandHold, pattern, primary, secondary)
            .await?,
        dead_hang: ask_single(history, SlotId::DeadHang, pattern, primary, secondary).await?,
        hip_flexor_stretch: ask_single(
            history,
            SlotId::HipFlexorStretch,
            pattern,
            primary,
            secondary,
        )
        .await?,
        hip_external_rotator_stretch: ask_single(
            history,
            SlotId::HipExternalRotatorStretch,
            pattern,
            primary,
            secondary,
        )
        .await?,
        hamstring_stretch: ask_single(
            history,
            SlotId::HamstringStretch,
            pattern,
            primary,
            secondary,
        )
        .await?,
        groin_stretch: ask_single(history, SlotId::GroinStretch, pattern, primary, secondary)
            .await?,
    })
}

/// The patterns a block can be built around.
///
/// **Two, not four.** The ladder, the anchor and the entry test are all about a
/// lower-body maximum, and an upper push or pull is an accessory slot whichever
/// block it sits in. Stated by the operator, twice — the four-item list came
/// from treating `SlotId`'s patterns as interchangeable, which they are not.
const PATTERNS: [(PrimaryPattern, &str); 2] = [
    (PrimaryPattern::KneeDominant, "knee dominant"),
    (PrimaryPattern::HipDominant, "hip dominant"),
];

fn ask_pattern() -> Result<PrimaryPattern, Failure> {
    println!("\nwhich pattern is the primary?");
    for (at, (_, name)) in PATTERNS.iter().enumerate() {
        println!("  {}. {name}", at + 1);
    }
    ask_until("  which? [1] ", |typed| {
        let number = if typed.is_empty() {
            1
        } else {
            typed
                .parse::<usize>()
                .map_err(|_| format!("{typed:?} is neither of the two"))?
        };
        PATTERNS
            .get(number.wrapping_sub(1))
            .map(|(pattern, _)| *pattern)
            .ok_or_else(|| format!("there is no {number} on the list"))
    })
}

/// The gym's week, as the diary gives it, and the role a block gates on.
///
/// **Nothing is asked here any more.** This used to ask which session each of
/// the gym's days was — light or heavy — and write the answer onto the
/// programme, which is the copy issue #63 removes: a slot states its role, the
/// operator states it once in `fitness schedule add`, and a block reads it.
/// What is left is a lookup and two refusals.
///
/// **Ordinary days, not the days around the start.** A block starting inside a
/// holiday would otherwise be offered whatever that holiday left, which is the
/// alteration deciding the shape of the block rather than interrupting it. The
/// calendar takes the alteration out separately, as skips.
///
/// **The two sessions are not interchangeable.** The higher-intensity one is
/// where the ladder gates and where an entry test is taken, so a week with none
/// is a week no block can advance in.
fn gym_week(diary: &Diary, start: Date) -> Result<(TrainingWeek, SessionRole), Failure> {
    let Some(week) = diary.training_week(start, Discipline::Gym) else {
        return Err(usage(format!(
            "the schedule gives the gym no day of the week as of {start}, so there \
             is nothing for a mesocycle to run on. Record the week first: \
             fitness schedule add"
        )));
    };

    let gating = SessionRole::new(Relative::Higher, Relative::Lower);
    if !week.offers(gating) {
        return Err(usage(format!(
            "the gym's week as of {start} is {} — a block gates on the \
             higher-intensity session and takes its test in one, so it cannot run \
             in a week that holds none",
            week.describe()
        )));
    }

    println!(
        "\nthe schedule gives the gym {} as of {start}.",
        week.describe()
    );
    Ok((week, gating))
}

/// How many weeks the block gets, from the dates it has to run between.
///
/// **The operator states dates and the tool derives the plan.** "From the week
/// commencing 14 September through the week commencing 14 December" is how a
/// block gets decided; how that divides into an entry test and three phases is
/// the tool's job, and asking for a count of phase weeks was asking him to do
/// the arithmetic and the holidays in his head.
///
/// **So the dates are the only question.** Decision 0019 removed the arithmetic
/// and left the question standing, defaulted to the answer it had just worked
/// out — which invited an answer contradicting the end date the operator had
/// given one line earlier. A block that should end sooner is a block with an
/// earlier `ends?`, and a span too long for one block is refused rather than
/// quietly filled: fifteen phase weeks is where the top-set ladder stops being
/// liftable, and there is nothing to put in the remainder.
///
/// **What the schedule takes is taken here**, not discovered later. A week the
/// diary leaves nothing in is not a training week, so the span holds one fewer
/// — and because the calendar counts the same way in the other direction, a
/// duration derived here spans back to exactly these dates.
fn ask_weeks(
    climbing: Climbing,
    diary: &Diary,
    start: Date,
    week: &TrainingWeek,
) -> Result<u32, Failure> {
    loop {
        let last = ask_until("ends? ", |typed| {
            let ends = parse_date(typed)?;
            if ends <= start {
                return Err(format!("a block cannot end on {ends}, before it starts"));
            }
            Ok(ends)
        })?;

        // The gym's own losses. A day the other discipline keeps is a day this
        // programme cannot run, which is why the question is asked of the
        // diary rather than of a list of holidays.
        let skips: Vec<Skip> = diary
            .unavailable(start, last, Discipline::Gym)
            .into_iter()
            .map(Skip::day)
            .collect();
        let available = Calendar::training_weeks_within(start, last, week, &skips);

        // **A block's first week measures the maximum the rest is a share of,
        // and it is not a phase**, so `duration_weeks` is one fewer than the
        // span. A ladder has no such week — every week it holds is a climbing
        // week — so its duration is the span itself.
        let weeks = match climbing {
            // Unreachable: an SBS cycle's length is the chart's, so `ask_climb`
            // never gets here. Answered rather than left to a wildcard, so that
            // adding a template forces a decision here.
            Climbing::Linear | Climbing::Sbs => available,
            Climbing::Block => available.saturating_sub(1),
        };
        if weeks == 0 {
            println!("  {start} to {last} leaves no room to train — try a later end");
            continue;
        }

        report_span(start, last, available, &skips);

        match climbing {
            Climbing::Block => match BlockPlan::new(weeks) {
                Ok(plan) => {
                    describe(plan);
                    return Ok(weeks);
                }
                Err(error) => {
                    println!("  {error}");
                    println!("  {}", remedy(error));
                }
            },
            // **A ladder has no table to describe and no ceiling to refuse
            // against.** What it does need is somewhere to climb: one week is a
            // single session's load, not a progression. The climb itself lives
            // in linear progression rather than in the mesocycle, so
            // whether it makes a ladder over this duration is `Linear::new`'s
            // to answer at authoring.
            // Unreachable for `Sbs`, as above: the chart's four weeks are not
            // negotiated with the calendar.
            Climbing::Linear | Climbing::Sbs => {
                if weeks < 2 {
                    println!("  a ladder needs somewhere to climb, and {weeks} week is one load");
                    println!("  try a later end");
                    continue;
                }
                println!("  {weeks} weeks of climbing, at the rate linear progression climbs by.");
                return Ok(weeks);
            }
        }
    }
}

/// Which end of the span to move, for a duration no block can hold.
///
/// **The direction is the whole of the advice.** One line told the operator to
/// try a later end whichever way the block failed, and for a block already too
/// long that is the wrong way — following it makes the next attempt worse than
/// the one it was correcting.
const fn remedy(error: InvalidBlock) -> &'static str {
    match error {
        InvalidBlock::TooShort { .. } => "try a later end",
        // Fifteen phase weeks, plus the week that measures the anchor.
        InvalidBlock::TooLong { .. } => {
            "a block runs at most 15 weeks of phases, so 16 with its entry test \
             — try an earlier end"
        }
        // Not reachable from a duration, and a wrong word here would be worse
        // than a vague one.
        InvalidBlock::EntryTestTooLong { .. } => "try different dates",
    }
}

/// What the dates came to, and what the diary took out of them.
fn report_span(start: Date, last: Date, available: u32, skips: &[Skip]) {
    let taken: Vec<String> = skips.iter().map(ToString::to_string).collect();
    if taken.is_empty() {
        println!("  {available} weeks, {start} to {last}. Nothing lost to the schedule.");
        return;
    }
    // **Printed rather than silently absorbed.** Silence here looks identical
    // to the bug where a week away quietly cost a rung.
    println!(
        "  {available} weeks, {start} to {last}, after the schedule takes {}.",
        taken.join(", ")
    );
}

/// The split, said back in the words the operator's own table uses.
fn describe(plan: BlockPlan) {
    println!(
        "  the test, then {} accumulation, {} intensification, {} realisation — {} weeks in all.",
        plan.accumulation_weeks(),
        plan.intensification_weeks(),
        plan.realisation_weeks(),
        plan.duration_weeks().saturating_add(1),
    );
    println!("  The last realisation week is the exit test.");
}

/// What the record says the primary is worth, as a one-rep maximum.
struct Best {
    /// The set's own load and repetitions, so the operator can see what the
    /// number was read off rather than being handed a figure.
    load: Kg,
    reps: u32,
    on: Date,
    /// Converted through the repetition-maximum table, and quantised onto the
    /// grid the exercise is loaded on.
    maximum: Kg,
}

/// What a completed set is worth as a one-rep maximum.
///
/// The same published table the block's own percentages run on
/// ([`rep_max`]), applied in the other direction: a set of `n` at zero in
/// reserve *is* an `n`-rep maximum, so dividing by its share gives the one-rep
/// maximum it implies.
impl Best {
    /// The set this was read off, as the operator would say it.
    ///
    /// **The set, not just the number.** A maximum handed over bare is a figure
    /// to be trusted or not; the set behind it is something he can recognise.
    fn describe(&self, lift: &str) -> String {
        if self.reps == 1 {
            format!("your best {lift} is {}kg, on {}", self.load, self.on)
        } else {
            format!(
                "your best {lift} is {}kg × {}, on {} — a maximum of {}kg",
                self.load, self.reps, self.on, self.maximum,
            )
        }
    }
}

fn as_one_rep_max(load: Kg, reps: RepCount) -> Option<Kg> {
    let points = i64::from(rep_max(reps)?.as_basis_points());
    let grams = i64::try_from(load.as_grams())
        .ok()?
        .checked_mul(10_000)?
        .checked_div(points)?;
    Some(Kg::from_grams(u64::try_from(grams).ok()?))
}

/// The best one-rep maximum the record implies for a lift.
///
/// **Every completed set is a candidate, not just the heaviest.** A triple at 85
/// implies more than a single at 88, and the block's own percentages already
/// agree — so the comparison is made in the unit the anchor is stated in rather
/// than in bare load.
///
/// **Warm-ups among them** (issue #127). The record holds six back squat days
/// whose heaviest completed set is a bridging single tagged warm-up, and a
/// single at 92.5 is evidence about a maximum whatever the source called it. It
/// moves no number the record currently implies — the working sets win on every
/// lift — which is the point: the narrowing was wrong rather than load-bearing.
///
/// `None` where nothing has been performed, which is a real state: an exercise
/// exists before it is prescribed and is prescribed before it has been done.
async fn best_of(
    history: &(impl ExerciseHistory + Sync),
    lift: RepsExercise,
    scale: Option<&LoadSteps>,
) -> Result<Option<Best>, Failure> {
    let performances = history
        .performances(lift)
        .await
        .map_err(|error| Failure::message(error.to_string(), exit::STORE))?;

    let mut best: Option<Best> = None;
    for (performance, _) in performances {
        for set in &performance.sets {
            let Load::Absolute(load) = set.load() else {
                continue;
            };
            let Some(reps) = set.reps() else {
                continue;
            };
            let Some(maximum) = as_one_rep_max(load, reps) else {
                continue;
            };
            let maximum = scale.map_or(maximum, |steps| steps.quantise(maximum));
            if best
                .as_ref()
                .is_none_or(|held| maximum.as_grams() > held.maximum.as_grams())
            {
                best = Some(Best {
                    load,
                    reps: reps.as_u32(),
                    on: performance.on(),
                    maximum,
                });
            }
        }
    }
    Ok(best)
}
/// The anchor, once the load and where it came from are settled.
///
/// **No ceiling is ever asked for here.** `Anchor::failed` is what an entry test
/// *found*, and this is authored before the test is taken.
fn anchor(load: Kg, from: Date, provenance: AnchorProvenance) -> Result<Anchor, Failure> {
    Anchor::new(load, None, provenance, from).map_err(usage)
}

fn declared_load(typed: &str) -> Result<Kg, String> {
    if typed.is_empty() {
        return Err("the ramp aims at this, so there is no sensible default".to_owned());
    }
    Kg::try_from(typed.trim_end_matches("kg").to_owned()).map_err(|error| error.to_string())
}

/// Which of the three programmes this build can author.
///
/// **The wizard reached one of them until 2026-09-02.** It authored a block
/// whatever the operator wanted, and the only way to a test or a ladder was a
/// hand-written document — which is the input format it has now replaced
/// outright.
const TEMPLATES: [(&str, &str); 4] = [
    ("sbs", "Stronger By Science's four-week chart, twice a week"),
    (
        "block",
        "accumulate, intensify, realise — and test at each end",
    ),
    ("linear", "one ladder, climbing every week it runs"),
    ("test", "a single week, measuring"),
];

fn ask_template() -> Result<&'static str, Failure> {
    println!("which kind of mesocycle?");
    for (at, (name, gloss)) in TEMPLATES.iter().enumerate() {
        println!("  {:>2}. {name:<8} {gloss}", at.saturating_add(1));
    }
    ask_until("  which? [1] ", |typed| {
        if typed.is_empty() {
            return Ok(TEMPLATES[0].0);
        }
        TEMPLATES
            .iter()
            .enumerate()
            .find(|(at, (name, _))| {
                typed == at.saturating_add(1).to_string() || typed.eq_ignore_ascii_case(name)
            })
            .map(|(_, (name, _))| *name)
            .ok_or_else(|| format!("{typed:?} is not one of the four"))
    })
}

/// The questions every programme answers, whatever its template.
struct Common {
    plan: PlanName,
    start: Date,
    pattern: PrimaryPattern,
    week: TrainingWeek,
    gating: SessionRole,
}

fn ask_common(diary: &Diary, template: &str) -> Result<Common, Failure> {
    // **The plan is what is named, not the mesocycle** (issue #86). A mesocycle
    // is the *n*th gym mesocycle of a plan; the name is the plan's, and
    // re-authoring under it is what corrects the plan as a whole.
    let plan = ask_until("which plan? ", |typed| {
        PlanName::try_from(typed.to_owned()).map_err(|error| {
            format!(
                "{error} — a plan is identified by its name, and this {template} \
                 goes into the plan you name here"
            )
        })
    })?;
    let start = ask_until("starts? ", parse_date)?;

    let pattern = ask_pattern()?;
    let (week, gating) = gym_week(diary, start)?;

    Ok(Common {
        plan,
        start,
        pattern,
        week,
        gating,
    })
}

/// Who published this mesocycle, and which of its microcycles this is.
///
/// **Answered with defaults rather than looked up.** This build holds no
/// catalogue of published gym programmes — the chart is a table in `domain` and
/// the title is the operator's to state — so the questions carry the answers
/// settled on 2026-09-06 and take Return for each.
fn ask_provided(microcycles: Vec<u32>) -> Result<ProvidedFrom, Failure> {
    println!("\nwho published this, and which of its microcycles this is");
    ProvidedFrom::new(ask_programme()?, microcycles).map_err(|error| Failure::usage(&error))
}

/// Which published programme, and who published it.
fn ask_programme() -> Result<ExternalProgramme, Failure> {
    let provider = ask_until("  provider? [Stronger By Science] ", |typed| {
        let typed = if typed.is_empty() {
            "Stronger By Science"
        } else {
            typed
        };
        Provider::try_from(typed.to_owned()).map_err(|error| error.to_string())
    })?;
    let programme = ask_until("  programme? [Squat 2x Int] ", |typed| {
        let typed = if typed.is_empty() {
            "Squat 2x Int"
        } else {
            typed
        };
        ProgrammeName::try_from(typed.to_owned()).map_err(|error| error.to_string())
    })?;
    Ok(ExternalProgramme::new(provider, programme))
}

/// **Asked after the duration, not before it.** The dates are what a programme
/// *is*; the lift is the first thing it is about, and the seventeen slots
/// follow it. Moving it in front of `ends?` puts an exercise between two dates.
///
/// **Offered rather than typed, since 2026-09-07.** The pattern narrows the
/// primary to three exercises knee-dominant or two hip-dominant, and until now
/// this took free text — so answering it needed the operator to already know
/// which lifts were acceptable, and a typo came back as "not in the
/// vocabulary" rather than as a list. A word is still read as a key, so a lift
/// off the list is one word away; what changed is that nothing has to be
/// remembered to answer.
pub fn ask_lift(template: &str, pattern: PrimaryPattern) -> Result<RepsExercise, Failure> {
    let offers = domain::prescription::candidates::for_primary(pattern);
    println!("\nthe lift this {template} is about");
    for (at, key) in offers.iter().enumerate() {
        println!("  {:>2}. {}", at.saturating_add(1), named(key));
    }

    let question = format!("  which? [{}] ", offers.first().copied().map_or("", named));
    ask_until(&question, move |typed| {
        let key = if typed.is_empty() {
            (*offers
                .first()
                .ok_or_else(|| "nothing is offered; name an exercise".to_owned())?)
            .to_owned()
        } else if let Ok(number) = typed.parse::<usize>() {
            (*offers
                .get(number.wrapping_sub(1))
                .ok_or_else(|| format!("there is no {number} on the list"))?)
            .to_owned()
        } else {
            typed.to_owned()
        };
        match Exercise::named(&key) {
            Some(Exercise::Reps(exercise)) => Ok(exercise),
            Some(_) => Err(format!(
                "{key:?} is not counted in repetitions, and a primary needs one"
            )),
            None => Err(format!(
                "{key:?} is not an exercise — pick a number, or name one from \
                 the vocabulary"
            )),
        }
    })
}

async fn ask_mesocycle(
    template: &'static str,
    diary: &Diary,
    history: &(impl ExerciseHistory + Sync),
    parameters: &Ready,
) -> Result<(PlanName, Authored), Failure> {
    match template {
        "test" => ask_test(diary, history, parameters).await,
        "sbs" => ask_climb(Climbing::Sbs, diary),
        "linear" => ask_climb(Climbing::Linear, diary),
        _ => ask_climb(Climbing::Block, diary),
    }
}

/// **A test is a week, so it is never asked how long it is.** `Shape::Test` has
/// nowhere to put a duration, and `Test::week` derives the calendar from the
/// start alone.
async fn ask_test(
    diary: &Diary,
    history: &(impl ExerciseHistory + Sync),
    parameters: &Ready,
) -> Result<(PlanName, Authored), Failure> {
    println!("A test: one week, measuring.\n");
    let common = ask_common(diary, "test")?;
    let lift = ask_lift("test", common.pattern)?;
    let primary = lift.name();

    let scale = parameters.scales.for_exercise(Exercise::Reps(lift));
    let best = best_of(history, lift, scale).await?;

    println!("\nwhat should the test aim at?");
    // **Deferring is the ordinary case**: a test between two programmes is for
    // the load the lift has got to, and what the record shows is what knows
    // that. A number here is the seed at the front of a sequence — the one
    // anchor in the model that nothing can derive, because nothing came before
    // it to measure one.
    let asserted = match best.as_ref() {
        Some(best) => {
            println!("  {}", best.describe(primary));
            println!("   1. whatever the record says the lift is at by then");
            println!("   2. a number of my own");
            let choice = ask_until("  which? [1] ", |typed| match typed {
                "" | "1" => Ok(1),
                "2" => Ok(2),
                other => Err(format!("{other:?} is not one of the two")),
            })?;
            if choice == 1 {
                None
            } else {
                Some(anchor(
                    ask_until("  what should it aim at? ", declared_load)?,
                    common.start,
                    AnchorProvenance::Asserted,
                )?)
            }
        }
        // Nothing performed, so there is nothing to describe and nothing the
        // record could hand over either.
        None => Some(anchor(
            ask_until("  what should it aim at? ", declared_load)?,
            common.start,
            AnchorProvenance::Asserted,
        )?),
    };
    let reps = ask_until("  attempted at how many reps? [1] ", |typed| {
        if typed.is_empty() {
            return Ok(1);
        }
        parse_count("reps", typed)
    })?;

    // **A test may be a programme's or nobody's.** *Squat 2x Int* gives a test
    // week, and which of its weeks that is is the programme's to say (#794); a
    // week that exists only to measure a lift before something else begins was
    // given by nobody, and may not claim otherwise.
    let given = ask_until("\n  is this a programme's test week? [y/N] ", yes_or_no)?;
    let programme = if given {
        println!("\nwhose test week this is");
        Some(ask_programme()?)
    } else {
        None
    };

    let secondary = match ask_secondary(common.pattern)? {
        None => None,
        Some((pattern, lift)) => {
            let best = best_of(
                history,
                lift,
                parameters.scales.for_exercise(Exercise::Reps(lift)),
            )
            .await?;
            println!("\nwhat should the {} test aim at?", lift.name());
            if let Some(best) = best.as_ref() {
                println!("  {}", best.describe(lift.name()));
            }
            // A lift's first test has nothing behind it to read, so this is
            // asked where the primary's could be deferred.
            let typed = ask("  what should it aim at? [what the record says] ")?;
            let asserted = if typed.is_empty() {
                None
            } else {
                Some(anchor(
                    declared_load(&typed).map_err(usage)?,
                    common.start,
                    AnchorProvenance::Asserted,
                )?)
            };
            let programme = if given {
                println!("\nwhose test week it is for the {}", lift.name());
                Some(ask_programme()?)
            } else {
                None
            };
            Some(AuthoredSecondary {
                lift: Secondary::new(pattern, Exercise::Reps(lift), programme),
                asserted,
            })
        }
    };

    Ok((
        common.plan,
        Authored {
            start: common.start,
            pattern: common.pattern,
            primary_exercise: Exercise::Reps(lift),
            week: common.week,
            shape: Shape::Test {
                reps: count(reps)?,
                programme,
                asserted,
            },
            secondary,
        },
    ))
}

fn yes_or_no(typed: &str) -> Result<bool, String> {
    match typed.to_lowercase().as_str() {
        "" | "n" | "no" => Ok(false),
        "y" | "yes" => Ok(true),
        other => Err(format!("{other:?} is not y or n")),
    }
}

/// Which climbing template, and so which week the span's first one is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Climbing {
    /// Every week it holds is a climbing week.
    Linear,
    /// The first week measures the anchor and is not a phase.
    Block,
    /// A published chart: four weeks, stated, with its test as the last session.
    Sbs,
}

fn ask_climb(climbing: Climbing, diary: &Diary) -> Result<(PlanName, Authored), Failure> {
    // **None of the three is asked what it climbs from any more.** An anchor
    // belongs to a microcycle and is a function of the test before it, so a
    // programme that climbs reads one rather than stating one. What still states
    // one is the test at the front of a sequence, which has nothing to read.
    let template = match climbing {
        Climbing::Linear => "ladder",
        Climbing::Block => "block",
        Climbing::Sbs => "cycle",
    };
    println!("A {template}: what it is, before what it contains.\n");
    let common = ask_common(diary, template)?;
    // **Never asked how long it is.** The chart is four weeks; offering the
    // question would invite an answer this build cannot prescribe, exactly as a
    // test is never asked its duration.
    let weeks = if matches!(climbing, Climbing::Sbs) {
        domain::prescription::sbs::WEEKS
    } else {
        ask_weeks(climbing, diary, common.start, &common.week)?
    };
    let lift = ask_lift(template, common.pattern)?;

    let shape = match climbing {
        Climbing::Linear => Shape::Linear {
            gating: common.gating,
            weeks,
        },
        // The chart states every set it runs, so there is nothing to ask about
        // the shape — only about who published it. What week one programmes from
        // is read off the record when a session is asked for, which is what lets
        // `fitness plan` author three of these months ahead.
        Climbing::Sbs => Shape::Provided {
            from: ask_provided((1..=domain::prescription::sbs::WEEKS).collect())?,
        },
        Climbing::Block => {
            let entry_reps = ask_until(
                "  the entry test attempts it at how many reps? [3] ",
                |typed| {
                    if typed.is_empty() {
                        return Ok(3);
                    }
                    parse_count("reps", typed)
                },
            )?;
            let typed = ask("  and the light session of that week runs at? [skip] ")?;
            let light = if typed.is_empty() {
                None
            } else {
                Some(declared_load(&typed).map_err(usage)?)
            };
            // **Asked only where nothing can answer it.** The entry test ramps
            // toward what the lift is at; where something measured that, the
            // record says so and this week reads it. A number is wanted only at
            // the front of a sequence, where there is nothing behind to read.
            let typed = ask("  and it ramps toward? [what the record says] ")?;
            let asserted = if typed.is_empty() {
                None
            } else {
                Some(anchor(
                    declared_load(&typed).map_err(usage)?,
                    common.start,
                    AnchorProvenance::Asserted,
                )?)
            };
            Shape::Block {
                gating: common.gating,
                weeks,
                entry_test: Some(
                    EntryTest::new(count(entry_reps)?, light, asserted).map_err(usage)?,
                ),
            }
        }
    };

    // **Only a provided cycle takes a secondary lift**, under a programme of
    // its own: spring 2027's leg press follows *Squat 1x Int* beside the
    // deadlift's *DL 1x Int* (#973).
    let secondary = if matches!(climbing, Climbing::Sbs) {
        match ask_secondary(common.pattern)? {
            None => None,
            Some((pattern, secondary)) => {
                println!("\nthe programme the {} follows", secondary.name());
                Some(AuthoredSecondary {
                    lift: Secondary::new(
                        pattern,
                        Exercise::Reps(secondary),
                        Some(ask_programme()?),
                    ),
                    asserted: None,
                })
            }
        }
    } else {
        None
    };

    Ok((
        common.plan,
        Authored {
            start: common.start,
            pattern: common.pattern,
            primary_exercise: Exercise::Reps(lift),
            week: common.week,
            shape,
            secondary,
        },
    ))
}

/// The secondary lift, where the lighter session runs one (#973).
///
/// **Its pattern defaults to the other one**: the week's two sessions are
/// ordinarily a hinge and a squat pattern, and the primary is the more taxing.
fn ask_secondary(
    primary: PrimaryPattern,
) -> Result<Option<(PrimaryPattern, RepsExercise)>, Failure> {
    let runs = ask_until(
        "\n  does the lighter session run a secondary lift? [y/N] ",
        yes_or_no,
    )?;
    if !runs {
        return Ok(None);
    }
    let other = PATTERNS
        .iter()
        .position(|(pattern, _)| *pattern != primary)
        .unwrap_or(0);
    println!("\nwhich pattern is the secondary?");
    for (at, (_, name)) in PATTERNS.iter().enumerate() {
        println!("  {}. {name}", at + 1);
    }
    let pattern = ask_until(&format!("  which? [{}] ", other + 1), |typed| {
        let number = if typed.is_empty() {
            other + 1
        } else {
            typed
                .parse::<usize>()
                .map_err(|_| format!("{typed:?} is neither of the two"))?
        };
        PATTERNS
            .get(number.wrapping_sub(1))
            .map(|(pattern, _)| *pattern)
            .ok_or_else(|| format!("there is no {number} on the list"))
    })?;
    Ok(Some((pattern, ask_lift("lighter session", pattern)?)))
}

/// Ask, and author.
///
/// **Nothing is written to disk.** The questions produced a TOML document until
/// 2026-09-06 and that document was then read back; what it carried is now
/// carried by [`Authored`], and the store is the only record.
///
/// **It writes a whole plan, not a mesocycle** (issue #86). The plan in force
/// under the name given is read, this mesocycle is put into its gym programme,
/// and the lot is re-authored — which is what lets `fitness plan` write the
/// cycling side and this command write the gym side of the same plan without
/// either superseding the other.
///
/// # Errors
///
/// [`Failure`] if there is nobody to ask, if the store holds no generation
/// parameters or no schedule, or if what the answers make is refused.
pub async fn add(store: &Store, zone: &OperatorZone) -> Result<(), Failure> {
    interactive()?;

    let history = store.exercise_history();

    // **Asked before the first question, not discovered after the last.** A
    // programme cannot be authored against nothing (§ 14), and finding that out
    // at the end costs the operator every answer he has just given. Setting the
    // machine up is what puts them there; see `setup::seed_parameters`.
    let parameter_store = store.parameters();
    let parameters = ready(&parameter_store).await?;

    let diary = store
        .diary()
        .diary()
        .await
        .map_err(|error| Failure::message(error.to_string(), exit::STORE))?;

    let template = ask_template()?;
    let (name, answers) = ask_mesocycle(template, &diary, &history, &parameters).await?;

    println!("\nAnd the slots. A number picks from the list; anything else is read");
    println!("as an exercise, so something you have never done is one word away.");

    let secondary = answers
        .secondary
        .as_ref()
        .map(|secondary| (secondary.lift.pattern(), secondary.lift.exercise()));
    let fills = ask_fills(
        &history,
        answers.pattern,
        answers.primary_exercise,
        secondary,
    )
    .await?;

    // **The days the gym loses, worked out here and recorded.** The schedule
    // knows when there is room to train and which slots are the gym's; the
    // programme is told its window and reads back what it loses. Resolved at
    // authoring so the stored programme is complete on its own — a holiday
    // coming off the calendar afterwards cannot retroactively move what it
    // prescribed.
    let interruptions = interruptions(&diary, &answers);

    let mesocycle = domain::prescription::authored::mesocycle(
        answers,
        fills,
        &interruptions,
        zone.as_time_zone(),
        &parameters.planned_with.linear,
        &parameters.scales,
    )
    .map_err(|error| Failure::usage(&error))?;

    let plans = store.plans(zone);
    let existing = plans
        .named(&name)
        .await
        .map_err(|error| Failure::message(error.to_string(), exit::STORE))?;
    let plan = with_gym(name, existing.as_ref(), mesocycle.clone())?;

    let (id, authored) = Authoring::new(plans)
        .author(&plan)
        .await
        .map_err(|error| Failure::message(error.to_string(), exit::STORE))?;

    output::mesocycle_authored(id, authored, &plan, &mesocycle, &parameters);
    Ok(())
}

/// The plan with this mesocycle in its gym programme.
///
/// **A mesocycle is placed by the day it starts.** Adding one is ordinarily
/// appending — the autumn's four go in one at a time — and re-running with a
/// start date already in the plan replaces that mesocycle, which is how a
/// mesocycle is corrected now that it has no name of its own to re-author under.
///
/// The cycling side is carried through untouched, so `fitness plan` and this
/// command can write the two halves of one plan in either order.
fn with_gym(
    name: PlanName,
    existing: Option<&Plan>,
    mesocycle: GymMesocycle,
) -> Result<Plan, Failure> {
    let start = mesocycle.calendar().start();
    let mut gym: Vec<GymMesocycle> = existing
        .and_then(Plan::gym)
        .map(|side| {
            side.mesocycles()
                .filter(|held| held.calendar().start() != start)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    gym.push(mesocycle);
    gym.sort_by_key(|held| held.calendar().start());

    Plan::new(
        name,
        jiff::Timestamp::now(),
        Some(Mesocycles::new(gym).map_err(|error| Failure::usage(&error))?),
        existing.and_then(Plan::cycling).cloned(),
    )
    .map_err(|error| Failure::usage(&error))
}

/// What `plan` already knows before the gym questions begin.
///
/// A struct rather than five arguments because they arrive together and mean one
/// thing: the gym programme the operator has already chosen by picking a
/// provider, a lift and a start date.
pub struct GymOutline<'a> {
    pub start: Date,
    pub pattern: PrimaryPattern,
    pub lift: RepsExercise,
    /// Who published it, and under what name.
    pub published: &'a ExternalProgramme,
    /// Progressions after the entry test.
    pub progressions: usize,
}

/// The week the plan opens on, measuring the lift the rest of it is about.
///
/// **The programme's own test week**, not a generic week measuring a lift:
/// *Squat 2x Int*'s is its taper and one-repetition maximum, which is what the
/// block opens on (issue #59), and recorded as its test week (#794).
///
/// Nothing precedes it in the plan, so there is nothing for its target to
/// inherit from: it is declared, from the record where the record speaks.
///
/// **Which week it is, is the programme's to say and not a question.** It
/// asked until 2026-09-07, and there was only ever one answer: a test week is
/// the only thing an entry test can be derived from, so offering the choice
/// invited a wrong one. The operator: *"it doesn't make sense to ask which
/// microcycle to derive the entry test from because it can only be derived from
/// a test week."*
fn ask_entry_test(
    lift: RepsExercise,
    published: &ExternalProgramme,
    best: Option<&Best>,
    start: Date,
) -> Result<Shape, Failure> {
    println!("\nthe entry test");
    let reps = ask_until("  attempted at how many reps? [1] ", |typed| {
        if typed.is_empty() {
            return Ok(1);
        }
        parse_count("reps", typed)
    })?;
    // **This one always states a number**, and it is the only week in the plan
    // that does. It is at the front: nothing ran before it, so there is no test
    // for it to read an anchor off and the operator supplies one. Everything
    // after it — this test's own result included — is read from the record.
    let asserted = match best {
        Some(best) => {
            println!("  {}", best.describe(lift.name()));
            println!(
                "   1. what the record stands at{:>13}",
                format!("{}kg", best.maximum)
            );
            println!("   2. a number of my own");
            let choice = ask_until("  which? [1] ", |typed| match typed {
                "" | "1" => Ok(1),
                "2" => Ok(2),
                other => Err(format!("{other:?} is not one of the two")),
            })?;
            if choice == 1 {
                // Arithmetic over a set taken to failure, dated to that set.
                anchor(best.maximum, best.on, AnchorProvenance::Estimated)?
            } else {
                anchor(
                    ask_until("  what should it aim at? ", declared_load)?,
                    start,
                    AnchorProvenance::Asserted,
                )?
            }
        }
        None => anchor(
            ask_until("  what should it aim at? ", declared_load)?,
            start,
            AnchorProvenance::Asserted,
        )?,
    };

    Ok(Shape::Test {
        reps: count(reps)?,
        programme: Some(published.clone()),
        asserted: Some(asserted),
    })
}

/// The gym half of a plan: an entry test and the progressions after it.
///
/// **This is `plan` composing the wizard rather than restating it** (issue #73).
/// Every question here is one `mesocycle add` already asks; what differs is that
/// they are asked once for the whole plan instead of once per mesocycle, and the
/// four mesocycles are laid out from the answers rather than typed in over three
/// months.
///
/// **No progression states an anchor.** Each opens from the cycle before it —
/// week 4 day 2 is a one-repetition maximum, so each leaves the next one's
/// opening behind it — and those tests have not happened when the plan is
/// authored. What seeds the chain is the entry test at the front, which is the
/// one week with nothing behind it to read.
///
/// # Errors
///
/// [`Failure`] if the schedule gives the gym no days as of `start`, if there is
/// nobody to ask, or if the answers do not assemble into a mesocycle.
pub async fn gym_side(
    store: &Store,
    zone: &OperatorZone,
    parameters: &Ready,
    outline: &GymOutline<'_>,
) -> Result<Vec<GymMesocycle>, Failure> {
    let GymOutline {
        start,
        pattern,
        lift,
        published,
        progressions,
    } = *outline;
    let history = store.exercise_history();
    let diary = store
        .diary()
        .diary()
        .await
        .map_err(|error| Failure::message(error.to_string(), exit::STORE))?;

    println!("\nthe gym side: asked once, for the whole plan\n");
    let (week, _) = gym_week(&diary, start)?;

    println!("\nAnd the slots. A number picks from the list; anything else is read");
    println!("as an exercise, so something you have never done is one word away.");
    let fills = ask_fills(&history, pattern, Exercise::Reps(lift), None).await?;

    let scale = parameters.scales.for_exercise(Exercise::Reps(lift));
    let best = best_of(&history, lift, scale).await?;

    let entry = ask_entry_test(lift, published, best.as_ref(), start)?;

    let mut shapes: Vec<(Date, Shape)> = vec![(start, entry)];
    for cycle in 0..progressions {
        let weeks = 1 + cycle * (domain::prescription::sbs::WEEKS as usize);
        let at = week_after(start, weeks)?;
        let numbers: Vec<u32> = (1..=domain::prescription::sbs::WEEKS).collect();
        shapes.push((
            at,
            Shape::Provided {
                from: ProvidedFrom::new(published.clone(), numbers)
                    .map_err(|error| Failure::usage(&error))?,
            },
        ));
    }

    let mut mesocycles = Vec::new();
    for (at, shape) in shapes {
        let answers = Authored {
            start: at,
            pattern,
            primary_exercise: Exercise::Reps(lift),
            week: week.clone(),
            shape,
            secondary: None,
        };
        let skips = interruptions(&diary, &answers);
        mesocycles.push(
            domain::prescription::authored::mesocycle(
                answers,
                fills.clone(),
                &skips,
                zone.as_time_zone(),
                &parameters.planned_with.linear,
                &parameters.scales,
            )
            .map_err(|error| Failure::usage(&error))?,
        );
    }
    Ok(mesocycles)
}

/// The Monday `weeks` after this one.
fn week_after(date: Date, weeks: usize) -> Result<Date, Failure> {
    let weeks = i64::try_from(weeks).map_err(|_| usage("a plan longer than the calendar"))?;
    date.checked_add(jiff::Span::new().weeks(weeks))
        .map_err(|_| usage("a plan running past the end of the calendar"))
}

/// The days this programme's window loses, from the schedule.
///
/// Empty where nothing has been recorded about the operator's week, which is a
/// machine that has not run `fitness schedule add` yet — not a claim that the
/// block runs through everything. The window itself is
/// [`Authored::window`](domain::prescription::Authored::window), which is where
/// the reasoning about its span lives.
fn interruptions(diary: &Diary, answers: &Authored) -> Vec<Skip> {
    let Some((from, until)) = answers.window() else {
        return Vec::new();
    };
    diary
        .unavailable(from, until, Discipline::Gym)
        .into_iter()
        .map(Skip::day)
        .collect()
}
