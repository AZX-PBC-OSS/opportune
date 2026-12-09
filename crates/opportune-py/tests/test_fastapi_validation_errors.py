"""FastAPI request validation errors: discriminated rules, integer bounds, selector dispatch,
RFC 6901 pointer escaping, and body/parameter pointers."""

import json
from typing import Any

import pytest
from fastapi.testclient import TestClient

from tests.fastapi_helpers import (
    BAD_CAP,
    LEAD_TIME_WITH_BAD_WORKING_DAYS,
    REQUEST,
    WINDOW_RULE,
    confirmation,
    create_app,
    findings,
    resolve_pointer,
)

CAP_LIMIT_PAST_U32: dict[str, Any] = {
    **BAD_CAP,
    "params": {**BAD_CAP["params"], "limit": 2**32},
}
"""A cap whose `u32` limit is one past the width the wire states."""

NESTED_SELECTOR_TYPOS: list[tuple[dict[str, Any], str]] = [
    ({"any": [{"idz": ["ana"]}]}, "/rules/0/who/any/0"),
    ({"all": [True, {"idz": ["ana"]}]}, "/rules/0/who/all/1"),
    ({"not": {"idz": ["ana"]}}, "/rules/0/who/not"),
    ({"any": [{"any": [{"idz": []}]}]}, "/rules/0/who/any/0/any/0"),
]
"""One typo per recursive form, and one two levels in: where each one sits."""

WINDOW_WITH_ZONE: dict[str, Any] = {
    "id": "business_hours",
    "kind": "window",
    "params": {"weekly": {"mon": ["09:00-17:00"]}, "zone": 5},
}
"""A window rule whose one bad field is the zone every window rule needs."""

BLACKOUT_OVERLONG_SPAN: dict[str, Any] = {
    "id": "lunch",
    "kind": "blackout",
    "params": {"zone": "UTC", "spans": [["2027-03-09T12:00", "2027-03-09T13:00", "x"]]},
}
"""A blackout whose span is an array of three local date-times rather than two."""

CLEARANCE_WITH_BAD_GAP: dict[str, Any] = {
    "id": "buffers",
    "kind": "clearance",
    "params": {"before": "10m", "after": "10m", "min_gap": 5},
}
"""A clearance rule whose one bad field is the gap it requires."""

LEAD_TIME_WITH_BAD_DAYS: dict[str, Any] = {
    "id": "horizon",
    "kind": "lead_time",
    "params": {"min": "1h", "max": {"days": "x"}},
    "who": True,
}
"""A lead-time rule whose calendar-day maximum is not a number."""

STATUS_POLICY_WITH_UNKNOWN_STATUS: dict[str, Any] = {
    "id": "provisional",
    "kind": "status_policy",
    "params": {"entries": [{"effect": "block", "status": "oof"}]},
}
"""A status-policy entry naming a status the closed set does not carry."""

REST_WITH_BAD_BOUNDARY: dict[str, Any] = {
    "id": "rest",
    "kind": "rest",
    "params": {"late_after": "18:00", "not_before": 5},
}
"""A rest rule whose one bad field is the wall clock it resumes at."""

WINDOW_WITH_NUMERIC_HOUR: dict[str, Any] = {
    "id": "business_hours",
    "kind": "window",
    "params": {"weekly": {"mon": [5]}, "zone": "UTC"},
}
"""A window rule whose Monday states an hour as a number, inside the day map."""

BLACKOUT_WITH_NUMERIC_END: dict[str, Any] = {
    "id": "lunch",
    "kind": "blackout",
    "params": {"zone": "UTC", "spans": [["2027-03-09T12:00", 5]]},
}
"""A blackout whose span ends at a number, the second element of the tuple."""

TERM_WITH_NUMERIC_PERSON: dict[str, Any] = {
    "goal": {
        "parts": [{"duration": "30m", "requirement": {"all": [{"person": 5}]}}],
        "search_window": ["2027-03-09T15:00Z", "2027-03-09T18:00Z"],
        "zone": "UTC",
    }
}
"""A request whose one bad field is the participant a requirement term names."""

NOT_WITH_BAD_IDS: dict[str, Any] = {"who": {"not": {"not": {"ids": "ana"}}}}
"""A window rule whose negated, negated form names its ids as a string."""

ALL_WITH_BAD_IDS: dict[str, Any] = {"who": {"all": [{"tag": "x"}, {"ids": 5}]}}
"""A window rule whose second `all` clause names its ids as a number."""

TAG_WITH_NUMERIC_TAG: dict[str, Any] = {"who": {"tag": 5}}
"""A selector naming the tag form, whose own field is spelled the union's tag."""

STRAY_KEY_IN_RULE: dict[str, Any] = {**WINDOW_RULE, "bogus": 1}
"""A window rule carrying a key no rule reads, the shape a mistyped field name takes."""

STRAY_KEY_IN_WINDOW_PARAMS: dict[str, Any] = {
    **WINDOW_RULE,
    "params": {**WINDOW_RULE["params"], "bogus": 1},
}
"""A window rule whose stray key sits one level below the rule's `kind` tag."""

ZONE_PERIOD_WITH_NUMERIC_FROM: dict[str, Any] = {
    "participants": [
        {
            "id": "ana",
            "zone": "UTC",
            "calendar": [],
            "zone_periods": [{"from": 5, "until": "2027-03-09T17:00Z", "zone": "America/New_York"}],
        }
    ]
}
"""A participant whose zone period states its start, an aliased key, as a number."""

POINTERS: list[tuple[dict[str, Any], str, Any]] = [
    ({"rules": [WINDOW_WITH_ZONE]}, "/rules/0/params/zone", 5),
    (
        {"rules": [BLACKOUT_OVERLONG_SPAN]},
        "/rules/0/params/spans/0",
        [
            "2027-03-09T12:00",
            "2027-03-09T13:00",
            "x",
        ],
    ),
    ({"rules": [CLEARANCE_WITH_BAD_GAP]}, "/rules/0/params/min_gap", 5),
    ({"rules": [BAD_CAP]}, "/rules/0/params/limit", -1),
    ({"rules": [LEAD_TIME_WITH_BAD_DAYS]}, "/rules/0/params/max/days", "x"),
    ({"rules": [LEAD_TIME_WITH_BAD_WORKING_DAYS]}, "/rules/0/params/max/working_days", -2),
    ({"rules": [REST_WITH_BAD_BOUNDARY]}, "/rules/0/params/not_before", 5),
    ({"rules": [WINDOW_WITH_NUMERIC_HOUR]}, "/rules/0/params/weekly/mon/0", 5),
    ({"rules": [BLACKOUT_WITH_NUMERIC_END]}, "/rules/0/params/spans/0/1", 5),
    ({"rules": [STATUS_POLICY_WITH_UNKNOWN_STATUS]}, "/rules/0/params/entries/0/status", "oof"),
    (TERM_WITH_NUMERIC_PERSON, "/goal/parts/0/requirement/all/0/person", 5),
    ({"rules": [{**WINDOW_RULE, **NOT_WITH_BAD_IDS}]}, "/rules/0/who/not/not/ids", "ana"),
    ({"rules": [{**WINDOW_RULE, **ALL_WITH_BAD_IDS}]}, "/rules/0/who/all/1/ids", 5),
    ({"rules": [{**WINDOW_RULE, **TAG_WITH_NUMERIC_TAG}]}, "/rules/0/who/tag", 5),
    ({"rules": [STRAY_KEY_IN_RULE]}, "/rules/0/bogus", 1),
    ({"rules": [STRAY_KEY_IN_WINDOW_PARAMS]}, "/rules/0/params/bogus", 1),
    (ZONE_PERIOD_WITH_NUMERIC_FROM, "/participants/0/zone_periods/0/from", 5),
]
"""One document per rule kind, term and lead-time form, per aliased key, and per stray key.

A stray key is the one finding whose segment is by definition absent from the
models: only the `kind` tag above it is the validator's, so the pointer has to drop
that tag and name the key the client wrote (it is the key's presence that the
`extra_forbidden` finding reports).
"""


def test_a_validation_error_from_with_updates_is_served_as_the_same_envelope() -> None:
    """A package boundary that raises Pydantic's failure is the same client, same body.

    ``with_updates`` revalidates the document it merges into, so a route applying a
    client's field change to a stored rule meets :class:`pydantic.ValidationError`
    rather than the engine's rejection. Registering
    :func:`~opportune.error_envelope_from_validation_error` for it serves the one
    envelope, with the finding pointing at the key the client wrote.
    """
    app = create_app()
    with TestClient(app) as client:
        answer = client.post("/rules/clone", json={"id": 5})

    assert answer.status_code == 422, answer.text
    body = answer.json()
    assert set(body) == {"code", "message", "path", "errors"}
    assert body["code"] == "invalid_request"
    assert [(finding["code"], finding["path"]) for finding in body["errors"]] == [
        ("string_type", "/id")
    ]


def test_a_bad_field_inside_a_discriminated_rule_is_one_error_at_that_field() -> None:
    """The union explosion is what the schema's discriminator exists to stop."""
    app = create_app()
    with TestClient(app) as client:
        answer = client.post("/availability", json={**REQUEST, "rules": [BAD_CAP]})

    assert answer.status_code == 422, answer.text
    items = findings(answer)
    assert len(items) == 1, f"one bad field is one finding, not one per union member: {items}"
    # The rule's `kind` tag is the validator's bookkeeping, so the pointer names the
    # field the client wrote and nothing between it and the rule.
    assert items[0]["path"] == "/rules/0/params/limit"
    assert items[0]["code"] == "greater_than_equal"


def test_a_wire_integer_past_its_width_is_a_finding_at_the_field_the_client_wrote() -> None:
    """An oversized `u32` is bounded by the model, so the client learns which key to change.

    `CapParams.limit` is a `u32` whose schema states only the minimum, so before the
    generated model carried the width's upper bound an oversized limit validated here
    and was refused by serde: the answer was a 422 whose envelope held no finding at
    all, whose path named the whole rule, and whose message was the engine's reader
    talking about `u32` and a column. The bound turns it into the same finding a
    negative limit already produces, at the key the client wrote.
    """
    app = create_app()
    document = {**REQUEST, "rules": [CAP_LIMIT_PAST_U32]}
    with TestClient(app) as client:
        answer = client.post("/availability", json=document)

    assert answer.status_code == 422, answer.text
    body = answer.json()
    assert body["code"] == "invalid_request", body
    assert [(finding["code"], finding["path"]) for finding in findings(answer)] == [
        ("less_than_equal", "/rules/0/params/limit")
    ], body
    assert resolve_pointer(document, "/rules/0/params/limit") == 2**32


@pytest.mark.parametrize(
    ("weight", "expected_code"),
    [
        (2**31, "less_than_equal"),
        (-(2**31) - 1, "greater_than_equal"),
    ],
    ids=["past-i32-max", "past-i32-min"],
)
def test_a_request_weight_outside_i32_is_a_finding_at_its_participant_pointer(
    weight: int,
    expected_code: str,
) -> None:
    """An out-of-range `Request.weights` entry fails at FastAPI/Pydantic with `/weights/{id}`."""
    app = create_app()
    document = {**REQUEST, "weights": {"ana": weight}}
    with TestClient(app) as client:
        answer = client.post("/availability", json=document)

    assert answer.status_code == 422, answer.text
    body = answer.json()
    assert body["code"] == "invalid_request", body
    assert [(finding["code"], finding["path"]) for finding in findings(answer)] == [
        (expected_code, "/weights/ana")
    ], body
    assert resolve_pointer(document, "/weights/ana") == weight


@pytest.mark.parametrize(
    "weight",
    [2**31 - 1, -(2**31)],
    ids=["i32-max", "i32-min"],
)
def test_a_request_weight_at_either_i32_boundary_reaches_the_engine(weight: int) -> None:
    """`i32::MAX` and `i32::MIN` weights validate cleanly and are answered by the engine."""
    app = create_app()
    with TestClient(app) as client:
        answer = client.post("/availability", json={**REQUEST, "weights": {"ana": weight}})

    assert answer.status_code == 200, answer.text
    assert answer.json()["offers"]


@pytest.mark.parametrize(
    ("who", "code", "needle"),
    [
        ({"idz": ["ana"]}, "selector_form_unknown", "`idz`"),
        (["ana"], "selector_not_a_form", "`list`"),
        ({"ids": ["ana"], "tag": "x"}, "selector_forms", "names 2 keys"),
    ],
    ids=["misspelled-key", "not-a-mapping", "two-forms"],
)
def test_a_malformed_selector_is_one_error_naming_the_forms(
    who: object, code: str, needle: str
) -> None:
    """A selector is `true` or a mapping naming its form, so neither mistake is a wall.

    Without the dispatch the union reports every arm's rejection — and a recursive
    arm's rejections of the arms inside it — for both the misspelled key and the
    list, and none of them says what a selector may be.
    """
    app = create_app()
    with TestClient(app) as client:
        answer = client.post(
            "/availability",
            json={**REQUEST, "rules": [{**WINDOW_RULE, "who": who}]},
        )

    assert answer.status_code == 422, answer.text
    items = findings(answer)
    assert len(items) == 1, items
    assert items[0]["path"] == "/rules/0/who"
    assert items[0]["code"] == code
    assert needle in items[0]["message"], items[0]["message"]
    assert "tag" in items[0]["message"], "the message names the forms a caller may write"


@pytest.mark.parametrize(
    ("key", "pointer"),
    [("a/b", "/a~1b"), ("a~b", "/a~0b"), ("a/b~c", "/a~1b~0c")],
    ids=["slash", "tilde", "both"],
)
def test_a_finding_pointer_escapes_the_key_the_client_wrote(key: str, pointer: str) -> None:
    """RFC 6901 escaping is how a client finds the field a finding names.

    An unexpected key is the one segment of a finding's location the caller chooses,
    so a pointer built by joining the segments unescaped names a different field
    than the one that has to change. `~` encodes to `~0` and `/` to `~1`, in that
    order, or a key holding both decodes to the wrong place.
    """
    app = create_app()
    with TestClient(app) as client:
        answer = client.post("/availability", json={**REQUEST, key: 1})

    assert answer.status_code == 422, answer.text
    assert [finding["path"] for finding in findings(answer)] == [pointer]


@pytest.mark.parametrize(
    ("nested", "pointer"),
    NESTED_SELECTOR_TYPOS,
    ids=["any", "all", "not", "any-of-any"],
)
def test_a_selector_typo_nested_in_a_recursive_form_is_one_finding_too(
    nested: dict[str, Any], pointer: str
) -> None:
    """`any`/`all`/`not` hold selectors, so a typo one level in is the same mistake.

    The dispatch reads the inner mapping and raises the one finding that names the
    forms, but every outer arm still reports itself, so the client is told the
    document was rejected in 12 places and no finding says which key a selector may
    have — the union wall this dispatch exists to remove, one level in. The same
    holds for a known key with a bad value (`{"ids": "nope"}`), the spelling a
    caller writes after reading the message the dispatch prints.

    What is pinned is the contract the top-level case already meets: one finding,
    whose pointer names the mapping the caller wrote — through every `any`/`not`
    level and list index between — and whose message names the key and the forms. A
    pointer that stopped at `/rules/0/who`, or that carried one of the validator's
    tags on the way down, would pass a prefix check; the exact path is asserted for
    that reason, including a selector nested two levels in.
    """
    document = {**REQUEST, "rules": [{**WINDOW_RULE, "who": nested}]}
    app = create_app()
    with TestClient(app) as client:
        answer = client.post("/availability", json=document)

    assert answer.status_code == 422, answer.text
    items = findings(answer)
    assert len(items) == 1, items
    assert [finding["path"] for finding in items] == [pointer], items
    landed = resolve_pointer(document, pointer)
    assert isinstance(landed, dict) and "idz" in landed, landed
    assert "`idz`" in items[0]["message"], items[0]["message"]
    assert "tag" in items[0]["message"], "the message names the forms a caller may write"


def test_a_selector_form_that_refuses_its_value_reports_that_form_at_its_field() -> None:
    """The key selects its arm, so the arm's own finding is the only one reported.

    ``ids`` names the ids form, so the list it is given is that form's own failure at
    the field it is about, not a report from each arm the union could have tried. The
    pointer drops the tag the union reports for the form the caller named — it is the
    validator's bookkeeping, not a key — and names the field itself.
    """
    app = create_app()
    with TestClient(app) as client:
        answer = client.post(
            "/availability", json={**REQUEST, "rules": [{**WINDOW_RULE, "who": {"ids": "ana"}}]}
        )

    assert answer.status_code == 422, answer.text
    items = findings(answer)
    assert len(items) == 1, items
    assert items[0]["path"] == "/rules/0/who/ids"
    assert items[0]["code"] == "list_type"


def test_both_handlers_serve_the_one_envelope_shape() -> None:
    """A client reads one 422 contract whichever layer rejected its request."""
    app = create_app()
    broken = json.loads(json.dumps(REQUEST))
    broken["participants"][0]["zone"] = "Mars/Olympus_Mons"
    with TestClient(app) as client:
        from_engine = client.post("/availability", json=broken)
        from_model = client.post("/availability", json={**REQUEST, "rules": [BAD_CAP]})

    assert from_engine.status_code == from_model.status_code == 422
    engine_body = from_engine.json()
    model_body = from_model.json()
    assert set(engine_body) == set(model_body) == {"code", "message", "path", "errors"}
    assert engine_body["code"] == model_body["code"] == "invalid_request"
    assert engine_body["path"] is model_body["path"] is None, (
        "the pointers live on the findings, not on the failure"
    )
    assert [(finding["code"], finding["path"]) for finding in engine_body["errors"]] == [
        ("zone_unknown", "/participants/0/zone")
    ]
    # One resolver finds either layer's finding in the document the client sent: the
    # engine's pointer is a path into the body, and so is the model's.
    assert resolve_pointer(broken, engine_body["errors"][0]["path"]) == "Mars/Olympus_Mons"
    assert resolve_pointer({**REQUEST, "rules": [BAD_CAP]}, model_body["errors"][0]["path"]) == -1


def test_a_confirmation_body_carrying_a_search_field_is_a_422_at_that_field() -> None:
    """The confirmation route reads one closed document, so a search field is unknown.

    A caller that forwards the search request instead of projecting it sends the
    search window the confirmation goal has no field for. The route's model reports
    it at the goal object that carries it, and the pointer resolves in the body the
    client sent, rather than the field being dropped and the booking judged against
    a document nobody wrote.
    """
    proposal = {"events": [{"part": "main", "start": "2027-03-09T15:00Z", "assignment": [["ana"]]}]}
    body = confirmation(REQUEST, proposal)
    body["goal"]["search_window"] = ["2027-03-09T15:00Z", "2027-03-09T18:00Z"]

    app = create_app()
    with TestClient(app) as client:
        answer = client.post("/check-slot", json=body)

    assert answer.status_code == 422, answer.text
    items = findings(answer)
    assert [(finding["code"], finding["path"]) for finding in items] == [
        ("extra_forbidden", "/goal/search_window")
    ], items
    assert resolve_pointer(body, "/goal/search_window") == [
        "2027-03-09T15:00Z",
        "2027-03-09T18:00Z",
    ]


@pytest.mark.parametrize(("override", "pointer", "value"), POINTERS)
def test_a_body_finding_points_at_the_field_the_client_wrote(
    override: dict[str, Any], pointer: str, value: Any
) -> None:
    """A finding's pointer resolves in the document the client sent, and only there.

    A frontend resolver walks one RFC 6901 pointer whether the engine or the request
    model rejected the request, so a pointer carrying the validator's own segments —
    the ``body`` parameter, the arm a union picked, the tag a rule's ``kind`` names —
    names a place in no document a client can show. What each case pins is the whole
    path from the request's own key down to the field at fault — through a rule's
    parameters, into a window's day map and a span's second element, around a nested
    selector, and onto the aliased keys a document writes (``not``, ``from``); the
    value is the one the client wrote there, so the pointer is proven to land on it
    rather than merely to start with the right prefix.
    """
    document = {**REQUEST, **override}
    app = create_app()
    with TestClient(app) as client:
        answer = client.post("/availability", json=document)

    assert answer.status_code == 422, answer.text
    items = findings(answer)
    assert [finding["path"] for finding in items] == [pointer], items
    assert resolve_pointer(document, pointer) == value


def test_a_body_that_is_not_json_names_no_field_at_all() -> None:
    """A syntax error is about the text, not a field, so the finding carries no path.

    Starlette hands the request model bytes it could not parse, and Pydantic reports
    the character offset it stopped at — a place in the text, not an RFC 6901 pointer
    into a body. Serving it as a pointer would send a frontend resolver looking for a
    field named after the offset, and the engine spells the same failure with no path,
    so this one does too.
    """
    app = create_app()
    with TestClient(app) as client:
        answer = client.post(
            "/availability", content=b'{"now": ', headers={"content-type": "application/json"}
        )

    assert answer.status_code == 422, answer.text
    items = findings(answer)
    assert [(finding["code"], finding["path"]) for finding in items] == [("json_invalid", None)]


def test_a_body_that_is_not_an_object_points_at_the_document_as_a_whole() -> None:
    """``""`` is RFC 6901's pointer to the document itself.

    A client that sends an array where the request is expected leaves no field to
    name, so the finding is about the body itself: the one pointer that resolves to
    the document rather than one built from a parameter name the client never wrote.
    The engine's own envelope spells the same reading as a null ``path``, so a
    resolver treats ``""`` as the document and a null ``path`` as no field at all.
    """
    app = create_app()
    with TestClient(app) as client:
        answer = client.post("/availability", json=[1, 2])

    assert answer.status_code == 422, answer.text
    assert [finding["path"] for finding in findings(answer)] == [""]


def test_a_parameter_outside_the_body_keeps_the_segment_naming_where_it_arrived() -> None:
    """A query or path parameter is not a body field, so its pointer has to say so."""
    app = create_app()
    with TestClient(app) as client:
        answer = client.get("/window/soon", params={"limit": "ten"})

    assert answer.status_code == 422, answer.text
    assert sorted(finding["path"] for finding in findings(answer)) == [
        "/path/days",
        "/query/limit",
    ]
