//! Canonicalising gym sessions: building each from whichever normalised
//! records hold it (#247).
//!
//! **`canonicalise` is the derivation and matching is one step of it**, which is
//! why the module is named for the first. § 9's *"deterministic matching"*
//! decides which accounts are accounts of one visit; the merge then assembles
//! one session from them. Naming the whole after its first half would leave the
//! second without a word.
//!
//! § II.4's two halves: deterministic matching decides which normalised
//! accounts are accounts of one visit, and the merge assembles one session
//! from them field by field. Both are code and neither consults an overlay
//! (§ 9).
//!
//! **The day is the match.** No source in the operator's record holds two gym
//! sessions on one day — not the watch across 478 sessions, not Hevy across
//! 143 — so a day names a visit, and the sources that hold a clock agree to
//! within 33 minutes on the 133 days two of them recorded. The exception is
//! the spreadsheets, which hold two accounts on 20 days: 13 are `1RM.xlsx`
//! beside `Strength training 2019.xlsx`, two workbooks of one visit, and 7 are
//! one workbook deriving one session twice (#298). Both want merging, so
//! neither is a second visit.
//!
//! **A day-dated account may belong to the day before or after.** The operator's
//! sheets name a day in their title and he did not always train that day:
//! `Bench day (2019-03-06)` is the watch's activity on the 7th and
//! `Deadlift day (2019-03-17)` the 18th. So a group of accounts that holds no
//! clock at all joins an adjacent day where exactly one adjacent day holds
//! one. It fires twice on the record and never ambiguously — no day-only group
//! has a clocked day on both sides.
//!
//! **A visit with no exercises is no canonical session.** The operator,
//! 2026-10-01: *"A canonical gym session must have exercises and may have
//! heart rate data. Heart rate only isn't a meaningful gym session."* 160 of
//! his 551 gym days are a watch recording and nothing else, and they are
//! normalised sessions with no canonical one rather than canonical sessions
//! with a hole in them (§ 37).

use std::collections::BTreeMap;

use jiff::civil::Date;

use crate::canonical::{Attributed, NormalisedSessionId, Occurred, Reach, TakenFrom};
use crate::measure::{MeasuredHeartRate, PositiveDuration};
use crate::sequence::{AtLeastTwo, NonEmpty};

use super::{
    canonical::{CanonicalExercise, CanonicalGymSession, CanonicalItem, CanonicalSet, Identified},
    load::Load,
    normalised::{NormalisedGymSession, Recorder},
    outcome::Performed,
};

/// Every canonical gym session the normalised layer gives, oldest first.
///
/// `accounts` is the whole normalised layer. The order within a day decides
/// nothing — every tie is broken on the normalised session's id — but the
/// result is ordered by when each visit happened.
pub fn canonical_sessions(accounts: Vec<NormalisedGymSession>) -> Vec<CanonicalGymSession> {
    let mut visits = group_by_day(accounts);
    migrate_day_only_groups(&mut visits);
    visits
        .into_values()
        .filter_map(|accounts| merge(&accounts))
        .collect()
}

/// The canonical gym sessions on the days `reach` rebuilds, from whichever of
/// `accounts` fall on the days it reads (#610).
///
/// **The same derivation as [`canonical_sessions`], over less of the record.**
/// Every visit on a rebuilt day is decided by the accounts within two days of
/// it, all of which `reach` reads, so what this gives for those days is what
/// the whole layer gives for them. Accounts outside the days read are ignored,
/// so the reader may hand over more than it was asked for.
pub fn canonical_sessions_within(
    accounts: Vec<NormalisedGymSession>,
    reach: &Reach,
) -> Vec<CanonicalGymSession> {
    let read = accounts
        .into_iter()
        .filter(|account| reach.read().contains(&account.occurred().day()))
        .collect();
    canonical_sessions(read)
        .into_iter()
        .filter(|session| reach.rebuilt().contains(&session.occurred().day()))
        .collect()
}

/// How many days either side of its own day an account can change a visit
/// on (#610).
///
/// **Two, because that is how far one day's accounts reach.** A visit on a day
/// is that day's accounts and any day-only group migrating in from the day
/// either side, and whether one migrates depends on whether the day beyond it
/// holds a clock. So an account added to or removed from one day can change
/// the visits on the two days either side of it.
pub const REACHES: i64 = 2;

/// The accounts of each day, oldest day first.
fn group_by_day(accounts: Vec<NormalisedGymSession>) -> BTreeMap<Date, Vec<NormalisedGymSession>> {
    let mut days: BTreeMap<Date, Vec<NormalisedGymSession>> = BTreeMap::new();
    for account in accounts {
        days.entry(account.occurred().day())
            .or_default()
            .push(account);
    }
    for group in days.values_mut() {
        group.sort_by_key(NormalisedGymSession::id);
    }
    days
}

/// Move each day-only group onto the adjacent day, where exactly one adjacent
/// day holds a clock and this one holds none.
fn migrate_day_only_groups(visits: &mut BTreeMap<Date, Vec<NormalisedGymSession>>) {
    let moves: Vec<(Date, Date)> = visits
        .iter()
        .filter(|(_, group)| !group.iter().any(is_clocked))
        .filter_map(|(day, _)| adjacent_clocked_day(visits, *day).map(|to| (*day, to)))
        .collect();
    for (from, to) in moves {
        let Some(group) = visits.remove(&from) else {
            continue;
        };
        let destination = visits.entry(to).or_default();
        destination.extend(group);
        destination.sort_by_key(NormalisedGymSession::id);
    }
}

/// The one adjacent day holding a clock, where there is exactly one.
fn adjacent_clocked_day(
    visits: &BTreeMap<Date, Vec<NormalisedGymSession>>,
    day: Date,
) -> Option<Date> {
    let mut found = None;
    for offset in [-1, 1] {
        let Ok(neighbour) = day.checked_add(jiff::Span::new().days(offset)) else {
            continue;
        };
        let clocked = visits
            .get(&neighbour)
            .is_some_and(|group| group.iter().any(is_clocked));
        if clocked {
            if found.is_some() {
                // A day with a clocked day on each side. Nothing decides
                // between them, so the overlay's job rather than a guess.
                return None;
            }
            found = Some(neighbour);
        }
    }
    found
}

const fn is_clocked(account: &NormalisedGymSession) -> bool {
    account.occurred().instant().is_some()
}

/// One visit's accounts, merged. [`None`] where none of them holds an exercise.
fn merge(accounts: &[NormalisedGymSession]) -> Option<CanonicalGymSession> {
    let items = NonEmpty::new(merge_items(accounts)).ok()?;
    let started = accounts
        .iter()
        .min_by(|left, right| finest(left.occurred(), right.occurred()))?;
    let occurred = Attributed::new(started.occurred().clone(), started.id());
    let lasted = started
        .occurred()
        .instant()
        .and_then(|_| duration(accounts))
        .map(|length| Attributed::new(length.copied(), length.normalised_session()));
    Some(CanonicalGymSession::new(
        occurred,
        items,
        heart_rate(accounts),
        lasted,
        accounts.iter().map(account).collect(),
    ))
}

/// One source's own start and length, nothing trimmed.
fn account(session: &NormalisedGymSession) -> super::canonical::Account {
    super::canonical::Account {
        stream: session.stream().clone(),
        normalised: session.id(),
        occurred: session.occurred().clone(),
        duration: session.duration().map(Attributed::copied),
    }
}

/// An instant before a day, and the earlier instant before the later one.
///
/// A day and an instant on it do not disagree — [`Occurred`] says so — so the
/// finer account is not being preferred over a rival, it is the same fact
/// known more precisely.
fn finest(left: &Occurred, right: &Occurred) -> std::cmp::Ordering {
    match (left.instant(), right.instant()) {
        (Some(left), Some(right)) => left.instant().cmp(&right.instant()),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

/// The visit's heart rate: one account's whole, never merged.
///
/// § 10 keeps method-dependent quantities (§ 6) out of the merge — there is no
/// single value two accounts of a heart rate could reduce to — and only a
/// watch records one, so on this record there is never more than one to choose
/// between. The lowest id where there is, so a rebuild gives the same answer.
fn heart_rate(accounts: &[NormalisedGymSession]) -> Option<Attributed<MeasuredHeartRate>> {
    accounts
        .iter()
        .filter_map(NormalisedGymSession::heart_rate)
        .min_by_key(|rate| rate.normalised_session())
        .cloned()
}

/// How long the visit took: the longest account of it, less any stretch at the
/// end the watch was left running through.
///
/// **The longest, because each account is a floor on the visit.** An account
/// says he was training over the span it covers and says nothing about the rest
/// — Hevy starts 47 minutes before the watch on 2025-03-31 and both end within
/// a minute of each other, so he was logging before he started the watch, and
/// Hevy holds 5 minutes of 2025-02-12's 57-minute recording. Preferring either
/// recorder over the other loses whichever part the other one saw.
///
/// **A watch left running is the one way an account overstates the visit**, and
/// #321 is the issue that found it. The operator, 2026-09-29: *"I sometimes
/// forget to stop the session on my watch in the gym and only stop it when I
/// get home."* So the watch's account is its recording less that stretch, and
/// the floors are compared after it is taken off rather than before.
///
/// Ties go to the lowest id, so a rebuild gives the same answer.
fn duration(accounts: &[NormalisedGymSession]) -> Option<Attributed<PositiveDuration>> {
    let stated: Vec<&NormalisedGymSession> = accounts
        .iter()
        .filter(|account| account.duration().is_some())
        .collect();
    stated
        .iter()
        .filter_map(|account| {
            let recorded = account.duration()?;
            let visit = match account.recorder() {
                Recorder::Watch => {
                    left_running(account, &stated).unwrap_or_else(|| recorded.copied())
                }
                Recorder::Operator => recorded.copied(),
            };
            Some((visit, account.id()))
        })
        // The longest floor, and the lowest id where two state the same.
        .max_by_key(|(visit, id)| (*visit, std::cmp::Reverse(*id)))
        .map(|(visit, id)| Attributed::new(visit, id))
}

/// How long a stretch has to stay below the floor before it is read as the
/// watch having been left running rather than a rest between sets.
///
/// **Eight minutes, and the operator's to change.** The record does not pick
/// it: across his 50 bracketed sessions anything from six to eight minutes
/// gives the same three, and ten or more loses 2025-03-17, whose heart rate
/// holds 72 to 93 for the twenty minutes after Hevy's last set. What the
/// record does say is that five minutes is too short — it admits a four-minute
/// trim on 2025-02-24, which is the length of walking to the car.
const LEFT_RUNNING_MINUTES: u64 = 8;

/// The length of the visit, where the watch was left running past its end.
/// [`None`] where nothing in the record says it was.
///
/// **Three things together, because no two of them separate his sessions.**
/// #321 found that no single-source statistic tells a genuinely long session
/// from one the watch was left running through — § II.3 makes a normalised
/// entity a function of what *one* source served, and every self-normalising
/// form tried is interleaved. So:
///
/// 1. **Another account says he was still training later than this.** It gives
///    a floor on the visit, nothing more: cutting at it would throw away the
///    16 to 36 minutes of elevated heart rate that follow it on four of the
///    six. Within two minutes of the watch is agreement rather than
///    disagreement — the operator's seven 2026 long sessions agree that
///    closely and were genuinely 94 to 104 minutes — and nothing is trimmed.
/// 2. **The readings fall below anything he reached while that account says he
///    was training, and stay there.** His working heart rate is not comparable
///    across the record — the 2018–2020 sessions trained at 60 to 90bpm
///    throughout — so the comparison is to this session's own floor and no
///    absolute figure. The operator, 2026-09-30, ruling out the obvious one:
///    *"the resting heart rate in the car would be a guess and one that was
///    constantly changing."*
/// 3. **The account bounding it covers more of the visit than the trim would
///    discard.** Hevy holds 5 minutes of 2025-02-12's 57-minute recording, and
///    a floor read off five minutes is not a floor; an account that covers less
///    of the visit than this would cut is a fragment rather than evidence about
///    its end.
///
/// A rise in the last minute or two is *not* required. The operator,
/// 2026-09-30, asked whether it should be: *"It's corroboration, I could have
/// noticed that my watch was still running while I was in the car."* 2025-07-25
/// is the clearest case in the record and the watch wrote nothing at all for
/// its last sixteen minutes, so a terminal rise would miss it — which is why a
/// minute the watch wrote nothing in does not break a stretch either.
fn left_running(
    watch: &NormalisedGymSession,
    stated: &[&NormalisedGymSession],
) -> Option<PositiveDuration> {
    let recorded = watch.duration()?.copied().as_seconds();
    let series = watch.heart_rate()?.value().series()?;
    let recording_began = watch.occurred().instant()?.instant();

    let logged_end = stated
        .iter()
        .filter(|account| account.id() != watch.id())
        .filter_map(|account| {
            // The log may have started before the watch — Hevy does on
            // 2025-07-25 by a minute and on 2025-08-08 by seven — so the
            // offset is signed and only the end it works out to is not.
            let start = account.occurred().instant()?.instant();
            let offset = start.as_second() - recording_began.as_second();
            let length = i64::try_from(account.duration()?.copied().as_seconds()).ok()?;
            u64::try_from(offset.checked_add(length)?).ok()
        })
        .max()?;
    // Agreement, not disagreement: his seven 2026 long sessions sit here.
    if logged_end + AGREEMENT_SECONDS >= recorded {
        return None;
    }

    let beats = per_minute(series);
    let floor = beats
        .iter()
        .filter(|(minute, _)| *minute * 60 <= logged_end)
        .map(|(_, median)| *median)
        .min()?;
    let began = quiet_stretch(&beats, logged_end, recorded, floor)?;
    // A fragment of a log says nothing about where the visit ended.
    if logged_end < recorded.saturating_sub(began) {
        return None;
    }
    PositiveDuration::from_seconds(began).ok()
}

/// How close another account's end has to be to the watch's before the two are
/// reading the same end rather than disagreeing about it. Two minutes: the
/// operator's seven 2026 long sessions agree to within that, and were
/// genuinely 94 to 104 minutes.
const AGREEMENT_SECONDS: u64 = 120;

/// The recording a minute at a time, each minute the median of its readings.
///
/// **The minute is the unit, because the second is not.** The watch writes on
/// its own judgement — 2,785 readings across the 5,935 seconds of 2026-09-25,
/// one to ten seconds apart — and a drive home has traffic lights in it, so one
/// reading above a floor is noise where a minute above it is not.
fn per_minute(series: &crate::measure::HeartRateSeries) -> BTreeMap<u64, u32> {
    let mut readings: BTreeMap<u64, Vec<u32>> = BTreeMap::new();
    for sample in series.samples().iter() {
        readings
            .entry(sample.at.as_seconds() / 60)
            .or_default()
            .push(sample.beats_per_minute.as_u32());
    }
    readings
        .into_iter()
        .filter_map(|(minute, beats)| median(beats).map(|median| (minute, median)))
        .collect()
}

/// The middle of a minute's readings, or the lower of the two middles.
fn median(mut beats: Vec<u32>) -> Option<u32> {
    beats.sort_unstable();
    beats.get((beats.len().saturating_sub(1)) / 2).copied()
}

/// Where the stretch the watch was left running through begins, in seconds
/// from the start of the recording.
///
/// The longest stretch after `logged_end` that never rises to `floor` and lasts
/// at least [`LEFT_RUNNING_MINUTES`]. A minute holding no reading continues a
/// stretch rather than breaking it: on 2025-07-25 the watch wrote nothing for
/// sixteen minutes, and silence is not evidence of training.
fn quiet_stretch(
    beats: &BTreeMap<u64, u32>,
    logged_end: u64,
    recorded: u64,
    floor: u32,
) -> Option<u64> {
    let mut longest: Option<(u64, u64)> = None;
    let mut began: Option<u64> = None;
    for minute in (logged_end / 60 + 1)..=(recorded / 60) {
        if beats.get(&minute).is_some_and(|median| *median >= floor) {
            began = None;
            continue;
        }
        let start = *began.get_or_insert(minute);
        let minutes = minute - start + 1;
        if minutes >= LEFT_RUNNING_MINUTES && longest.is_none_or(|(_, longest)| minutes > longest) {
            longest = Some((start, minutes));
        }
    }
    longest.map(|(start, _)| start * 60)
}

/// Where in a visit an exercise sits: its key, and which time round it is.
///
/// **An exercise key is not unique within a session.** A session can return to
/// a lift after another — the watch's own grouping says so, since consecutive
/// sets it placed the same way are one exercise and a later run of them is
/// another — so the nth `back-squat-barbell` of one account corresponds to the
/// nth of another, and the key alone would merge two separate blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Slot<'a> {
    key: Key<'a>,
    occurrence: usize,
}

/// What an exercise is named, as far as aligning two accounts goes.
///
/// **A source's exercise is keyed on the source's identifier**, so it lines up
/// with that exercise in another serving of the same log and with nothing else:
/// not with one of ours, and not with what a watch could not name (#1008).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key<'a> {
    /// Nothing named it: a watch's guess that got nowhere, or only described a
    /// movement.
    Unnamed,
    Ours(&'static str),
    Source(&'a str),
}

impl<'a> Key<'a> {
    fn of(exercise: &'a CanonicalExercise) -> Self {
        if let Some(key) = exercise.exercise_key() {
            return Self::Ours(key);
        }
        exercise
            .source_exercise()
            .map_or(Self::Unnamed, |source| Self::Source(source.id.as_str()))
    }
}

/// One account's exercises, each with the slot it fills and the item it sits
/// in, worked out once.
struct Flattened<'a> {
    id: NormalisedSessionId,
    recorder: Recorder,
    /// Slot, the exercise, and which of this account's items holds it.
    exercises: Vec<(Slot<'a>, &'a CanonicalExercise, usize)>,
    /// Which items this account recorded as supersets.
    supersets: Vec<usize>,
}

impl<'a> Flattened<'a> {
    fn of(account: &'a NormalisedGymSession) -> Self {
        let mut seen: BTreeMap<Key<'a>, usize> = BTreeMap::new();
        let mut exercises = Vec::new();
        let mut supersets = Vec::new();
        for (index, item) in account.items().iter().enumerate() {
            if matches!(item, CanonicalItem::Superset(_)) {
                supersets.push(index);
            }
            for exercise in item.exercises() {
                let key = Key::of(exercise);
                let occurrence = seen.entry(key).or_default();
                exercises.push((
                    Slot {
                        key,
                        occurrence: *occurrence,
                    },
                    exercise,
                    index,
                ));
                *occurrence += 1;
            }
        }
        Self {
            id: account.id(),
            recorder: account.recorder(),
            exercises,
            supersets,
        }
    }

    fn version_of(&self, slot: Slot<'a>) -> Option<&'a CanonicalExercise> {
        self.exercises
            .iter()
            .find(|(held, _, _)| *held == slot)
            .map(|(_, exercise, _)| *exercise)
    }

    /// The slots this account performed back to back with `slot`, where it
    /// recorded a superset containing it.
    fn superset_with(&self, slot: Slot<'a>) -> Option<Vec<Slot<'a>>> {
        let (_, _, item) = self
            .exercises
            .iter()
            .find(|(held, _, _)| *held == slot)
            .copied()?;
        if !self.supersets.contains(&item) {
            return None;
        }
        Some(
            self.exercises
                .iter()
                .filter(|(_, _, held)| *held == item)
                .map(|(slot, _, _)| *slot)
                .collect(),
        )
    }
}

/// Every item of the visit, in the order performed.
fn merge_items(accounts: &[NormalisedGymSession]) -> Vec<CanonicalItem> {
    let mut flattened: Vec<Flattened<'_>> = accounts.iter().map(Flattened::of).collect();
    realign_guesses(&mut flattened);
    let spine = spine(&flattened);
    let mut items = Vec::with_capacity(spine.len());
    let mut done: Vec<Slot> = Vec::new();

    for slot in spine {
        if done.contains(&slot) {
            continue;
        }
        // A superset is a thing a source recorded, never worked out here, so
        // one account recording it is enough and its members are that
        // account's. Lowest id where two did, as every other tie is broken.
        //
        // **A member already placed is not placed again** (#893). On
        // 2025-02-26 Hevy grouped jump rope and dumbbell snatch with a hanging
        // knee raise and Beyond The White Board grouped the same two with
        // toes-to-bar, and building each account's superset in turn put both
        // of the shared exercises in the session twice, every set counted
        // double.
        let grouped = flattened
            .iter()
            .find_map(|account| account.superset_with(slot))
            .map(|members| {
                members
                    .into_iter()
                    .filter(|member| !done.contains(member))
                    .collect::<Vec<_>>()
            });
        match grouped {
            Some(members) if members.len() > 1 => {
                let merged: Vec<CanonicalExercise> = members
                    .iter()
                    .filter_map(|member| merge_slot(&flattened, *member))
                    .collect();
                done.extend(members);
                match AtLeastTwo::new(merged) {
                    Ok(members) => items.push(CanonicalItem::Superset(Box::new(members))),
                    // Every member but one dropped out, so what is left was
                    // not performed back to back with anything.
                    Err(_) => {
                        if let Some(one) = merge_slot(&flattened, slot) {
                            items.push(CanonicalItem::exercise(one));
                        }
                    }
                }
            }
            _ => {
                done.push(slot);
                if let Some(exercise) = merge_slot(&flattened, slot) {
                    items.push(CanonicalItem::exercise(exercise));
                }
            }
        }
    }
    items
}

/// A watch's guess never names an exercise the operator's own record already
/// accounts for.
///
/// **Because a guess is not a claim about identity.** 2019-03-14: the watch
/// classified three sets of 10 × 70 as `BARBELL_DEADLIFT` and the operator's
/// own sheet for that block calls the same three sets Romanian deadlifts. Two
/// keys, one exercise, and keying the slot on the name alone put both in the
/// canonical session — 23 sets where the visit had 19, with three of them
/// counted twice.
///
/// So where a watch's sets coincide with a recorded exercise's, set for set,
/// that is the exercise it was of, and the log names it. `Identified` already
/// says why the other way round is not available: *"Flattening them would let
/// a reader take `BARBELL_DEADLIFT` for the operator's word when his own sheet
/// for that block says Romanian deadlift."*
///
/// **Set for set, and nothing weaker.** A watch exercise that merely overlaps
/// a log's is the ordinary case — the watch records sets a sheet summarised
/// away — and on this record it always shares the log's key, so there is
/// nothing to realign and no reason to risk pairing two exercises that only
/// resemble each other.
fn realign_guesses(flattened: &mut [Flattened<'_>]) {
    let recorded: Vec<(Slot, &CanonicalExercise)> = flattened
        .iter()
        .filter(|account| account.recorder == Recorder::Operator)
        .flat_map(|account| {
            account
                .exercises
                .iter()
                .map(|(slot, exercise, _)| (*slot, *exercise))
        })
        .collect();
    if recorded.is_empty() {
        return;
    }
    for account in flattened
        .iter_mut()
        .filter(|account| account.recorder == Recorder::Watch)
    {
        let mut claimed: Vec<Slot> = Vec::new();
        for (slot, exercise, _) in &mut account.exercises {
            if recorded.iter().any(|(held, _)| held == slot) {
                // The watch's own name for it is already the log's.
                claimed.push(*slot);
                continue;
            }
            let found = recorded
                .iter()
                .find(|(held, theirs)| !claimed.contains(held) && same_sets(theirs, exercise));
            if let Some((held, _)) = found {
                claimed.push(*held);
                *slot = *held;
            }
        }
    }
}

/// The order the visit's slots are in.
///
/// **The fullest account's order, then whatever it did not hold.** The account
/// with the most exercises is the one that saw most of the visit, so its order
/// is the visit's; a slot only another account holds goes after it, in that
/// account's own order. Ties on count go to the lowest id, so the spine does
/// not depend on the order rows arrived in.
fn spine<'a>(flattened: &[Flattened<'a>]) -> Vec<Slot<'a>> {
    let mut ordered: Vec<&Flattened<'a>> = flattened.iter().collect();
    ordered.sort_by_key(|account| {
        (
            std::cmp::Reverse(account.exercises.len()),
            account.id.as_i64(),
        )
    });
    let mut spine: Vec<Slot> = Vec::new();
    for account in ordered {
        for (slot, _, _) in &account.exercises {
            if !spine.contains(slot) {
                spine.push(*slot);
            }
        }
    }
    spine
}

/// One slot, merged from every account that holds it.
fn merge_slot(flattened: &[Flattened<'_>], slot: Slot) -> Option<CanonicalExercise> {
    let mut versions: Vec<Account<'_>> = flattened
        .iter()
        .filter_map(|account| {
            account.version_of(slot).map(|exercise| Account {
                exercise,
                recorder: account.recorder,
                id: account.id,
            })
        })
        .collect();
    corroborated(&mut versions);
    merged(&versions)
}

/// One account's version of a slot.
#[derive(Clone, Copy)]
struct Account<'a> {
    exercise: &'a CanonicalExercise,
    recorder: Recorder,
    id: NormalisedSessionId,
}

/// Drop the versions a second account does not back where another is backed.
///
/// **The rule 2019-03-14 wants.** Three accounts of that visit: `1RM.xlsx`
/// has the face pulls at 27, 27, 27 and the front squats at 40 × 3,
/// `Strength training 2019.xlsx` has 32, 32, 27 and 45, 45, 45 × 12, and the
/// watch has what the second sheet has. The first is the block's template and
/// the second is what he performed, and nothing about either *file* says which
/// — what says it is that a third account holds one of them and not the other.
/// The operator, in #247: *"The canonical session takes the sets that agree
/// with Garmin."*
///
/// Where nothing corroborates anything, every version stands and the merge
/// keeps what each adds. That is the ordinary case: a sheet recording the top
/// set of an exercise the watch recorded whole.
fn corroborated(versions: &mut Vec<Account<'_>>) {
    if versions.len() < 3 {
        // Two accounts cannot corroborate each other against a third that is
        // not there, and one needs no filtering.
        return;
    }
    let backed: Vec<(Account<'_>, usize)> = versions
        .iter()
        .map(|version| {
            let backing = versions
                .iter()
                .filter(|other| {
                    other.id != version.id && same_sets(version.exercise, other.exercise)
                })
                .count();
            (*version, backing)
        })
        .collect();
    let most = backed
        .iter()
        .map(|(_, backing)| *backing)
        .max()
        .unwrap_or(0);
    if most == 0 {
        return;
    }
    *versions = backed
        .into_iter()
        .filter(|(_, backing)| *backing == most)
        .map(|(version, _)| version)
        .collect();
}

/// Whether two accounts of one exercise say the same thing, set for set.
///
/// Set for set, because this decides corroboration and an account that agrees
/// about three sets of four is not another account of the same thing — it is
/// the other case, a fuller record of it.
fn same_sets(left: &CanonicalExercise, right: &CanonicalExercise) -> bool {
    match (left, right) {
        (
            CanonicalExercise::ForReps { sets: left, .. },
            CanonicalExercise::ForReps { sets: right, .. },
        ) => pairwise(
            &left.iter().collect::<Vec<_>>(),
            &right.iter().collect::<Vec<_>>(),
        ),
        (
            CanonicalExercise::ForDuration { sets: left, .. },
            CanonicalExercise::ForDuration { sets: right, .. },
        ) => pairwise(
            &left.iter().collect::<Vec<_>>(),
            &right.iter().collect::<Vec<_>>(),
        ),
        (
            CanonicalExercise::ForDistance { sets: left, .. },
            CanonicalExercise::ForDistance { sets: right, .. },
        ) => pairwise(
            &left.iter().collect::<Vec<_>>(),
            &right.iter().collect::<Vec<_>>(),
        ),
        _ => false,
    }
}

fn pairwise<M: Copy + PartialEq>(left: &[&CanonicalSet<M>], right: &[&CanonicalSet<M>]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right.iter())
            .all(|(left, right)| same_measure(left, right) && same_load(left, right))
}

/// Whether two sets record the same amount of work, where both say.
///
/// A set whose count nothing states — the gym's log writing "Burpee" in a
/// round — neither agrees nor disagrees with one that has a count, so it is
/// not evidence either way.
fn same_measure<M: Copy + PartialEq>(left: &CanonicalSet<M>, right: &CanonicalSet<M>) -> bool {
    match (left.outcome.value(), right.outcome.value()) {
        (Performed::Completed(Some(left)), Performed::Completed(Some(right))) => left == right,
        (Performed::Completed(None), Performed::Completed(_))
        | (Performed::Completed(_), Performed::Completed(None))
        | (Performed::Failed, Performed::Failed) => true,
        _ => false,
    }
}

/// Whether two sets' loads are one value.
fn same_load<M>(left: &CanonicalSet<M>, right: &CanonicalSet<M>) -> bool {
    match (
        left.load.as_ref().map(Attributed::copied),
        right.load.as_ref().map(Attributed::copied),
    ) {
        (Some(left), Some(right)) => one_value(left, right),
        (None, None) => true,
        _ => false,
    }
}

/// Whether two loads are the same load recorded at two resolutions.
///
/// The operator, 2026-10-03: *"the watch input only allows for integers, kg or
/// lbs, if Garmin has a decimal kg value I must have updated it after the
/// fact. So, 43kg Vs 42.5kg is no disagreement, it's the same value at
/// different levels of resolution."*
///
/// So a load the watch holds as a whole kilogramme stands for anything within
/// half a kilogramme of it, and one it holds as a whole pound for anything
/// within half a pound — 131 of its 2,610 loads are pounds converted, and
/// 2019-11-01's 18.13, 24.06 and 24.94 kg are 40, 53 and 55 lb. Two figures
/// that differ by more than the dial could have rounded away are a real
/// difference and this says so.
fn one_value(left: Load, right: Load) -> bool {
    if left == right {
        return true;
    }
    let (Load::Absolute(left), Load::Absolute(right)) = (left, right) else {
        // A relative load is a delta the operator typed; no watch records one,
        // so there is no coarser account of it to allow for.
        return false;
    };
    let (left, right) = (left.as_grams(), right.as_grams());
    let apart = left.abs_diff(right);
    (dialled_in_kilogrammes(left) || dialled_in_kilogrammes(right)) && apart < GRAMS_IN_KILOGRAMME
        || (dialled_in_pounds(left) || dialled_in_pounds(right)) && apart < GRAMS_IN_POUND
}

const GRAMS_IN_KILOGRAMME: u64 = 1_000;
/// A pound in grams, to the gram: 0.45359237 kg exactly, by definition.
const GRAMS_IN_POUND: u64 = 454;

const fn dialled_in_kilogrammes(grams: u64) -> bool {
    grams.is_multiple_of(GRAMS_IN_KILOGRAMME)
}

/// Whether a figure is a whole number of pounds, within the rounding that
/// converting it to grams leaves behind.
fn dialled_in_pounds(grams: u64) -> bool {
    let pounds = (grams * 100).div_euclid(GRAMS_IN_POUND * 100);
    [pounds, pounds + 1]
        .into_iter()
        .any(|whole| (whole * GRAMS_IN_POUND).abs_diff(grams) <= 5)
}

/// What is known about the account a value came from, for the one decision
/// that needs it.
#[derive(Clone, Copy)]
struct Meta {
    recorder: Recorder,
    /// Whether this account's own loads change across the exercise's sets.
    ///
    /// The operator, 2026-10-03, on a load that differs between two accounts
    /// of one set: *"A change of weight within a exercise sounds like a record
    /// of performance. I'm unlikely to have prescribed 2x 12 @ 40kg + 1x 12 @
    /// 42.5kg, but I am likely to have changed within the workout because 40kg
    /// was too easy."* So where two figures really differ, the account that
    /// shows the bar changing is the one recording what happened.
    varies: bool,
}

/// Every surviving version of one slot, merged field by field.
fn merged(versions: &[Account<'_>]) -> Option<CanonicalExercise> {
    let (base, rest) = fullest(versions)?;
    let meta: BTreeMap<NormalisedSessionId, Meta> = versions
        .iter()
        .map(|version| {
            (
                version.id,
                Meta {
                    recorder: version.recorder,
                    varies: varies(version.exercise),
                },
            )
        })
        .collect();

    let mut exercise = base.exercise.clone();
    for other in rest {
        exercise = fold(exercise, other.exercise, &meta);
    }
    Some(exercise)
}

/// The version that saw most of the exercise, and the rest in id order.
fn fullest<'v>(versions: &'v [Account<'v>]) -> Option<(&'v Account<'v>, Vec<&'v Account<'v>>)> {
    let mut ordered: Vec<&Account<'_>> = versions.iter().collect();
    ordered.sort_by_key(|version| {
        (
            std::cmp::Reverse(version.exercise.set_count()),
            version.id.as_i64(),
        )
    });
    let (base, rest) = ordered.split_first()?;
    Some((base, rest.to_vec()))
}

/// Whether an account's loads change across the exercise's sets.
fn varies(exercise: &CanonicalExercise) -> bool {
    let loads: Vec<Option<Load>> = match exercise {
        CanonicalExercise::ForReps { sets, .. } => sets.iter().map(load_of).collect(),
        CanonicalExercise::ForDuration { sets, .. } => sets.iter().map(load_of).collect(),
        CanonicalExercise::ForDistance { sets, .. } => sets.iter().map(load_of).collect(),
    };
    loads.iter().zip(loads.iter().skip(1)).any(|(a, b)| a != b)
}

fn load_of<M>(set: &CanonicalSet<M>) -> Option<Load> {
    set.load.as_ref().map(Attributed::copied)
}

/// One more account folded into the exercise so far.
fn fold(
    into: CanonicalExercise,
    other: &CanonicalExercise,
    meta: &BTreeMap<NormalisedSessionId, Meta>,
) -> CanonicalExercise {
    match (into, other) {
        (
            CanonicalExercise::ForReps { identified, sets },
            CanonicalExercise::ForReps {
                identified: theirs,
                sets: other,
            },
        ) => CanonicalExercise::ForReps {
            identified: name(identified, theirs),
            sets: align(sets, other, meta),
        },
        (
            CanonicalExercise::ForDuration { exercise, sets },
            CanonicalExercise::ForDuration { sets: other, .. },
        ) => CanonicalExercise::ForDuration {
            exercise,
            sets: align(sets, other, meta),
        },
        (
            CanonicalExercise::ForDistance { exercise, sets },
            CanonicalExercise::ForDistance { sets: other, .. },
        ) => CanonicalExercise::ForDistance {
            exercise,
            sets: align(sets, other, meta),
        },
        // Two accounts whose measures differ are not accounts of one exercise,
        // whatever key they share. What is already built stands.
        (built, _) => built,
    }
}

/// Which account's name for the exercise the canonical one takes.
///
/// **A record beats a guess.** A log says what the operator did; a watch's
/// classifier says what it made of it, and `Identified` keeps them apart
/// precisely so the second cannot pass for the first. Between two records, or
/// two guesses, the lowest id.
fn name(
    mine: Attributed<Identified, TakenFrom>,
    theirs: &Attributed<Identified, TakenFrom>,
) -> Attributed<Identified, TakenFrom> {
    match (mine.value().is_recorded(), theirs.value().is_recorded()) {
        (true, false) => mine,
        (false, true) => theirs.clone(),
        _ if theirs.taken_from() < mine.taken_from() => theirs.clone(),
        _ => mine,
    }
}

/// Another account's sets, aligned onto the sets so far and merged into them.
///
/// **Two accounts of the same number of sets are aligned by order.** Order is
/// the one thing both of them preserve, and it settles the case values cannot:
/// 2019-03-20's front squat is 47.5 × 3 in the sheet and 50 × 3 on the watch,
/// with the counts differing on the last set too, so nothing pairs by value and
/// aligning that way gave four sets for a three-set exercise.
///
/// **Otherwise, on what was done rather than on position.** A sheet records the
/// top set of an exercise the watch recorded whole — 2018-04-28's bench press
/// is 4 × 36 in the sheet and 10 × 40, 6 × 40, 4 × 36 on the watch — so the
/// sheet's one set is the watch's third and not its first. A set that aligns
/// with nothing is a set only this account saw, and it is kept.
fn align<M: Copy + PartialEq>(
    sets: NonEmpty<CanonicalSet<M>>,
    other: &NonEmpty<CanonicalSet<M>>,
    meta: &BTreeMap<NormalisedSessionId, Meta>,
) -> NonEmpty<CanonicalSet<M>> {
    /// A set built so far, and whether another account has already been
    /// merged into it. Taken rather than removed, so order is preserved.
    struct Built<M> {
        set: CanonicalSet<M>,
        taken: bool,
    }

    if sets.count() == other.count() {
        let paired: Vec<CanonicalSet<M>> = sets
            .iter()
            .zip(other.iter())
            .map(|(mine, theirs)| combine(mine, theirs, meta))
            .collect();
        return NonEmpty::new(paired).unwrap_or(sets);
    }

    let mut built: Vec<Built<M>> = sets
        .iter()
        .cloned()
        .map(|set| Built { set, taken: false })
        .collect();
    let mut extra: Vec<CanonicalSet<M>> = Vec::new();

    for theirs in other.iter() {
        let free = |built: &Built<M>| !built.taken && same_measure(&built.set, theirs);
        // One whose load also agrees first, so a set is not merged into a
        // heavier one of the same count while its own twin waits.
        let chosen = built
            .iter()
            .position(|one| free(one) && same_load(&one.set, theirs))
            .or_else(|| built.iter().position(free));
        match chosen.and_then(|index| built.get_mut(index)) {
            Some(one) => {
                one.taken = true;
                one.set = combine(&one.set, theirs, meta);
            }
            None => extra.push(theirs.clone()),
        }
    }

    let mut merged: Vec<CanonicalSet<M>> = built.into_iter().map(|one| one.set).collect();
    merged.extend(extra);
    NonEmpty::new(merged).unwrap_or(sets)
}

/// Two accounts of one set, field by field.
fn combine<M: Copy + PartialEq>(
    mine: &CanonicalSet<M>,
    theirs: &CanonicalSet<M>,
    meta: &BTreeMap<NormalisedSessionId, Meta>,
) -> CanonicalSet<M> {
    CanonicalSet {
        outcome: outcome(&mine.outcome, &theirs.outcome, meta),
        load: load(mine.load.as_ref(), theirs.load.as_ref(), meta),
        began: either(mine.began.as_ref(), theirs.began.as_ref(), meta),
        intensity: either(mine.intensity.as_ref(), theirs.intensity.as_ref(), meta),
        kind: either(mine.kind.as_ref(), theirs.kind.as_ref(), meta),
        rest_after: either(mine.rest_after.as_ref(), theirs.rest_after.as_ref(), meta),
        sources: mine.sources.union(&theirs.sources).cloned().collect(),
    }
}

/// What became of the set: a stated amount over an unstated one.
fn outcome<M: Copy>(
    mine: &Attributed<Performed<Option<M>>, TakenFrom>,
    theirs: &Attributed<Performed<Option<M>>, TakenFrom>,
    meta: &BTreeMap<NormalisedSessionId, Meta>,
) -> Attributed<Performed<Option<M>>, TakenFrom> {
    match (mine.value(), theirs.value()) {
        (Performed::Completed(None), Performed::Completed(Some(_))) => *theirs,
        (Performed::Completed(Some(_)), Performed::Completed(None)) => *mine,
        _ => *prefer(mine, theirs, meta),
    }
}

/// The set's load.
///
/// Where the two are one value the finer figure stands and nothing is being
/// chosen between. Where they really differ, the account whose loads change
/// across the exercise is the one recording what happened; failing that, the
/// watch, which reads the bar as the set is performed.
fn load(
    mine: Option<&Attributed<Load, TakenFrom>>,
    theirs: Option<&Attributed<Load, TakenFrom>>,
    meta: &BTreeMap<NormalisedSessionId, Meta>,
) -> Option<Attributed<Load, TakenFrom>> {
    let (Some(mine), Some(theirs)) = (mine, theirs) else {
        return mine.or(theirs).copied();
    };
    if one_value(mine.copied(), theirs.copied()) {
        return Some(*finer(mine, theirs, meta));
    }
    let varies = |value: &Attributed<Load, TakenFrom>| {
        value
            .normalised()
            .and_then(|session| meta.get(&session))
            .is_some_and(|meta| meta.varies)
    };
    match (varies(mine), varies(theirs)) {
        (true, false) => Some(*mine),
        (false, true) => Some(*theirs),
        _ => Some(*recorded_by(mine, theirs, meta, Recorder::Watch)),
    }
}

/// Of two accounts of one load that agree, the one that states it exactly.
///
/// The operator's own record, where it has one: only the watch's figure is
/// rounded to its dial, so the other is the same value stated to the
/// kilogramme the bar actually held.
fn finer<'v>(
    mine: &'v Attributed<Load, TakenFrom>,
    theirs: &'v Attributed<Load, TakenFrom>,
    meta: &BTreeMap<NormalisedSessionId, Meta>,
) -> &'v Attributed<Load, TakenFrom> {
    recorded_by(mine, theirs, meta, Recorder::Operator)
}

/// Whichever of the two came from the given kind of record, else the lowest id.
fn recorded_by<'v, T>(
    mine: &'v Attributed<T, TakenFrom>,
    theirs: &'v Attributed<T, TakenFrom>,
    meta: &BTreeMap<NormalisedSessionId, Meta>,
    wanted: Recorder,
) -> &'v Attributed<T, TakenFrom> {
    let is = |value: &Attributed<T, TakenFrom>| {
        value
            .normalised()
            .and_then(|session| meta.get(&session))
            .is_some_and(|meta| meta.recorder == wanted)
    };
    match (is(mine), is(theirs)) {
        (true, false) => mine,
        (false, true) => theirs,
        _ => prefer(mine, theirs, meta),
    }
}

/// Whichever account states the field at all; the operator's where both do.
fn either<T: Clone>(
    mine: Option<&Attributed<T, TakenFrom>>,
    theirs: Option<&Attributed<T, TakenFrom>>,
    meta: &BTreeMap<NormalisedSessionId, Meta>,
) -> Option<Attributed<T, TakenFrom>> {
    match (mine, theirs) {
        (Some(mine), Some(theirs)) => {
            Some(recorded_by(mine, theirs, meta, Recorder::Operator).clone())
        }
        (one, other) => one.or(other).cloned(),
    }
}

/// The operator's record over a watch's, and the lowest id where that does not
/// decide it — so a rebuild gives the same answer.
fn prefer<'v, T>(
    mine: &'v Attributed<T, TakenFrom>,
    theirs: &'v Attributed<T, TakenFrom>,
    meta: &BTreeMap<NormalisedSessionId, Meta>,
) -> &'v Attributed<T, TakenFrom> {
    let operator = |value: &Attributed<T, TakenFrom>| {
        value
            .normalised()
            .and_then(|session| meta.get(&session))
            .is_some_and(|meta| meta.recorder == Recorder::Operator)
    };
    match (operator(mine), operator(theirs)) {
        (true, false) => mine,
        (false, true) => theirs,
        _ if theirs.taken_from() < mine.taken_from() => theirs,
        _ => mine,
    }
}
