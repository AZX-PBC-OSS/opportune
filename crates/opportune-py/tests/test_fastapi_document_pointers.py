"""Validation error pointer resolution for standalone document models, multi-body routes,
caller-owned models with tag-like keys, and direct `TypeAdapter` validation."""

import json
from typing import Any

import pytest
from fastapi import FastAPI
from fastapi import Request as HttpRequest
from fastapi.exceptions import RequestValidationError
from fastapi.responses import JSONResponse
from fastapi.testclient import TestClient
from pydantic import BaseModel, TypeAdapter, ValidationError
from pydantic import Json as PydanticJson

from opportune import (
    LeadTimeMax,
    Request,
    Requirement,
    Rule,
    Selector,
    Term,
    error_envelope_from_validation_error,
)
from tests.fastapi_helpers import (
    BAD_CAP,
    LEAD_TIME_WITH_BAD_WORKING_DAYS,
    REQUEST,
    WINDOW_RULE,
    findings,
    resolve_pointer,
)


class _WindowDraft(BaseModel):
    """A caller's own draft of a window rule."""

    id: int


class _StoredRule(BaseModel):
    """A caller's own body: a draft nested under the key its kind is spelled with."""

    window: _WindowDraft


class _LooseDraft(BaseModel):
    """A caller's own body whose only key is spelled like a term's form."""

    person: int


class _CapLimit(BaseModel):
    """A caller's own nested draft, whose field a sibling of its parent shares."""

    limit: int


class _CappedDraft(BaseModel):
    """A caller's own body under a rule kind's name, beside a sibling of that name.

    ``cap`` is the tag a cap rule is selected by and ``limit`` is a field of both
    levels, so the reading that drops ``cap`` as a tag still names a place in the
    body — a place holding a different value than the one the finding is about.
    """

    cap: _CapLimit
    limit: int


class _LimitDraft(BaseModel):
    """A required field whose parent can be equal to another parent."""

    limit: int


class _CapParamsDraft(BaseModel):
    """A nested object under a key that looks like a rule tag."""

    params: _LimitDraft


class _DuplicateParentDraft(BaseModel):
    """Two equal-but-distinct parents for two missing `limit` fields."""

    cap: _CapParamsDraft
    params: _LimitDraft


class _NestedPerson(BaseModel):
    """A caller's own draft nested under the key its own field is spelled with."""

    person: int


class _PersonDraft(BaseModel):
    """A caller's own body whose one key is a term's tag and holds the same key."""

    person: _NestedPerson


def serving_envelopes(app: FastAPI) -> FastAPI:
    """`app` with the documented handler: one envelope for a refused body."""

    @app.exception_handler(RequestValidationError)
    async def unreadable(_: HttpRequest, error: RequestValidationError) -> JSONResponse:
        return JSONResponse(
            status_code=422, content=error_envelope_from_validation_error(error).model_dump()
        )

    return app


def _a_route_per_document_model() -> FastAPI:
    """An app whose body parameter *is* the document model rather than a request.

    ``Rule``, ``Selector`` and ``Term`` are the package's own documents, so a route
    that validates one — an "is this rule acceptable?" endpoint, a picker handing its
    mapping back — declares it directly instead of nesting it in a ``Request``.
    """
    app = serving_envelopes(FastAPI())

    @app.post("/rule")
    def rule(document: Rule) -> dict[str, str]:
        return {}

    @app.post("/selector")
    def selector(document: Selector) -> dict[str, str]:
        return {}

    @app.post("/term")
    def term(document: Term) -> dict[str, str]:
        return {}

    @app.post("/max")
    def lead_time_max(document: LeadTimeMax) -> dict[str, str]:
        return {}

    return app


def _a_route_per_callers_own_model() -> FastAPI:
    """An app whose bodies are the caller's own models, not the package's.

    ``{"window": {"id": …}}`` wraps a draft under a key spelled like a rule kind, and
    ``{"person": …}`` is a mapping whose only key is spelled like a term's form. Both
    are keys the client wrote, so neither is the validator's tag. ``/capped`` and
    ``/nested`` are the two shapes where dropping such a key as a tag still leaves a
    reading that names a place in the body.
    """
    app = serving_envelopes(FastAPI())

    @app.post("/stored")
    def stored(document: _StoredRule) -> dict[str, str]:
        return {}

    @app.post("/draft")
    def draft(document: _LooseDraft) -> dict[str, str]:
        return {}

    @app.post("/capped")
    def capped(document: _CappedDraft) -> dict[str, str]:
        return {}

    @app.post("/nested")
    def nested(document: _PersonDraft) -> dict[str, str]:
        return {}

    @app.post("/duplicate")
    def duplicate(document: _DuplicateParentDraft) -> dict[str, str]:
        return {}

    return app


@pytest.mark.parametrize(
    ("route", "document", "pointer", "value"),
    [
        ("/rule", BAD_CAP, "/params/limit", -1),
        ("/rule", {**WINDOW_RULE, "bogus": 1}, "/bogus", 1),
        ("/rule", LEAD_TIME_WITH_BAD_WORKING_DAYS, "/params/max/working_days", -2),
        ("/selector", {"ids": 5}, "/ids", 5),
        ("/term", {"at_least": 2, "of": {"ids": 5}}, "/of/ids", 5),
        ("/max", {"calendar": 5, "working_days": 2}, "/calendar", 5),
    ],
    ids=[
        "rule",
        "rule-with-a-stray-key",
        "rule-nesting-a-lead-time-maximum",
        "selector",
        "term",
        "lead-time-max",
    ],
)
def test_a_body_that_is_the_document_model_points_at_the_field_the_client_wrote(
    route: str, document: dict[str, Any], pointer: str, value: Any
) -> None:
    """The tag a union reports is the validator's, whichever model the body is.

    ``Rule``, ``Selector`` and ``Term`` are documents a route may declare on its own,
    and one resolver reads their findings as it reads a request's: a pointer that
    carries the arm the validator picked (``/cap/params/limit``, ``/ids/ids``) names a
    key the client never wrote, so the field it has to change cannot be found.
    """
    app = _a_route_per_document_model()
    with TestClient(app) as client:
        answer = client.post(route, json=document)

    assert answer.status_code == 422, answer.text
    items = findings(answer)
    assert [finding["path"] for finding in items] == [pointer], items
    assert resolve_pointer(document, pointer) == value


def test_a_missing_field_of_a_document_model_points_at_the_key_to_add() -> None:
    """A finding about a field the client has not written yet still drops the tag.

    The path a missing field names goes nowhere by definition, so the reading is
    confirmed by its parent — the object the finding states the field belongs to —
    rather than by the field itself. A bare ``Rule`` body therefore keeps the strip it
    did — the ``kind`` tag is consumed and ``id`` stands alone — rather than falling
    back to Pydantic's tag-bearing location now that an unresolvable segment stops a
    whole reading.
    """
    app = _a_route_per_document_model()
    document = {name: value for name, value in WINDOW_RULE.items() if name != "id"}
    with TestClient(app) as client:
        answer = client.post("/rule", json=document)

    assert answer.status_code == 422, answer.text
    assert [(finding["code"], finding["path"]) for finding in findings(answer)] == [
        ("missing", "/id")
    ]


def _a_route_with_two_body_parameters() -> FastAPI:
    """An app whose route reads two body parameters rather than one document.

    ``/rule-for-request`` answers whether a stored rule is acceptable for a request,
    so the two arrive side by side: FastAPI nests each under its parameter name.
    """
    app = serving_envelopes(FastAPI())

    @app.post("/rule-for-request")
    def rule_for_request(request: Request, rule: Rule) -> dict[str, str]:
        return {}

    return app


def test_a_route_with_two_body_parameters_keeps_each_parameters_name() -> None:
    """FastAPI nests each body parameter under its own name, and that name is a key.

    A route taking ``request`` and ``rule`` reads one object holding both, so the
    client's own document has a ``request`` key above the request it sent. The
    pointer has to keep it and drop only the validator's ``body`` and the rule's
    ``kind`` tag, so a resolver finds ``/request/rules/0/params/limit`` in the body.
    """
    document = {"request": {**REQUEST, "rules": [BAD_CAP]}, "rule": WINDOW_RULE}
    app = _a_route_with_two_body_parameters()
    with TestClient(app) as client:
        answer = client.post("/rule-for-request", json=document)

    assert answer.status_code == 422, answer.text
    items = findings(answer)
    assert [finding["path"] for finding in items] == ["/request/rules/0/params/limit"], items
    assert resolve_pointer(document, "/request/rules/0/params/limit") == -1


@pytest.mark.parametrize(
    ("route", "document", "pointer", "value"),
    [
        ("/stored", {"window": {"id": "x"}}, "/window/id", "x"),
        ("/draft", {"person": "x"}, "/person", "x"),
        ("/capped", {"cap": {"limit": "x"}, "limit": 5}, "/cap/limit", "x"),
        ("/nested", {"person": {"person": "x"}}, "/person/person", "x"),
    ],
    ids=[
        "nested-under-a-kinds-name",
        "named-like-a-term",
        "a-sibling-holds-the-stripped-key",
        "the-same-key-nested",
    ],
)
def test_a_body_of_the_callers_own_model_keeps_the_keys_it_wrote(
    route: str, document: dict[str, Any], pointer: str, value: Any
) -> None:
    """A document these models do not describe is served the pointer into itself.

    The walk reads a key spelled like one of the package's union tags as the tag
    only when a document it declares accounts for the rest of the location; a
    caller's own body is read against the body the failure carries, so the reading
    that lands on the value the finding is about wins over one that would drop a key
    the client wrote. The last three cases are the ones a reading that merely *exists*
    in the body cannot tell apart: dropping ``cap`` or the outer ``person`` as a tag
    still names a place in the document — a sibling that holds the same value, a
    sibling that is fine, or the object the offending field sits inside.
    """
    app = _a_route_per_callers_own_model()
    with TestClient(app) as client:
        answer = client.post(route, json=document)

    assert answer.status_code == 422, answer.text
    assert [finding["path"] for finding in findings(answer)] == [pointer]
    assert resolve_pointer(document, pointer) == value


def test_a_sibling_holding_the_same_value_cannot_stand_in_for_the_stripped_key() -> None:
    """Dropping a real key as a union tag must not land on an equal-valued sibling.

    ``cap`` is the tag a cap rule is selected by and ``limit`` is a field of both
    levels, so dropping ``cap`` leaves a reading that still resolves — to a sibling
    the document also holds. When that sibling's value is the one the finding is
    about, equality cannot tell the two readings apart; only the location as
    reported, which spells out both keys, names the field the finding is about.
    """
    app = _a_route_per_callers_own_model()
    document = {"cap": {"limit": "x"}, "limit": "x"}
    with TestClient(app) as client:
        answer = client.post("/capped", json=document)

    assert answer.status_code == 422, answer.text
    assert [finding["path"] for finding in findings(answer)] == ["/cap/limit", "/limit"]
    assert resolve_pointer(document, "/cap/limit") == "x"


@pytest.mark.parametrize(
    ("root", "payload", "code", "pointer", "value"),
    [
        (
            Requirement,
            {"all": [{"person": 5}]},
            "string_type",
            "/all/0/person",
            5,
        ),
        (list[Rule], [BAD_CAP], "greater_than_equal", "/0/params/limit", -1),
        (
            list[Requirement],
            [{"all": [{"person": 5}]}],
            "string_type",
            "/0/all/0/person",
            5,
        ),
    ],
    ids=["class-document", "list-of-an-alias", "list-of-a-class"],
)
def test_a_document_named_by_the_caller_is_read_as_itself(
    root: Any, payload: Any, code: str, pointer: str, value: Any
) -> None:
    """A stored document validated on its own is read through its own keys.

    ``Requirement`` is a document the package declares as a class, and ``all`` is both
    its own key and one of ``Selector``'s form tags, so a walk with nothing to check
    a reading against cannot tell them apart — it strips ``all`` and names a key the
    document does not have. Naming the payload the caller validated, the shape the
    ``TypeAdapter`` pattern in ``docs/api.md`` holds in the same scope, makes the
    reading that lands on the offending value the one served.

    A JSON column holds a list as readily as an object, and a list of documents has a
    first reading of its own: ``Span`` is a two-element tuple alias, so it reads the
    leading index and keeps everything after it, and without a document that is the
    reading served (``/0/cap/params/limit``). The named document settles it the way
    it settles the class case — ``/0/params/limit`` and ``/0/all/0/person`` — so the
    parameter's contract is pinned for the containers a stored column holds, not only
    for a bare object.
    """
    adapter: TypeAdapter[Any] = TypeAdapter(root)
    with pytest.raises(ValidationError) as raised:
        adapter.validate_python(payload)

    envelope = error_envelope_from_validation_error(raised.value, document=payload)

    assert [(finding.code, finding.path) for finding in envelope.errors] == [(code, pointer)]
    assert resolve_pointer(payload, pointer) == value


def test_missing_fields_with_equal_parents_keep_their_own_paths() -> None:
    """A missing field is confirmed by its identical parent, not an equal sibling.

    The two `limit` findings have equal `{}` inputs, but they belong to different
    objects. Equality alone therefore serves the second path twice; identity selects
    the first finding's actual parent while retaining equality for decoded copies.
    """
    app = _a_route_per_callers_own_model()
    with TestClient(app) as client:
        answer = client.post("/duplicate", json={"cap": {"params": {}}, "params": {}})

    assert answer.status_code == 422, answer.text
    assert [(finding["code"], finding["path"]) for finding in findings(answer)] == [
        ("missing", "/cap/params/limit"),
        ("missing", "/params/limit"),
    ]


def test_a_missing_field_in_a_separately_decoded_document_uses_equality() -> None:
    """The `document=` contract also works when validation parsed a separate copy."""
    text = '{"all":[{"at_least":2}]}'
    adapter: TypeAdapter[Requirement] = TypeAdapter(Requirement)
    with pytest.raises(ValidationError) as raised:
        adapter.validate_json(text)

    envelope = error_envelope_from_validation_error(raised.value, document=json.loads(text))

    assert [(finding.code, finding.path) for finding in envelope.errors] == [
        ("missing", "/all/0/of")
    ]


def test_a_finding_about_a_missing_field_names_the_object_it_belongs_to() -> None:
    """An absent field is confirmed by its parent, so a tag-spelled key is not lost.

    ``{"window": {}}`` is a caller's own draft under a key spelled like a rule's
    ``kind``; the field at fault is the ``id`` its inner model requires, and the value
    the finding states is the empty object the field belongs to. That value is what
    tells the right reading from one that dropped ``window`` as a tag, which names a
    field this document does not have at all.
    """
    app = _a_route_per_callers_own_model()
    with TestClient(app) as client:
        answer = client.post("/stored", json={"window": {}})

    assert answer.status_code == 422, answer.text
    assert [(finding["code"], finding["path"]) for finding in findings(answer)] == [
        ("missing", "/window/id")
    ]


def test_a_json_field_error_keeps_the_field_pointer() -> None:
    """A `Json[T]` field's syntax error is about that field, not the whole body."""

    class Document(BaseModel):
        payload: PydanticJson[int]

    payload = {"payload": "not json"}
    with pytest.raises(ValidationError) as raised:
        Document.model_validate(payload)

    envelope = error_envelope_from_validation_error(raised.value, document=payload)

    assert [(finding.code, finding.path) for finding in envelope.errors] == [
        ("json_invalid", "/payload")
    ]
    assert resolve_pointer(payload, "/payload") == "not json"


def test_a_pydantic_field_named_body_is_not_mistaken_for_fastapis_parameter() -> None:
    """A plain model's `body` field is a key, not FastAPI's location marker.

    The helper also accepts a Pydantic ``ValidationError`` directly. Only a
    ``RequestValidationError`` carries the framework's ``body`` attribute, so that
    attribute is what distinguishes the parameter marker from a caller's own key.
    """

    class BodyDocument(BaseModel):
        body: int

    payload = {"body": "not an integer"}
    with pytest.raises(ValidationError) as raised:
        BodyDocument.model_validate(payload)

    for document in (None, payload):
        envelope = error_envelope_from_validation_error(raised.value, document=document)
        assert [(finding.code, finding.path) for finding in envelope.errors] == [
            ("int_parsing", "/body")
        ]
    assert resolve_pointer(payload, "/body") == "not an integer"


def test_a_validation_error_with_no_body_still_points_at_the_field_the_caller_wrote() -> None:
    """A stored rule is read with a ``TypeAdapter``, and that failure carries no body.

    ``docs/api.md`` reads a stored rule back with ``TypeAdapter(opportune.Rule)``, so
    the envelope an application builds from that failure has to name the field the
    stored document states — with the ``kind`` tag dropped — even though there is no
    body to check a reading against. It is the same walk with the last verification
    step absent, and every route in this module carries a body, so only this pins it.
    """
    adapter: TypeAdapter[Rule] = TypeAdapter(Rule)
    with pytest.raises(ValidationError) as raised:
        adapter.validate_python(BAD_CAP)

    envelope = error_envelope_from_validation_error(raised.value)

    assert envelope.code == "invalid_request"
    assert [(finding.code, finding.path) for finding in envelope.errors] == [
        ("greater_than_equal", "/params/limit")
    ]
