//! Which discipline and which session each free slot of a week takes (#673).
//!
//! **Worked out, never stated.** The operator, 2026-10-31: a pattern says when
//! he is free and whether each slot is longer or shorter — *"evenings are
//! shorter sessions and sunday morning is longer, it doesn't matter how
//! long"* — and the rest follows from rules. Moving Friday evening to Saturday
//! evening is then one changed slot, and the week rearranges itself.
//!
//! The rules, in the order they are applied:
//!
//! 1. **At most [`Limits`]**: a session a day and six days a week. Where a day
//!    has to go it is the last of the week, so the next starts fresh.
//! 2. **The slots a day uses are the ones that make the shortest gap in the
//!    week as long as possible**, counted in parts of a day. With Friday and
//!    Sunday evenings fixed and all of Saturday free, Saturday evening wins: a
//!    morning and an afternoon either side.
//! 3. **The gym takes half the sessions, rounded up, and cycling the rest, and
//!    they alternate.**
//! 4. **A longer slot takes the long, easier ride** where cycling has two or
//!    more rides and one of them can have it; with two, the later. Every other
//!    ride is the shorter, harder one, and a single ride is the harder one.
//! 5. **The harder gym session is the one with the most recovery before it**,
//!    counted between sessions rather than calendar days. That is the
//!    full-body split of one or two gym sessions; three alternate their
//!    primaries (#676), so a role is not this module's to give them.
//!
//! **Choosing the slots reads a week as though it repeats**, so the gap before
//! Monday's session is from the week's own last: which slots a week uses
//! depends on that week's free time alone.
//!
//! **A fixture is a session to recover from** (#996). Padel on a Sunday
//! evening is never given a session, but the recovery before Monday's is
//! counted from it, and so is the recovery before any session it falls ahead
//! of in the week. It plays no part in choosing the slots.
//!
//! **The roles read the week before as it was** (#960). The recovery before a
//! week's first session is from the last session of the week before, as that
//! week's own free time arranges it. That is what makes Sunday morning to
//! Monday evening a shorter recovery than Wednesday to Friday — and it stays
//! so when only the *following* Sunday moves to Saturday afternoon, which
//! read as repeating gave Monday six parts of a day and the harder session.

use std::collections::BTreeMap;

use super::{Allocation, Discipline, Relative, SessionRole};
use jiff::civil::Weekday;

use crate::schedule::{Fixture, PartOfDay, SlotLength, TrainingSlot};

/// How much of the free time a week may use.
///
/// **Parameters, not constants**: the operator stated them on 2026-10-31 and
/// said they are liable to change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub sessions_a_day: u8,
    pub days_a_week: u8,
}

impl Limits {
    /// What the operator stated on 2026-10-31.
    pub const STATED: Self = Self {
        sessions_a_day: 1,
        days_a_week: 6,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Self::STATED
    }
}

/// The shorter, harder session.
const HARDER: SessionRole = SessionRole::new(Relative::Higher, Relative::Lower);
/// The longer, easier session.
const EASIER: SessionRole = SessionRole::new(Relative::Lower, Relative::Higher);

/// Parts of a day in a week, which the gaps are counted in.
const PARTS_A_WEEK: usize = 21;

/// Where a part of a day sits in the week, in parts of a day from Monday
/// morning.
fn at(weekday: Weekday, part: PartOfDay) -> usize {
    let part = match part {
        PartOfDay::Morning => 0,
        PartOfDay::Afternoon => 1,
        PartOfDay::Evening => 2,
    };
    usize::try_from(weekday.to_monday_zero_offset()).unwrap_or(0) * 3 + part
}

/// Where a slot sits in the week.
fn position(slot: TrainingSlot) -> usize {
    at(slot.weekday, slot.part)
}

/// Where each fixture sits in the week.
fn fixed(fixtures: &[Fixture]) -> Vec<usize> {
    fixtures
        .iter()
        .map(|fixture| at(fixture.weekday, fixture.part))
        .collect()
}

/// The last session of a week, a fixture among them, which the week after
/// counts its first recovery from ([`last_session`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastSession(usize);

/// The parts of a day between each session and the one before it, the first
/// reaching back to the week's last.
fn gaps_before(positions: &[usize]) -> Vec<usize> {
    let Some(last) = positions.last() else {
        return Vec::new();
    };
    let mut previous = *last;
    positions
        .iter()
        .map(|at| {
            let gap = (at + PARTS_A_WEEK - previous - 1) % PARTS_A_WEEK;
            previous = *at;
            // A single session has the whole rest of the week either side.
            if positions.len() == 1 {
                PARTS_A_WEEK - 1
            } else {
                gap
            }
        })
        .collect()
}

/// The parts of a day before each session, counted from the session or
/// fixture before it in the week, or else from `before`, the last of the week
/// before, or a whole week further back where that week had none.
fn recovery(positions: &[usize], fixtures: &[usize], before: Option<usize>) -> Vec<usize> {
    positions
        .iter()
        .map(|at| {
            let within = positions
                .iter()
                .chain(fixtures)
                .copied()
                .filter(|earlier| earlier < at)
                .max();
            match within.or(before) {
                Some(earlier) if earlier < *at => at - earlier - 1,
                Some(earlier) => at + PARTS_A_WEEK - earlier - 1,
                None => at + PARTS_A_WEEK,
            }
        })
        .collect()
}

/// Every way of choosing `take` of `from`, in order.
fn choices(from: &[TrainingSlot], take: usize) -> Vec<Vec<TrainingSlot>> {
    if take == 0 {
        return vec![Vec::new()];
    }
    let mut all = Vec::new();
    for (at, slot) in from.iter().enumerate() {
        let rest = from.get(at + 1..).unwrap_or_default();
        for mut tail in choices(rest, take - 1) {
            tail.insert(0, *slot);
            all.push(tail);
        }
    }
    all
}

/// The disciplines of a week's sessions, and the ride that is the long one.
///
/// The gym takes the first of an odd number, so it has the extra one. With an
/// even number either can go first, and the one that lets a longer slot take
/// the long ride wins — the later long ride where both do, and the gym first
/// where neither does.
fn disciplines(slots: &[(TrainingSlot, SlotLength)]) -> (Vec<Discipline>, Option<usize>) {
    let alternate = |gym_first: bool| -> Vec<Discipline> {
        (0..slots.len())
            .map(|at| {
                if (at % 2 == 0) == gym_first {
                    Discipline::Gym
                } else {
                    Discipline::Cycling
                }
            })
            .collect()
    };
    let long_ride = |held: &[Discipline]| -> Option<usize> {
        let rides = held.iter().filter(|d| **d == Discipline::Cycling).count();
        if rides < 2 {
            return None;
        }
        slots
            .iter()
            .zip(held)
            .enumerate()
            .filter(|(_, ((_, length), discipline))| {
                **discipline == Discipline::Cycling && *length == SlotLength::Longer
            })
            .map(|(at, _)| at)
            .next_back()
    };

    let gym_first = alternate(true);
    let gym_long = long_ride(&gym_first);
    if slots.len() % 2 == 1 {
        return (gym_first, gym_long);
    }
    let cycling_first = alternate(false);
    let cycling_long = long_ride(&cycling_first);
    match (gym_long, cycling_long) {
        (Some(gym), Some(cycling)) if cycling > gym => (cycling_first, cycling_long),
        (None, Some(_)) => (cycling_first, cycling_long),
        _ => (gym_first, gym_long),
    }
}

/// Which discipline and which session each free slot of a week takes, with
/// these fixtures in it, after a week whose last session was `before`
/// ([`last_session`] of that week).
///
/// A slot the week does not use is not in the answer. A gym session is given
/// no role where the gym has more than two, because which session each one is
/// depends on a split that is not built yet (#676).
#[must_use]
pub fn arrange(
    free: &BTreeMap<TrainingSlot, SlotLength>,
    fixtures: &[Fixture],
    limits: Limits,
    before: Option<LastSession>,
) -> BTreeMap<TrainingSlot, (Discipline, Option<SessionRole>)> {
    let chosen = choose(free, limits);
    let (held, long_ride) = disciplines(&chosen);
    let positions: Vec<usize> = chosen.iter().map(|(slot, _)| position(*slot)).collect();
    let recovery = recovery(&positions, &fixed(fixtures), before.map(|last| last.0));

    let gym: Vec<usize> = held
        .iter()
        .enumerate()
        .filter(|(_, discipline)| **discipline == Discipline::Gym)
        .map(|(at, _)| at)
        .collect();
    // The later of two with equal recovery.
    let harder_gym = gym
        .iter()
        .copied()
        .max_by_key(|at| (recovery.get(*at).copied().unwrap_or(0), *at));

    chosen
        .iter()
        .zip(&held)
        .enumerate()
        .map(|(at, ((slot, _), discipline))| {
            let role = match discipline {
                Discipline::Cycling if Some(at) == long_ride => Some(EASIER),
                Discipline::Cycling => Some(HARDER),
                Discipline::Gym if gym.len() > 2 => None,
                Discipline::Gym if Some(at) == harder_gym => Some(HARDER),
                Discipline::Gym => Some(EASIER),
            };
            (*slot, (*discipline, role))
        })
        .collect()
}

/// The last session of a week, the slot its free time is last given a
/// session in or a fixture after it, which the week after counts its first
/// recovery from.
#[must_use]
pub fn last_session(
    free: &BTreeMap<TrainingSlot, SlotLength>,
    fixtures: &[Fixture],
    limits: Limits,
) -> Option<LastSession> {
    choose(free, limits)
        .last()
        .map(|(slot, _)| position(*slot))
        .into_iter()
        .chain(fixed(fixtures))
        .max()
        .map(LastSession)
}

/// The slots a week uses (rules 1 and 2), in order.
fn choose(
    free: &BTreeMap<TrainingSlot, SlotLength>,
    limits: Limits,
) -> Vec<(TrainingSlot, SlotLength)> {
    // Monday first, which `TrainingSlot` orders by, so equal days are adjacent
    // and the days that go are the last of the week.
    let mut days: Vec<Vec<TrainingSlot>> = Vec::new();
    for slot in free.keys() {
        match days.last_mut() {
            Some(day)
                if day
                    .first()
                    .is_some_and(|first| first.weekday == slot.weekday) =>
            {
                day.push(*slot);
            }
            _ => days.push(vec![*slot]),
        }
    }
    days.truncate(usize::from(limits.days_a_week));

    let per_day = usize::from(limits.sessions_a_day);
    let mut weeks: Vec<Vec<TrainingSlot>> = vec![Vec::new()];
    for day in &days {
        let options = choices(day, per_day.min(day.len()));
        weeks = weeks
            .iter()
            .flat_map(|week| {
                options.iter().map(move |option| {
                    let mut next = week.clone();
                    next.extend(option);
                    next
                })
            })
            .collect();
    }

    // Best first: the shortest gap longest, then a long ride where one can be
    // had, then the next shortest gap and so on, then the later parts of a
    // day, which is when an ordinary week trains. **The long ride comes before
    // balancing the rest**: a completely free week is six mornings, because
    // only the mornings give Saturday's long ride a longer slot, though
    // evenings from Tuesday would even out the gaps either side of Monday.
    weeks
        .into_iter()
        .map(|week| {
            let positions: Vec<usize> = week.iter().map(|slot| position(*slot)).collect();
            let mut gaps = gaps_before(&positions);
            gaps.sort_unstable();
            let shortest = gaps.first().copied().unwrap_or(PARTS_A_WEEK);
            let with_lengths: Vec<(TrainingSlot, SlotLength)> = week
                .iter()
                .map(|slot| {
                    (
                        *slot,
                        free.get(slot).copied().unwrap_or(SlotLength::Shorter),
                    )
                })
                .collect();
            let has_long_ride = disciplines(&with_lengths).1.is_some();
            ((shortest, has_long_ride, gaps, positions), with_lengths)
        })
        .max_by(|(left, _), (right, _)| left.cmp(right))
        .map(|(_, week)| week)
        .unwrap_or_default()
}

/// [`arrange`], as the allocations a week's slots carry.
#[must_use]
pub fn allocations(
    free: &BTreeMap<TrainingSlot, SlotLength>,
    fixtures: &[Fixture],
    limits: Limits,
    before: Option<LastSession>,
) -> BTreeMap<TrainingSlot, Allocation> {
    arrange(free, fixtures, limits, before)
        .into_iter()
        .map(|(slot, (discipline, role))| (slot, Allocation { discipline, role }))
        .collect()
}

/// A pattern's own week, arranged: the ordinary week, so the week before it is
/// the same week and its first recovery is from its own last session.
#[must_use]
pub fn ordinary_allocations(
    free: &BTreeMap<TrainingSlot, SlotLength>,
    fixtures: &[Fixture],
    limits: Limits,
) -> BTreeMap<TrainingSlot, Allocation> {
    allocations(free, fixtures, limits, last_session(free, fixtures, limits))
}
