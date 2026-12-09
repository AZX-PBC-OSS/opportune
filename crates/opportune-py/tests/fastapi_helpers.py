"""Shared FastAPI test application, fixtures, and assertion helpers.

This is the application an integration guide would write: an ``Engine`` built once
by the app's lifespan, a route that declares :class:`~opportune.Request` and
:class:`~opportune.Response` and returns the model, a second route that hands the
engine's own document straight back as the response body, an ``async def`` route
that awaits the engine off the event loop, two confirmation routes that declare the
single :class:`~opportune.SlotCheckRequest` body they read, a public booking route
that serves the projection a visitor may see, a second one that serves the projection
of the answer the app's cache holds rather than of a live search, and three exception
handlers that serve one :class:`~opportune.ErrorEnvelope` for a rejected request, for
a request the request model could not read, and for a change the package's own
validation refused.
"""

import json
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import Any, cast

import httpx2
from fastapi import FastAPI
from fastapi import Request as HttpRequest
from fastapi.exceptions import RequestValidationError
from fastapi.responses import JSONResponse
from fastapi.responses import Response as HttpResponse
from pydantic import ValidationError

from opportune import (
    CalendarOutcome,
    Engine,
    ErrorEnvelope,
    OpportuneError,
    PublicResponse,
    PublicSlotCheck,
    Request,
    Response,
    SlotCheck,
    SlotCheckRequest,
    error_envelope_from_opportune_error,
    error_envelope_from_validation_error,
    http_status_for_error,
    presets,
    public_response,
    public_slot_check,
    to_slot_check_request,
    upgrade_rule,
    with_updates,
)

REQUEST: dict[str, Any] = {
    "now": "2027-03-09T15:00Z",
    "goal": {
        "parts": [{"duration": "30m", "requirement": {"all": [{"person": "ana"}]}}],
        "search_window": ["2027-03-09T15:00Z", "2027-03-09T18:00Z"],
        "zone": "UTC",
    },
    "participants": [{"id": "ana", "zone": "UTC", "calendar": []}],
}
"""One 30-minute booking for one participant over three empty hours."""

EXPLAINED: dict[str, Any] = {
    **REQUEST,
    "participants": [
        {
            "id": "ana",
            "zone": "UTC",
            "calendar": [{"span": ["2027-03-09T16:00Z", "2027-03-09T16:30Z"], "status": "busy"}],
        }
    ],
    "rules": [
        {
            "id": "business_hours",
            "kind": "window",
            "params": {"weekly": {"mon,tue,wed,thu,fri,sat,sun": ["09:00-17:00"]}, "zone": "UTC"},
        }
    ],
    "explain": {"limit": 10},
}
"""The same three hours with a busy block and a window rule, so starts are excluded.

Every excluded reason leaves at least one optional field absent (``event_key``,
``params``, ``participant``, ``rule``), which is the shape a typed route diverges on
when the response model writes ``null`` for them and the raw route does not.
"""

BAD_CAP: dict[str, Any] = {
    "id": "interviews",
    "kind": "cap",
    "params": {
        "count": {"tag": "interview"},
        "limit": -1,
        "measure": "count",
        "per": "each",
        "period": "day",
        "zone": "participant",
    },
}
"""A cap whose one bad field is the limit; every other member of the union is valid."""

WINDOW_RULE: dict[str, Any] = {
    "id": "business_hours",
    "kind": "window",
    "params": {"weekly": {"mon": ["09:00-17:00"]}, "zone": "UTC"},
}
"""A window rule with no selector of its own, so a test names only the one it is about."""

LEAD_TIME_WITH_BAD_WORKING_DAYS: dict[str, Any] = {
    "id": "horizon",
    "kind": "lead_time",
    "params": {"min": "1h", "max": {"calendar": "org", "working_days": -2}},
    "who": True,
}
"""A lead-time rule whose working-day maximum is negative."""

REJECTED_DOCUMENT: dict[int | str, dict[str, Any]] = {422: {"model": ErrorEnvelope}}
"""The 422 the routes declare, so the served document describes the real envelope."""


@asynccontextmanager
async def lifespan(app: FastAPI) -> AsyncGenerator[None]:
    """Build the one engine the app serves with, and drop it with the app."""
    app.state.engine = Engine()
    yield


def create_app(engine: Engine | None = None) -> FastAPI:
    """The application described in the module docstring.

    ``engine`` is a pre-built engine for a caller that already has one: an app with
    two configurations builds one per app, and a test driving the app over an ASGI
    transport has no lifespan to build one. Every other caller passes none, and the
    lifespan builds the engine the app serves with.

    The stored schema version is the app's own configuration: it is the version of
    the documents this deployment wrote, which is what an upgrade has to be told.
    """
    app = FastAPI(lifespan=None if engine is not None else lifespan)
    if engine is not None:
        app.state.engine = engine
    app.state.stored_schema_version = 1
    app.state.cached_answer = None

    def envelope(answer: ErrorEnvelope) -> JSONResponse:
        """The envelope as a body: the one shape both handlers serve."""
        return JSONResponse(status_code=422, content=answer.model_dump())

    @app.exception_handler(OpportuneError)
    async def rejected(_: HttpRequest, error: OpportuneError) -> JSONResponse:
        """The envelope for a rejection the caller can fix, and nothing else.

        A failure of the engine's configuration, of this deployment's stored data or
        of this app's own call is not the client's to fix, and its message and path
        name internals the client can neither see nor act on, so it is answered as
        a server failure that says neither.
        """
        if http_status_for_error(error) != 422:
            return JSONResponse(
                status_code=500,
                content={"code": "internal_error", "message": "the request could not be served"},
            )
        return envelope(error_envelope_from_opportune_error(error))

    @app.exception_handler(RequestValidationError)
    async def unreadable(_: HttpRequest, error: RequestValidationError) -> JSONResponse:
        """The same envelope for a document the request model refused."""
        return envelope(error_envelope_from_validation_error(error))

    @app.exception_handler(ValidationError)
    async def refused(_: HttpRequest, error: ValidationError) -> JSONResponse:
        """The same envelope for a change this package's own validation refused.

        ``with_updates`` revalidates the document it merges into, so a route applying
        a client's field change to a stored record meets Pydantic's own failure rather
        than the engine's — and a client that wrote a value no model accepts is the
        same client, reading the same envelope, whichever of the three raised.
        """
        return envelope(error_envelope_from_validation_error(error))

    @app.post("/availability", response_model_exclude_none=True, responses=REJECTED_DOCUMENT)
    def availability(request: Request, http: HttpRequest) -> Response:
        return http.app.state.engine.find_availability(request)

    @app.post("/availability/public", response_model_exclude_none=True, responses=REJECTED_DOCUMENT)
    def availability_public(request: Request, http: HttpRequest) -> PublicResponse:
        """The same search, projected for the visitor a booking link was sent to."""
        return public_response(http.app.state.engine.find_availability(request))

    @app.post("/availability/async", response_model_exclude_none=True, responses=REJECTED_DOCUMENT)
    async def availability_async(request: Request, http: HttpRequest) -> Response:
        return await http.app.state.engine.find_availability_async(request)

    @app.post("/availability/raw", responses=REJECTED_DOCUMENT)
    def availability_raw(request: Request, http: HttpRequest) -> HttpResponse:
        return HttpResponse(
            content=http.app.state.engine.find_availability_json(request),
            media_type="application/json",
        )

    @app.post("/availability/cached", response_model_exclude_none=True, responses=REJECTED_DOCUMENT)
    def availability_cached(request: Request, http: HttpRequest) -> PublicResponse:
        """The projection of the answer the app's cache holds, not of a live search.

        The cache is filled once with the engine's own JSON text and read back per
        hit, so what this route projects is a mapping — the document as stored,
        which the helper has to read rather than a model it is handed.
        """
        if http.app.state.cached_answer is None:
            http.app.state.cached_answer = http.app.state.engine.find_availability_json(request)
        return public_response(json.loads(http.app.state.cached_answer))

    @app.post("/check-slot", response_model_exclude_none=True, responses=REJECTED_DOCUMENT)
    def check_slot(confirmation: SlotCheckRequest, http: HttpRequest) -> SlotCheck:
        """Judge a proposed booking: the confirmation step before one is written.

        The body is one confirmation document: the goal, the proposal and the request
        data the check reads, with none of the search window, grid, candidate starts
        or display zone a search carries.
        """
        return http.app.state.engine.check_slot(confirmation)

    @app.post("/check-slot/public", response_model_exclude_none=True, responses=REJECTED_DOCUMENT)
    def check_slot_public(confirmation: SlotCheckRequest, http: HttpRequest) -> PublicSlotCheck:
        """The same judgement, projected for the visitor confirming the booking."""
        return public_slot_check(http.app.state.engine.check_slot(confirmation))

    @app.post("/rules/clone", responses=REJECTED_DOCUMENT)
    def clone_rule(overrides: dict[str, Any]) -> dict[str, str]:
        """The stored business-hours rule with the client's field changes applied.

        ``with_updates`` validates the merged document rather than copying fields
        over it, so a change no model accepts raises Pydantic's own failure here —
        the boundary the third exception handler serves.
        """
        rule = presets.business_hours("mon-fri", "09:00-17:00")
        return {"rule": with_updates(rule, **overrides).model_dump_json(by_alias=True)}

    @app.post("/rules/upgrade", responses=REJECTED_DOCUMENT)
    def upgrade(document: dict[str, Any], http: HttpRequest) -> dict[str, str]:
        """Rewrite a stored rule document this deployment wrote, as a read does."""
        return {"rule": upgrade_rule(json.dumps(document), http.app.state.stored_schema_version)}

    @app.get("/window/{days}", responses=REJECTED_DOCUMENT)
    def window(days: int, limit: int = 1) -> dict[str, int]:
        """An availability window, whose parameters arrive in the path and the query."""
        return {"days": days, "limit": limit}

    @app.post("/calendar-view", response_model_exclude_none=True, responses=REJECTED_DOCUMENT)
    def calendar_view(
        payload: dict[str, Any], http: HttpRequest, zone: str = "UTC"
    ) -> CalendarOutcome:
        return http.app.state.engine.calendar_view_to_blocks(payload, zone)

    return app


def findings(answer: httpx2.Response) -> list[dict[str, Any]]:
    """The findings of the 422 `answer`'s envelope."""
    body: dict[str, Any] = answer.json()
    assert set(body) == {"code", "message", "path", "errors"}, body
    items: list[dict[str, Any]] = body["errors"]
    return items


def confirmation(request: dict[str, Any], proposal: dict[str, Any]) -> dict[str, Any]:
    """The single confirmation body the two confirmation routes take.

    A search request plus the proposal for one of its offers, projected with
    :func:`~opportune.to_slot_check_request`: what a caller confirming a booking
    holds, and the document the route declares as its body.
    """
    return to_slot_check_request(request, proposal).model_dump(by_alias=True, exclude_none=True)


def resolve_pointer(document: Any, pointer: str) -> Any:
    """The value `pointer` names in `document`, with RFC 6901's escapes decoded."""
    for token in pointer.split("/")[1:]:
        key = token.replace("~1", "/").replace("~0", "~")
        if isinstance(document, list):
            document = cast("list[Any]", document)[int(key)]
        elif isinstance(document, dict):
            document = cast("dict[str, Any]", document)[key]
        else:
            raise AssertionError(f"{pointer} names no field of the document")
    return document
