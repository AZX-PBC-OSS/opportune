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
    offer_end,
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
            "eligible": [["ana"]],
            "end": "2027-06-14T10:00Z",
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

    for accessor in (offer_start, offer_end):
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
                eligible=[["bob"]],
                end="2027-03-08T21:00Z",
                part="visit",
                reserve=[to_the_visit],
                start="2027-03-08T20:55Z",
            ),
            OfferEvent(
                assignment=[["ana"]],
                eligible=[["ana"]],
                end="2027-03-08T21:50Z",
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
    assert offer_assigned_hosts(OFFER_DOCUMENT) == offer_assigned_hosts(typed) == ["ana"]
    assert offer_calendar_unknown(OFFER_DOCUMENT) is True
    assert offer_reserve(OFFER_DOCUMENT) == offer_reserve(typed) == []
    assert offer_to_proposal(OFFER_DOCUMENT) == offer_to_proposal(typed)
    assert offer_to_proposal(OFFER_DOCUMENT).events[0].start == "2027-06-14T09:30Z"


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
