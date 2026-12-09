"""HTTP status classification (`http_status_for_error`) and error-envelope helper contracts."""

import json
from collections.abc import Callable
from typing import Any

import pytest
from fastapi.testclient import TestClient
from pydantic import ValidationError

from opportune import (
    Diagnostic,
    Engine,
    Limits,
    OpportuneError,
    error_envelope_from_opportune_error,
    error_envelope_from_validation_error,
    http_status_for_error,
    parse_calendar,
    parse_goal,
    parse_rule,
    presets,
    upgrade_rule,
)
from tests.fastapi_helpers import REQUEST, WINDOW_RULE, create_app

UNKNOWN_ZONE: dict[str, Any] = {
    **REQUEST,
    "participants": [{"id": "ana", "zone": "Mars/Olympus_Mons", "calendar": []}],
}
"""The same request with its one participant in a zone no database has."""

SURROGATE_ID: dict[str, Any] = {
    **REQUEST,
    "participants": [{"id": "\ud800", "zone": "UTC", "calendar": []}],
}
"""The same request with an ID that has no UTF-8 spelling in its JSON text."""

SERVER_CODES: tuple[str, ...] = (
    "argument_not_utf8",
    "invalid_argument",
    "invalid_limits",
    "payload_invalid",
    "serialization_failed",
    "tzdb_bundled_unavailable",
    "tzdb_directory_unusable",
    "tzdb_not_configured",
    "tzdb_version_missing",
    "tzdb_version_without_directory",
    "unsupported_schema_version",
)
"""Every code that names the deployment's own failure, written out.

Deliberately not read off the set the helper classifies by: a test that iterated that
set would stay green if a code were dropped from it, which is the one mistake this
vocabulary has to catch.
"""

CALLER_CODES: tuple[str, ...] = (
    "invalid_json",
    "invalid_request",
    "invalid_type",
    "marker_tag_invalid",
    "proposal_part_unknown",
    "zone_unknown",
)
"""Codes a caller fixes by changing what it sent, as the native registries spell them."""


def test_a_stored_document_this_build_cannot_read_is_a_500_that_names_nothing_internal() -> None:
    """The deployment's own failure is a server error, and its internals stay on the server.

    The version a stored document was written with is the application's own
    configuration, so a build that cannot read it is not the client's mistake. The
    body is what a client sees of any such failure: no code, message or pointer from
    the engine's own vocabulary reaches it, so an unusable database directory's path
    cannot either.
    """
    app = create_app()
    app.state.stored_schema_version = 2
    with TestClient(app, raise_server_exceptions=False) as client:
        answer = client.post("/rules/upgrade", json=WINDOW_RULE)

    assert answer.status_code == 500, answer.text
    assert answer.json() == {
        "code": "internal_error",
        "message": "the request could not be served",
    }


@pytest.mark.parametrize(
    ("produce", "status"),
    [
        pytest.param(
            lambda: Engine(tzdb_version="2026f"), 500, id="tzdb-version-without-directory"
        ),
        pytest.param(
            lambda: Engine(tzdb_dir="/nonexistent/opportune-tzdb"),
            500,
            id="tzdb-directory-unusable",
        ),
        pytest.param(
            lambda: Engine(tzdb_dir="\ud800"),
            500,
            id="argument-not-utf8",
        ),
        pytest.param(
            lambda: presets.horizon(1.5),  # pyright: ignore[reportArgumentType]
            500,
            id="package-argument",
        ),
        pytest.param(lambda: upgrade_rule(json.dumps(WINDOW_RULE), 2), 500, id="stored-version"),
        pytest.param(
            lambda: Engine(limits=Limits.model_construct(max_participants=2**64)),
            500,
            id="limits-the-native-reader-refuses",
        ),
        pytest.param(
            lambda: Engine().find_availability({"now": 5}),
            422,
            id="malformed-request-mapping",
        ),
        pytest.param(
            lambda: Engine().required_ranges({"now": 5}),
            422,
            id="malformed-ranges-mapping",
        ),
        pytest.param(
            lambda: Engine().find_availability(SURROGATE_ID),
            422,
            id="unwritable-document",
        ),
        pytest.param(
            lambda: Engine().find_availability(UNKNOWN_ZONE),
            422,
            id="rejected-request",
        ),
        pytest.param(
            lambda: parse_rule({"id": "r_min", "kind": "lead_time", "params": {"min": "1d"}}),
            422,
            id="parse-rule-bad-document",
        ),
        pytest.param(
            lambda: parse_calendar(json.dumps({"zone": "UTC"})),  # pyright: ignore[reportArgumentType]
            422,
            id="parse-calendar-string",
        ),
        pytest.param(
            lambda: parse_goal(
                {
                    "parts": [
                        {
                            "duration": "45m",
                            "requirement": {"all": [{"person": "ana"}]},
                            "travel": {"by_participant": {1: {"before": "5m"}}},
                        }
                    ],
                    "search_window": ["2027-03-09T15:00Z", "2027-03-10T15:00Z"],
                    "zone": "UTC",
                }
            ),
            422,
            id="parse-goal-non-text-key",
        ),
    ],
)
def test_the_status_helper_separates_the_deployments_failure_from_the_callers(
    produce: Callable[[], object], status: int
) -> None:
    """A deployment's own failure and a refusal of what a caller sent are not one status.

    Each producer here is a real one — the engine's own construction, a preset given a
    value no form accepts, an upgrade of a stored document, a request document the
    engine rejects, and one whose text has no UTF-8 spelling — so the codes the helper
    classifies are the codes the package actually raises, and a code moving between
    the two classes shows up here.
    """
    with pytest.raises(OpportuneError) as raised:
        produce()

    assert http_status_for_error(raised.value) == status, raised.value.code


@pytest.mark.parametrize(
    ("code", "status"),
    [pytest.param(code, 500, id=code) for code in SERVER_CODES]
    + [pytest.param(code, 422, id=code) for code in CALLER_CODES],
)
def test_every_code_in_the_vocabulary_carries_the_status_its_class_names(
    code: str, status: int
) -> None:
    """The whole vocabulary is pinned, not only the codes this build can produce.

    Five of the eleven server codes name a failure no producer here can raise: a wheel
    compiled without the bundled time zone database answers ``tzdb_bundled_unavailable``,
    ``tzdb_not_configured`` or ``tzdb_version_missing``, a document the engine could not
    write answers ``serialization_failed``, and ``payload_invalid`` names a provider
    response the application fetched rather than anything a client sent. The table
    above is the only thing holding those five at ``500``, so dropping one from the set
    the helper classifies by would answer a deployment's own failure as a ``422``
    carrying its message — the leak the split exists to prevent — with the suite still
    green.
    """
    raised = OpportuneError(code, "the value was rejected", path=None, errors=[])

    assert http_status_for_error(raised) == status, raised.code


def test_the_validation_envelope_preserves_a_rejection_that_is_already_structured() -> None:
    """Handing the wrong helper an ``OpportuneError`` serves the right envelope.

    A handler registered for both failures — ``except (OpportuneError,
    ValidationError)`` — may call either helper, so the one that reads Pydantic
    findings has to answer a rejection with the rejection's own ``code``, ``message``,
    ``path`` and ``errors``. An empty ``invalid_request`` would drop the code a client
    switches on and the pointer a client fixes, and would do it silently.
    """
    finding = Diagnostic(
        code="zone_unknown", message="unknown time zone `Mars/Olympus_Mons`", path="/zone"
    )
    rejection_error = OpportuneError(
        "invalid_request",
        "the request is invalid",
        path=None,
        errors=[finding],
    )

    from_engine = error_envelope_from_validation_error(rejection_error)
    from_rejection = error_envelope_from_opportune_error(rejection_error)

    assert from_engine == from_rejection
    assert from_engine.code == "invalid_request"
    assert from_engine.message == "the request is invalid"
    assert from_engine.path is None
    assert from_engine.errors == [finding]

    # The same for a code that names one field, with its pointer kept.
    point = OpportuneError(
        "zone_name_invalid", "the zone is blank", path="/participant_zone", errors=[]
    )
    assert error_envelope_from_validation_error(point) == error_envelope_from_opportune_error(point)
    assert point.path == "/participant_zone"


def test_the_validation_envelope_answers_an_exception_that_carries_no_findings() -> None:
    """A catch-all handler gets an envelope, not a second failure inside the handler.

    The helper is the documented backstop for a handler registered for
    ``Exception``: an exception that carries no findings is answered with its own
    message and an empty finding list, and the package's own rejection is answered
    with its own envelope before the findings are looked for, so a *list* named
    ``errors`` is never called.
    """
    plain = error_envelope_from_validation_error(RuntimeError("boom"))
    assert plain.code == "invalid_request"
    assert plain.message == "boom"
    assert plain.errors == []


def test_the_status_helper_refuses_a_value_it_does_not_classify() -> None:
    """A ``ValidationError`` is the sibling helper's document, not this one's.

    Classifying by ``code`` against an exception that has none raised an
    ``AttributeError`` from inside the handler itself, which is the one place an
    application cannot afford a second failure: the helper names the class it reads
    instead.
    """
    with pytest.raises(TypeError) as raised:
        http_status_for_error(ValidationError.from_exception_data("x", []))  # pyright: ignore[reportArgumentType]

    assert "OpportuneError" in str(raised.value)
    assert "ValidationError" in str(raised.value)
    assert "error_envelope_from_validation_error" in str(raised.value)
