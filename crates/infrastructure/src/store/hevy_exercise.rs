//! Hevy's exercise catalogue, in SQLite (#1008).
//!
//! **Dated and never overwritten** (§ 13): a template is written again only
//! where a listing serves it differently, under the time of that listing, and
//! each listing is kept so a template a later listing no longer holds is still
//! read as it was last served.

use application::StoreError;
use jiff::Timestamp;
use sqlx::SqlitePool;

use super::{corrupt, store_error};
use crate::hevy::{HevyExercise, HevyExercises};

/// Hevy's catalogue, as it has been listed.
#[derive(Debug, Clone)]
pub struct SqliteHevyExerciseStore {
    pool: SqlitePool,
}

impl SqliteHevyExerciseStore {
    pub const fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Each template as it was last listed, and when the catalogue was last
    /// listed whole.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unreachable or holds a time that does not
    /// read.
    pub async fn catalogue(&self) -> Result<HevyExercises, StoreError> {
        let rows = sqlx::query!(
            r#"
            SELECT t.id AS "id!: String", t.title AS "title!: String",
                   t.exercise_type AS "kind!: String"
            FROM hevy_exercise_template AS t
            WHERE t.listed_at = (
                SELECT max(latest.listed_at) FROM hevy_exercise_template AS latest
                WHERE latest.id = t.id
            )
            ORDER BY t.id
            "#
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| store_error(&error))?;
        let listed = sqlx::query_scalar!(
            r#"SELECT max(listed_at) AS "listed: String" FROM hevy_exercise_listing"#
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|error| store_error(&error))?
        .map(|listed| listed.parse::<Timestamp>().map_err(|error| corrupt(&error)))
        .transpose()?;
        Ok(HevyExercises::new(
            rows.into_iter().map(|row| HevyExercise {
                id: row.id,
                title: row.title,
                kind: row.kind,
            }),
            listed,
        ))
    }

    /// Keep one listing: every template it served differently from how it was
    /// last kept, and that it was listed.
    ///
    /// # Errors
    ///
    /// [`StoreError`] if the store is unreachable or refuses a row.
    pub async fn record(
        &self,
        listing: &[HevyExercise],
        listed: Timestamp,
    ) -> Result<(), StoreError> {
        let kept = self.catalogue().await?;
        let at = listed.to_string();
        let mut transaction = super::writing(&self.pool)
            .await
            .map_err(|error| store_error(&error))?;
        for template in listing {
            if kept.get(&template.id) == Some(template) {
                continue;
            }
            sqlx::query!(
                "INSERT INTO hevy_exercise_template (id, listed_at, title, exercise_type)
                 VALUES (?, ?, ?, ?)
                 ON CONFLICT (id, listed_at) DO NOTHING",
                template.id,
                at,
                template.title,
                template.kind
            )
            .execute(&mut *transaction)
            .await
            .map_err(|error| store_error(&error))?;
        }
        sqlx::query!(
            "INSERT INTO hevy_exercise_listing (listed_at) VALUES (?)
             ON CONFLICT (listed_at) DO NOTHING",
            at
        )
        .execute(&mut *transaction)
        .await
        .map_err(|error| store_error(&error))?;
        transaction
            .commit()
            .await
            .map_err(|error| store_error(&error))
    }
}

/// An interpretive parameter of Hevy's sessions (#809, #1008).
impl application::Input for SqliteHevyExerciseStore {
    fn reads() -> application::Reads {
        application::Reads::of([application::Node::Interpretive(
            application::Interpretive::HevyExercises,
        )])
    }
}
