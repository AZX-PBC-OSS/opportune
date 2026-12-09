"""FastAPI route integration: typed, raw JSON, async, check-slot, adapters, and app isolation."""

import asyncio
import json
from typing import Any

import httpx2
import pytest
from fastapi import FastAPI
from fastapi import Request as HttpRequest
from fastapi.responses import JSONResponse
from fastapi.testclient import TestClient

from opportune import (
    Engine,
    Limits,
    OpportuneError,
    Request,
    default_limits,
    error_envelope_from_opportune_error,
    http_status_for_error,
    with_updates,
)
from tests.fastapi_helpers import EXPLAINED, REQUEST, confirmation, create_app

CALENDAR_VIEW: dict[str, Any] = {
    "value": [
        {
            "id": "AAMkAD",
            "isAllDay": False,
            "showAs": "busy",
            "start": {"dateTime": "2027-03-09T09:00:00.0000000", "timeZone": "UTC"},
            "end": {"dateTime": "2027-03-09T10:00:00.0000000", "timeZone": "UTC"},
        }
    ]
}
"""A healthy Graph ``calendarView`` response: one busy hour."""


def _limits(*, max_participants: int) -> Limits:
    """The default limits with one replaced, so a test names only what it changes."""
    return with_updates(default_limits(), max_participants=max_participants)


def test_the_typed_route_answers_with_the_engines_own_database_version() -> None:
    app = create_app()
    with TestClient(app) as client:
        answer = client.post("/availability", json=REQUEST)
        assert answer.status_code == 200, answer.text
        body = answer.json()
        assert body["meta"]["tzdb"] == app.state.engine.tzdb_version

    assert body["meta"]["schema"] == 1, "the served body names the wire schema version"
    assert next(offer["events"][0]["start"] for offer in body["offers"]) == "2027-03-09T15:00Z"
    assert body["truncated"] is False


def test_the_raw_route_answers_the_document_the_engine_wrote() -> None:
    """The fast path passes the engine's text on; it never re-encodes the answer."""
    app = create_app()
    with TestClient(app) as client:
        raw = client.post("/availability/raw", json=REQUEST)
        typed = client.post("/availability", json=REQUEST)
        assert raw.status_code == 200, raw.text
        assert raw.text == app.state.engine.find_availability_json(Request.model_validate(REQUEST))

    assert raw.headers["content-type"] == "application/json"
    assert json.loads(raw.text) == typed.json(), "both routes answer the same document"


def test_a_typed_route_with_exclusions_answers_the_document_the_raw_route_does() -> None:
    """Every optional field an excluded reason omits has to stay omitted.

    ``Reason.event_key``, ``params``, ``participant`` and ``rule`` are absent from
    the engine's document when they do not apply, and a response model that writes
    them as ``null`` hands a client a different document from the raw route's. The
    comparison is against the engine's own text, so a route that grew a
    ``response_model_exclude_none`` back out fails here rather than in a client.
    """
    app = create_app()
    with TestClient(app) as client:
        typed = client.post("/availability", json=EXPLAINED)
        raw = client.post("/availability/raw", json=EXPLAINED)

    assert typed.status_code == 200, typed.text
    assert raw.status_code == 200, raw.text
    assert typed.json() == json.loads(raw.text)
    assert "null" not in raw.text, "the engine's document omits what does not apply"

    excluded = typed.json()["excluded"]
    assert {reason["code"] for entry in excluded for reason in entry["reasons"]} == {
        "blocked",
        "outside_window",
    }
    blocked = next(
        reason for entry in excluded for reason in entry["reasons"] if reason["code"] == "blocked"
    )
    assert set(blocked) == {"participant", "code", "tags"}, "no absent field came back as null"


def test_an_async_route_answers_over_an_asgi_transport() -> None:
    """A route written ``async def`` awaits the engine and answers the same document."""
    app = create_app(Engine())

    async def drive() -> httpx2.Response:
        transport = httpx2.ASGITransport(app=app)
        async with httpx2.AsyncClient(transport=transport, base_url="http://test") as client:
            return await client.post("/availability/async", json=EXPLAINED)

    answer = asyncio.run(drive())

    assert answer.status_code == 200, answer.text
    assert answer.json() == json.loads(app.state.engine.find_availability_json(EXPLAINED))
    assert answer.json()["meta"]["schema"] == 1


def test_a_proposal_that_does_not_fit_is_a_422_the_client_can_act_on() -> None:
    """A confirmation's rejection is the caller's to fix, so it is answered as one."""
    app = create_app()
    proposal = {
        "events": [{"part": "other", "start": "2027-03-09T15:00Z", "assignment": [["ana"]]}]
    }
    with TestClient(app) as client:
        refused = client.post("/check-slot", json=confirmation(REQUEST, proposal))
        accepted = client.post(
            "/check-slot",
            json=confirmation(
                REQUEST,
                {
                    "events": [
                        {
                            "part": "main",
                            "start": "2027-03-09T15:00Z",
                            "assignment": [["ana"]],
                        }
                    ]
                },
            ),
        )

    assert accepted.status_code == 200, accepted.text
    assert accepted.json()["valid"] is True

    assert refused.status_code == 422, refused.text
    envelope = refused.json()
    assert set(envelope) == {"code", "message", "path", "errors"}
    assert (envelope["code"], envelope["path"]) == (
        "proposal_part_unknown",
        "/proposal/events/0/part",
    )
    assert envelope["errors"] == []


def test_a_rejection_the_engine_raises_reaches_the_exception_handler() -> None:
    app = create_app()
    body = json.loads(json.dumps(REQUEST))
    body["participants"][0]["zone"] = "Mars/Olympus_Mons"
    with TestClient(app) as client:
        answer = client.post("/availability", json=body)

    assert answer.status_code == 422, answer.text
    envelope = answer.json()
    assert envelope["code"] == "invalid_request"
    assert envelope["message"]
    assert [(finding["code"], finding["path"]) for finding in envelope["errors"]] == [
        ("zone_unknown", "/participants/0/zone")
    ]


def test_an_adapters_rejection_reaches_the_same_envelope() -> None:
    """A conversion failure is the engine's rejection, not the framework's 500."""
    app = create_app()
    with TestClient(app) as client:
        healthy = client.post("/calendar-view", json=CALENDAR_VIEW)
        blank_zone = client.post("/calendar-view", json=CALENDAR_VIEW, params={"zone": "  "})

    assert healthy.status_code == 200, healthy.text
    assert healthy.json()["blocks"][0]["event_id"] == "AAMkAD"

    assert blank_zone.status_code == 422, blank_zone.text
    envelope = blank_zone.json()
    assert set(envelope) == {"code", "message", "path", "errors"}
    assert (envelope["code"], envelope["path"]) == ("zone_name_invalid", "/participant_zone")
    assert envelope["errors"] == [], "the argument is at fault, not a field of a document"


def test_a_provider_payload_the_server_fetched_is_answered_500() -> None:
    """A Graph response the adapter cannot read is the deployment's failure.

    The client's own request was answered; what could not be read is a document the
    application fetched from Microsoft, so a route serving the conversion answers
    ``500`` with none of the adapter's message. Serving it as the ``422`` a caller
    fixes would accuse the caller of a payload it never sent, and would echo the
    provider's shape back to it.
    """
    app = FastAPI()

    def envelope(error: OpportuneError) -> JSONResponse:
        if http_status_for_error(error) != 422:
            return JSONResponse(
                status_code=500,
                content={"code": "internal_error", "message": "the request could not be served"},
            )
        return JSONResponse(
            status_code=422,
            content=error_envelope_from_opportune_error(error).model_dump(),
        )

    @app.exception_handler(OpportuneError)
    async def rejected(_: HttpRequest, error: OpportuneError) -> JSONResponse:
        return envelope(error)

    @app.post("/schedule")
    def schedule(payload: dict[str, Any], http: HttpRequest) -> dict[str, Any]:
        return http.app.state.engine.get_schedule_to_blocks(payload)

    app.state.engine = Engine()
    with pytest.raises(OpportuneError) as raised:
        app.state.engine.get_schedule_to_blocks({"value": 7})
    assert raised.value.code == "payload_invalid", "a real producer, not a synthetic code"
    assert http_status_for_error(raised.value) == 500

    with TestClient(app) as client:
        answer = client.post("/schedule", json={"value": 7})

    assert answer.status_code == 500, answer.text
    assert answer.json() == {
        "code": "internal_error",
        "message": "the request could not be served",
    }, "the adapter's message names the provider's shape, so it stays out of the body"


def test_two_apps_keep_their_own_engine_limits() -> None:
    """An engine is app-scoped state: two apps in one process never share it."""
    crowded: dict[str, Any] = {
        **REQUEST,
        "participants": [
            {"id": "ana", "zone": "UTC", "calendar": []},
            {"id": "bo", "zone": "UTC", "calendar": []},
        ],
        "goal": {
            "parts": [{"duration": "30m", "requirement": {"all": [{"person": "ana"}]}}],
            "search_window": ["2027-03-09T15:00Z", "2027-03-09T18:00Z"],
            "zone": "UTC",
        },
    }
    one_participant = create_app(Engine(limits=_limits(max_participants=1)))
    two_participants = create_app(Engine(limits=_limits(max_participants=2)))

    with TestClient(one_participant) as strict_client, TestClient(two_participants) as open_client:
        refused = strict_client.post("/availability", json=crowded)
        offered = open_client.post("/availability", json=crowded)

    assert refused.status_code == 422, refused.text
    assert [finding["code"] for finding in refused.json()["errors"]] == ["participants_limit"]
    assert offered.status_code == 200, offered.text


def test_a_document_whose_text_has_no_utf8_spelling_is_a_rejection_either_route() -> None:
    """A client can send a lone surrogate escape, and both routes have to answer 422.

    JSON allows a `\\ud800` escape with no pair, and Pydantic's parser accepts it, so
    a body this small is enough to hand a request model a string with no UTF-8
    spelling. That is the package's rejection — the typed route serialises the model
    and the raw route serialises it too — and an application's `OpportuneError`
    handler has to see it rather than an unhandled encoder failure behind a 500.
    """
    poisoned = json.dumps(REQUEST).replace('"id": "ana"', '"id": "\\ud800"')
    assert "\\ud800" in poisoned, "the body carries the escape, not the character"

    app = create_app()
    with TestClient(app, raise_server_exceptions=False) as client:
        for route in ("/availability", "/availability/raw"):
            answer = client.post(
                route, content=poisoned.encode(), headers={"content-type": "application/json"}
            )

            assert answer.status_code == 422, f"{route}: {answer.status_code} {answer.text}"
            assert answer.json()["code"] == "invalid_json", answer.text
