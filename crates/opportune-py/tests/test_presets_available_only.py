"""Stated-availability preset (`presets.available_only`) behaviour and instant bounds."""

import pytest

import opportune
from opportune import (
    Explain,
    IdsSelector,
    OpportuneError,
    Participant,
    Request,
    Requirement,
    WindowRule,
    find_availability,
    offer_start,
    person,
    presets,
    single_goal,
    validate,
)
from tests.scheduling_helpers import reasons_at


def test_u20_the_available_only_preset_limits_the_attendee_to_the_stated_spans() -> None:
    candidate, availability = presets.available_only(
        "cand",
        [
            ("2027-06-14T14:00Z", "2027-06-14T15:00Z"),
            ("2027-06-14T15:30Z", "2027-06-14T16:30Z"),
        ],
    )
    request = Request(
        now="2027-06-14T00:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T13:00Z", "2027-06-14T17:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[]), candidate],
        rules=[availability],
        explain=Explain(limit=100),
    )

    response = find_availability(request)

    assert [offer_start(offer) for offer in response.offers] == [
        "2027-06-14T14:00Z",
        "2027-06-14T14:30Z",
        "2027-06-14T15:30Z",
        "2027-06-14T16:00Z",
    ]
    assert ("cand", "outside_window", "available_only:cand") in reasons_at(
        response, "2027-06-14T15:00Z"
    )


def test_available_only_coalesces_spans_and_splits_them_at_utc_midnight() -> None:
    candidate, availability = presets.available_only(
        "cand",
        [
            ("2027-06-14T23:30Z", "2027-06-15T00:30Z"),
            ("2027-06-15T00:30Z", "2027-06-15T01:00Z"),
        ],
    )

    assert isinstance(availability, WindowRule)
    assert availability.who == IdsSelector(ids=["cand"]), "the window binds only the attendee"
    assert availability.params.dates == {
        "2027-06-14": ["23:30-24:00"],
        "2027-06-15": ["00:00-01:00"],
    }, "one coalesced span, split at UTC midnight, the first half ending 24:00"

    request = Request(
        now="2027-06-14T00:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T23:00Z", "2027-06-15T01:30Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[]), candidate],
        rules=[availability],
    )

    assert [offer_start(offer) for offer in find_availability(request).offers] == [
        "2027-06-14T23:30Z",
        "2027-06-15T00:00Z",
        "2027-06-15T00:30Z",
    ]


def test_available_only_refuses_an_id_or_rule_id_that_is_not_text() -> None:
    """Stated availability names an attendee and a rule, both by text.

    The preset builds the attendee and the rule it returns, so a value outside the
    schema is the package's rejection rather than the model's ``ValidationError``
    escaping a caller's handler for it.
    """
    spans = [("2027-06-14T09:00Z", "2027-06-14T10:00Z")]

    for call in (
        lambda: presets.available_only(5, spans),  # pyright: ignore[reportArgumentType]
        lambda: presets.available_only("ana", spans, rule_id=5),  # pyright: ignore[reportArgumentType]
    ):
        with pytest.raises(OpportuneError) as raised:
            call()
        assert raised.value.code == "invalid_argument", raised.value.message
        assert "id" in raised.value.message, raised.value.message

    attendee, rule = presets.available_only("ana", spans)
    assert (attendee.id, rule.id) == ("ana", "available_only:ana")


def test_available_only_refuses_a_stated_instant_outside_the_engine_range() -> None:
    """A stated span endpoint outside the instants the engine holds is the
    package's ``invalid_argument``, not a dated window the engine never matches.

    The preset writes a stated availability as dated windows over UTC days, so a
    span in 1900 once produced a rule that validated clean, warned
    ``no_candidate_in_window`` and matched no offer — a caller error dressed up as
    an empty calendar. The endpoints must be instants the engine holds, so both
    ends are bounded inclusively: exactly ``1975-01-01T00:00Z`` or
    ``2100-01-01T00:00Z`` is accepted, one minute past either is refused, and the
    refusal comes before any date key is written.
    """
    rejections = (
        (("1900-06-01T00:00Z", "1900-06-01T02:00Z"), "1900-06-01T00:00Z"),
        (("1974-12-31T23:59Z", "2027-06-14T10:00Z"), "1974-12-31T23:59Z"),
        (("2027-06-14T09:00Z", "2100-01-01T00:01Z"), "2100-01-01T00:01Z"),
    )
    for span, instant in rejections:
        with pytest.raises(OpportuneError) as raised:
            presets.available_only("cand", [span])
        assert raised.value.code == "invalid_argument", raised.value.message
        assert instant in raised.value.message, raised.value.message
        assert "1975-01-01T00:00Z..=2100-01-01T00:00Z" in raised.value.message, raised.value.message

    for boundary, span in (
        ("1975-01-01T00:00Z", ("1975-01-01T00:00Z", "1975-01-01T02:00Z")),
        ("2100-01-01T00:00Z", ("2099-12-31T22:00Z", "2100-01-01T00:00Z")),
    ):
        _, rule = presets.available_only("cand", [span])
        assert isinstance(rule, WindowRule)
        assert rule.params.dates, f"the inclusive endpoint {boundary} is accepted"


def test_an_available_only_span_inside_the_engine_range_validates_and_offers() -> None:
    """A span inside the supported range still validates clean and matches.

    The stated availability sits inside the search window, so the engine's own
    reading of the window — not a boundary tolerance — decides what is bookable.
    The spans that touch either endpoint have their own test below.
    """
    candidate, availability = presets.available_only(
        "cand", [("2027-06-14T14:00Z", "2027-06-14T16:00Z")]
    )
    request = Request(
        now="2027-06-14T00:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T13:00Z", "2027-06-14T17:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[]), candidate],
        rules=[availability],
        explain=Explain(limit=100),
    )

    diagnostics = opportune.validate(request)
    assert diagnostics.errors == []
    assert diagnostics.warnings == [], (
        "the stated availability is inside the search window, so it is never the "
        "no_candidate_in_window warning an inert rule reads as"
    )
    response = find_availability(request)
    assert [offer_start(offer) for offer in response.offers] == [
        "2027-06-14T14:00Z",
        "2027-06-14T14:30Z",
        "2027-06-14T15:00Z",
        "2027-06-14T15:30Z",
    ]


def test_an_available_only_endpoint_is_the_instant_it_names_not_the_date_it_writes() -> None:
    """A span endpoint is the instant it spells, in whatever offset it is written.

    The engine holds instants, so the range must read the instant an endpoint names
    rather than the civil date on its face: ``1974-12-31T19:00-05:00`` is
    ``1975-01-01T00:00Z`` and is accepted, while ``1975-01-01T00:59+01:00`` is a
    minute before the range and is refused although its date reads 1975. Judging the
    date instead would accept a span naming an instant no `Instant` covers — writing
    the inert rule this guard exists to refuse — and refuse one that is in range.
    """
    candidate, availability = presets.available_only(
        "cand", [("1974-12-31T19:00-05:00", "1975-01-01T02:00Z")]
    )
    assert availability.params.dates == {"1975-01-01": ["00:00-02:00"]}, (
        "the offset spelling of the earliest instant is in range"
    )

    request = Request(
        now="1975-01-01T00:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("1975-01-01T00:00Z", "1975-01-01T04:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[]), candidate],
        rules=[availability],
        explain=Explain(limit=100),
    )
    assert validate(request).errors == [], "the engine reads the window at its own earliest instant"

    for span, instant in (
        (("1975-01-01T00:59+01:00", "1975-01-02T00:00Z"), "1975-01-01T00:59+01:00"),
        (("2099-12-31T00:00Z", "2099-12-31T20:00-05:00"), "2099-12-31T20:00-05:00"),
    ):
        with pytest.raises(OpportuneError) as raised:
            presets.available_only("cand", [span])
        assert raised.value.code == "invalid_argument", raised.value.message
        assert instant in raised.value.message, raised.value.message
        assert "1975-01-01T00:00Z..=2100-01-01T00:00Z" in raised.value.message, raised.value.message


def test_an_available_only_span_at_either_end_of_the_engine_range_is_bookable() -> None:
    """The inclusive endpoints are instants the engine holds, not merely accepted text.

    The range is the engine's own, so a span touching ``1975-01-01T00:00Z`` or ending
    at ``2100-01-01T00:00Z`` writes a window the engine reads and offers from, with no
    ``no_candidate_in_window`` warning — the accepted boundary is not the inert rule
    one minute outside it would be.
    """
    boundary_requests = (
        (
            ("1975-01-01T00:00Z", "1975-01-01T01:00Z"),
            "1975-01-01T00:00Z",
            ("1975-01-01T00:00Z", "1975-01-01T02:00Z"),
            ["1975-01-01T00:00Z", "1975-01-01T00:30Z"],
        ),
        (
            ("2099-12-31T23:00Z", "2100-01-01T00:00Z"),
            "2099-12-31T00:00Z",
            ("2099-12-31T22:00Z", "2100-01-01T00:00Z"),
            ["2099-12-31T23:00Z", "2099-12-31T23:30Z"],
        ),
    )
    for span, now, window, expected in boundary_requests:
        candidate, availability = presets.available_only("cand", [span])
        request = Request(
            now=now,
            goal=single_goal(
                "30m",
                Requirement(all=[person("ana")]),
                zone="UTC",
                search_window=window,
            ),
            participants=[Participant(id="ana", zone="UTC", calendar=[]), candidate],
            rules=[availability],
            explain=Explain(limit=100),
        )

        diagnostics = validate(request)
        assert diagnostics.errors == [], span
        assert diagnostics.warnings == [], span
        assert [offer_start(offer) for offer in find_availability(request).offers] == expected, span


def test_an_available_only_endpoint_accepts_the_lower_case_rfc_3339_spelling() -> None:
    """RFC 3339 lets the separator and the UTC designator be lower case.

    ``2027-06-14t09:00z`` is the instant ``2027-06-14T09:00Z`` names, so it writes the
    window the TypeScript ``availableOnly`` writes for the same spelling rather than being
    refused as text that is not an instant. Folding the spelling changes nothing else: the
    range still reads the instant, a lower-case endpoint outside it is still refused with
    the range named, and the message echoes the spelling the caller wrote.
    """
    _, upper = presets.available_only("cand", [("2027-06-14T09:00Z", "2027-06-14T11:30Z")])
    _, lower = presets.available_only("cand", [("2027-06-14t09:00z", "2027-06-14t11:30z")])
    _, offset = presets.available_only("cand", [("2027-06-14t09:00+00:00", "2027-06-14T11:30Z")])
    assert upper.params.dates == {"2027-06-14": ["09:00-11:30"]}
    assert lower.params.dates == upper.params.dates, "the lower-case spelling is the same instant"
    assert offset.params.dates == upper.params.dates

    with pytest.raises(OpportuneError) as raised:
        presets.available_only("cand", [("1900-06-01t00:00z", "1900-06-01T02:00Z")])
    assert raised.value.code == "invalid_argument", raised.value.message
    assert "`1900-06-01t00:00z`" in raised.value.message, raised.value.message
    assert "1975-01-01T00:00Z..=2100-01-01T00:00Z" in raised.value.message, raised.value.message


def test_available_only_for_two_attendees_composes_in_one_request() -> None:
    """The attendee decides the rule ID, so a second attendee is a second rule."""
    # Each attendee states different availability, so the offers are the
    # intersection: either rule alone would offer a start the other forbids.
    ana, ana_availability = presets.available_only(
        "ana", [("2027-06-14T10:00Z", "2027-06-14T11:00Z")]
    )
    bob, bob_availability = presets.available_only(
        "bob", [("2027-06-14T10:30Z", "2027-06-14T11:30Z")]
    )
    assert (ana_availability.id, bob_availability.id) == (
        "available_only:ana",
        "available_only:bob",
    )

    renamed = presets.available_only(
        "cy", [("2027-06-14T10:00Z", "2027-06-14T11:00Z")], rule_id="cy_available"
    )[1]
    assert renamed.id == "cy_available", "an explicit ID still wins"

    request = Request(
        now="2027-06-14T00:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("xx")]),
            zone="UTC",
            search_window=("2027-06-14T09:00Z", "2027-06-14T12:00Z"),
        ),
        participants=[Participant(id="xx", zone="UTC", calendar=[]), ana, bob],
        rules=[ana_availability, bob_availability],
    )

    assert validate(request).errors == [], "two attendees' availability does not collide"
    assert [offer_start(offer) for offer in find_availability(request).offers] == [
        "2027-06-14T10:30Z"
    ], "both attendees' stated availability is in force, not just one of them"


def test_available_only_rejects_non_rfc3339_and_sub_minute_utc_offsets() -> None:
    """Strict RFC 3339 parsing rejects ISO week dates, basic forms, space separators,
    and sub-minute UTC offsets instead of silently flooring them."""
    for bad_instant in (
        "2027-W24-1T09:00Z",
        "20270614T0900Z",
        "2027-06-14 09:00Z",
        "2027-06-14T09:00:00+00:00:30",
        "2027-06-14T09:00:00.000001Z",
    ):
        with pytest.raises(OpportuneError) as raised:
            presets.available_only("cand", [(bad_instant, "2027-06-14T10:00Z")])
        assert raised.value.code == "invalid_argument", bad_instant
