"""Single-part sugar helpers (`person`, `at_least`, `single_goal`) and offer accessors."""

import pytest
from pydantic import ValidationError

from opportune import (
    AtLeastTerm,
    CalendarSpec,
    Engine,
    Explain,
    Grid,
    IdsSelector,
    Occurrence,
    Offer,
    OfferEvent,
    OpportuneError,
    Participant,
    ParticipantTravel,
    Proposal,
    ProposalEvent,
    Request,
    Requirement,
    ReserveSpan,
    SlotCheckGoal,
    SlotCheckRequest,
    Travel,
    at_least,
    find_availability,
    http_status_for_error,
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
    single_slot_goal,
    to_slot_check_request,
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


def test_single_slot_goal_carries_the_confirmation_fields_and_no_search_field() -> None:
    """The confirmation shortcut builds exactly what a one-part goal builds.

    Confirmation reads no search field, so the goal it builds states none: the ID,
    tags and travel reach the part, the zone reaches the goal, and the engine reads
    the goal the builder wrote.
    """
    travel = Travel(before="10m")
    goal = single_slot_goal(
        "45m",
        Requirement(all=[person("ana")]),
        zone="Europe/London",
        part_id="visit",
        tags="job/plumbing",
        travel=travel,
    )

    assert set(goal.model_dump()) == {"parts", "zone"}, "a confirmation goal states no search field"
    assert goal.zone == "Europe/London"
    part = goal.parts[0]
    assert (part.id, part.tags, part.travel, part.duration) == (
        "visit",
        ["job/plumbing"],
        travel,
        "45m",
    )

    checked = Engine().check_slot(
        SlotCheckRequest(
            now="2027-06-14T08:00Z",
            goal=goal,
            proposal=Proposal(
                events=[
                    ProposalEvent(part="visit", start="2027-06-14T09:00Z", assignment=[["ana"]])
                ]
            ),
            participants=[Participant(id="ana", zone="Europe/London", calendar=[])],
        )
    )
    assert checked.valid is True, checked.reasons

    plain = single_slot_goal("30m", Requirement(all=[person("ana")]), zone="UTC")
    assert (plain.parts[0].id, plain.parts[0].tags, plain.parts[0].travel) == (None, [], None), (
        "omitting the optional fields keeps the shapes the shortcut always built"
    )


def test_single_slot_goal_rejects_a_malformed_argument_as_the_packages_error() -> None:
    """A goal the generated models refuse is the package's rejection, not a
    ``ValidationError`` an application handler for ``OpportuneError`` misses."""
    with pytest.raises(OpportuneError) as raised:
        single_slot_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            tags=5,  # pyright: ignore[reportArgumentType]
        )
    assert raised.value.code == "invalid_argument"
    assert "`tags`" in raised.value.message
    assert isinstance(raised.value.__cause__, TypeError), "the reading that could not iterate stays"

    with pytest.raises(OpportuneError) as raised:
        single_slot_goal("30m", {"all": [{"idz": ["ana"]}]}, zone="UTC")
    assert raised.value.code == "invalid_argument"
    assert "not a term form" in raised.value.message, raised.value.message
    assert isinstance(raised.value.__cause__, ValidationError)


def test_to_slot_check_request_copies_the_confirmation_fields_and_drops_the_search_ones() -> None:
    """The projection is the confirmation document, not a second search request.

    The shared fields are copied as they are and every search-only field is left
    behind, so a route that holds the search request confirms an offer without
    restating the participants, rules, occurrences, excluded keys or calendars.
    """
    request = Request(
        now="2027-03-06T12:00Z",
        goal=single_goal(
            "60m",
            Requirement(all=[person("bob")]),
            zone="America/New_York",
            search_window=("2027-03-08T18:00Z", "2027-03-08T23:00Z"),
            display_zone="America/New_York",
            grid={"step": "15m"},
            part_id="visit",
            tags=["job/plumbing"],
        ),
        participants=[Participant(id="bob", zone="America/New_York", calendar=[])],
        rules=[presets.business_hours("mon-sat", "08:00-18:00")],
        calendars={"org": CalendarSpec(zone="America/New_York", working_days="mon-fri")},
        exclude_event_keys=["evt-rebooked"],
        weights={"bob": 3},
        limit=0,
        explain=Explain(limit=10),
        cursor="opaque",
    )
    proposal = Proposal(
        events=[ProposalEvent(part="visit", start="2027-03-08T20:55Z", assignment=[["bob"]])]
    )

    projected = to_slot_check_request(request, proposal)

    assert set(projected.model_dump(by_alias=True)) == {
        "calendars",
        "exclude_event_keys",
        "goal",
        "now",
        "occurrences",
        "participants",
        "proposal",
        "rules",
    }
    assert set(projected.goal.model_dump(by_alias=True)) == {"parts", "zone"}
    assert projected.now == request.now
    assert projected.goal.parts == request.goal.parts
    assert projected.goal.zone == request.goal.zone
    assert projected.participants == request.participants
    assert projected.rules == request.rules
    assert projected.calendars == request.calendars
    assert projected.exclude_event_keys == request.exclude_event_keys
    assert projected.proposal == proposal

    stored = request.model_dump(by_alias=True, exclude_none=True)
    assert to_slot_check_request(stored, proposal) == projected, (
        "the mapping a request is stored as projects the same way"
    )


def test_to_slot_check_request_confirms_what_the_bare_confirmation_does() -> None:
    """Search-only settings on the source request cannot change the verdict.

    The request here carries a grid *and* candidate starts, which the engine
    refuses as a search, plus the weights, limit, explanation and cursor it never
    reads. The confirmation projected from it answers exactly what a confirmation
    built from the shared fields alone answers: the same validity, reasons,
    warnings, flags and reserve spans.
    """
    engine = Engine()
    request = Request(
        now="2027-03-09T15:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-03-09T15:00Z", "2027-03-09T18:00Z"),
            display_zone="America/New_York",
            grid={"step": "15m"},
            candidates=["2027-03-09T15:00Z"],
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
        rules=[presets.cap_per_day({"tag": "interview"}, 2, rule_id="daily_limit")],
        weights={"ana": 2},
        limit=0,
        explain=Explain(limit=10),
        cursor="opaque",
    )
    proposal = Proposal(
        events=[ProposalEvent(part="main", start="2027-03-09T20:00Z", assignment=[["ana"]])]
    )
    bare = SlotCheckRequest(
        now=request.now,
        goal=SlotCheckGoal(parts=request.goal.parts, zone=request.goal.zone),
        proposal=proposal,
        participants=request.participants,
        rules=request.rules,
    )

    assert engine.validate(request).errors, "the search settings are a search the engine refuses"

    projected = engine.check_slot(to_slot_check_request(request, proposal))
    assert projected == engine.check_slot(bare)
    assert projected.valid is True, "no rule restricts this booking"
    assert [finding.code for finding in projected.warnings] == ["count_matches_no_part"], (
        "the warning about the unused cap survives the projection"
    )

    restricted = with_updates(request, rules=[presets.business_hours("mon-fri", "09:00-17:00")])
    refused = engine.check_slot(to_slot_check_request(restricted, proposal))
    assert refused.valid is False, "the restricted window refuses the evening start"
    assert refused == engine.check_slot(with_updates(bare, rules=restricted.rules)), (
        "a refused booking answers the same through both documents"
    )


def test_to_slot_check_request_preserves_occurrences_for_caps() -> None:
    """An existing booking still spends its cap after projection.

    The committed confirmation golden has no occurrences, so only a cap refusal
    proves this shared field reaches the engine rather than merely appearing in
    the projected model.
    """
    request = Request(
        now="2027-03-09T08:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-03-09T09:00Z", "2027-03-09T18:00Z"),
            tags=["interview"],
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
        rules=[presets.cap_per_day({"tag": "interview"}, 1, rule_id="daily_limit")],
        occurrences=[
            Occurrence(
                event_key="existing-interview",
                participants=["ana"],
                span=("2027-03-09T09:00Z", "2027-03-09T09:30Z"),
                tags=["interview"],
            )
        ],
    )
    proposal = Proposal(
        events=[ProposalEvent(part="main", start="2027-03-09T15:00Z", assignment=[["ana"]])]
    )

    checked = Engine().check_slot(to_slot_check_request(request, proposal))

    assert checked.valid is False
    assert [(reason.code, reason.rule) for reason in checked.reasons] == [
        ("cap_reached", "daily_limit")
    ]


def test_to_slot_check_request_refuses_a_document_it_cannot_project() -> None:
    """Malformed request and proposal inputs surface as 422 `invalid_request` rejections.

    Non-mappings are refused with no field findings, malformed mappings carry RFC 6901
    pointers and chain the underlying `ValidationError`, and discriminated-union rules
    strip Pydantic's internal arm tag from both `.errors` and `.message`.
    """
    request = Request(
        now="2027-03-09T15:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-03-09T15:00Z", "2027-03-09T18:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
    )
    proposal = Proposal(
        events=[ProposalEvent(part="main", start="2027-03-09T15:00Z", assignment=[["ana"]])]
    )

    for bad_request in (None, 5, "not a request"):
        with pytest.raises(OpportuneError) as raised:
            to_slot_check_request(bad_request, proposal)  # pyright: ignore[reportArgumentType]
        exc = raised.value
        assert exc.code == "invalid_request", repr(bad_request)
        assert http_status_for_error(exc) == 422
        assert exc.errors == []
        assert "neither a Request nor a mapping" in exc.message, exc.message

    for bad_proposal in (None, 5, "not a proposal"):
        with pytest.raises(OpportuneError) as raised:
            to_slot_check_request(request, bad_proposal)  # pyright: ignore[reportArgumentType]
        exc = raised.value
        assert exc.code == "invalid_request", repr(bad_proposal)
        assert http_status_for_error(exc) == 422
        assert exc.errors == []
        assert "neither a Proposal nor a mapping" in exc.message, exc.message

    for bad_mapping in ({}, {"now": request.now}):
        with pytest.raises(OpportuneError) as raised:
            to_slot_check_request(bad_mapping, proposal)
        exc = raised.value
        assert exc.code == "invalid_request", repr(bad_mapping)
        assert http_status_for_error(exc) == 422
        assert "the request is not a Request" in exc.message, exc.message
        assert exc.errors
        assert all(
            finding.path is not None and finding.path.startswith("/") for finding in exc.errors
        ), exc.errors
        assert isinstance(exc.__cause__, ValidationError)

    with pytest.raises(OpportuneError) as raised:
        to_slot_check_request(request, {"events": [{"part": "main"}]})
    exc = raised.value
    assert exc.code == "invalid_request"
    assert http_status_for_error(exc) == 422
    assert "the proposal is not a Proposal" in exc.message
    assert {finding.path for finding in exc.errors} == {
        "/events/0/assignment",
        "/events/0/start",
    }, exc.errors
    assert isinstance(exc.__cause__, ValidationError)

    malformed_window_request: dict[str, object] = {
        **request.model_dump(by_alias=True, exclude_none=True),
        "rules": [
            {
                "id": "hours",
                "kind": "window",
                "params": {"weekly": {"mon-fri": ["09:00-17:00"]}},
            }
        ],
    }
    with pytest.raises(OpportuneError) as raised:
        to_slot_check_request(malformed_window_request, proposal)
    exc = raised.value
    assert exc.code == "invalid_request"
    assert http_status_for_error(exc) == 422
    assert [finding.path for finding in exc.errors] == ["/rules/0/params/zone"], exc.errors
    assert "/rules/0/params/zone" in exc.message, exc.message
    assert "window" not in exc.message, exc.message
    assert all(
        finding.path is not None and "window" not in finding.path for finding in exc.errors
    ), exc.errors
    assert isinstance(exc.__cause__, ValidationError)
