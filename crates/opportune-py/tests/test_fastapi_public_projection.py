"""FastAPI public-projection routes: operator-field redaction, cached projections,
public cursor pagination, and public slot confirmation."""

import json
from typing import Any, cast

from fastapi.testclient import TestClient

from tests.fastapi_helpers import EXPLAINED, REQUEST, create_app, findings

PUBLIC_EXPLAINED: dict[str, Any] = {**EXPLAINED, "explain": {"limit": 1000}}
"""The explained request asking for every exclusion the engine will report.

A public booking route can be sent this as readily as an operator route can, so the
projection is what has to keep the internal detail out of the answer.
"""

OPERATOR_FIELDS = frozenset(
    {
        "warnings",
        "excluded",
        "excluded_truncated",
        "eligible",
        "assignment",
        "reserve",
        "reasons",
    }
)
"""Every field a public projection leaves behind, written out rather than read off it.

A test that iterated the projection's own fields would stay green if one were added
back, which is the one mistake this list has to catch.
"""


def _keys(value: object) -> set[str]:
    """Every key the JSON value `value` holds, at any depth."""
    if isinstance(value, dict):
        entries = cast("dict[str, object]", value)
        return set(entries) | {key for inner in entries.values() for key in _keys(inner)}
    if isinstance(value, list):
        return {key for inner in cast("list[object]", value) for key in _keys(inner)}
    return set()


def test_a_public_route_serves_no_operator_field_however_much_is_explained() -> None:
    """The explanation an operator asks for is what a booking link's visitor must not see.

    ``{"explain": {"limit": 1000}}`` asks the engine to report every start it did not
    offer, each with the participant, the block and the rule that kept it out of the
    list, and every offer says which hosts could fill each term and which were
    chosen. A visitor needs the offers and nothing of that, so the public route
    serves :func:`~opportune.public_response`'s projection. The operator route is
    compared in the same test: every field the projection drops is present there,
    which is what proves the projection — and not the request — removed it.
    """
    app = create_app()
    with TestClient(app) as client:
        public = client.post("/availability/public", json=PUBLIC_EXPLAINED)
        operator = client.post("/availability", json=PUBLIC_EXPLAINED)

    assert public.status_code == 200, public.text
    assert operator.status_code == 200, operator.text
    leaked = _keys(public.json()) & OPERATOR_FIELDS
    assert not leaked, f"a public answer carries the operator's own fields: {sorted(leaked)}"
    assert OPERATOR_FIELDS <= _keys(operator.json()), (
        "the operator route reports every one of these, so the request did ask for them"
    )

    body = public.json()
    assert body["offers"], "the visitor is still offered the times"
    assert set(body) == {"dates", "meta", "offers", "truncated"}
    assert set(body["offers"][0]) == {"events", "flags"}
    assert set(body["offers"][0]["events"][0]) == {
        "display_date",
        "end",
        "event_date",
        "part",
        "start",
    }


def test_a_public_route_projects_a_stored_answer_document_without_operator_fields() -> None:
    """A route serving a cached answer projects the document as stored.

    A route that caches the engine's answer as JSON hands the helper a mapping,
    not the model it was handed the first time, so the projection must be the
    same one the typed call returns — and no operator field may come back with
    it merely because the fields passed through a store.
    """
    app = create_app()
    with TestClient(app) as client:
        cached = client.post("/availability/cached", json=PUBLIC_EXPLAINED)
        typed = client.post("/availability/public", json=PUBLIC_EXPLAINED)

    assert cached.status_code == 200, cached.text
    assert cached.json() == typed.json(), "the stored document projects as the model does"
    leaked = _keys(cached.json()) & OPERATOR_FIELDS
    assert not leaked, f"a public answer carries the operator's own fields: {sorted(leaked)}"


def test_a_public_route_hands_back_the_cursor_that_fetches_the_next_page() -> None:
    """Pagination is a loop a visitor's client runs against the served routes.

    A truncated public answer carries ``next_cursor`` — a field the visitor acts
    on, so the projection keeps it — and sending it back in the next body resumes
    the search: the two pages together hold every start exactly once, and the last
    one says the list is whole. The typed operator route paginates the same way,
    so a cursor is not something only the projection happens to serve.
    """
    app = create_app()
    limited = {**PUBLIC_EXPLAINED, "limit": 1}
    with TestClient(app) as client:
        whole = client.post("/availability/public", json=PUBLIC_EXPLAINED).json()
        pages: list[dict[str, Any]] = []
        document: dict[str, Any] | None = None
        while document is None or document.get("next_cursor"):
            cursor = document["next_cursor"] if document else None
            page: dict[str, Any] = client.post(
                "/availability/public", json={**limited, "cursor": cursor}
            ).json()
            pages.append(page)
            assert len(pages) < 10, "the cursor walk did not end"
            document = page
        typed = client.post(
            "/availability",
            json={**limited, "cursor": pages[0]["next_cursor"]},
        )

    assert len(pages) > 1, "the fixture offers more than one page"
    first_page, last_page = pages[0], pages[-1]
    assert first_page["truncated"] is True
    assert first_page["next_cursor"], "the visitor is told there is a next page"
    assert set(first_page) == {"dates", "meta", "next_cursor", "offers", "truncated"}, (
        "the cursor is served beside the fields a visitor reads"
    )

    assert last_page["truncated"] is False
    assert "next_cursor" not in last_page, "a whole list names no next page"
    starts = [offer["events"][0]["start"] for page in pages for offer in page["offers"]]
    assert starts == sorted(set(starts)), "no start repeats across the pages"
    assert starts == [offer["events"][0]["start"] for offer in whole["offers"]], (
        "the pages concatenate to the unpaginated answer"
    )

    assert typed.status_code == 200, typed.text
    assert [offer["events"][0]["start"] for offer in typed.json()["offers"]] == [
        offer["events"][0]["start"] for offer in pages[1]["offers"]
    ], "the operator route resumes the cursor on the same page the visitor's did"


def test_a_bad_cursor_is_answered_the_envelope_at_its_field() -> None:
    """A cursor that is not canonical is refused where the client wrote it.

    A truncated answer's ``next_cursor`` is an opaque token a client sends back
    verbatim; a non-canonical one is the engine's ``invalid_cursor`` at
    ``/cursor``, served as the one envelope the routes declare.
    """
    app = create_app()
    with TestClient(app) as client:
        answer = client.post("/availability", json={**REQUEST, "cursor": "!!not-base64url!!"})

    assert answer.status_code == 422, answer.text
    body = answer.json()
    assert body["code"] == "invalid_request", body
    assert [(finding["code"], finding["path"]) for finding in findings(answer)] == [
        ("invalid_cursor", "/cursor")
    ]


def test_a_stored_answer_whose_cursor_is_not_text_is_answered_the_server_failure() -> None:
    """A cache that held a non-string ``next_cursor`` serves the envelope, not a traceback.

    The stored document is the app's own data, so a cursor this package cannot
    read is the package's ``invalid_argument`` rejection — the same failure the
    other unreadable stored documents are served as.
    """
    app = create_app()
    with TestClient(app) as client:
        assert client.post("/availability/cached", json=PUBLIC_EXPLAINED).status_code == 200
        stored = json.loads(app.state.cached_answer)
        stored["next_cursor"] = 7
        app.state.cached_answer = json.dumps(stored)
        answer = client.post("/availability/cached", json=PUBLIC_EXPLAINED)

    assert answer.status_code == 500, answer.text
    assert answer.json() == {"code": "internal_error", "message": "the request could not be served"}


def test_a_public_route_answers_the_envelope_for_a_stored_document_it_cannot_read() -> None:
    """A stored document an older deployment wrote under another shape is the app's data.

    A cache holds the engine's text from whenever it was written, so a route can
    hand the helper a document whose shape this build's models no longer
    describe. Before the helpers read mappings that raised a bare
    ``AttributeError`` and escaped as a 500 traceback; now the package's own
    rejection reaches the handler, which answers the failure the classification
    in :mod:`opportune.errors` gives a stored document — a server failure that
    says neither the message nor a field of the store.
    """
    app = create_app()
    with TestClient(app) as client:
        assert client.post("/availability/cached", json=PUBLIC_EXPLAINED).status_code == 200
        stored = json.loads(app.state.cached_answer)
        del stored["offers"]
        app.state.cached_answer = json.dumps(stored)
        answer = client.post("/availability/cached", json=PUBLIC_EXPLAINED)

    # An escaping AttributeError would propagate out of the TestClient rather
    # than arrive as this body: the handler served the package's rejection.
    assert answer.status_code == 500, answer.text
    assert answer.json() == {"code": "internal_error", "message": "the request could not be served"}
    assert "offers" not in answer.text, "the store's own fields stay out of the answer"


def test_a_public_confirmation_serves_the_verdict_without_why_it_failed() -> None:
    """A failed confirmation's reasons name the policies and the other participants."""
    proposal = {"events": [{"part": "main", "start": "2027-03-09T16:00Z", "assignment": [["ana"]]}]}
    app = create_app()
    with TestClient(app) as client:
        public = client.post(
            "/check-slot/public", json={"request": EXPLAINED, "proposal": proposal}
        )
        operator = client.post("/check-slot", json={"request": EXPLAINED, "proposal": proposal})

    assert public.status_code == 200, public.text
    assert operator.status_code == 200, operator.text
    assert operator.json()["valid"] is False
    assert operator.json()["reasons"], "the operator learns why the booking is refused"

    body = public.json()
    assert set(body) == {"flags", "meta", "valid"}
    assert body["valid"] is False, "the visitor still learns the booking cannot be made"
