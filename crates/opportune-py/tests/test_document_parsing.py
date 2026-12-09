"""The wire schema version and reading a rule, a working calendar and a goal as the
canonical documents the wire layer writes.

A caller validating a current-version document (such as an API request body or
newly authored configuration) gets the engine's own validation and canonical
spelling instead of a second validator written in Python. The parsers take the
generated model or a mapping, hand the document to the Rust wire layer, and read
the canonical answer back into the generated model, so the defaults, the
normalization, the error codes and the RFC 6901 pointers are the ones every other
entry point answers with. The first case pins the version those documents carry
against the constant the package states.

A value held as JSON text is refused rather than sniffed: persisted documents
stored with a recorded schema version go through :func:`opportune.upgrade_rule`
and its siblings.
"""

import json
from typing import Any

import pytest
from pydantic import BaseModel

from opportune import (
    SCHEMA_VERSION,
    OpportuneError,
    Participant,
    ParticipantTravel,
    Request,
    Requirement,
    find_availability,
    http_status_for_error,
    parse_calendar,
    parse_goal,
    parse_rule,
    person,
    presets,
    single_goal,
)

STORED_RULE: dict[str, Any] = {"id": "r_min", "kind": "lead_time", "params": {"min": "4h"}}
"""A rule as a caller would have persisted it, with the defaults left to the wire."""

STORED_CALENDAR: dict[str, Any] = {"zone": "Europe/London", "working_days": "mon-fri"}
"""A working calendar in the day-range spelling the wire normalizes to a day list."""

STORED_GOAL: dict[str, Any] = {
    "parts": [{"duration": "45m", "requirement": {"all": [{"person": "ana"}]}}],
    "search_window": ["2027-03-09T15:00Z", "2027-03-10T15:00Z"],
    "zone": "UTC",
}
"""A goal with its part id, travel and display zone left to the wire defaults."""


def _document(model: BaseModel) -> dict[str, Any]:
    """`model` as the canonical document a caller reads back."""
    document: dict[str, Any] = json.loads(model.model_dump_json(by_alias=True, exclude_none=True))
    return document


def test_the_schema_version_the_package_states_is_the_one_an_answer_reports() -> None:
    request = Request(
        now="2027-06-14T07:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T08:00Z", "2027-06-14T09:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
    )

    assert find_availability(request).meta.schema_ == SCHEMA_VERSION


def test_a_mapping_is_read_as_the_canonical_document() -> None:
    assert _document(parse_rule(STORED_RULE)) == {
        "kind": "lead_time",
        "id": "r_min",
        "who": {"role": "host"},
        "when": True,
        "params": {"min": "4h"},
    }
    assert _document(parse_calendar(STORED_CALENDAR)) == {
        "zone": "Europe/London",
        "working_days": "mon,tue,wed,thu,fri",
        "holidays": [],
    }
    assert _document(parse_goal(STORED_GOAL)) == {
        "parts": [
            {
                "id": "main",
                "tags": [],
                "duration": "45m",
                "requirement": {"all": [{"person": "ana"}]},
                "travel": {"before": "0h", "after": "0h", "by_participant": {}},
            }
        ],
        "search_window": ["2027-03-09T15:00Z", "2027-03-10T15:00Z"],
        "zone": "UTC",
        "display_zone": "UTC",
    }


def test_a_parsed_model_is_a_fixed_point_and_shares_nothing_with_its_argument() -> None:
    stored: dict[str, Any] = {"id": "r_min", "kind": "lead_time", "params": {"min": "4h"}}
    rule = parse_rule(stored)

    stored["params"]["min"] = "9h"
    assert _document(rule)["params"] == {"min": "4h"}, "the answer shares nothing with the argument"
    assert parse_rule(rule) == rule, "the canonical form is a fixed point"


def test_calendar_and_goal_models_are_fixed_points() -> None:
    calendar = parse_calendar(STORED_CALENDAR)
    goal = parse_goal(STORED_GOAL)

    assert parse_calendar(calendar) == calendar
    assert parse_goal(goal) == goal


@pytest.mark.parametrize(
    "stored",
    [
        {
            "id": "r_window",
            "kind": "window",
            "params": {"zone": "event", "weekly": {"mon-fri": ["09:00-17:00"]}},
        },
        {
            "id": "r_blackout",
            "kind": "blackout",
            "params": {
                "zone": "event",
                "spans": [["2027-01-01T00:00", "2027-01-02T00:00"]],
            },
        },
        {
            "id": "r_clearance",
            "kind": "clearance",
            "params": {"before": "10m", "after": "10m", "min_gap": "5m"},
        },
        STORED_RULE,
        {
            "id": "r_status",
            "kind": "status_policy",
            "params": {"entries": [{"status": "busy", "effect": "ignore"}]},
        },
        {
            "id": "r_rest",
            "kind": "rest",
            "params": {"late_after": "18:00", "not_before": "10:00"},
        },
        {
            "id": "r_cap",
            "kind": "cap",
            "params": {
                "count": {"tag": "interview"},
                "measure": "count",
                "limit": 2,
                "period": "day",
                "per": "each",
                "zone": "UTC",
            },
        },
    ],
    ids=["window", "blackout", "clearance", "lead-time", "status-policy", "rest", "cap"],
)
def test_every_rule_kind_reads_back_into_its_generated_model(stored: dict[str, Any]) -> None:
    parsed = parse_rule(stored)

    assert parsed.kind == stored["kind"]
    assert parse_rule(parsed) == parsed


def test_a_malformed_document_keeps_the_wire_layers_code_and_pointer() -> None:
    with pytest.raises(OpportuneError) as raised:
        parse_rule({"id": "r_min", "kind": "lead_time", "params": {"min": "1d"}})
    assert (raised.value.code, raised.value.path) == ("duration_contains_days", "/params/min")
    assert http_status_for_error(raised.value) == 422

    with pytest.raises(OpportuneError) as raised:
        parse_calendar({"zone": "UTC", "holidays": ["2027-01-01", "2027-02-29"]})
    assert (raised.value.code, raised.value.path) == ("date_invalid", "/holidays/1")
    assert http_status_for_error(raised.value) == 422

    with pytest.raises(OpportuneError) as raised:
        parse_goal(
            {
                "parts": [{"duration": "45m", "requirement": {"all": [{"person": "ana"}]}}],
                "candidates": ["2027-03-09T15:00:30Z"],
                "search_window": ["2027-03-09T15:00Z", "2027-03-10T15:00Z"],
                "zone": "UTC",
            }
        )
    assert (raised.value.code, raised.value.path) == ("instant_not_aligned", "/candidates/0")
    assert http_status_for_error(raised.value) == 422


def test_a_rule_serde_shape_error_points_to_the_enclosing_object() -> None:
    with pytest.raises(OpportuneError) as raised:
        parse_rule({"id": "r", "kind": "lead_time", "params": {"min": 42}})
    assert raised.value.code == "invalid_type"
    assert raised.value.path is None
    assert http_status_for_error(raised.value) == 422


@pytest.mark.parametrize(
    "bad_input",
    [json.dumps(STORED_RULE), [STORED_RULE], 42, None],
    ids=["json-string", "list", "int", "none"],
)
def test_a_non_mapping_is_refused_with_invalid_type_and_422(bad_input: Any) -> None:
    for parse in (parse_rule, parse_calendar, parse_goal):
        with pytest.raises(OpportuneError) as raised:
            parse(bad_input)
        assert raised.value.code == "invalid_type", parse.__name__
        assert http_status_for_error(raised.value) == 422, parse.__name__


def test_a_preset_builds_a_rule_the_parser_accepts() -> None:
    rule = presets.min_notice("4h", rule_id="r_min")
    assert _document(parse_rule(rule))["params"] == {"min": "4h"}


def test_a_nested_mapping_key_that_is_not_text_is_refused() -> None:
    document: dict[str, Any] = {
        "parts": [
            {
                "duration": "45m",
                "requirement": {"all": [{"person": "ana"}]},
                "travel": {
                    "before": "0h",
                    "after": "0h",
                    "by_participant": {1: {"before": "5m", "after": "10m"}},
                },
            }
        ],
        "search_window": ["2027-03-09T15:00Z", "2027-03-10T15:00Z"],
        "zone": "UTC",
    }

    with pytest.raises(OpportuneError) as raised:
        parse_goal(document)

    assert raised.value.code == "invalid_json"
    assert http_status_for_error(raised.value) == 422
    assert "key that is not text" in raised.value.message


def test_a_model_whose_nested_mapping_key_is_not_text_is_refused() -> None:
    goal = parse_goal(STORED_GOAL)
    travel = goal.parts[0].travel
    assert travel is not None
    assert travel.by_participant is not None
    # Deliberately bypass the annotation to exercise the runtime boundary.
    travel.by_participant[1] = ParticipantTravel(  # pyright: ignore[reportArgumentType]
        before="5m", after="10m"
    )

    with pytest.raises(OpportuneError) as raised:
        parse_goal(goal)

    assert raised.value.code == "invalid_json"
    assert http_status_for_error(raised.value) == 422
    assert "by_participant" in raised.value.message
