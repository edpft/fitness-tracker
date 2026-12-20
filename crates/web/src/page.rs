//! The page: the run its opening started, and what follows a run elsewhere.

use maud::{DOCTYPE, Markup, PreEscaped, html};

use crate::run::View;

/// The places the bar takes him between (#768), in the order it shows them.
///
/// The operator, 2026-11-10 (#749): *"I like the idea of a bottom bar and
/// today, progress, plan, and history make sense."*
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Today,
    Progress,
    Plan,
    History,
    Report,
}

impl Place {
    pub const ALL: [Self; 5] = [
        Self::Today,
        Self::Progress,
        Self::Plan,
        Self::History,
        Self::Report,
    ];

    pub const fn path(self) -> &'static str {
        match self {
            Self::Today => "/",
            Self::Progress => "/progress",
            Self::Plan => "/plan",
            Self::History => "/history",
            Self::Report => "/report",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Progress => "Progress",
            Self::Plan => "Plan",
            Self::History => "History",
            Self::Report => "Report",
        }
    }

    /// The place `here` is in: the place itself, the one its page is under,
    /// or History for a session opened from it.
    fn of(here: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|place| place.path() == here)
            .or_else(|| {
                here.strip_prefix(Self::History.path())
                    .filter(|rest| rest.starts_with('/'))
                    .map(|_| Self::History)
            })
            .or_else(|| {
                here.strip_prefix(Self::Plan.path())
                    .filter(|rest| rest.starts_with('/'))
                    .map(|_| Self::Plan)
            })
            .or_else(|| {
                PAGES
                    .iter()
                    .find(|page| page.path == here)
                    .map(|page| page.place)
            })
            .unwrap_or(Self::Today)
    }
}

/// The groups Progress shows its readings in (#769), in its order.
///
/// The operator, 2026-11-12: *"Progress must be measured against plan or
/// expectation, and the plan is the training in the macrocycle."* Performance
/// is what the tests and their estimates give; body weight and composition,
/// and resting heart rate, HRV and stress, are each read together; health is
/// held against guidelines or cohorts rather than the training.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Performance,
    Body,
    Response,
    Health,
}

impl Group {
    pub const fn heading(self) -> &'static str {
        match self {
            Self::Performance => "Performance",
            Self::Body => "Body weight and composition",
            Self::Response => "Resting heart rate, HRV and stress",
            Self::Health => "Health",
        }
    }
}

/// A page, the place it is opened from, and the group a metric's page is in.
pub struct Page {
    pub path: &'static str,
    pub name: &'static str,
    pub place: Place,
    pub group: Option<Group>,
}

const fn page(path: &'static str, name: &'static str, place: Place) -> Page {
    Page {
        path,
        name,
        place,
        group: None,
    }
}

const fn metric(path: &'static str, name: &'static str, group: Group) -> Page {
    Page {
        path,
        name,
        place: Place::Progress,
        group: Some(group),
    }
}

/// Every page, in the order its place shows them.
pub const PAGES: [Page; 13] = [
    page("/", "Today", Place::Today),
    metric("/ftp", "FTP tests", Group::Performance),
    metric(
        "/heart-rate",
        "Heart rate per power zone",
        Group::Performance,
    ),
    metric("/estimated-1rm", "Estimated 1RM", Group::Performance),
    metric(crate::body::PATH, crate::body::TITLE, Group::Body),
    metric(
        crate::response::PATH,
        crate::response::TITLE,
        Group::Response,
    ),
    metric("/sleep", "Sleep", Group::Health),
    metric("/pulse-wave-velocity", "Pulse wave velocity", Group::Health),
    page("/workout", "Workout", Place::Plan),
    page("/schedule", "Schedule", Place::Plan),
    page("/equipment", "Equipment", Place::Plan),
    page(crate::drinking::HERE, crate::drinking::TITLE, Place::Report),
    page(crate::illness::HERE, crate::illness::TITLE, Place::Report),
];

/// The bar fixed to the bottom of every page (#768), the place it is in
/// marked: as the page itself on the place, as where it was opened from on a
/// page under it.
pub fn bar(here: &str) -> Markup {
    let current = Place::of(here);
    html! {
        nav.places aria-label="Places" {
            @for place in Place::ALL {
                @if place.path() == here {
                    a href=(place.path()) aria-current="page" { (place.name()) }
                } @else if place == current {
                    a href=(place.path()) aria-current="true" { (place.name()) }
                } @else {
                    a href=(place.path()) { (place.name()) }
                }
            }
        }
    }
}

/// A page's name, after a ‹ back to the place it is opened from, and above
/// it the group a metric's page is in (#769), unless the page is the whole
/// group (#786).
pub fn header(here: &str, title: &str) -> Markup {
    let place = Place::of(here);
    let group = PAGES
        .iter()
        .find(|page| page.path == here)
        .and_then(|page| page.group)
        .filter(|group| group.heading() != title);
    html! {
        header.detail {
            a href=(place.path()) aria-label=(place.name()) { "‹" }
            div {
                @if let Some(group) = group { p.group { (group.heading()) } }
                h1 { (title) }
            }
        }
    }
}

/// The step the run is on, above a page drawn from the store, and the page
/// redrawn from the store when the run ends.
///
/// **Outside `main`**, which is what the redraw replaces, so the connection
/// that asks for it outlives it. The redraw asks for the page's own address
/// as htmx, which is how its handler knows not to start another run.
pub fn following(run: &View) -> Markup {
    html! {
        div.following hx-ext="sse" sse-connect=(format!("/run/step?since={}", run.ended())) {
            div sse-swap="step,ended" { (run.step()) }
            div hx-get="" hx-trigger="sse:ended" hx-target="main" hx-select="main" hx-swap="outerHTML" {}
        }
    }
}

/// `drawn`, a page of cards, below the step the run is on, each card that
/// waits on a part of the run asking to be drawn again as it is collected
/// (#830).
///
/// **Connected on all of it**, so every card is inside the connection whose
/// events it asks on, and **no redraw of the page when the run ends**: each
/// card asks on that for itself.
///
/// **Inside `body`, not on it**: a page opened from a link replaces what is
/// inside `body` and keeps `body` itself, so the connection goes with the page
/// it was opened for, and the next connects counting from where it was drawn.
///
/// **The step the run is on is shown where `follows`**: every page but the
/// home page, which shows none (#666).
pub fn carded(drawn: &str, run: &View, follows: bool) -> Markup {
    let connected = html! {
        @if follows {
            div.following sse-swap="step,ended" { (run.step()) }
        }
    };
    let opened = format!(
        r#"<div class="connected" hx-ext="sse" sse-connect="/run/step?since={}&amp;collected={}">{}"#,
        run.ended(),
        run.collected(),
        connected.0
    );
    PreEscaped(within_body(drawn, &opened, "</div>"))
}

/// `drawn`, with `start` first inside its `body` and `end` last.
fn within_body(drawn: &str, start: &str, end: &str) -> String {
    let opened = drawn
        .find("<body")
        .and_then(|at| drawn[at..].find('>').map(|close| at + close + 1));
    let closed = drawn.rfind("</body>");
    match (opened, closed) {
        (Some(opened), Some(closed)) if opened <= closed => format!(
            "{}{start}{}{end}{}",
            &drawn[..opened],
            &drawn[opened..closed],
            &drawn[closed..]
        ),
        _ => drawn.to_owned(),
    }
}

/// Whether a request is a page redrawing itself, rather than one being
/// opened: htmx asking, but not for a link followed (`HX-Boosted`) or a page
/// gone back to (`HX-History-Restore-Request`), which open it.
pub fn redrawing(headers: &axum::http::HeaderMap) -> bool {
    headers.contains_key("hx-request")
        && !headers.contains_key("hx-boosted")
        && !headers.contains_key("hx-history-restore-request")
}

/// A page whose data a run is collecting, where it has never been drawn on
/// this store (#467, #605): the step the run is on, and the page once no run
/// is collecting what it reads.
///
/// The operator, 2026-10-23: *"if we're in the middle of re fetching,
/// normalising, or canonicalisaing the data for a visualisation, we should just
/// show a loading spinner or some other place holder."*
pub fn collecting(here: &str, run: &View) -> Markup {
    let title = PAGES
        .iter()
        .find(|page| page.path == here)
        .map(|page| page.name)
        .or_else(|| {
            Place::ALL
                .into_iter()
                .find(|place| place.path() == here)
                .map(Place::name)
        })
        .unwrap_or(here);
    html! {
        (DOCTYPE)
        html lang="en" {
            head { (head(title, &[])) }
            body hx-boost="true" {
                (following(run))
                main {
                    (header(here, title))
                    p.collecting { "Collecting what this page shows…" }
                    div hx-get="" hx-trigger="every 2s" hx-target="main" hx-select="main" hx-swap="outerHTML" {}
                    (bar(here))
                }
            }
        }
    }
}

/// A page whose data a run is collecting, as it was last drawn before (#467).
/// The operator, 2026-10-27: *"keep the chart"* until the run has finished
/// with it.
///
/// **The drawing as it was, asking to be drawn again**: inside its `main`,
/// which is what a redraw replaces, so the asking ends with the first drawing
/// made with nothing collecting. Every two seconds as well as when this
/// server's run ends, because a run the terminal started sends this server
/// nothing.
pub fn kept(drawn: &str) -> Markup {
    asking(drawn, "every 2s")
}

/// A page as it was last drawn, asking at once to be drawn again, because
/// something it reads has moved since (#805).
pub fn moved(drawn: &str) -> Markup {
    asking(drawn, "load")
}

fn asking(drawn: &str, trigger: &str) -> Markup {
    let asking = html! {
        div hx-get="" hx-trigger=(trigger) hx-target="main" hx-select="main" hx-swap="outerHTML" {}
    };
    PreEscaped(drawn.replacen("</main>", &format!("{}</main>", asking.0), 1))
}

/// `drawn`, below the step the run is on (#805).
///
/// **Not kept with the drawing**: where a run has got to is the moment's, and
/// a drawing served again would follow a run long ended.
pub fn followed(drawn: &str, run: &View) -> Markup {
    PreEscaped(within_body(drawn, &following(run).0, ""))
}

/// What every page's head holds: its title, htmx, and the one stylesheet
/// (#614) with any rules of the page's own that are not yet in it.
///
/// **Links are followed by htmx** (`hx-boost` on each page's `body`, #830):
/// the page is swapped in place rather than loaded, so a browser holds one
/// connection to the run however many pages are opened. A page loaded afresh
/// stayed in Chrome's back/forward cache with its connection open, and five
/// pages on every card waited up to a minute for one of the six a browser
/// opens to a server. So the scripts are here, loaded once, and **no page is
/// kept for going back**: one gone back to is asked for again, as it now
/// stands.
pub fn head(title: &str, own: &[&str]) -> Markup {
    html! {
        meta charset="utf-8";
        meta name="viewport" content="width=device-width, initial-scale=1";
        meta name="htmx-config" content=r#"{"historyCacheSize":0}"#;
        title { (title) }
        script src="/htmx.min.js" {}
        script src="/sse.min.js" {}
        link rel="stylesheet" href=(STYLESHEET);
        @if !own.is_empty() {
            style { @for rules in own { (PreEscaped(rules)) } }
        }
    }
}

/// Where the one stylesheet is served.
pub const STYLESHEET: &str = "/style.css";

#[cfg(test)]
mod tests {
    use super::{PAGES, Place, bar, header};

    /// **The bar is the five places, the one a page is under marked**, and
    /// no pill (#768, #772).
    #[test]
    fn the_bar_marks_the_place_a_page_is_opened_from() {
        let shown = bar("/body").into_string();

        assert_eq!(shown.matches("<a ").count(), 5, "{shown}");
        assert!(
            shown.contains(r#"<a href="/progress" aria-current="true">Progress</a>"#),
            "{shown}"
        );
        assert_eq!(shown.matches("aria-current").count(), 1, "{shown}");
        assert!(!shown.contains("menu"), "{shown}");

        let on_plan = bar("/plan").into_string();
        assert!(
            on_plan.contains(r#"<a href="/plan" aria-current="page">Plan</a>"#),
            "{on_plan}"
        );
    }

    /// **‹ returns to the place a page is opened from**: Body weight and composition to
    /// Progress, Schedule to Plan (#768).
    #[test]
    fn back_returns_to_the_place() {
        let weight = header("/body", "Body weight and composition").into_string();
        assert!(
            weight.contains(r#"<a href="/progress" aria-label="Progress">‹</a>"#),
            "{weight}"
        );

        let drinking = header("/drinking", "Drinking").into_string();
        assert!(
            drinking.contains(r#"<a href="/report" aria-label="Report">‹</a>"#),
            "{drinking}"
        );

        let schedule = header("/schedule", "Schedule").into_string();
        assert!(
            schedule.contains(r#"<a href="/plan" aria-label="Plan">‹</a>"#),
            "{schedule}"
        );

        let session = header("/history/2026-10-30/1", "Gym session").into_string();
        assert!(
            session.contains(r#"<a href="/history" aria-label="History">‹</a>"#),
            "{session}"
        );
    }

    /// **Every page the pills reached is still reachable**: Today is the home
    /// page, Plan lists its pages, and Progress opens each of its own from a
    /// tile (`progress::tests`).
    #[test]
    fn every_plan_page_is_listed_by_plan() {
        let listed = crate::plan::page(&Ok(crate::plan::Shown {
            now: None,
            after: None,
            to_plan: None,
        }))
        .into_string();
        let reported = crate::reporting::page().into_string();

        for page in &PAGES {
            if page.place == Place::Today {
                assert_eq!(page.path, Place::Today.path());
            } else if page.place == Place::Plan {
                assert!(
                    listed.contains(&format!(r#"<a href="{}""#, page.path)),
                    "{} is on no place",
                    page.path
                );
            } else if page.place == Place::Report {
                assert!(
                    reported.contains(&format!(r#"<a href="{}""#, page.path)),
                    "{} is not listed by Report",
                    page.path
                );
            }
        }
    }
}
