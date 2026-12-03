//! What this adapter sends, and what it does with the answer.
//!
//! Against a mock rather than the live source, so it can assert on the exact
//! bytes of a request — which is the point. The one defect worth fearing here
//! produces a well-formed routine instructing the opposite of what was
//! prescribed, and only the request body shows it.
//!
//! **What no test here can catch is a wrong default**, because every one of them
//! points the adapter at a local stub. The composed URL is pinned by a unit test
//! beside the adapter instead; see `hevy::destination`.

use crate::support;

use application::{Deliverable, DeliveryReference, PrescriptionDestination as _};
use domain::{
    gym::{Load, SignedKg, exercise::RepsExercise},
    measure::{Duration, Kg, RepCount},
    plan::MesocycleOrdinal,
    planner::RerunOrdinal,
    planner::{Relative, SessionRole},
    prescription::{
        DerivedFrom, MesocycleId, PrescribedExercise, PrescribedItem, PrescribedRest,
        PrescribedSet, PrescribedSuperset, PrescribedWorkout, SessionOrdinal, SlotId,
        SupersetMember, Target, WeekIndex, WeekKind, WorkoutShape,
    },
    sequence::{AtLeastTwo, NonEmpty},
};
use infrastructure::HevyRoutines;
use serde_json::Value;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

/// A dip at seven kilograms of assistance, supersetted with a bodyweight
/// neutral-grip pull-up. The pairing in the next real session, and the two cases
/// that exercise both sides of the load axis.
fn session() -> Result<Deliverable, Box<dyn std::error::Error>> {
    let assisted_dip = PrescribedExercise::ForReps {
        exercise: RepsExercise::ChestDip,
        sets: NonEmpty::new(vec![PrescribedSet::fixed(
            Load::Relative(SignedKg::from_grams(-7_000)),
            Target::spanning(RepCount::new(4)?, RepCount::new(2)?),
        )])?,
        assisted: None,
    };

    let bodyweight_pull_up = PrescribedExercise::ForReps {
        exercise: RepsExercise::NeutralGripPullUp,
        sets: NonEmpty::new(vec![PrescribedSet::fixed(
            Load::BODYWEIGHT,
            Target::spanning(RepCount::new(4)?, RepCount::new(2)?),
        )])?,
        assisted: None,
    };

    let shape = WorkoutShape::new(NonEmpty::new(vec![PrescribedItem::Superset(
        PrescribedSuperset {
            members: AtLeastTwo::new(vec![
                SupersetMember {
                    slot: SlotId::UpperPush,
                    exercise: assisted_dip,
                },
                SupersetMember {
                    slot: SlotId::UpperPull,
                    exercise: bodyweight_pull_up,
                },
            ])?,
        },
    )])?);

    let workout = PrescribedWorkout::new(
        shape,
        "2026-08-24".parse()?,
        SessionRole::new(Relative::Lower, Relative::Higher),
        WeekKind::Climbing(WeekIndex::new(4)?),
        DerivedFrom::Anchor(support::mesocycle::anchor()?),
        MesocycleId::new(1),
        "2026-08-23T18:00:00Z".parse()?,
    );

    Ok(Deliverable {
        workout,
        plan: support::mesocycle::name("summer-2026-front-squat")?,
        mesocycle: MesocycleOrdinal::new(2)?,
        microcycle: Some(WeekIndex::new(4)?),
        rerun: None,
        ordinal: SessionOrdinal::new(7)?,
    })
}

/// The note on the routine a stub was posted, for a test about what it says.
///
/// A free function, so it returns rather than expecting where it can — the test
/// exemptions reach a `#[test]` body and not the helpers beside it. What is left
/// is the stub's own bookkeeping, which failing means the mock never ran.
async fn note_of(server: &MockServer) -> String {
    let requests = server.received_requests().await.unwrap_or_default();
    requests
        .iter()
        .find(|request| request.url.path() == "/v1/routines")
        .and_then(|posted| serde_json::from_slice::<Value>(&posted.body).ok())
        .and_then(|body| {
            body.get("routine")
                .and_then(|routine| routine.get("notes"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

/// The defect this whole feature has to not have.
///
/// Seven kilograms of *assistance* must reach the source as the assisted
/// template carrying a positive seven — never as the plain template carrying
/// seven, which instructs a dip fourteen kilograms harder than the one
/// prescribed and looks entirely reasonable on the phone.
#[test]
fn assistance_is_sent_as_the_assisted_template() {
    let sent = support::corpus::block_on(async {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine_folders": [{ "id": 42, "title": "summer-2026-front-squat" }]
            })))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/v1/routines"))
            .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
                "routine": { "id": "b459cba5-cd6d-463c-abd6-54f8eafcadcb" }
            })))
            .mount(&server)
            .await;

        let hevy =
            HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
        let delivered = hevy
            .deliver(&session().expect("the fixture session builds"))
            .await
            .outcome
            .expect("the session is delivered");

        let requests = server
            .received_requests()
            .await
            .expect("the mock recorded its requests");
        let posted = requests
            .iter()
            .find(|request| request.url.path() == "/v1/routines")
            .expect("a routine was posted");
        let body: Value = serde_json::from_slice(&posted.body).expect("the request body is json");

        (body, delivered.reference.to_string())
    })
    .expect("the runtime runs");

    let (body, reference) = sent;
    let exercises = body["routine"]["exercises"]
        .as_array()
        .expect("the routine carries exercises");

    let dip = &exercises[0];
    assert_eq!(
        dip["exercise_template_id"], "E9E4089F",
        "an assisted dip goes to the assisted template"
    );
    assert_eq!(
        dip["sets"][0]["weight_kg"], 7,
        "and the assistance is written as a positive number"
    );

    let pull_up = &exercises[1];
    assert_eq!(
        pull_up["exercise_template_id"], "72f032e8-d574-4dab-9bb3-b76377b973f8",
        "a neutral-grip pull-up is its own exercise, not an assisted plain one"
    );
    assert_eq!(
        pull_up["sets"][0]["weight_kg"], 0,
        "bodyweight is zero assistance"
    );

    // The pairing survives, and both members carry the same superset.
    assert_eq!(dip["superset_id"], pull_up["superset_id"]);
    assert!(!dip["superset_id"].is_null(), "a superset is identified");

    // A range crosses as a range rather than as a lie about its low bound.
    assert_eq!(dip["sets"][0]["rep_range"]["start"], 4);
    assert_eq!(dip["sets"][0]["rep_range"]["end"], 6);

    assert_eq!(
        body["routine"]["title"], "07 Light",
        "zero-padded and ordered, short enough to read on a phone"
    );
    assert_eq!(
        body["routine"]["notes"], "summer-2026-front-squat · mesocycle 2 · microcycle 4",
        "and the note is the session's address in the hierarchy, with no date in it (#312)"
    );
    assert_eq!(
        body["routine"]["folder_id"], 42,
        "the programme's existing folder is found rather than duplicated"
    );
    assert_eq!(reference, "b459cba5-cd6d-463c-abd6-54f8eafcadcb");
}

/// **A holding week is named, not numbered** (#190, #312).
///
/// It is a microcycle of neither the mesocycle that holds it nor the one that
/// follows: it sits between them so that the other discipline can re-run a test,
/// and climbs nothing. So the note says what it is where it would otherwise say
/// which microcycle — the operator reading his phone on that Monday is being told
/// the week does not advance the block.
#[test]
fn a_holding_week_says_so_where_a_microcycle_number_would_go() {
    let note = support::corpus::block_on(async {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine_folders": [{ "id": 42, "title": "summer-2026-front-squat" }]
            })))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/v1/routines"))
            .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
                "routine": { "id": "b459cba5-cd6d-463c-abd6-54f8eafcadcb" }
            })))
            .mount(&server)
            .await;

        let holding = Deliverable {
            microcycle: None,
            ..session().expect("the fixture session builds")
        };

        let hevy =
            HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
        hevy.deliver(&holding)
            .await
            .outcome
            .expect("the session is delivered");

        note_of(&server).await
    })
    .expect("the runtime runs");

    assert_eq!(note, "summer-2026-front-squat · mesocycle 2 · holding");
}

/// **A re-run says which attempt it is** (#313).
///
/// The operator, 2026-09-30: *"Say mesocycle 2 - microcycle 3 isn't completed,
/// then the rerun would be mesocycle 2 - microcycle 3 (rerun 1)."* Without it a
/// second attempt at one microcycle is the same routine twice, a week apart,
/// with nothing in it to say why.
#[test]
fn a_re_run_microcycle_says_which_attempt_it_is() {
    let note = support::corpus::block_on(async {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine_folders": [{ "id": 42, "title": "summer-2026-front-squat" }]
            })))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/v1/routines"))
            .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
                "routine": { "id": "b459cba5-cd6d-463c-abd6-54f8eafcadcb" }
            })))
            .mount(&server)
            .await;

        let again = Deliverable {
            rerun: RerunOrdinal::new(1),
            ..session().expect("the fixture session builds")
        };

        let hevy =
            HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
        hevy.deliver(&again)
            .await
            .outcome
            .expect("the session is delivered");

        note_of(&server).await
    })
    .expect("the runtime runs");

    assert_eq!(
        note,
        "summer-2026-front-squat · mesocycle 2 · microcycle 4 (rerun 1)"
    );
}

/// **A replacement is a `PUT` to the routine's own path, carrying the same body.**
///
/// Decision 0022. The two things a stub cannot tell us and a live run would find
/// the hard way: that the reference goes into the URL rather than the payload,
/// and that `PutRoutinesRequestBody` really does take what `POST` takes. The
/// published document says the two are identical field for field, and it is
/// wrong about one of them — see the test after this one.
#[test]
fn a_replacement_puts_the_same_body_to_the_routines_own_path() {
    let sent = support::corpus::block_on(async {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine_folders": [{ "id": 42, "title": "summer-2026-front-squat" }]
            })))
            .mount(&server)
            .await;

        // **A reply in a shape nobody has confirmed, naming an id that is not
        // the one asked for.** The update endpoint's answer is not read: the
        // reference comes from the path it was sent to, so the whole class of
        // failure that #119 was — a shape moving under a reply we depended on —
        // cannot reach this arm. If it ever does have to be read, this stub is
        // the wrong shape and the test will say so.
        Mock::given(method("PUT"))
            .and(path("/v1/routines/b459cba5-cd6d-463c-abd6-54f8eafcadcb"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine": { "id": "a-shape-this-adapter-has-never-seen" }
            })))
            .mount(&server)
            .await;

        let hevy =
            HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
        let occupying =
            DeliveryReference::try_from("b459cba5-cd6d-463c-abd6-54f8eafcadcb".to_owned())
                .expect("the reference is valid");
        let delivered = hevy
            .replace(&session().expect("the fixture session builds"), &occupying)
            .await
            .outcome
            .expect("the session is replaced");

        let requests = server
            .received_requests()
            .await
            .expect("the mock recorded its requests");
        let put = requests
            .iter()
            .find(|request| request.method == wiremock::http::Method::PUT)
            .expect("a routine was put");
        let body: Value = serde_json::from_slice(&put.body).expect("the request body is json");

        (
            put.url.path().to_owned(),
            body,
            delivered.reference.to_string(),
        )
    })
    .expect("the runtime runs");

    let (path_sent, body, reference) = sent;
    assert_eq!(
        path_sent, "/v1/routines/b459cba5-cd6d-463c-abd6-54f8eafcadcb",
        "the reference addresses the routine rather than travelling in the body"
    );
    assert!(
        body["routine"]["id"].is_null(),
        "and is not repeated inside it"
    );

    // The same body assertions as the create path, because it is the same body.
    let exercises = body["routine"]["exercises"]
        .as_array()
        .expect("the routine carries exercises");
    assert_eq!(exercises[0]["exercise_template_id"], "E9E4089F");
    assert_eq!(exercises[0]["sets"][0]["weight_kg"], 7);
    assert_eq!(exercises[0]["sets"][0]["rep_range"]["start"], 4);
    assert_eq!(body["routine"]["title"], "07 Light");
    assert_eq!(body["routine"]["folder_id"], 42);

    assert_eq!(
        reference, "b459cba5-cd6d-463c-abd6-54f8eafcadcb",
        "the place keeps its identity across a replacement, and takes it from \
         the path rather than from whatever the reply says"
    );
}

/// **The digest a delivery records is the digest the next run compares it
/// against** (#343).
///
/// The invariant the whole mechanism rests on. `deliver` hands back a
/// fingerprint of what it sent and the store keeps it; the next run asks
/// `rendering` what this build would send now and replaces the routine when the
/// two differ. Were they different functions of the same session, every run
/// would find a difference and rewrite the operator's routine daily.
///
/// **And the folder is outside it.** The two servers list the programme's
/// folder under different ids, so the bodies posted differ in `folder_id` and
/// in nothing else. The digests are equal, which is what lets `rendering` be
/// asked on every run without resolving a folder — and resolving one creates it
/// when it is missing.
#[test]
fn the_fingerprint_a_delivery_records_is_the_one_rendering_answers() {
    let digests = support::corpus::block_on(async {
        let mut sent = Vec::new();
        let mut answered = Vec::new();
        let mut filed = Vec::new();

        for folder in [42, 7] {
            let server = MockServer::start().await;

            Mock::given(method("GET"))
                .and(path("/v1/routine_folders"))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "routine_folders": [{ "id": folder, "title": "summer-2026-front-squat" }]
                })))
                .mount(&server)
                .await;

            Mock::given(method("POST"))
                .and(path("/v1/routines"))
                .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
                    "routine": { "id": "b459cba5-cd6d-463c-abd6-54f8eafcadcb" }
                })))
                .mount(&server)
                .await;

            let hevy =
                HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
            let session = session().expect("the fixture session builds");

            answered.push(hevy.rendering(&session).expect("the session renders"));
            sent.push(
                hevy.deliver(&session)
                    .await
                    .outcome
                    .expect("the session is delivered")
                    .rendering,
            );

            let requests = server
                .received_requests()
                .await
                .expect("the mock recorded its requests");
            let posted = requests
                .iter()
                .find(|request| request.url.path() == "/v1/routines")
                .expect("a routine was posted");
            let body: Value =
                serde_json::from_slice(&posted.body).expect("the request body is json");
            filed.push(body["routine"]["folder_id"].clone());
        }

        (sent, answered, filed)
    })
    .expect("the runtime runs");

    let (sent, answered, filed) = digests;
    assert_eq!(
        filed,
        vec![Value::from(42), Value::from(7)],
        "the two bodies really were filed differently"
    );
    assert_eq!(
        sent[0], answered[0],
        "what was recorded is what the next run will compare against"
    );
    assert_eq!(
        sent[0], sent[1],
        "and the folder the routine is filed in is no part of it"
    );
    assert_eq!(answered[0], answered[1]);
}

/// **A set without a range carries no `rep_range` key at all.**
///
/// `PUT` refuses a null where `POST` takes one, though the published schema
/// calls it nullable on both: the first replacement ever sent came back `400`
/// with "Expected object, received null" once per unranged set. The stub accepts
/// anything, so this pins the body rather than the source's verdict on it.
#[test]
fn a_replacement_omits_the_range_of_a_set_that_has_none() {
    let body = support::corpus::block_on(async {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine_folders": [{ "id": 42, "title": "summer-2026-front-squat" }]
            })))
            .mount(&server)
            .await;

        Mock::given(method("PUT"))
            .and(path("/v1/routines/b459cba5"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
            .mount(&server)
            .await;

        let hevy =
            HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
        let occupying =
            DeliveryReference::try_from("b459cba5".to_owned()).expect("the reference is valid");
        hevy.replace(
            &ramped_primary().expect("the ramp fixture builds"),
            &occupying,
        )
        .await
        .outcome
        .expect("the session is replaced");

        let requests = server
            .received_requests()
            .await
            .expect("the mock recorded its requests");
        let put = requests
            .iter()
            .find(|request| request.method == wiremock::http::Method::PUT)
            .expect("a routine was put");
        serde_json::from_slice::<Value>(&put.body).expect("the request body is json")
    })
    .expect("the runtime runs");

    let sets = body["routine"]["exercises"][0]["sets"]
        .as_array()
        .expect("the squat carries sets");
    assert_eq!(sets.len(), 3);
    for set in sets {
        assert!(set.get("rep_range").is_none(), "no range, no key: {set}");
        assert!(set["reps"].is_u64(), "the count crosses as reps: {set}");
    }
}

/// **A routine the source no longer holds is refused, not recreated.**
///
/// Hevy retires the id of anything removed by hand, so a 404 here means the
/// operator deleted the routine. Creating a new one would resolve the
/// disagreement between store and app by destroying the evidence of it.
#[test]
fn a_replacement_of_a_routine_that_is_gone_is_refused() {
    let refused = support::corpus::block_on(async {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine_folders": [{ "id": 42, "title": "summer-2026-front-squat" }]
            })))
            .mount(&server)
            .await;

        Mock::given(method("PUT"))
            .and(path("/v1/routines/gone"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;

        let hevy =
            HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
        let occupying =
            DeliveryReference::try_from("gone".to_owned()).expect("the reference is valid");
        let outcome = hevy
            .replace(&session().expect("the fixture session builds"), &occupying)
            .await
            .outcome;

        let posted = server
            .received_requests()
            .await
            .expect("the mock recorded its requests")
            .iter()
            .any(|request| request.method == wiremock::http::Method::POST);

        (format!("{outcome:?}"), posted)
    })
    .expect("the runtime runs");

    let (outcome, posted) = refused;
    assert!(
        outcome.contains("Vanished"),
        "a routine that is gone is its own answer: {outcome}"
    );
    assert!(!posted, "and nothing was created in its place");
}

/// A plan with no folder yet gets one, and the session goes into it.
#[test]
fn a_plan_without_a_folder_has_one_made_for_it() {
    let folder_id = support::corpus::block_on(async {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine_folders": []
            })))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
                "routine_folder": { "id": 7, "title": "summer-2026-front-squat" }
            })))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/v1/routines"))
            .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
                "routine": { "id": "created" }
            })))
            .mount(&server)
            .await;

        let hevy =
            HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
        hevy.deliver(&session().expect("the fixture session builds"))
            .await
            .outcome
            .expect("the session is delivered");

        let requests = server
            .received_requests()
            .await
            .expect("the mock recorded its requests");
        let posted = requests
            .iter()
            .find(|request| request.url.path() == "/v1/routines")
            .expect("a routine was posted");
        let body: Value = serde_json::from_slice(&posted.body).expect("the request body is json");
        body["routine"]["folder_id"].clone()
    })
    .expect("the runtime runs");

    assert_eq!(folder_id, 7);
}

/// § 36: a credential the source refuses degrades the system rather than
/// failing it, and says which system said no.
#[test]
fn a_refused_credential_is_reported_rather_than_swallowed() {
    let message = support::corpus::block_on(async {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(401).set_body_string("InvalidApiKey"))
            .mount(&server)
            .await;

        let hevy =
            HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
        let refused = hevy
            .deliver(&session().expect("the fixture session builds"))
            .await
            .outcome;

        match refused {
            Ok(_) => None,
            Err(error) => Some(error.to_string()),
        }
    })
    .expect("the runtime runs");

    let message = message.expect("a refused credential is an error");
    assert!(message.contains("hevy"), "{message}");
    assert!(message.contains("API key"), "{message}");
}

/// **The reply that would not parse is kept, and the error carries it** (#124).
///
/// The exact failure of 2026-09-09: `POST /v1/routines` succeeded, answered in a
/// shape the adapter could not read, and left the operator serde's complaint
/// about line 1 column 11 with the body already dropped — so column 11 had to be
/// reasoned back into `{"routine":` rather than read. This is that run, and it
/// asserts the two things that were missing: the bytes come back over the port,
/// and the message shows them.
#[test]
fn a_success_that_cannot_be_read_still_hands_back_what_was_said() {
    let (kept, message) = support::corpus::block_on(async {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine_folders": [{ "id": 42, "title": "summer-2026-front-squat" }]
            })))
            .mount(&server)
            .await;

        // The shape that broke: an array where the adapter reads an object.
        Mock::given(method("POST"))
            .and(path("/v1/routines"))
            .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
                "routine": [{ "id": "b459cba5" }]
            })))
            .mount(&server)
            .await;

        let hevy =
            HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
        let attempt = hevy
            .deliver(&session().expect("the fixture session builds"))
            .await;

        let kept = attempt
            .reply
            .map(|reply| (reply.status().to_string(), reply.text().into_owned()));

        (kept, format!("{:?}", attempt.outcome))
    })
    .expect("the runtime runs");

    let (status, body) = kept.expect("a reply that could not be read is still a reply");
    assert_eq!(status, "201 Created");
    assert!(
        body.contains(r#""routine":[{"id":"b459cba5"}]"#),
        "the bytes are what arrived, not a summary of them: {body}"
    );
    assert!(
        message.contains("Unidentifiable"),
        "and the delivery still failed: {message}"
    );
}

/// **A refusal is a reply too**, and the case that recorded least.
///
/// The status decided whether the body was worth reading, so a rejected routine
/// left a trimmed excerpt inside an error string and nothing else. Now the bytes
/// come back whole, before anything looks at the status.
#[test]
fn a_refusal_hands_back_what_the_destination_said() {
    let kept = support::corpus::block_on(async {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine_folders": [{ "id": 42, "title": "summer-2026-front-squat" }]
            })))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/v1/routines"))
            .respond_with(
                ResponseTemplate::new(400)
                    .set_body_string(r#"{"error":"exercise_template_id not found"}"#),
            )
            .mount(&server)
            .await;

        let hevy =
            HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
        let attempt = hevy
            .deliver(&session().expect("the fixture session builds"))
            .await;

        attempt.reply.map(|reply| {
            (
                reply.status().to_string(),
                reply.status().succeeded(),
                reply.text().into_owned(),
            )
        })
    })
    .expect("the runtime runs");

    let (status, succeeded, body) = kept.expect("a refusal is an answer");
    assert_eq!(status, "400 Bad Request");
    assert!(!succeeded, "the status says the act did not work out");
    assert!(body.contains("exercise_template_id not found"), "{body}");
}

/// **A replacement's reply is kept even though nothing reads it.**
///
/// `replace` asks the body for nothing — the reference comes from the path it
/// was sent to — and that is deliberate (#119). Not reading a reply is not a
/// reason to discard it: what Hevy echoed about the routine it just rewrote is
/// the same evidence a create's echo is.
#[test]
fn a_replacement_keeps_a_reply_it_does_not_read() {
    let kept = support::corpus::block_on(async {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine_folders": [{ "id": 42, "title": "summer-2026-front-squat" }]
            })))
            .mount(&server)
            .await;

        Mock::given(method("PUT"))
            .and(path("/v1/routines/b459cba5"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine": { "id": "a-shape-this-adapter-has-never-seen" }
            })))
            .mount(&server)
            .await;

        let hevy =
            HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
        let occupying =
            DeliveryReference::try_from("b459cba5".to_owned()).expect("the reference is valid");
        let attempt = hevy
            .replace(&session().expect("the fixture session builds"), &occupying)
            .await;

        attempt
            .reply
            .map(|reply| reply.text().into_owned())
            .zip(attempt.outcome.ok().map(|delivered| delivered.reference))
    })
    .expect("the runtime runs");

    let (body, reference) = kept.expect("the replacement succeeded and answered");
    assert_eq!(
        reference.as_str(),
        "b459cba5",
        "the path wins, not the body"
    );
    assert!(
        body.contains("a-shape-this-adapter-has-never-seen"),
        "{body}"
    );
}

/// A primary's ramp, rested the way generation rests one: nothing between the
/// warm-ups, the bottom of the range into the working set, and the whole range
/// between working sets.
fn ramped_primary() -> Result<Deliverable, Box<dyn std::error::Error>> {
    let range = Target::between(Duration::from_seconds(120), Duration::from_seconds(180))
        .ok_or("two to three minutes spans")?;
    let into_the_single = Target::Exactly(Duration::from_seconds(120));

    let rested = |mut set: PrescribedSet<RepCount>, rest: Option<Target<Duration>>| {
        set.rest = rest.map(PrescribedRest::After);
        set
    };

    let squat = PrescribedExercise::ForReps {
        exercise: RepsExercise::FrontSquatBarbell,
        sets: NonEmpty::new(vec![
            rested(
                PrescribedSet::warmup(
                    Load::Absolute(Kg::from_grams(30_000)),
                    Target::Exactly(RepCount::new(4)?),
                ),
                None,
            ),
            rested(
                PrescribedSet::warmup(
                    Load::Absolute(Kg::from_grams(70_000)),
                    Target::Exactly(RepCount::new(1)?),
                ),
                Some(into_the_single),
            ),
            rested(
                PrescribedSet::fixed(
                    Load::Absolute(Kg::from_grams(77_500)),
                    Target::Exactly(RepCount::new(3)?),
                ),
                Some(range),
            ),
        ])?,
        assisted: None,
    };

    let mut session = session()?;
    session.workout = PrescribedWorkout::new(
        WorkoutShape::new(NonEmpty::new(vec![PrescribedItem::Exercise {
            slot: SlotId::KneeDominant,
            exercise: squat,
        }])?),
        session.workout.issued_for(),
        session.workout.session_role(),
        session.workout.week(),
        session.workout.derived_from(),
        session.workout.mesocycle(),
        session.workout.issued_at(),
    );
    Ok(session)
}

/// **The longest rest the exercise instructs, not the first one found.**
///
/// The source holds one rest per exercise where we prescribe one per set, so
/// something has to be chosen. Taking the first put the *warm-up's* number on
/// the front squat — 2:00 where the working sets ask for up to 3:00 — and it
/// looked entirely plausible in the app. Caught by reading a preview rather than
/// by a test, which is what this closes.
#[test]
fn an_exercise_carries_the_longest_rest_it_instructs() {
    let rendered = support::corpus::block_on(async {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine_folders": [{ "id": 42, "title": "summer-2026-front-squat" }]
            })))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/v1/routines"))
            .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
                "routine": { "id": "rested" }
            })))
            .mount(&server)
            .await;

        let hevy =
            HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
        hevy.deliver(&ramped_primary().expect("the ramp fixture builds"))
            .await
            .outcome
            .expect("the session is delivered");

        let requests = server
            .received_requests()
            .await
            .expect("the mock recorded its requests");
        let posted = requests
            .iter()
            .find(|request| request.url.path() == "/v1/routines")
            .expect("a routine was posted");
        serde_json::from_slice::<Value>(&posted.body).expect("the request body is json")
    })
    .expect("the runtime runs");

    let squat = &rendered["routine"]["exercises"][0];
    assert_eq!(
        squat["rest_seconds"], 180,
        "the working sets' longest, not the warm-up's 120"
    );
    assert!(
        squat["notes"]
            .as_str()
            .is_some_and(|notes| notes.contains("120s-180s")),
        "and the range the source cannot hold survives in the notes: {}",
        squat["notes"]
    );
}

/// *DL 1x Int*'s week 2, trimmed to one set of each line: `2×1 @ 160` and
/// `3×3 @ 152.5` rested, then `6×3 @ 115` on the minute (#974).
fn emom_primary() -> Result<Deliverable, Box<dyn std::error::Error>> {
    let across = Some(PrescribedRest::After(
        Target::between(Duration::from_seconds(180), Duration::from_seconds(300))
            .ok_or("three to five minutes spans")?,
    ));
    let set = |grams: u64, reps: u32, rest| -> Result<_, Box<dyn std::error::Error>> {
        let mut set = PrescribedSet::fixed(
            Load::Absolute(Kg::from_grams(grams)),
            Target::Exactly(RepCount::new(reps)?),
        );
        set.rest = rest;
        Ok(set)
    };
    let deadlift = PrescribedExercise::ForReps {
        exercise: RepsExercise::DeadliftBarbell,
        sets: NonEmpty::new(vec![
            set(160_000, 1, across)?,
            set(152_500, 3, across)?,
            set(115_000, 3, Some(PrescribedRest::Emom))?,
            set(115_000, 3, Some(PrescribedRest::Emom))?,
        ])?,
        assisted: None,
    };

    let mut session = session()?;
    session.workout = PrescribedWorkout::new(
        WorkoutShape::new(NonEmpty::new(vec![PrescribedItem::Exercise {
            slot: SlotId::HipDominant,
            exercise: deadlift,
        }])?),
        session.workout.issued_for(),
        session.workout.session_role(),
        session.workout.week(),
        session.workout.derived_from(),
        session.workout.mesocycle(),
        session.workout.issued_at(),
    );
    Ok(session)
}

/// **Sets on the minute are an entry of their own, with no rest timer**
/// (#974). Hevy holds one rest per exercise, so the rested lines' rest would
/// otherwise ring between sets that start on the minute.
#[test]
fn sets_on_the_minute_cross_as_their_own_entry_with_no_rest() {
    let rendered = support::corpus::block_on(async {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine_folders": [{ "id": 42, "title": "summer-2026-front-squat" }]
            })))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/v1/routines"))
            .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
                "routine": { "id": "emom" }
            })))
            .mount(&server)
            .await;

        let hevy =
            HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
        hevy.deliver(&emom_primary().expect("the fixture builds"))
            .await
            .outcome
            .expect("the session is delivered");

        let requests = server
            .received_requests()
            .await
            .expect("the mock recorded its requests");
        let posted = requests
            .iter()
            .find(|request| request.url.path() == "/v1/routines")
            .expect("a routine was posted");
        serde_json::from_slice::<Value>(&posted.body).expect("the request body is json")
    })
    .expect("the runtime runs");

    let exercises = &rendered["routine"]["exercises"];
    let rested = &exercises[0];
    let emom = &exercises[1];
    assert_eq!(rested["exercise_template_id"], emom["exercise_template_id"]);
    assert_eq!(rested["sets"].as_array().map(Vec::len), Some(2));
    assert_eq!(rested["rest_seconds"], 300);
    assert_eq!(emom["sets"].as_array().map(Vec::len), Some(2));
    assert_eq!(emom["sets"][0]["weight_kg"], 115);
    assert!(emom["rest_seconds"].is_null(), "{}", emom["rest_seconds"]);
    assert_eq!(emom["notes"], "EMOM");
    assert!(exercises[2].is_null(), "two entries and no more");
}

/// A rep-max day's primary, which is the one shape that mixes the two schemas:
/// the ramp and the top set state a count, the back-offs state a range.
///
/// The real `05 Heavy` of 2026-10-02, trimmed to the sets that matter — `8, 8`
/// of the ramp, the `1×8 @ 8RM` top set, and one of the three `5-6` back-offs.
fn rep_max_primary() -> Result<Deliverable, Box<dyn std::error::Error>> {
    let squat = PrescribedExercise::ForReps {
        exercise: RepsExercise::FrontSquatBarbell,
        sets: NonEmpty::new(vec![
            PrescribedSet::warmup(
                Load::Absolute(Kg::from_grams(30_000)),
                Target::Exactly(RepCount::new(8)?),
            ),
            PrescribedSet::warmup(
                Load::Absolute(Kg::from_grams(65_000)),
                Target::Exactly(RepCount::new(5)?),
            ),
            PrescribedSet::fixed(
                Load::Absolute(Kg::from_grams(72_500)),
                Target::Exactly(RepCount::new(8)?),
            ),
            PrescribedSet::fixed(
                Load::Absolute(Kg::from_grams(72_500)),
                Target::spanning(RepCount::new(5)?, RepCount::new(1)?),
            ),
        ])?,
        assisted: None,
    };

    let mut session = session()?;
    session.workout = PrescribedWorkout::new(
        WorkoutShape::new(NonEmpty::new(vec![PrescribedItem::Exercise {
            slot: SlotId::KneeDominant,
            exercise: squat,
        }])?),
        session.workout.issued_for(),
        session.workout.session_role(),
        session.workout.week(),
        session.workout.derived_from(),
        session.workout.mesocycle(),
        session.workout.issued_at(),
    );
    session.ordinal = SessionOrdinal::new(5)?;
    Ok(session)
}

/// **A count crosses as a count, and a range as a range** (#346), even where one
/// entry holds both.
///
/// Hevy's app holds the schema on the exercise rather than the set, so an entry
/// carrying one `rep_range` is read as ranged throughout and every fixed count
/// in it renders blank. #342 answered that by widening each count to a
/// degenerate range, and #346 took it back out, because the app has *two* views
/// and only one of them was measured:
///
/// | | routine view | workout view |
/// |---|---|---|
/// | column heading | rep range | reps |
/// | a fixed `8` | `-` | `8` |
/// | a degenerate range `8-8` | `8-8` | `8-8` |
///
/// So widening bought a number in the view the session is read in beforehand
/// and paid for it in the view it is trained from. The operator, 2026-10-02:
/// *"the missing value in the routine is annoying but missing the value in the
/// workout makes the workout hard"*.
///
/// **The dash in the routine view is therefore the chosen behaviour**, not a
/// defect, and #341's "every set shows a count in the app" is withdrawn. This
/// pins the choice so it is not made again from the routine view alone.
#[test]
fn a_mixed_entry_keeps_each_set_in_the_schema_it_was_prescribed() {
    let rendered = support::corpus::block_on(async {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/v1/routine_folders"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "routine_folders": [{ "id": 42, "title": "summer-2026-front-squat" }]
            })))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/v1/routines"))
            .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
                "routine": { "id": "mixed-schema" }
            })))
            .mount(&server)
            .await;

        let hevy =
            HevyRoutines::new(server.uri(), "key").expect("the destination is constructible");
        hevy.deliver(&rep_max_primary().expect("the rep-max fixture builds"))
            .await
            .outcome
            .expect("the session is delivered");

        let requests = server
            .received_requests()
            .await
            .expect("the mock recorded its requests");
        let posted = requests
            .iter()
            .find(|request| request.url.path() == "/v1/routines")
            .expect("a routine was posted");
        serde_json::from_slice::<Value>(&posted.body).expect("the request body is json")
    })
    .expect("the runtime runs");

    let exercises = rendered["routine"]["exercises"]
        .as_array()
        .expect("the routine carries exercises");
    assert_eq!(
        exercises.len(),
        1,
        "one entry, because the schema is not a reason to split one: {rendered}"
    );

    let sets = exercises[0]["sets"]
        .as_array()
        .expect("the squat carries sets");
    let schema: Vec<String> = sets
        .iter()
        .map(|set| {
            set.get("rep_range").map_or_else(
                || format!("reps {}", set["reps"]),
                |range| format!("{}-{}", range["start"], range["end"]),
            )
        })
        .collect();
    assert_eq!(
        schema,
        vec!["reps 8", "reps 5", "reps 8", "5-6"],
        "each set states what it was prescribed, and nothing is widened"
    );

    // The two are exclusive on the wire whichever way round they fall: a set
    // states a count or a range, never both and never neither.
    for set in sets {
        assert_ne!(
            set["reps"].is_null(),
            set.get("rep_range").is_none(),
            "exactly one of the two schemas is stated: {set}"
        );
    }
}
