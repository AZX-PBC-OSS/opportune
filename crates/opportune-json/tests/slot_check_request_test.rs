//! The confirmation wire contract: the stateless document a caller sends to
//! confirm one proposed booking.
//!
//! A confirmation carries only what the check reads. The fixture here therefore
//! has no search window, grid, candidate list, display zone, weights, offer limit,
//! explanation or cursor, and the suite proves both that it parses and evaluates
//! without them and that each one is refused rather than silently ignored when it
//! is present. Proposal rejections are rooted at `/proposal`, so a binding can
//! point its client at a field in the document that was actually sent.

use opportune::model::{SlotCheckGoal, SlotCheckRequest};
use opportune_json::{
    WireSlotCheckGoal, WireSlotCheckRequest, parse_proposal, parse_slot_check_request, to_json,
};
use serde_json::{Value, json};

/// A confirmation with only the fields the check reads, and a participant whose
/// calendar the caller already fetched.
fn confirmation() -> Value {
    json!({
        "now": "2027-03-09T15:00Z",
        "goal": {
            "parts": [{
                "duration": "30m",
                "requirement": { "all": [{ "person": "ana" }] },
            }],
            "zone": "UTC",
        },
        "proposal": {
            "events": [{
                "part": "main",
                "start": "2027-03-09T15:00Z",
                "assignment": [["ana"]],
            }],
        },
        "participants": [{ "id": "ana", "zone": "UTC", "calendar": [] }],
    })
}

/// A JSON value as the document text a caller sends.
fn text(value: &Value) -> String {
    serde_json::to_string(value).expect("a fixture is JSON")
}

#[test]
fn a_minimal_confirmation_round_trips_through_the_wire() {
    let parsed = parse_slot_check_request(&text(&confirmation())).expect("the confirmation parses");

    let wire = WireSlotCheckRequest::from(&parsed);
    let written = to_json(&wire).expect("a confirmation serialises");
    assert_eq!(
        parse_slot_check_request(&written).expect("the written confirmation parses"),
        parsed,
    );
    assert_eq!(
        SlotCheckRequest::try_from(wire).expect("the owned wire value converts"),
        parsed,
    );
    assert_eq!(
        SlotCheckGoal::try_from(&WireSlotCheckGoal::from(&parsed.goal)).expect("the goal converts"),
        parsed.goal,
    );

    // The document states only the confirmation fields. `exclude_event_keys` is
    // the one optional member, and an empty list is omitted rather than written.
    let value: Value = serde_json::from_str(&written).expect("the written confirmation is JSON");
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("a confirmation is an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "calendars",
            "goal",
            "now",
            "occurrences",
            "participants",
            "proposal",
            "rules",
        ],
    );
    let mut goal_keys: Vec<&str> = value["goal"]
        .as_object()
        .expect("a confirmation goal is an object")
        .keys()
        .map(String::as_str)
        .collect();
    goal_keys.sort_unstable();
    assert_eq!(goal_keys, ["parts", "zone"]);
}

#[test]
fn every_confirmation_collection_survives_both_conversion_directions() {
    let mut document = confirmation();
    document["rules"] = json!([{
        "id": "notice",
        "kind": "lead_time",
        "params": { "min": "1h" },
    }]);
    document["occurrences"] = json!([{
        "event_key": "existing",
        "span": ["2027-03-09T12:00Z", "2027-03-09T12:30Z"],
        "tags": ["interview"],
        "participants": ["ana"],
    }]);
    document["exclude_event_keys"] = json!(["existing"]);
    document["calendars"] = json!({
        "ops": {
            "zone": "UTC",
            "working_days": "mon-fri",
            "holidays": ["2027-05-31"],
        },
    });

    let parsed = parse_slot_check_request(&text(&document)).expect("the confirmation parses");
    assert_eq!(parsed.rules[0].id, "notice");
    assert_eq!(parsed.occurrences[0].event_key, "existing");
    assert_eq!(parsed.exclude_event_keys, ["existing"]);
    assert!(parsed.calendars.contains_key("ops"));

    let wire = WireSlotCheckRequest::from(&parsed);
    assert_eq!(
        SlotCheckRequest::try_from(&wire).expect("the borrowed wire value converts"),
        parsed,
    );
    assert_eq!(
        SlotCheckGoal::try_from(WireSlotCheckGoal::from(&parsed.goal))
            .expect("the owned goal wire value converts"),
        parsed.goal,
    );
    let written = to_json(&wire).expect("the confirmation serialises");
    assert_eq!(
        parse_slot_check_request(&written).expect("the written confirmation parses"),
        parsed,
    );
}

#[test]
fn defaulted_confirmation_collections_accept_explicit_null() {
    let mut document = confirmation();
    for field in [
        "participants",
        "rules",
        "occurrences",
        "exclude_event_keys",
        "calendars",
    ] {
        document[field] = Value::Null;
    }

    let parsed = parse_slot_check_request(&text(&document)).expect("null means the default");
    assert!(parsed.participants.is_empty());
    assert!(parsed.rules.is_empty());
    assert!(parsed.occurrences.is_empty());
    assert!(parsed.exclude_event_keys.is_empty());
    assert!(parsed.calendars.is_empty());
}

#[cfg(feature = "bundled-tzdb")]
#[test]
fn a_minimal_confirmation_evaluates_without_any_search_field() {
    use opportune::Engine;
    use opportune_json::check_slot;

    let engine = Engine::builder()
        .build()
        .expect("the bundled database builds");
    let checked = check_slot(&engine, &text(&confirmation())).expect("the booking fits the goal");
    let checked: Value = serde_json::from_str(&checked).expect("a SlotCheck document");
    assert_eq!(checked["valid"], json!(true), "{checked}");
    assert_eq!(checked["reasons"], json!([]), "{checked}");
}

/// An unknown key is reported at the object that carries it, and the message names
/// the key, so a binding can point its client at the field to remove.
#[test]
fn a_search_only_field_is_rejected_at_the_object_that_carries_it() {
    let cases: [(&str, &str, Value); 8] = [
        (
            "/goal",
            "search_window",
            json!(["2027-03-09T15:00Z", "2027-03-09T16:00Z"]),
        ),
        ("/goal", "grid", json!({ "step": "15m" })),
        ("/goal", "candidates", json!(["2027-03-09T15:00Z"])),
        ("/goal", "display_zone", json!("Europe/London")),
        ("", "weights", json!({ "ana": 2 })),
        ("", "limit", json!(5)),
        ("", "explain", json!({ "limit": 3 })),
        ("", "cursor", json!("opaque")),
    ];
    for (object, field, value) in cases {
        let mut document = confirmation();
        match object {
            "" => document[field] = value,
            "/goal" => document["goal"][field] = value,
            other => panic!("`{other}` names no object the fixture carries"),
        }
        let error = parse_slot_check_request(&text(&document)).unwrap_err();
        assert_eq!(error.code(), "unknown_field", "{object}/{field}: {error}");
        assert_eq!(
            error.path(),
            object,
            "{object}/{field}: the pointer names the object carrying the key",
        );
        assert!(
            error.message().contains(field),
            "{object}/{field}: the message names the key: {error}",
        );
    }
}

#[test]
fn an_embedded_proposal_error_points_inside_the_confirmation() {
    // A domain rejection while converting the embedded proposal.
    let mut document = confirmation();
    document["proposal"]["events"][0]["start"] = json!("2027-03-09T15:00:30Z");
    let error = parse_slot_check_request(&text(&document)).unwrap_err();
    assert_eq!(error.code(), "instant_not_aligned");
    assert_eq!(error.path(), "/proposal/events/0/start");

    // The same document parsed as a standalone proposal keeps the proposal's own
    // root, because that is where the field sits in what the caller sent.
    let standalone = parse_proposal(&text(&document["proposal"])).unwrap_err();
    assert_eq!(standalone.code(), "instant_not_aligned");
    assert_eq!(standalone.path(), "/events/0/start");

    // A shape rejection serde reports while reading the embedded proposal is
    // rooted there too, rather than at the confirmation's own members.
    let mut document = confirmation();
    document["proposal"]["events"][0]["start"] = json!(5);
    let error = parse_slot_check_request(&text(&document)).unwrap_err();
    assert_eq!(error.code(), "invalid_type");
    assert_eq!(error.path(), "/proposal/events/0/start");
}
