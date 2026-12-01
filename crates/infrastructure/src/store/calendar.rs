//! The school and public holidays as their publishers last served them (#809).
//!
//! **The body as served, read when it is read**, so what the holidays are is
//! decided in one place, the adapter that reads a feed, whether it was served
//! a moment ago or a term ago.

use application::{
    Calendar, CalendarStore, HolidayCalendar, Kept, Served, SourceError, StoreError,
};
use domain::schedule::Holidays;
use jiff::{Timestamp, civil::Date};
use sqlx::SqlitePool;

use super::{authoring::Authoring, store_error};
use crate::calendar::{public::public_holidays, school::school_holidays};

/// Each calendar, kept.
#[derive(Debug, Clone)]
pub struct SqliteCalendarStore {
    store: Authoring,
}

impl SqliteCalendarStore {
    pub const fn new(pool: SqlitePool) -> Self {
        Self {
            store: Authoring::new(pool),
        }
    }
}

/// **Both calendars, whichever was written**: a store kept as its publisher
/// last served it is written by a run, and a revision too many is one redraw.
impl application::Authors for SqliteCalendarStore {
    fn authors() -> std::collections::BTreeSet<application::Node> {
        Calendar::ALL
            .map(|calendar| {
                application::Node::Generation(application::Generation::Calendar(calendar))
            })
            .into()
    }
}

impl CalendarStore for SqliteCalendarStore {
    async fn kept(&self, calendar: Calendar) -> Result<Option<Kept>, StoreError> {
        let name = calendar.as_str();
        let row = sqlx::query!(
            r#"
            SELECT served AS "served!: String",
                   etag,
                   last_modified,
                   asked.asked_at AS "asked_at!: String"
              FROM calendar
              JOIN calendar_asked AS asked USING (name)
             WHERE name = ?
            "#,
            name
        )
        .fetch_optional(&mut *self.store.reading().await?)
        .await
        .map_err(|error| store_error(&error))?;
        row.map(|row| {
            Ok(Kept {
                served: Served {
                    body: row.served,
                    etag: row.etag,
                    last_modified: row.last_modified,
                },
                asked: row.asked_at.parse().map_err(|_| StoreError::Corrupt {
                    detail: format!(
                        "the {name} calendar was asked at {:?}, which is not a moment",
                        row.asked_at
                    ),
                })?,
            })
        })
        .transpose()
    }

    /// **Read from the body as served**, by the adapter that reads the feed,
    /// so what a calendar publishes is decided in one place. A body that cannot
    /// be read publishes nothing, so it is asked for again.
    async fn published_to(&self, calendar: Calendar) -> Result<Option<Date>, StoreError> {
        let Some(kept) = self.kept(calendar).await? else {
            return Ok(None);
        };
        Ok(match calendar {
            Calendar::School => school_holidays(&kept.served.body)
                .ok()
                .and_then(|holidays| holidays.school_published_to()),
            Calendar::Public => public_holidays(&kept.served.body)
                .ok()
                .and_then(|holidays| holidays.public_published_to()),
        })
    }

    async fn keep(
        &self,
        calendar: Calendar,
        served: &Served,
        asked: Timestamp,
    ) -> Result<(), StoreError> {
        let name = calendar.as_str();
        let asked = asked.to_string();
        let mut tx = self.store.writing::<Self>().await?;
        sqlx::query!(
            r#"
            INSERT INTO calendar (name, served, etag, last_modified)
            VALUES (?, ?, ?, ?)
            ON CONFLICT (name) DO UPDATE
               SET served = excluded.served,
                   etag = excluded.etag,
                   last_modified = excluded.last_modified
            "#,
            name,
            served.body,
            served.etag,
            served.last_modified
        )
        .execute(&mut **tx)
        .await
        .map_err(|error| store_error(&error))?;
        asked_at(&mut tx, name, &asked).await?;
        tx.commit().await
    }

    async fn unchanged(&self, calendar: Calendar, asked: Timestamp) -> Result<(), StoreError> {
        let name = calendar.as_str();
        let asked = asked.to_string();
        let mut tx = self.store.writing::<Asked>().await?;
        asked_at(&mut tx, name, &asked).await?;
        tx.commit().await
    }
}

/// **When a publisher was asked authors nothing**: no page reads it, so a
/// calendar asked again and served the same redraws none.
struct Asked;

impl application::Authors for Asked {
    fn authors() -> std::collections::BTreeSet<application::Node> {
        std::collections::BTreeSet::new()
    }
}

/// Keep when `name` was last asked for, inside a write.
async fn asked_at(
    tx: &mut sqlx::Transaction<'static, sqlx::Sqlite>,
    name: &str,
    asked: &str,
) -> Result<(), StoreError> {
    sqlx::query!(
        r#"
        INSERT INTO calendar_asked (name, asked_at) VALUES (?, ?)
        ON CONFLICT (name) DO UPDATE SET asked_at = excluded.asked_at
        "#,
        name,
        asked
    )
    .execute(&mut **tx)
    .await
    .map(drop)
    .map_err(|error| store_error(&error))
}

/// Both calendars, as last served.
///
/// **None served yet is no data, not no holidays**: a store no run has asked
/// a publisher for answers as a calendar that cannot be read does.
impl HolidayCalendar for SqliteCalendarStore {
    async fn holidays(&self) -> Result<Holidays, SourceError> {
        let body = |calendar: Calendar| async move {
            self.kept(calendar)
                .await
                .map_err(|error| SourceError::Unavailable {
                    detail: error.to_string(),
                })?
                .map(|kept| kept.served.body)
                .ok_or_else(|| SourceError::Unavailable {
                    detail: format!(
                        "the {} calendar has not been fetched yet",
                        calendar.as_str()
                    ),
                })
        };
        let school = school_holidays(&body(Calendar::School).await?)?;
        let public = public_holidays(&body(Calendar::Public).await?)?;
        Ok(school.and(public))
    }
}

/// What a page reads it through reads the calendars (#809).
impl application::Input for SqliteCalendarStore {
    fn reads() -> application::Reads {
        Calendar::ALL
            .map(|calendar| {
                application::Node::Generation(application::Generation::Calendar(calendar))
            })
            .into_iter()
            .collect()
    }
}

impl application::NotRaw for SqliteCalendarStore {}
