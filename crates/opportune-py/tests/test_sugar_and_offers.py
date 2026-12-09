"""Single-part sugar helpers (`person`, `at_least`, `single_goal`) and offer accessors."""

import pytest
from pydantic import ValidationError

from opportune import (
    AtLeastTerm,
    Grid,
    IdsSelector,
    Offer,
    OfferEvent,
    OpportuneError,
    Participant,
    ParticipantTravel,
    Request,
    Requirement,
    ReserveSpan,
    Travel,
    at_least,
    find_availability,
    offer_assigned_hosts,
    offer_calendar_unknown,
    offer_display_date,
    offer_end,
    offer_event_date,
    offer_reserve,
    offer_start,
    offer_to_proposal,
    person,
    presets,
    single_goal,
    validate,
    with_updates,
)

OFFER_DOCUMENT: dict[str, object] = {
    "events": [
        {
            "assignment": [["ana"]],
            "display_date": "2027-06-13",
            "eligible": [["ana"]],
            "end": "2027-06-14T10:00Z",
            "event_date": "2027-06-14",
            "part": "main",
            "reserve": [],
            "start": "2027-06-14T09:30Z",
        }
    ],
    "flags": ["calendar_unknown"],
}
"""One offer as the document a caller stores it as, rather than as the model."""


def test_a_sugar_selector_the_models_refuse_is_the_packages_error() -> None:
    """A sugar helper takes the mapping a document states, so it rejects one as a preset does.

    ``at_least`` accepted only a built selector before it took ``SelectorInput``, so a
    mapping it could not read was a ``pydantic.ValidationError`` raised out of the
    model — an exception an application's handler for this package's own error never
    sees, even though a raw mapping is a supported typed input path.
    """
    with pytest.raises(OpportuneError) as raised:
        at_least(1, {"idz": ["ana"]})

    assert raised.value.code == "invalid_argument", raised.value.message
    assert "`of`" in raised.value.message, raised.value.message
    assert raised.value.__cause__ is not None, "the model's finding stays attached"

    assert at_least(1, {"ids": ["ana"]}) == at_least(1, IdsSelector(ids=["ana"])), (
        "a mapping the models read is the selector it names"
    )
    assert at_least(1, True) == AtLeastTerm(at_least=1, of=True), (
        "`True` is the selector that names everyone, and it survives the wrapper"
    )


def test_an_offer_with_no_events_is_the_packages_error_not_an_index_error() -> None:
    """No engine answer is eventless, and a handler catches one exception for both."""
    empty = Offer(events=[], flags=[])

    for accessor in (offer_start, offer_end, offer_event_date, offer_display_date):
        with pytest.raises(OpportuneError) as raised:
            accessor(empty)
        assert raised.value.code == "invalid_argument"
        assert "no events" in raised.value.message

    assert offer_reserve(empty) == []
    assert offer_assigned_hosts(empty) == []


def test_offer_reserve_returns_the_travel_every_event_holds() -> None:
    """A multi-part offer holds travel per part, and the accessor flattens all of it.

    Reading only the first event's reserve would pass every single-part fixture
    while dropping the holds a caller writes for the later parts of one visit.
    """
    to_the_visit = ReserveSpan(
        kind="travel",
        participant="bob",
        span=("2027-03-08T20:30Z", "2027-03-08T20:55Z"),
    )
    to_the_follow_up = ReserveSpan(
        kind="travel",
        participant="ana",
        span=("2027-03-08T21:00Z", "2027-03-08T21:20Z"),
    )
    offer = Offer(
        events=[
            OfferEvent(
                assignment=[["bob"]],
                display_date="2027-03-08",
                eligible=[["bob"]],
                end="2027-03-08T21:00Z",
                event_date="2027-03-08",
                part="visit",
                reserve=[to_the_visit],
                start="2027-03-08T20:55Z",
            ),
            OfferEvent(
                assignment=[["ana"]],
                display_date="2027-03-09",
                eligible=[["ana"]],
                end="2027-03-08T21:50Z",
                event_date="2027-03-08",
                part="follow_up",
                reserve=[to_the_follow_up],
                start="2027-03-08T21:20Z",
            ),
        ],
        flags=[],
    )

    assert offer_reserve(offer) == [to_the_visit, to_the_follow_up], (
        "every event's holds, in the order the offer's events are in"
    )


def test_every_offer_accessor_reads_the_mapping_an_offer_is_stored_as() -> None:
    """An offer held in a JSON column is the argument, not one rebuilt by hand."""
    typed = Offer.model_validate(OFFER_DOCUMENT)

    assert offer_start(OFFER_DOCUMENT) == offer_start(typed) == "2027-06-14T09:30Z"
    assert offer_end(OFFER_DOCUMENT) == offer_end(typed) == "2027-06-14T10:00Z"
    assert offer_event_date(OFFER_DOCUMENT) == offer_event_date(typed) == "2027-06-14"
    assert offer_display_date(OFFER_DOCUMENT) == offer_display_date(typed) == "2027-06-13"
    assert offer_assigned_hosts(OFFER_DOCUMENT) == offer_assigned_hosts(typed) == ["ana"]
    assert offer_calendar_unknown(OFFER_DOCUMENT) is True
    assert offer_reserve(OFFER_DOCUMENT) == offer_reserve(typed) == []
    assert offer_to_proposal(OFFER_DOCUMENT) == offer_to_proposal(typed)
    assert offer_to_proposal(OFFER_DOCUMENT).events[0].start == "2027-06-14T09:30Z"


def test_offer_date_accessors_read_the_first_event_when_an_offer_has_more_than_one() -> None:
    first = Offer.model_validate(OFFER_DOCUMENT).events[0]
    later = first.model_copy(
        update={
            "part": "follow_up",
            "start": "2027-06-15T09:30Z",
            "end": "2027-06-15T10:00Z",
            "event_date": "2027-06-15",
            "display_date": "2027-06-14",
        }
    )
    offer = Offer(events=[first, later], flags=[])

    assert offer_event_date(offer) == "2027-06-14"
    assert offer_display_date(offer) == "2027-06-13"


@pytest.mark.parametrize("missing", ["event_date", "display_date"])
def test_offer_date_accessors_reject_a_stored_event_missing_a_date(missing: str) -> None:
    document = Offer.model_validate(OFFER_DOCUMENT).model_dump()
    document["events"][0].pop(missing)

    for accessor in (offer_event_date, offer_display_date):
        with pytest.raises(OpportuneError) as raised:
            accessor(document)
        assert raised.value.code == "invalid_argument"
        assert missing in raised.value.message


def test_offer_date_accessors_read_the_first_events_dates_in_each_zone() -> None:
    """A date accessor answers the first event's date in the zone it names.

    The page is shown in London while the host and the grid are in New York, so the
    window crosses London's midnight: a start after 23:00Z is still the 14th in New
    York and already the 15th in London, and the two accessors must answer
    differently. The display date is the date ``Response.dates`` counts the offer
    under, so grouping the offers by it reproduces the answer's own histogram.
    """
    request = Request(
        now="2027-06-14T20:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="America/New_York",
            display_zone="Europe/London",
            search_window=("2027-06-14T22:00Z", "2027-06-15T02:00Z"),
        ),
        participants=[Participant(id="ana", zone="America/New_York", calendar=[])],
    )
    response = find_availability(request)

    first = response.offers[0]
    assert offer_start(first) == "2027-06-14T22:00Z"
    assert offer_event_date(first) == "2027-06-14"
    assert offer_display_date(first) == "2027-06-14"

    after_midnight = next(
        offer for offer in response.offers if offer_start(offer) == "2027-06-14T23:00Z"
    )
    assert offer_event_date(after_midnight) == "2027-06-14"
    assert offer_display_date(after_midnight) == "2027-06-15"

    grouped = {
        entry.date: sum(1 for offer in response.offers if offer_display_date(offer) == entry.date)
        for entry in response.dates
    }
    assert grouped == {entry.date: entry.offers for entry in response.dates}, (
        "the offers grouped by their display date match the answer's date counts"
    )


@pytest.mark.parametrize(
    "offer",
    [{}, {"events": "x", "flags": []}, {"events": [5], "flags": []}, 5, None],
    ids=["empty", "events-not-a-list", "event-not-an-event", "not-a-document", "none"],
)
def test_an_offer_that_is_not_one_is_the_packages_rejection(offer: object) -> None:
    """A malformed offer is refused by every accessor, as this package's own error.

    The accessors read a returned model's fields, so a document that is not an offer —
    a column holding `{}`, a list where an event belongs — used to raise
    ``AttributeError`` or ``IndexError`` from this module's own code, which a handler
    written for ``OpportuneError`` never sees.
    """
    for accessor in (
        offer_start,
        offer_end,
        offer_event_date,
        offer_display_date,
        offer_assigned_hosts,
        offer_calendar_unknown,
        offer_reserve,
        offer_to_proposal,
    ):
        with pytest.raises(OpportuneError) as raised:
            accessor(offer)  # pyright: ignore[reportArgumentType]
        assert raised.value.code == "invalid_argument", raised.value.message
        assert "`offer`" in raised.value.message, raised.value.message
        assert raised.value.__cause__ is not None, "the model's finding stays attached"


def test_person_refuses_an_id_that_is_not_text() -> None:
    """A participant is named by text, and the model's refusal is this package's error."""
    for id in (5, None, ["ana"]):
        with pytest.raises(OpportuneError) as raised:
            person(id)  # pyright: ignore[reportArgumentType]
        assert raised.value.code == "invalid_argument", raised.value.message
        assert "`id`" in raised.value.message, raised.value.message
        assert type(id).__name__ in raised.value.message, raised.value.message

    assert person("ana").person == "ana"


def test_single_goal_carries_the_fields_a_real_booking_link_needs() -> None:
    """The display zone, grid, candidates, part ID, tags and travel reach the goal
    and the part, and every one of them still defaults when it is not named."""
    travel = Travel(
        before="15m",
        after="15m",
        by_participant={"ana": ParticipantTravel(before="30m", after="30m")},
    )
    goal = single_goal(
        "45m",
        Requirement(all=[person("ana")]),
        zone="Europe/London",
        search_window=("2027-06-14T08:00Z", "2027-06-15T08:00Z"),
        display_zone="America/New_York",
        grid={"step": "15m"},
        part_id="interview",
        tags=["interview/front-end"],
        travel=travel,
    )

    assert goal.display_zone == "America/New_York"
    assert goal.grid == Grid(step="15m")
    part = goal.parts[0]
    assert (part.id, part.tags, part.travel) == (
        "interview",
        ["interview/front-end"],
        travel,
    )

    request = Request(
        now="2027-06-14T08:00Z",
        goal=goal,
        participants=[Participant(id="ana", zone="Europe/London", calendar=[])],
    )
    assert validate(request).errors == []

    exact = single_goal(
        "30m",
        Requirement(all=[person("ana")]),
        zone="UTC",
        search_window=("2027-06-14T08:00Z", "2027-06-15T08:00Z"),
        candidates=["2027-06-14T09:00Z"],
    )
    assert exact.candidates == ["2027-06-14T09:00Z"]
    assert validate(with_updates(request, goal=exact)).errors == []

    plain = single_goal(
        "30m",
        Requirement(all=[person("ana")]),
        zone="UTC",
        search_window=("2027-06-14T08:00Z", "2027-06-15T08:00Z"),
    )
    assert (plain.display_zone, plain.grid, plain.candidates) == (None, None, None)
    assert (plain.parts[0].id, plain.parts[0].tags, plain.parts[0].travel) == (
        None,
        [],
        None,
    ), "omitting the new fields keeps the shapes the shortcut always built"


def test_single_goal_rejects_a_model_failure_as_the_packages_error() -> None:
    """A mapping the generated goal refuses is the package's rejection, not a
    ``ValidationError`` an application handler for ``OpportuneError`` misses."""
    with pytest.raises(OpportuneError) as raised:
        single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T08:00Z", "2027-06-15T08:00Z"),
            grid={"step": 5},
        )

    assert raised.value.code == "invalid_argument"
    assert isinstance(raised.value.__cause__, ValidationError)


def test_single_goal_reads_one_string_tag_or_candidate_as_one_value() -> None:
    """``str`` satisfies ``Sequence[str]``, so a caller holding one tag or one
    instant as a string type-checks; reading it as a sequence of characters would
    build a goal the caller never wrote — tag letters, and a ``when`` selector that
    names the tag silently stops applying to the part."""
    tagged = single_goal(
        "30m",
        Requirement(all=[person("ana")]),
        zone="UTC",
        search_window=("2027-06-14T08:00Z", "2027-06-14T12:00Z"),
        tags="interview",
    )
    assert tagged.parts[0].tags == ["interview"]

    request = Request(
        now="2027-06-14T08:00Z",
        goal=tagged,
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
        rules=[presets.business_hours("mon", "09:00-17:00", zone="UTC", when={"tag": "interview"})],
    )
    assert [offer_start(offer) for offer in find_availability(request).offers] == [
        "2027-06-14T09:00Z",
        "2027-06-14T09:30Z",
        "2027-06-14T10:00Z",
        "2027-06-14T10:30Z",
        "2027-06-14T11:00Z",
        "2027-06-14T11:30Z",
    ], "the rule scoped to the tag applies to the one-tag part"

    exact = single_goal(
        "30m",
        Requirement(all=[person("ana")]),
        zone="UTC",
        search_window=("2027-06-14T08:00Z", "2027-06-15T08:00Z"),
        candidates="2027-06-14T09:00Z",
    )
    assert exact.candidates == ["2027-06-14T09:00Z"]

    with pytest.raises(OpportuneError) as raised:
        single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T08:00Z", "2027-06-15T08:00Z"),
            tags=5,  # pyright: ignore[reportArgumentType]
        )
    assert raised.value.code == "invalid_argument"
    assert "`tags`" in raised.value.message
