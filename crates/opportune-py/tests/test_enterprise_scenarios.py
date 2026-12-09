"""End-to-end personal and enterprise scheduling scenarios built with presets and sugar.

Every request here is built from the package's own surface — presets build the
rules, sugar builds the goal, terms and proposal — so a preset that produced a
model the engine rejects, or a sugar helper that drifted from the general shapes,
fails here rather than in an application.
"""

from opportune import (
    Block,
    CalendarSpec,
    Engine,
    Explain,
    Goal,
    Part,
    Participant,
    Request,
    Requirement,
    TagSelector,
    WorkingDaysMax,
    ZonePeriod,
    at_least,
    check_slot,
    find_availability,
    limits_with,
    offer_assigned_hosts,
    offer_calendar_unknown,
    offer_end,
    offer_start,
    offer_to_proposal,
    person,
    presets,
    single_goal,
    to_slot_check_request,
    validate,
    with_updates,
)
from tests.scheduling_helpers import block, reasons_at


def test_u1_a_personal_thirty_minute_link_takes_about_ten_lines() -> None:
    request = Request(
        now="2027-06-14T07:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("rich")]),
            zone="Europe/London",
            search_window=("2027-06-13T23:00Z", "2027-06-18T23:00Z"),
        ),
        participants=[Participant(id="rich", zone="Europe/London", calendar=[])],
        rules=[presets.business_hours(), presets.buffers(), presets.min_notice()],
    )

    response = find_availability(request)

    assert offer_start(response.offers[0]) == "2027-06-14T11:00Z", "four hours of notice"
    assert offer_end(response.offers[0]) == "2027-06-14T11:30Z"
    assert response.offers[0].flags == [], "a supplied calendar is not unknown"
    assert response.dates[0].offers == 10


def test_u17_the_booth_window_narrows_the_team_day_in_the_conference_zone() -> None:
    request = Request(
        now="2027-06-14T08:00Z",
        goal=Goal(
            zone="America/Anchorage",
            search_window=("2027-06-14T16:00Z", "2027-06-15T02:00Z"),
            parts=[
                Part(
                    duration="30m",
                    tags=["booth"],
                    requirement=Requirement(all=[person("team")]),
                )
            ],
        ),
        participants=[
            Participant(
                id="team",
                zone="UTC",
                calendar=[],
                zone_periods=[
                    ZonePeriod(
                        **{
                            "from": "2027-06-13T08:00Z",
                            "until": "2027-06-15T08:00Z",
                            "zone": "America/Anchorage",
                        }
                    )
                ],
            )
        ],
        rules=[
            presets.business_hours(
                "mon-sun",
                "10:00-16:00",
                zone="event",
                rule_id="booth",
                when=TagSelector(tag="booth"),
            ),
            presets.business_hours("mon-sun", "08:00-18:00", rule_id="hours"),
        ],
        explain=Explain(limit=100),
    )

    response = find_availability(request)

    assert [offer_start(offer) for offer in response.offers][:2] == [
        "2027-06-14T18:00Z",
        "2027-06-14T18:30Z",
    ], "10:00 in Anchorage, the booth's opening, not the team's 08:00"
    assert len(response.offers) == 12, "six booth hours of half-hour slots"
    assert ("team", "outside_window", "booth") in reasons_at(response, "2027-06-14T16:00Z"), (
        "the team's own day starts before the booth opens"
    )


def test_u7_u11_the_panel_respects_each_interviewers_daily_cap() -> None:
    def booked(host: str, day: str) -> list[Block]:
        return [
            block(
                (f"2027-06-{day}T00:15Z", f"2027-06-{day}T00:45Z"),
                ["interview"],
                key=f"{host}-{day}-a",
            ),
            block(
                (f"2027-06-{day}T00:45Z", f"2027-06-{day}T01:15Z"),
                ["interview"],
                key=f"{host}-{day}-b",
            ),
        ]

    pool = ["ana", "bo", "cy"]
    request = Request(
        now="2027-06-13T18:15Z",
        goal=Goal(
            zone="Asia/Kathmandu",
            search_window=("2027-06-14T03:15Z", "2027-06-14T06:15Z"),
            candidates=[
                "2027-06-14T03:15Z",
                "2027-06-14T03:45Z",
                "2027-06-14T04:15Z",
                "2027-06-14T04:45Z",
                "2027-06-14T05:15Z",
                "2027-06-14T05:45Z",
            ],
            parts=[
                Part(
                    duration="30m",
                    tags=["interview"],
                    requirement=Requirement(
                        all=[at_least(1, TagSelector(tag="pool/interviewers"))]
                    ),
                )
            ],
        ),
        participants=[
            *(
                Participant(
                    id=host,
                    zone="Asia/Kathmandu",
                    tags=["pool/interviewers"],
                    calendar=booked(host, "14"),
                )
                for host in pool
            ),
            Participant(
                id="dee",
                zone="Asia/Kathmandu",
                tags=["pool/interviewers"],
                calendar=[block(("2027-06-14T04:15Z", "2027-06-14T06:15Z"), key="dee-block")],
            ),
        ],
        rules=[
            presets.business_hours("mon-sun", "09:00-18:00", rule_id="hours"),
            presets.cap_per_day(TagSelector(tag="interview"), 2, rule_id="each_day"),
            presets.cap_per_week(
                TagSelector(tag="interview"), 8, per="pooled", zone="event", rule_id="pool_week"
            ),
        ],
        explain=Explain(limit=100),
    )

    response = find_availability(request)

    assert [offer_assigned_hosts(offer) for offer in response.offers] == [["dee"], ["dee"]], (
        "ana, bo and cy are at two interviews each; only dee can take the panel"
    )
    assert {
        code for _, code, rule in reasons_at(response, "2027-06-14T04:15Z") if rule == "each_day"
    } == {"cap_reached"}

    over_quota = with_updates(
        request,
        participants=[
            *(
                Participant(
                    id=host,
                    zone="Asia/Kathmandu",
                    tags=["pool/interviewers"],
                    calendar=[*booked(host, "14"), *booked(host, "15")],
                )
                for host in pool
            ),
            Participant(
                id="dee",
                zone="Asia/Kathmandu",
                tags=["pool/interviewers"],
                calendar=[block(("2027-06-14T04:15Z", "2027-06-14T06:15Z"), key="dee-block")],
            ),
        ],
    )

    exhausted = find_availability(over_quota)

    assert exhausted.offers == [], "the pool has used its eight interviews for the week"
    assert exhausted.warnings == [], "every counted block carries its own key"
    assert ("dee", "cap_reached", "pool_week") in reasons_at(exhausted, "2027-06-14T03:15Z")


def test_u4_u22_weighted_round_robin_offers_confirm_with_check_slot() -> None:
    request = Request(
        now="2027-06-13T13:30Z",
        goal=Goal(
            zone="Australia/Lord_Howe",
            search_window=("2027-06-13T22:30Z", "2027-06-14T01:30Z"),
            parts=[
                Part(
                    duration="30m",
                    requirement=Requirement(all=[at_least(1, TagSelector(tag="team/sales"))]),
                )
            ],
        ),
        participants=[
            Participant(
                id="ana",
                zone="Australia/Lord_Howe",
                tags=["team/sales"],
                calendar=[block(("2027-06-13T23:30Z", "2027-06-14T00:30Z"))],
            ),
            Participant(
                id="bo",
                zone="Australia/Lord_Howe",
                tags=["team/sales"],
                calendar=[block(("2027-06-14T00:00Z", "2027-06-14T00:30Z"))],
            ),
            Participant(
                id="cy",
                zone="Australia/Lord_Howe",
                tags=["team/sales"],
                calendar=[
                    block(("2027-06-13T22:30Z", "2027-06-13T23:30Z")),
                    block(("2027-06-14T00:00Z", "2027-06-14T00:30Z")),
                ],
            ),
        ],
        rules=[presets.business_hours("mon-sun", "09:00-18:00", rule_id="hours")],
        weights={"bo": 2, "cy": 5},
    )

    response = find_availability(request)

    assigned = [offer_assigned_hosts(offer) for offer in response.offers]
    assert assigned == [["bo"], ["bo"], ["cy"], ["cy"], ["cy"]], "the weights decide the rotation"
    assert not offer_calendar_unknown(response.offers[0])

    proposal = offer_to_proposal(response.offers[0])
    checked = check_slot(to_slot_check_request(request, proposal))
    assert checked.valid, "a returned offer always confirms"
    assert checked.reasons == []

    moved = with_updates(
        proposal,
        events=[with_updates(proposal.events[0], start="2027-06-14T00:00Z")],
    )
    refused = check_slot(to_slot_check_request(request, moved))
    assert not refused.valid, "an offered slot moved onto a busy block no longer confirms"
    assert "blocked" in {reason.code for reason in refused.reasons}


def test_u14_short_horizon_and_notice_bound_the_dates_offered() -> None:
    request = Request(
        now="2027-06-17T02:15Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("rich")]),
            zone="Asia/Kathmandu",
            search_window=("2027-06-16T18:15Z", "2027-06-23T18:15Z"),
        ),
        participants=[Participant(id="rich", zone="Asia/Kathmandu", calendar=[])],
        rules=[
            presets.min_notice("1h"),
            presets.horizon(WorkingDaysMax(working_days=3, calendar="org")),
        ],
        calendars={"org": CalendarSpec(zone="Asia/Kathmandu", working_days="mon,tue,wed,thu,fri")},
    )

    response = find_availability(request)

    assert offer_start(response.offers[0]) == "2027-06-17T03:15Z", "one hour of notice"
    assert [date.date for date in response.dates if date.offers][-1] == "2027-06-22", (
        "Friday, Monday and Tuesday are the three working days the horizon allows"
    )
    assert response.dates[-1].offers == 0, "the date after the horizon is listed but unbookable"


def test_u15_rest_protects_the_morning_after_a_late_finish() -> None:
    request = Request(
        now="2027-06-13T13:30Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="Australia/Lord_Howe",
            search_window=("2027-06-14T19:30Z", "2027-06-15T01:30Z"),
        ),
        participants=[
            Participant(
                id="ana",
                zone="Australia/Lord_Howe",
                calendar=[block(("2027-06-14T08:00Z", "2027-06-14T09:30Z"))],
            )
        ],
        rules=[
            presets.business_hours("mon-sun", "06:00-18:00", rule_id="hours"),
            presets.rest(),
        ],
        explain=Explain(limit=100),
    )

    response = find_availability(request)

    assert [offer_start(offer) for offer in response.offers] == [
        "2027-06-14T23:30Z",
        "2027-06-15T00:00Z",
        "2027-06-15T00:30Z",
        "2027-06-15T01:00Z",
    ], "10:00 in Lord Howe, after the evening that ran past 18:00"
    assert ("ana", "rest", "rest") in reasons_at(response, "2027-06-14T19:30Z")


def test_u13_a_monthly_cap_counts_the_months_demos() -> None:
    """A monthly cap rolls at the calendar month, leaving the next month free."""
    request = Request(
        now="2027-06-14T08:00Z",
        goal=Goal(
            zone="UTC",
            search_window=("2027-06-14T08:00Z", "2027-07-02T18:00Z"),
            candidates=["2027-06-16T14:00Z", "2027-07-01T14:00Z"],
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
                    Block(
                        span=("2027-06-14T09:00Z", "2027-06-14T10:00Z"),
                        tags=["sales/demo"],
                        event_key="demo/1",
                    ),
                    Block(
                        span=("2027-06-15T09:00Z", "2027-06-15T10:00Z"),
                        tags=["sales/demo"],
                        event_key="demo/2",
                    ),
                ],
            )
        ],
        rules=[presets.cap_per_month(TagSelector(tag="sales/demo"), 2)],
        explain=Explain(limit=100),
    )

    assert validate(request).errors == [], "the engine reads the rule the preset built"
    response = find_availability(request)

    assert [offer_start(offer) for offer in response.offers] == ["2027-07-01T14:00Z"], (
        "June's two demos exhaust the month; July's bucket is empty"
    )
    assert ("ana", "cap_reached", "cap_per_month") in reasons_at(response, "2027-06-16T14:00Z")


def _demo_request(booked: list[tuple[str, str]]) -> Request:
    """A fortnight of 30-minute `sales/demo` bookings for one host, capped weekly."""
    return Request(
        now="2027-06-14T08:00Z",
        goal=Goal(
            zone="UTC",
            search_window=("2027-06-14T08:00Z", "2027-06-17T18:00Z"),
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
                    Block(span=span, tags=["sales/demo"], event_key=f"demo/{index}")
                    for index, span in enumerate(booked)
                ],
            )
        ],
        rules=[presets.cap_per_week(TagSelector(tag="sales/demo"), 360, measure="minutes")],
        explain=Explain(limit=100),
    )


def test_u13_a_cap_measured_in_minutes_bounds_the_hours_of_demos() -> None:
    """Six hours of demo time a week, measured in minutes rather than counted."""
    rule = presets.cap_per_week(TagSelector(tag="sales/demo"), 360, measure="minutes")
    assert (rule.params.measure, rule.params.limit, rule.params.period) == ("minutes", 360, "week")

    spent = [("2027-06-14T09:00Z", "2027-06-14T12:00Z"), ("2027-06-15T09:00Z", "2027-06-15T12:00Z")]
    request = _demo_request(spent)
    assert validate(request).errors == [], "the engine reads the rule the preset built"

    exhausted = find_availability(request)
    assert exhausted.offers == [], "the week's six hours are already booked"
    assert ("ana", "cap_reached", "cap_per_week") in reasons_at(exhausted, "2027-06-14T08:00Z")

    room = find_availability(_demo_request([spent[0], ("2027-06-15T09:00Z", "2027-06-15T11:00Z")]))
    assert room.offers, "five hours booked leaves an hour of demo time to book"


def test_exclude_event_keys_rescheduling_and_validation() -> None:
    """`exclude_event_keys` frees the event's time and cap slot; empty keys and
    excess key counts fail validation with exact pointers."""
    request = Request(
        now="2027-06-14T08:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T09:00Z", "2027-06-14T11:00Z"),
            tags="interview",
        ),
        participants=[
            Participant(
                id="ana",
                zone="UTC",
                calendar=[
                    block(("2027-06-14T09:00Z", "2027-06-14T09:30Z"), ["interview"], key="evt-move")
                ],
            )
        ],
        rules=[presets.cap_per_day({"tag": "interview"}, 1)],
    )
    assert find_availability(request).offers == [], "daily cap of 1 is already used"

    rescheduled = find_availability(with_updates(request, exclude_event_keys=["evt-move"]))
    starts = [offer_start(o) for o in rescheduled.offers]
    assert "2027-06-14T09:00Z" in starts
    assert "2027-06-14T10:00Z" in starts

    empty = validate(with_updates(request, exclude_event_keys=["  "]))
    assert [(e.code, e.path) for e in empty.errors] == [
        ("event_key_empty", "/exclude_event_keys/0")
    ]

    narrow = Engine(limits=limits_with(max_occurrences=1))
    too_many = narrow.validate(with_updates(request, exclude_event_keys=["k1", "k2"]))
    assert [(e.code, e.path) for e in too_many.errors] == [
        ("exclude_event_keys_limit", "/exclude_event_keys")
    ]


def test_all_day_blocks_are_excluded_from_cap_counting_while_still_blocking() -> None:
    """An `all_day=True` block still blocks its span without consuming a weekly cap."""
    request = Request(
        now="2027-06-14T08:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T09:00Z", "2027-06-16T10:00Z"),
            candidates=["2027-06-14T09:00Z", "2027-06-15T09:00Z"],
            tags="interview",
        ),
        participants=[
            Participant(
                id="ana",
                zone="UTC",
                calendar=[
                    Block(
                        span=("2027-06-14T00:00Z", "2027-06-15T00:00Z"),
                        status="busy",
                        all_day=True,
                        tags=["interview"],
                        event_key="ooo-monday",
                    )
                ],
            )
        ],
        rules=[presets.cap_per_week({"tag": "interview"}, 1)],
    )
    assert [offer_start(o) for o in find_availability(request).offers] == ["2027-06-15T09:00Z"]
