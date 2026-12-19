//! What a slot offers when a block is authored, in the order it is offered
//! (#249).

use domain::{
    gym::exercise::Exercise,
    prescription::{SlotId, candidates},
};

use crate::{ExerciseHistory, StoreError};

/// One of a slot's candidates, and how many sessions have performed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    pub exercise: Exercise,
    /// `None` for a hold: [`ExerciseHistory`] answers for exercises counted
    /// in repetitions, because that is what progression needs, and "never
    /// performed" beside a stretch done every session would be worse than
    /// nothing.
    pub performed: Option<usize>,
}

/// A slot's candidates, most-performed first.
///
/// **The record decides the order and the operator decides the list.**
/// Sorting by what has been performed puts the answer he usually gives at the
/// top; the list is his ([`candidates::for_slot`]), and equal counts keep his
/// order, which is the tie-break he stated.
///
/// # Errors
///
/// [`StoreError`] if the store is unavailable.
pub async fn offers(
    history: &(impl ExerciseHistory + Sync),
    slot: SlotId,
) -> Result<Vec<Offer>, StoreError> {
    let mut offers = Vec::new();
    // Every key names an exercise: `candidates`' own tests hold it to that.
    for exercise in candidates::for_slot(slot)
        .iter()
        .filter_map(|key| Exercise::named(key))
    {
        let performed = match exercise {
            Exercise::Reps(lift) => Some(history.performances(lift).await?.len()),
            Exercise::Duration(_) | Exercise::Distance(_) => None,
        };
        offers.push(Offer {
            exercise,
            performed,
        });
    }
    offers.sort_by_key(|offer| std::cmp::Reverse(offer.performed.unwrap_or(0)));
    Ok(offers)
}
