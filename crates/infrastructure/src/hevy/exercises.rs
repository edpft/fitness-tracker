//! Hevy's exercise catalogue, which names what the mapping does not (#1008).
//!
//! **Consulted to interpret a workout, so it is an interpretive parameter**
//! (§ 13): a template none of ours is mapped to passes through under the title
//! and the exercise type the catalogue gives it (§ 8), and the catalogue is
//! kept dated rather than overwritten.
//!
//! **Listed whole, and only when a workout names a template that neither the
//! mapping nor the catalogue holds.** The operator, 2026-12-08, chose that over
//! fetching the one template: a few pages, rarely, and every template's title
//! and type are then to hand when he rules what a new one is.

use std::{collections::BTreeMap, fmt::Write as _};

use application::DeliveryError;
use domain::gym::{Named, SourceExercise, SourceExerciseId, SourceExerciseName};
use jiff::Timestamp;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{destination::HevyRoutines, mapping::LoadReading};

const TEMPLATES_ENDPOINT: &str = "/v1/exercise_templates";

/// Hevy's own maximum page size for templates.
const PAGE_SIZE: u32 = 100;

/// How many pages to walk at most. Hevy's library is a few hundred templates,
/// so this is generous, and it bounds a walk the source never ends.
const PAGE_LIMIT: u32 = 50;

/// One template, as the catalogue lists it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct HevyExercise {
    pub id: String,
    pub title: String,
    /// What a set of it records: `weight_reps`, `duration`, and so on.
    /// Hevy calls it `type` when it lists a template, though it takes
    /// `exercise_type` when one is created (`templates.rs`).
    #[serde(rename = "type")]
    pub kind: String,
}

/// What a template's sets are counted in, and how its weight reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counted {
    Reps(LoadReading),
    Duration(LoadReading),
    Distance(LoadReading),
}

impl HevyExercise {
    /// How its sets are counted, from Hevy's exercise type. `None` for a type
    /// this build does not know, which refuses the entry rather than guessing.
    ///
    /// The weight of an assisted type is assistance, as it is on the mapped
    /// assisted templates; a weighted bodyweight type adds to bodyweight.
    pub fn counted(&self) -> Option<Counted> {
        Some(match self.kind.as_str() {
            "weight_reps" | "reps_only" | "bodyweight_reps" => Counted::Reps(LoadReading::Absolute),
            "bodyweight_assisted_reps" => Counted::Reps(LoadReading::RelativeNegated),
            "weighted_bodyweight" => Counted::Reps(LoadReading::Relative),
            "duration" | "weight_duration" => Counted::Duration(LoadReading::Absolute),
            "distance_duration" | "short_distance_weight" => {
                Counted::Distance(LoadReading::Absolute)
            }
            _ => return None,
        })
    }

    /// The exercise, in Hevy's terms.
    ///
    /// `None` where Hevy served a blank id or title, which nothing could name.
    pub fn exercise(&self) -> Option<SourceExercise> {
        Some(SourceExercise {
            id: SourceExerciseId::try_from(self.id.clone()).ok()?,
            name: SourceExerciseName::try_from(self.title.clone()).ok()?,
        })
    }

    /// The exercise, as one passed through in a measure's vocabulary.
    pub fn named<E>(&self) -> Option<Named<E>> {
        self.exercise().map(Named::Source)
    }
}

/// The catalogue as it stands: each template's latest listing, and when it was
/// last listed whole.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HevyExercises {
    templates: BTreeMap<String, HevyExercise>,
    listed: Option<Timestamp>,
}

impl HevyExercises {
    pub fn new(
        templates: impl IntoIterator<Item = HevyExercise>,
        listed: Option<Timestamp>,
    ) -> Self {
        Self {
            templates: templates
                .into_iter()
                .map(|template| (template.id.clone(), template))
                .collect(),
            listed,
        }
    }

    pub fn get(&self, id: &str) -> Option<&HevyExercise> {
        self.templates.get(id)
    }

    /// When the catalogue was last listed whole, if ever.
    pub const fn listed(&self) -> Option<Timestamp> {
        self.listed
    }

    /// What the derivation's terms carry of the catalogue: a digest of every
    /// template it would pass through, with the title and type it would pass
    /// through under.
    ///
    /// **So either kind of change re-derives the whole layer.** A listing that
    /// names a new template, renames one or retypes one changes it; so does a
    /// build that maps a template the catalogue held, which drops it out. Only
    /// templates the mapping does not cover count, so a listing that changes
    /// nothing a workout could pass through changes nothing.
    pub fn terms(&self) -> String {
        let mut digest = Sha256::new();
        for template in self.templates.values() {
            if super::mapping::lookup(&template.id).is_none() {
                digest.update(template.id.as_bytes());
                digest.update([0]);
                digest.update(template.title.as_bytes());
                digest.update([0]);
                digest.update(template.kind.as_bytes());
                digest.update([0]);
            }
        }
        let listed = self
            .listed
            .map_or_else(|| "never".to_owned(), |listed| listed.to_string());
        let hex = digest
            .finalize()
            .iter()
            .take(8)
            .fold(String::new(), |mut hex, byte| {
                let _ = write!(hex, "{byte:02x}");
                hex
            });
        format!("catalogue {hex} listed {listed}")
    }
}

#[derive(Debug, Deserialize)]
struct Page {
    #[serde(default)]
    exercise_templates: Vec<HevyExercise>,
    /// How many pages the catalogue runs to, so a catalogue of exactly a
    /// whole number of pages does not ask for one past its end.
    #[serde(default)]
    page_count: Option<u32>,
}

impl HevyRoutines {
    /// Every template in the account's catalogue: Hevy's library and the
    /// operator's own.
    ///
    /// # Errors
    ///
    /// [`DeliveryError`] if Hevy is unreachable, refuses the key, or serves a
    /// page that does not read.
    pub async fn exercises(&self) -> Result<Vec<HevyExercise>, DeliveryError> {
        let mut listed = Vec::new();
        for page in 1..=PAGE_LIMIT {
            let body: Page = self
                .read(|client| {
                    client
                        .get(self.url(TEMPLATES_ENDPOINT))
                        .header("api-key", self.api_key())
                        .query(&[
                            ("page", page.to_string()),
                            ("pageSize", PAGE_SIZE.to_string()),
                        ])
                })
                .await?;
            let served = body.exercise_templates.len();
            listed.extend(body.exercise_templates);
            if served < PAGE_SIZE as usize || body.page_count.is_some_and(|count| page >= count) {
                break;
            }
        }
        Ok(listed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(id: &str, kind: &str) -> HevyExercise {
        HevyExercise {
            id: id.to_owned(),
            title: format!("Title of {id}"),
            kind: kind.to_owned(),
        }
    }

    /// The page as Hevy's published spec gives it
    /// (developers.hevy.com/openapi.json, `ExerciseTemplate`). 81174a0 read
    /// `exercise_type`, which Hevy only takes when one is created, and every
    /// real listing failed.
    #[test]
    fn a_page_reads_as_hevy_lists_it() {
        let page: Page = serde_json::from_str(
            r#"{"page":1,"page_count":5,"exercise_templates":[{
                "id":"b459cba5-cd6d-463c-abd6-54f8eafcadcb",
                "title":"Bench Press (Barbell)",
                "type":"weight_reps",
                "primary_muscle_group":"chest",
                "secondary_muscle_groups":["triceps"],
                "equipment":"barbell",
                "is_custom":false,
                "thumbnail_url":null}]}"#,
        )
        .expect("Hevy's own example reads");
        assert_eq!(page.page_count, Some(5));
        assert_eq!(
            page.exercise_templates,
            [HevyExercise {
                id: "b459cba5-cd6d-463c-abd6-54f8eafcadcb".to_owned(),
                title: "Bench Press (Barbell)".to_owned(),
                kind: "weight_reps".to_owned(),
            }]
        );
    }

    #[test]
    fn an_assisted_type_reads_its_weight_as_assistance() {
        assert_eq!(
            template("X", "bodyweight_assisted_reps").counted(),
            Some(Counted::Reps(LoadReading::RelativeNegated))
        );
        assert_eq!(
            template("X", "duration").counted(),
            Some(Counted::Duration(LoadReading::Absolute))
        );
        assert_eq!(template("X", "floors_duration").counted(), None);
    }

    #[test]
    fn a_mapped_template_leaves_the_terms_alone() {
        let without = HevyExercises::new([template("NEW00001", "weight_reps")], None);
        let with_mapped = HevyExercises::new(
            [
                template("NEW00001", "weight_reps"),
                // Ab Wheel, which the mapping holds.
                template("99D5F10E", "reps_only"),
            ],
            None,
        );
        assert_eq!(without.terms(), with_mapped.terms());
    }

    #[test]
    fn a_renamed_template_changes_the_terms() {
        let before = HevyExercises::new([template("NEW00001", "weight_reps")], None);
        let mut renamed = template("NEW00001", "weight_reps");
        renamed.title = "Another title".to_owned();
        let after = HevyExercises::new([renamed], None);
        assert_ne!(before.terms(), after.terms());
    }
}
