"""Engine limits, offer/exclusion truncation, and cursor pagination across call shapes."""

import asyncio
import json

import pytest
from pydantic import ValidationError

from opportune import (
    Engine,
    Explain,
    Limits,
    OpportuneError,
    Participant,
    Request,
    Requirement,
    Response,
    default_limits,
    find_availability,
    find_availability_json,
    limits_with,
    person,
    presets,
    public_response,
    single_goal,
    with_updates,
)


def _four_slot_request() -> Request:
    """A request whose empty two-hour window offers four half-hour slots."""
    return Request(
        now="2027-06-14T08:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T09:00Z", "2027-06-14T11:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
    )


def _paged(engine: Engine, request: Request) -> list[Response]:
    """Every page of `request`'s answer, following the engine's own cursors."""
    pages: list[Response] = []
    while True:
        cursor = pages[-1].next_cursor if pages else None
        pages.append(engine.find_availability(request.model_copy(update={"cursor": cursor})))
        if pages[-1].next_cursor is None:
            return pages
        assert len(pages) < 10, "the walk did not end"


def test_the_default_limits_are_the_engines_own_and_override_cleanly() -> None:
    """The reading of §10 defaults is the engine's, and an override reaches it."""
    defaults = default_limits()
    assert defaults.model_dump() == {
        "max_participants": 500,
        "max_blocks_per_participant": 10_000,
        "max_search_window_days": 92,
        "max_candidate_starts": 100_000,
        "max_explain_limit": 10_000,
        "max_rules": 2_500,
        "max_occurrences": 50_000,
        "max_requirement_slots": 64,
        "max_duration_minutes": 10_080,
        "max_zone_periods_per_participant": 1_000,
    }

    overridden = limits_with(max_search_window_days=120)
    assert isinstance(overridden, Limits)
    assert overridden.max_search_window_days == 120
    assert overridden.max_participants == defaults.max_participants

    assert with_updates(defaults, max_explain_limit=1).max_explain_limit == 1

    with pytest.raises(ValidationError):
        limits_with(max_participants=-1)
    with pytest.raises(ValidationError):
        limits_with(no_such_limit=1)

    # The override is a document the native engine parses, not only a model: an
    # engine built from it enforces the window it names.
    narrow = Engine(limits=limits_with(max_search_window_days=1))
    with pytest.raises(OpportuneError) as raised:
        narrow.find_availability(
            Request(
                now="2027-06-14T08:00Z",
                goal=single_goal(
                    "30m",
                    Requirement(all=[person("ana")]),
                    zone="UTC",
                    search_window=("2027-06-14T08:00Z", "2027-06-18T08:00Z"),
                ),
                participants=[Participant(id="ana", zone="UTC", calendar=[])],
            )
        )
    assert [(finding.code, finding.path) for finding in raised.value.errors] == [
        ("search_window_limit", "/goal/search_window")
    ]


def test_an_offer_limit_truncates_the_list_and_an_explain_limit_the_exclusions() -> None:
    """Reaching a limit truncates; it is not a validation error (§10)."""
    request = Request(
        now="2027-06-14T08:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T08:00Z", "2027-06-14T13:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
        rules=[presets.business_hours("mon-sun", "09:00-12:00")],
        limit=2,
    )

    truncated = find_availability(request)
    assert len(truncated.offers) == 2
    assert truncated.truncated is True
    assert truncated.dates[0].offers == 6, "the date still reports every offer it had"

    explained = find_availability(with_updates(request, limit=None, explain=Explain(limit=1)))
    assert len(explained.offers) == 6
    assert len(explained.excluded) == 1
    assert explained.excluded_truncated is True


def test_pagination_walks_every_page_and_keeps_the_window_whole() -> None:
    """Following ``next_cursor`` collects exactly the unpaginated answer's offers.

    The cursor is the engine's own resume point, so a caller never shifts the
    search window to page: every page reports the whole window's ``dates`` — the
    counts a visitor reads as availability — and the pages concatenate to the
    answer the same request gives without a limit.
    """
    engine = Engine()
    limited = _four_slot_request().model_copy(update={"limit": 2})
    whole = engine.find_availability(_four_slot_request())

    pages = _paged(engine, limited)

    assert len(pages) == 2, "four slots two at a time fill two pages"
    assert [offer.events[0].start for offer in pages[0].offers + pages[1].offers] == [
        offer.events[0].start for offer in whole.offers
    ], "the pages concatenate to the unpaginated answer"
    assert pages[0].truncated and pages[0].next_cursor is not None
    assert pages[1].truncated is False and pages[1].next_cursor is None, (
        "the last page says the list is whole"
    )
    assert all(page.dates == whole.dates for page in pages), (
        "every page reports the whole window's dates, not its own"
    )


def test_pagination_is_the_same_answer_over_every_call_shape() -> None:
    """Sync, async, raw JSON and the free function answer one request identically.

    The async call is the one an ``async def`` route awaits and the ``_json`` call
    the one a raw route serves, so a cursor read out of one shape must resume in
    another: a page fetched one way continues exactly where the last one ended.
    """
    engine = Engine()
    request = _four_slot_request().model_copy(update={"limit": 2})

    sync = engine.find_availability(request)
    assert asyncio.run(engine.find_availability_async(request)).model_dump_json() == (
        sync.model_dump_json()
    ), "the async call serves the same page"
    assert Response.model_validate_json(engine.find_availability_json(request)) == sync, (
        "the raw document is the same answer"
    )
    assert find_availability(request) == sync, "the free function serves the same answer"
    assert find_availability_json(request) == engine.find_availability_json(request), (
        "the free raw call serves the same document"
    )

    resumed = request.model_copy(update={"cursor": sync.next_cursor})
    assert sync.next_cursor is not None, "the fixture is truncated"
    next_page = asyncio.run(engine.find_availability_async(resumed))
    assert [offer.events[0].start for offer in next_page.offers] == [
        offer.events[0].start for offer in _paged(engine, request)[1].offers
    ], "a cursor read out of one shape resumes in another"
    assert Response.model_validate_json(engine.find_availability_json(resumed)) == next_page, (
        "the raw JSON call resumes onto the same second page"
    )


def test_the_projection_hands_back_the_cursor_that_resumes_the_search() -> None:
    """A truncated answer's cursor survives the projection; a whole one's does not.

    ``next_cursor`` is one of the fields a visitor acts on — the next page is
    fetched with it — so the projection keeps it, exactly as the answer wrote it
    and however the answer reached the helper: as the engine's model or as the
    document a cache holds.
    """
    engine = Engine()
    limited = _four_slot_request().model_copy(update={"limit": 2})
    page = engine.find_availability(limited)
    projected = public_response(page)

    assert page.next_cursor is not None, "the fixture is truncated"
    assert projected.next_cursor == page.next_cursor
    last = engine.find_availability(limited.model_copy(update={"cursor": page.next_cursor}))
    assert public_response(last).next_cursor is None, "the last page offers nothing to resume"

    stored = json.loads(page.model_dump_json(by_alias=True, exclude_none=True))
    assert public_response(stored) == projected, "the stored document projects identically"

    whole_stored = json.loads(last.model_dump_json(by_alias=True, exclude_none=True))
    whole_stored["next_cursor"] = None
    assert public_response(whole_stored).next_cursor is None, (
        "a stored whole answer may spell its absent cursor as null"
    )


@pytest.mark.parametrize("malformed", [7, b"djE6MzAyMTY2OTE"], ids=["number", "bytes"])
def test_a_stored_answer_whose_cursor_is_not_text_is_refused(malformed: object) -> None:
    """A mapping whose ``next_cursor`` is not a string is a defect, not a cursor.

    A cache holds whatever was written to it, and a document that carries a number
    or bytes where the engine writes text would hand a route's visitor a cursor no
    page accepts. The helper refuses the value at its mapping boundary rather than
    letting Pydantic coerce bytes into a cursor the caller did not write.
    """
    page = Engine().find_availability(_four_slot_request().model_copy(update={"limit": 2}))
    stored = json.loads(page.model_dump_json(by_alias=True, exclude_none=True))
    stored["next_cursor"] = malformed

    with pytest.raises(OpportuneError) as raised:
        public_response(stored)

    assert raised.value.code == "invalid_argument"
    assert "next_cursor" in raised.value.message


def test_a_model_built_without_validation_whose_cursor_is_not_text_is_refused() -> None:
    """A model constructed from stored data gets the same rejection as a mapping.

    ``model_copy`` deliberately skips Pydantic validation, so a migration can
    produce a ``Response`` whose cursor is not text. The public projection must not
    leak the raw ``ValidationError`` its own model would raise for that document.
    """
    page = Engine().find_availability(_four_slot_request().model_copy(update={"limit": 2}))
    stored = page.model_copy(update={"next_cursor": 7})

    with pytest.raises(OpportuneError) as raised:
        public_response(stored)

    assert raised.value.code == "invalid_argument"
    assert "next_cursor" in raised.value.message


def test_an_invalid_cursor_is_rejected_at_its_field_wherever_it_is_sent() -> None:
    """A cursor the engine cannot read is the request's finding, at ``/cursor``.

    The pointer is the field the client wrote, the code is the engine's stable one,
    and the rejection is the same whether the document reaches the search or only
    the static pass — a caller paging cannot be told less than where to correct.
    """
    engine = Engine()
    request = _four_slot_request().model_copy(update={"cursor": "!!not-base64url!!"})

    with pytest.raises(OpportuneError) as raised:
        engine.find_availability(request)
    assert [(finding.code, finding.path) for finding in raised.value.errors] == [
        ("invalid_cursor", "/cursor")
    ]

    checked = engine.validate(request)
    assert [(finding.code, finding.path) for finding in checked.errors] == [
        ("invalid_cursor", "/cursor")
    ]
