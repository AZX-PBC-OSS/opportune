"""Rule presets (`business_hours`, `weekly_hours`, `dated_hours`, `buffers`, `horizon`,
`cap_per_*`, `min_notice`, `status_policy`) and their validation and scoping contracts."""

from collections.abc import Callable, Sequence

import pytest

from opportune import (
    Block,
    DateMax,
    DaysMax,
    DurationMax,
    Engine,
    Explain,
    Goal,
    Grid,
    IdsSelector,
    KindSelector,
    NotSelector,
    OpportuneError,
    Part,
    Participant,
    Request,
    Requirement,
    Rule,
    Selector,
    StatusPolicyEntry,
    StatusPolicyRule,
    TagSelector,
    at_least,
    find_availability,
    offer_start,
    person,
    presets,
    single_goal,
    validate,
    with_updates,
)
from tests.scheduling_helpers import block, reasons_at

U2_WEEKLY_HOURS = {
    "id": "weekly_hours",
    "kind": "window",
    "who": {"ids": ["ana"]},
    "when": {"tag": "interview"},
    "params": {
        "zone": "event",
        "weekly": {
            "mon": ["09:00-17:00"],
            "tue": ["09:00-12:00", "14:00-18:00"],
            "wed": ["09:00-17:00"],
            "thu": ["10:00-16:00"],
            "fri": ["22:00-02:00"],
        },
        "dates": {"2027-06-15": ["10:00-12:00"], "2027-12-25": []},
    },
}
"""The U2 schedule every binding writes from the same inputs, as one wire rule."""


def test_the_buffers_preset_holds_the_gap_after_an_existing_meeting() -> None:
    request = Request(
        now="2027-06-14T09:00Z",
        goal=Goal(
            zone="UTC",
            search_window=("2027-06-14T10:00Z", "2027-06-14T11:30Z"),
            grid=Grid(step="10m"),
            parts=[Part(duration="20m", requirement=Requirement(all=[person("ana")]))],
        ),
        participants=[
            Participant(
                id="ana",
                zone="UTC",
                calendar=[block(("2027-06-14T10:00Z", "2027-06-14T10:40Z"))],
            )
        ],
        rules=[presets.buffers()],
        explain=Explain(limit=100),
    )

    response = find_availability(request)

    assert offer_start(response.offers[0]) == "2027-06-14T10:50Z", "ten minutes clear first"
    assert ("ana", "clearance", "buffers") in reasons_at(response, "2027-06-14T10:40Z")


def test_buffers_min_gap_keeps_two_events_apart() -> None:
    """The least gap between two events holds even with no other buffer."""
    rule = presets.buffers("0m", "0m", min_gap="15m")
    assert rule.params.min_gap == "15m"

    request = Request(
        now="2027-06-14T08:00Z",
        goal=Goal(
            zone="UTC",
            search_window=("2027-06-14T10:30Z", "2027-06-14T12:00Z"),
            candidates=["2027-06-14T11:00Z", "2027-06-14T11:15Z"],
            parts=[Part(duration="30m", requirement=Requirement(all=[person("ana")]))],
        ),
        participants=[
            Participant(
                id="ana",
                zone="UTC",
                calendar=[block(("2027-06-14T10:05Z", "2027-06-14T11:00Z"))],
            )
        ],
        rules=[rule],
        explain=Explain(limit=100),
    )

    assert validate(request).errors == []
    response = find_availability(request)

    assert [offer_start(offer) for offer in response.offers] == ["2027-06-14T11:15Z"], (
        "five minutes after the meeting is too close; exactly fifteen is enough"
    )
    assert ("ana", "clearance", "buffers") in reasons_at(response, "2027-06-14T11:00Z")


def test_dated_hours_opens_a_booth_only_on_the_conference_dates() -> None:
    """A dated window is the whole window: a date it does not open is closed."""
    request = Request(
        now="2027-06-14T06:00Z",
        goal=Goal(
            zone="America/New_York",
            search_window=("2027-06-14T04:00Z", "2027-06-17T04:00Z"),
            parts=[Part(duration="30m", requirement=Requirement(all=[person("team")]))],
        ),
        participants=[Participant(id="team", zone="America/New_York", calendar=[])],
        rules=[
            presets.business_hours("mon-fri", "08:00-18:00", rule_id="hours"),
            presets.dated_hours(
                {
                    "2027-06-14": "10:00-16:00",
                    "2027-06-15": ["10:00-12:00", "13:00-16:00"],
                    "2027-06-16": [],
                },
                zone="event",
            ),
        ],
        explain=Explain(limit=100),
    )

    response = find_availability(request)

    assert [f"{entry.date}:{entry.offers}" for entry in response.dates] == [
        "2027-06-14:12",
        "2027-06-15:10",
        "2027-06-16:0",
    ], "the booth's two days, and the conference date its own hours leave closed"
    assert response.offers[0].events[0].start == "2027-06-14T14:00Z", (
        "10:00 in New York, the booth's opening"
    )
    assert ("team", "outside_window", "dated_hours") in reasons_at(response, "2027-06-15T16:00Z"), (
        "12:00-13:00 is between the Tuesday sessions"
    )
    assert ("team", "outside_window", "dated_hours") in reasons_at(response, "2027-06-16T14:00Z"), (
        "a conference date with no hours is closed"
    )


def test_who_and_when_scope_a_preset_rule() -> None:
    """`who` narrows the participants a rule constrains and `when` the parts it applies to."""

    def hours_with(who: IdsSelector | None) -> Request:
        return Request(
            now="2027-06-14T00:00Z",
            goal=Goal(
                zone="UTC",
                search_window=("2027-06-14T00:00Z", "2027-06-15T00:00Z"),
                parts=[Part(duration="30m", requirement=Requirement(all=[person("ana")]))],
            ),
            participants=[
                Participant(id="ana", zone="UTC", calendar=[]),
                Participant(id="bo", zone="UTC", calendar=[]),
            ],
            rules=[presets.business_hours("mon-sun", "09:00-17:00", who=who)],
        )

    everyone = find_availability(hours_with(None))
    assert len(everyone.offers) == 16, "nine to five in half-hour starts"

    only_bo = find_availability(hours_with(IdsSelector(ids=["bo"])))
    assert len(only_bo.offers) == 48, (
        "ana is the only required host, and the rule constrains bo alone"
    )
    assert offer_start(only_bo.offers[0]) == "2027-06-14T00:00Z"

    def demo_capped(when: Selector) -> Request:
        return Request(
            now="2027-06-14T08:00Z",
            goal=Goal(
                zone="UTC",
                search_window=("2027-06-14T08:00Z", "2027-06-15T18:00Z"),
                candidates=["2027-06-14T14:00Z", "2027-06-15T14:00Z"],
                parts=[
                    Part(
                        duration="30m",
                        tags=["sales/demo"],
                        requirement=Requirement(all=[person("ana")]),
                    )
                ],
            ),
            participants=[
                Participant(
                    id="ana",
                    zone="UTC",
                    calendar=[
                        block(
                            ("2027-06-14T09:00Z", "2027-06-14T09:30Z"),
                            ["sales/demo"],
                            key="demo/1",
                        )
                    ],
                )
            ],
            rules=[presets.cap_per_day(TagSelector(tag="sales/demo"), 1, when=when)],
            explain=Explain(limit=100),
        )

    matched = find_availability(demo_capped(TagSelector(tag="sales/demo")))
    assert [offer_start(offer) for offer in matched.offers] == ["2027-06-15T14:00Z"]

    unmatched = find_availability(demo_capped(TagSelector(tag="other")))
    assert [offer_start(offer) for offer in unmatched.offers] == [
        "2027-06-14T14:00Z",
        "2027-06-15T14:00Z",
    ], "a `when` the part does not match leaves the cap unapplied"


def test_cap_presets_scoped_by_a_negated_selector_round_trip_to_the_engine() -> None:
    """A negated selector is the one a rule's dump spells with its field name.

    ``not`` is a Python keyword, so the field is ``not_`` and ``model_dump()`` writes
    that. A cap scoped with ``NotSelector`` therefore has to read back from the
    model's own dump — which is what ``with_updates``, a stored row and a re-read all
    do — or every preset call that passes ``who=`` raises instead of returning its
    rule. The search answers the model and the dump identically, which is the wire
    promise the dump exists for.
    """
    negated = NotSelector(not_=IdsSelector(ids=["bo"]))
    rules: list[Rule] = [
        presets.cap_per_day(True, 2, rule_id="capped_day", who=negated),
        presets.cap_per_week(True, 5, rule_id="capped_week", who=negated),
        presets.cap_per_month(True, 20, rule_id="capped_month", who=negated),
    ]
    request = Request(
        now="2027-06-14T00:00Z",
        goal=Goal(
            zone="UTC",
            search_window=("2027-06-14T00:00Z", "2027-06-15T00:00Z"),
            parts=[Part(duration="30m", requirement=Requirement(all=[person("ana")]))],
        ),
        participants=[
            Participant(id="ana", zone="UTC", calendar=[]),
            Participant(id="bo", zone="UTC", calendar=[]),
        ],
        rules=rules,
    )
    assert [rule.who for rule in rules] == [negated, negated, negated], "the scoping survives"

    dumped = request.model_dump()
    assert Request.model_validate(dumped) == request

    engine = Engine()
    assert engine.find_availability(dumped) == engine.find_availability(request)


def test_horizon_accepts_a_duration_a_date_and_a_calendar_day_count() -> None:
    """The latest start is typed, or the shorthand a caller writes most often."""
    assert presets.horizon("4h").params.max == DurationMax(duration="4h")
    assert presets.horizon("1h30m").params.max == DurationMax(duration="1h30m")
    assert presets.horizon("2027-07-01").params.max == DateMax(date="2027-07-01")
    assert presets.horizon(7).params.max == DaysMax(days=7)
    assert presets.horizon(DaysMax(days=3)).params.max == DaysMax(days=3), (
        "a typed form passes through unchanged"
    )

    for shorthand in ("14d", "soon", "2027-02-30"):
        with pytest.raises(OpportuneError) as raised:
            presets.horizon(shorthand)
        assert raised.value.code == "invalid_argument", shorthand
        assert shorthand in raised.value.message, raised.value.message

    for shorthand in ("14d", "soon"):
        with pytest.raises(OpportuneError) as raised:
            presets.horizon(shorthand)
        assert "is not a duration such as" in raised.value.message, (
            "the message names what the value is not, rather than claiming it is a "
            "duration the engine reads"
        )

    with pytest.raises(OpportuneError) as raised:
        presets.horizon(-1)
    assert raised.value.code == "invalid_argument", raised.value.message
    assert "-1" in raised.value.message, (
        "a day count that cannot be one is refused naming the value the caller wrote, "
        "not a `days` argument this signature does not have"
    )

    with pytest.raises(OpportuneError) as raised:
        presets.horizon(1.5)  # pyright: ignore[reportArgumentType]
    assert raised.value.code == "invalid_argument", raised.value.message

    request = Request(
        now="2027-06-14T08:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T08:00Z", "2027-06-24T08:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
        rules=[presets.horizon(2)],
    )

    bounded = find_availability(request)
    assert [entry.date for entry in bounded.dates if entry.offers][-1] == "2027-06-16", (
        "two calendar days after today is the last date a start may fall on"
    )


def test_horizon_refuses_a_missing_maximum_instead_of_dropping_the_bound() -> None:
    """A caller whose horizon is unset gets the rejection, not an unbounded rule."""
    with pytest.raises(OpportuneError) as raised:
        presets.horizon(None)  # pyright: ignore[reportArgumentType]
    assert raised.value.code == "invalid_argument", raised.value.message
    assert "None" in raised.value.message, raised.value.message


def test_who_and_when_scope_the_lead_time_and_clearance_presets() -> None:
    """The scope options reach every rule kind, not only windows and caps."""

    def notice(when: Selector) -> list[str]:
        request = Request(
            now="2027-06-14T08:00Z",
            goal=Goal(
                zone="UTC",
                search_window=("2027-06-14T08:00Z", "2027-06-14T18:00Z"),
                candidates=["2027-06-14T09:00Z"],
                parts=[
                    Part(
                        duration="30m",
                        tags=["demo"],
                        requirement=Requirement(all=[person("ana")]),
                    )
                ],
            ),
            participants=[Participant(id="ana", zone="UTC", calendar=[])],
            rules=[presets.min_notice("4h", when=when)],
        )
        return [offer_start(offer) for offer in find_availability(request).offers]

    assert notice(TagSelector(tag="demo")) == [], "the notice binds the matching part"
    assert notice(TagSelector(tag="other")) == ["2027-06-14T09:00Z"], (
        "a `when` the part does not match leaves the notice unapplied"
    )

    def minimum_gap(who: Selector) -> list[str]:
        request = Request(
            now="2027-06-14T08:00Z",
            goal=Goal(
                zone="UTC",
                search_window=("2027-06-14T08:00Z", "2027-06-14T18:00Z"),
                candidates=["2027-06-14T10:00Z", "2027-06-14T11:30Z"],
                parts=[Part(duration="30m", requirement=Requirement(all=[person("ana")]))],
            ),
            participants=[
                Participant(
                    id="ana",
                    zone="UTC",
                    calendar=[block(("2027-06-14T11:00Z", "2027-06-14T11:30Z"), key="m1")],
                ),
                Participant(id="bo", zone="UTC", calendar=[]),
            ],
            rules=[presets.buffers("0m", "0m", min_gap="45m", who=who)],
        )
        return [offer_start(offer) for offer in find_availability(request).offers]

    assert minimum_gap(IdsSelector(ids=["ana"])) == [], (
        "thirty minutes before the meeting and none after are both under the gap"
    )
    assert minimum_gap(IdsSelector(ids=["bo"])) == [
        "2027-06-14T10:00Z",
        "2027-06-14T11:30Z",
    ], "ana's meeting does not constrain a rule scoped to bo"


def test_a_preset_rejects_an_argument_the_models_would_refuse() -> None:
    """A preset's invalid value is the package's error, never a ValidationError."""
    for call, named in [
        (lambda: presets.cap_per_day(TagSelector(tag="interview"), -1), "limit"),
        (lambda: presets.cap_per_month(TagSelector(tag="demo"), -1), "limit"),
        (lambda: presets.business_hours(who={"idz": ["ana"]}), "who"),
    ]:
        with pytest.raises(OpportuneError) as raised:
            call()
        assert raised.value.code == "invalid_argument", raised.value.message
        assert named in raised.value.message, raised.value.message
        assert raised.value.__cause__ is not None, "the model's finding stays attached"


def test_a_selector_mapping_is_the_rule_a_typed_selector_builds() -> None:
    """A preset takes the mapping a document states, and the model reads it into the form.

    ``SelectorInput`` is what makes a recipe, a JSON column and an HTTP body the same
    argument, so a mapping has to be *validated into* the generated form rather than
    carried through: a rule holding a bare dict is one the engine would refuse to
    dump, and the docs promise the two spellings build the same rule. ``who``'s
    ``with_updates`` path and ``count``'s ``CapParams`` field are the two places a
    preset hands a mapping to a validated field, so both are exercised here.
    """
    mapped = presets.business_hours(who={"ids": ["ana"]}, when={"tag": "interview"})
    typed = presets.business_hours(who=IdsSelector(ids=["ana"]), when=TagSelector(tag="interview"))

    assert mapped == typed
    assert isinstance(mapped.who, IdsSelector), mapped.who
    assert isinstance(mapped.when, TagSelector), mapped.when

    capped = presets.cap_per_day({"tag": "interview"}, 2)
    assert capped == presets.cap_per_day(TagSelector(tag="interview"), 2)
    assert isinstance(capped.params.count, TagSelector), capped.params.count


def test_a_preset_selector_typo_names_the_forms_a_selector_has() -> None:
    """The wrapper reports the one finding the model raises, so the sentence is actionable.

    A union reports a misspelled key once per arm, and the wrapper would then hand the
    caller the first arm's wording ("Input should be True"); the ``Selector`` dispatch
    makes the model itself raise the key and the forms it could have been.
    """
    with pytest.raises(OpportuneError) as raised:
        presets.business_hours(who={"idz": ["ana"]})

    message = raised.value.message
    assert "`idz`" in message, message
    assert "tag" in message and "role" in message, "the message names the forms a caller may write"
    assert "Input should be" not in message, message


def test_a_pooled_cap_demands_the_zone_it_is_counted_in() -> None:
    """A pooled cap has no participant to take a zone from, so the caller must name one."""
    with pytest.raises(OpportuneError) as raised:
        presets.cap_per_week(TagSelector(tag="interview"), 8, per="pooled")

    assert raised.value.code == "invalid_argument"
    assert "zone" in raised.value.message

    pooled = presets.cap_per_week(TagSelector(tag="interview"), 8, per="pooled", zone="event")
    assert (pooled.params.per, pooled.params.zone) == ("pooled", "event")

    each = presets.cap_per_day(TagSelector(tag="interview"), 2)
    assert (each.params.per, each.params.zone) == ("each", "participant"), (
        "the defaults stay the per-participant cap a single-host rule means"
    )


def test_business_hours_rejects_an_argument_it_could_never_mean() -> None:
    """A pair of clock times is two values, not one range, and the error names the value."""
    with pytest.raises(OpportuneError) as raised:
        presets.business_hours(hours=("09:00", "17:00"))

    assert raised.value.code == "invalid_argument"
    assert "09:00" in raised.value.message

    with pytest.raises(OpportuneError) as raised:
        # An untyped caller passes a list where the signature says a day key.
        presets.business_hours(days=["mon", "tue"])  # pyright: ignore[reportArgumentType]
    assert raised.value.code == "invalid_argument"
    assert "days" in raised.value.message

    for hours in (None, 5):
        with pytest.raises(OpportuneError) as raised:
            # An optional value the caller did not set is `None`, not a range list.
            presets.business_hours(hours=hours)  # pyright: ignore[reportArgumentType]
        assert raised.value.code == "invalid_argument"
        assert "`hours`" in raised.value.message, raised.value.message

    split = presets.business_hours("mon-fri", ["09:00-12:00", "13:00-17:00", "23:30-24:00"])
    assert split.params.weekly == {"mon-fri": ["09:00-12:00", "13:00-17:00", "23:30-24:00"]}


def _single_goal(**fields: object) -> Goal:
    """A one-part goal whose optional fields are the ones a test hands it."""
    return single_goal(
        "30m",
        Requirement(all=[person("ana")]),
        zone="UTC",
        search_window=("2027-06-14T08:00Z", "2027-06-14T18:00Z"),
        **fields,  # pyright: ignore[reportArgumentType]
    )


@pytest.mark.parametrize(
    ("call", "named"),
    [
        (lambda: presets.business_hours(hours={"09:00-17:00": "x"}), "`hours`"),  # pyright: ignore[reportArgumentType]
        (lambda: presets.weekly_hours({"mon": {"09:00-17:00": "x"}}), "`weekly[mon]`"),  # pyright: ignore[reportArgumentType]
        (
            lambda: presets.dated_hours({"2027-06-14": {"09:00-17:00": "x"}}),  # pyright: ignore[reportArgumentType]
            "`dates[2027-06-14]`",
        ),
        (lambda: _single_goal(tags={"interview": True}), "`tags`"),
        (lambda: _single_goal(candidates={"2027-06-14T09:00Z": True}), "`candidates`"),
    ],
    ids=["hours", "weekly", "dated", "tags", "candidates"],
)
def test_a_mapping_where_a_sequence_of_values_belongs_is_the_packages_rejection(
    call: Callable[[], object],
    named: str,
) -> None:
    """A dict where a list belongs is refused, never read as its keys.

    Iterating a mapping yields its keys, and a key that happens to be a wall range or
    a tag reads as a perfectly valid value: ``{"09:00-17:00": "x"}`` would have been
    one open day and ``{"interview": True}`` one tag, so the value the caller wrote
    was silently replaced by one they never named.
    """
    with pytest.raises(OpportuneError) as raised:
        call()

    assert raised.value.code == "invalid_argument", raised.value.message
    assert named in raised.value.message, raised.value.message


def test_horizon_refuses_a_day_count_past_the_wire_range() -> None:
    """A day count is a `u32` on the wire, so the boundary refuses what serde would.

    The ceiling comes from the generated model's own bound, which the codegen derives
    from the schema's integer `format`; the preset inherits it rather than restating
    a number that could drift from the schema.
    """
    assert presets.horizon(0xFFFF_FFFF).params.max == DaysMax(days=0xFFFF_FFFF)

    with pytest.raises(OpportuneError) as raised:
        presets.horizon(0x1_0000_0000)

    assert raised.value.code == "invalid_argument", raised.value.message
    assert "4294967296" in raised.value.message, raised.value.message


def test_weekly_hours_writes_the_document_every_binding_reads() -> None:
    """Per-weekday hours, a split shift, a midnight-crossing range, a closed date
    and an override are one rule, encoded as the Rust and TypeScript presets encode
    them."""
    rule = presets.weekly_hours(
        {
            "mon": "09:00-17:00",
            "tue": ["09:00-12:00", "14:00-18:00"],
            "wed": "09:00-17:00",
            "thu": "10:00-16:00",
            "fri": "22:00-02:00",
        },
        dates={"2027-06-15": "10:00-12:00", "2027-12-25": []},
        zone="event",
        who={"ids": ["ana"]},
        when={"tag": "interview"},
    )

    assert rule.model_dump(mode="json", by_alias=True, exclude_none=True) == U2_WEEKLY_HOURS


def test_u2_weekly_hours_offers_only_the_days_and_hours_it_names() -> None:
    """The ordinary week is one rule: each weekday's own hours, a closed holiday
    and a date that keeps only its own hours."""
    request = Request(
        now="2027-06-14T00:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T00:00Z", "2027-06-18T00:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
        rules=[
            presets.weekly_hours(
                {
                    "mon": "09:00-17:00",
                    "tue": ["09:00-12:00", "14:00-18:00"],
                    "wed": "09:00-17:00",
                    "thu": "10:00-16:00",
                },
                # The Monday holiday is closed and Wednesday gets its own hours,
                # both overriding the weekday key.
                dates={"2027-06-14": [], "2027-06-16": ["13:00-15:00"]},
                zone="UTC",
            )
        ],
    )

    starts = [offer_start(offer) for offer in find_availability(request).offers]

    assert "2027-06-14T09:00Z" not in starts, "the closed date overrides Monday's hours"
    assert "2027-06-15T09:00Z" in starts, "Tuesday's morning session"
    assert "2027-06-15T13:00Z" not in starts, "Tuesday's lunch is closed"
    assert "2027-06-15T14:00Z" in starts, "Tuesday's afternoon session"
    assert "2027-06-16T09:30Z" not in starts, "the date replaces Wednesday's shared hours"
    assert "2027-06-16T13:00Z" in starts, "the date's own hours"
    assert "2027-06-16T15:00Z" not in starts, "and nothing after them"
    assert "2027-06-17T09:30Z" not in starts, "Thursday starts at 10:00"
    assert "2027-06-17T10:00Z" in starts
    assert "2027-06-17T16:00Z" not in starts, "a 30-minute booking cannot fit at 16:00"
    assert not any(start.startswith("2027-06-18") for start in starts), "Friday has no hours"


def test_weekly_hours_rejects_a_shape_or_an_overlap_it_could_never_mean() -> None:
    """The preset names the argument whose shape is wrong, and leaves range
    overlap to the engine, which reports the key that holds it."""
    with pytest.raises(OpportuneError) as raised:
        presets.weekly_hours(["mon"])  # pyright: ignore[reportArgumentType]
    assert raised.value.code == "invalid_argument"
    assert "`weekly`" in raised.value.message

    with pytest.raises(OpportuneError) as raised:
        presets.weekly_hours({"mon": "9-5"})
    assert raised.value.code == "invalid_argument"
    assert "`weekly[mon]`" in raised.value.message

    request = Request(
        now="2027-06-14T00:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T00:00Z", "2027-06-15T00:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
        rules=[presets.weekly_hours({"mon": ["09:00-12:00", "11:00-13:00"]}, zone="UTC")],
    )
    with pytest.raises(OpportuneError) as raised:
        find_availability(request)
    assert raised.value.code == "window_ranges_overlap"
    assert raised.value.path == "/rules/0/params/weekly/mon"

    # Two keys that claim one day are the mistake this preset exists to make
    # unnecessary, so it is rejected rather than intersected or merged.
    repeated = with_updates(
        request,
        rules=[presets.weekly_hours({"mon": "09:00-17:00", "mon-fri": "10:00-16:00"}, zone="UTC")],
    )
    with pytest.raises(OpportuneError) as raised:
        find_availability(repeated)
    assert raised.value.code == "window_weekday_repeated"
    assert raised.value.path == "/rules/0/params/weekly"


def test_weekly_hours_carries_a_crossing_range_and_an_explicitly_closed_day() -> None:
    """Wire shapes exercised nowhere else in the preset suite: a
    weekday range measured past midnight, and a weekday mapped to no hours at all."""

    def starts(weekly: dict[str, str | Sequence[str]], window: tuple[str, str]) -> list[str]:
        request = Request(
            now=window[0],
            goal=single_goal(
                "30m",
                Requirement(all=[person("ana")]),
                zone="UTC",
                search_window=window,
            ),
            participants=[Participant(id="ana", zone="UTC", calendar=[])],
            rules=[presets.weekly_hours(weekly, zone="UTC")],
        )
        return [offer_start(offer) for offer in find_availability(request).offers]

    assert starts({"fri": "22:00-02:00"}, ("2027-06-18T20:00Z", "2027-06-19T04:00Z")) == [
        "2027-06-18T22:00Z",
        "2027-06-18T22:30Z",
        "2027-06-18T23:00Z",
        "2027-06-18T23:30Z",
        "2027-06-19T00:00Z",
        "2027-06-19T00:30Z",
        "2027-06-19T01:00Z",
        "2027-06-19T01:30Z",
    ], "Friday's range is open past midnight into Saturday"
    explicitly_closed = starts(
        {"mon": [], "tue": "09:00-17:00"},
        ("2027-06-14T00:00Z", "2027-06-16T00:00Z"),
    )
    assert not [start for start in explicitly_closed if start.startswith("2027-06-14")], (
        "a weekday mapped to no hours is closed, not an invalid rule"
    )
    assert explicitly_closed[0] == "2027-06-15T09:00Z", "its sibling weekday still opens"


def test_status_policy_preset_kind_selector_and_ignores_resource_warning() -> None:
    """An unscoped `status_policy` warns on resources; scoping with `KindSelector`
    silences the warning while keeping tentative holds blocking on resources."""
    unscoped = presets.status_policy([{"status": "tentative", "effect": "ignore"}])
    assert isinstance(unscoped, StatusPolicyRule)
    assert unscoped.id == "status_policy"

    for bad_entries in (None, "tentative", {"status": "tentative"}, [5]):
        with pytest.raises(OpportuneError) as raised:
            presets.status_policy(bad_entries)  # pyright: ignore[reportArgumentType]
        assert raised.value.code == "invalid_argument"

    base = Request(
        now="2027-06-14T08:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana"), at_least(1, KindSelector(kind="resource"))]),
            zone="UTC",
            search_window=("2027-06-14T09:00Z", "2027-06-14T10:00Z"),
        ),
        participants=[
            Participant(
                id="ana",
                kind="person",
                zone="UTC",
                calendar=[
                    Block(span=("2027-06-14T09:00Z", "2027-06-14T09:30Z"), status="tentative")
                ],
            ),
            Participant(
                id="room-a",
                kind="resource",
                zone="UTC",
                calendar=[
                    Block(span=("2027-06-14T09:00Z", "2027-06-14T09:30Z"), status="tentative")
                ],
            ),
        ],
        rules=[unscoped],
    )
    diagnostics = validate(base)
    assert diagnostics.errors == []
    assert any(
        w.code == "status_policy_ignores_resource" and w.path == "/rules/0"
        for w in diagnostics.warnings
    ), diagnostics.warnings

    scoped = presets.status_policy(
        [StatusPolicyEntry(status="tentative", effect="ignore")],
        who=KindSelector(kind="person"),
    )
    safe = with_updates(base, rules=[scoped])
    assert validate(safe).warnings == []
    assert [offer_start(o) for o in find_availability(safe).offers] == ["2027-06-14T09:30Z"]


def test_status_policy_refuses_an_iterable_whose_order_it_would_choose() -> None:
    """The order entries are written in is the precedence they apply in.

    A set, a mapping's values or a one-shot iterable would let the preset decide that
    order, silently producing a policy whose precedence nobody wrote — which is the one
    thing a caller reading a rule back cannot debug. Only an ordered sequence states it,
    and the rejection names that reason.
    """
    entry = {"status": "tentative", "effect": "ignore"}

    for unordered in (
        {"status", "effect"},
        frozenset({"status"}),
        set[str](),
        {"first": entry, "second": entry}.values(),
        (stated for stated in [entry]),
    ):
        with pytest.raises(OpportuneError) as raised:
            presets.status_policy(unordered)  # pyright: ignore[reportArgumentType]
        assert raised.value.code == "invalid_argument", repr(unordered)
        assert "sequence" in raised.value.message, raised.value.message

    stated = presets.status_policy((entry,))
    assert stated.params.entries == [StatusPolicyEntry(status="tentative", effect="ignore")]
