"""Rule scope composition (`unless`, `and_who`, `except_who`) and disjoint scoped rule IDs."""

import pytest

from opportune import (
    AllSelector,
    Block,
    CapRule,
    Engine,
    Explain,
    Goal,
    IdsSelector,
    KindSelector,
    NotSelector,
    OpportuneError,
    Part,
    Participant,
    Request,
    Requirement,
    Role,
    RoleSelector,
    Rule,
    StatusPolicyEntry,
    StatusPolicyRule,
    TagSelector,
    WindowRule,
    WorkingDaysMax,
    and_who,
    except_who,
    find_availability,
    offer_start,
    person,
    presets,
    single_goal,
    unless,
    validate,
    with_updates,
)
from tests.scheduling_helpers import reasons_at


def _hours_scoped_to(participant: str, hours: str) -> Rule:
    """A window rule named ``hours`` open `hours`, scoped to that participant.

    The scoping goes through :func:`and_who`, so the rule reads the way a caller
    composes one: a preset narrowed to the participants it names.
    """
    return and_who(
        presets.business_hours("mon-sun", hours, rule_id="hours"), {"ids": [participant]}
    )


def test_disjoint_participants_may_each_carry_their_own_rule_of_the_same_id() -> None:
    """Two participants' rules named alike are two rules, not one repeated one.

    ``ana`` and ``bob`` each carry a window rule named ``hours`` with their own
    hours, and the booking needs both. Validation passes, each participant is
    judged by their own window alone — the same ID citing one participant's hours
    at one start and the other's at the next — and the citation is the unprefixed
    ``hours`` beside the participant it applies to, the one a caller used to have
    to prefix and strip.
    """
    engine = Engine()
    request = Request(
        now="2027-06-14T08:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana"), person("bob")]),
            zone="UTC",
            search_window=("2027-06-14T09:00Z", "2027-06-14T11:00Z"),
        ),
        participants=[
            Participant(id="ana", zone="UTC", calendar=[]),
            Participant(id="bob", zone="UTC", calendar=[]),
        ],
        rules=[
            _hours_scoped_to("ana", "09:00-10:00"),
            _hours_scoped_to("bob", "10:00-11:00"),
        ],
        explain=Explain(limit=10),
    )

    answer = engine.find_availability(request)

    assert [offer.events[0].start for offer in answer.offers] == [], (
        "the two windows never overlap, so no start suits both"
    )
    assert reasons_at(answer, "2027-06-14T09:30Z") == [("bob", "outside_window", "hours")], (
        "bob is excluded by his own window alone, ana's never touching him"
    )
    assert reasons_at(answer, "2027-06-14T10:30Z") == [("ana", "outside_window", "hours")], (
        "ana is excluded by her own window alone, bob's never touching her"
    )


def test_disjoint_scopes_carved_by_except_who_may_share_a_rule_id_too() -> None:
    """``except_who`` carves a scope the duplicate check reads as disjoint.

    A rule scoped to ``ana`` and ``bob`` and then excepting ``ana`` applies to
    ``bob`` alone, so it shares its ID with a rule scoped to ``ana`` the way two
    disjoint rules may — and the same carve that keeps ``ana`` overlaps, and is
    refused.
    """
    engine = Engine()
    shared = presets.business_hours("mon-sun", "09:00-11:00", rule_id="hours")

    def request_with(second: Rule) -> Request:
        return Request(
            now="2027-06-14T08:00Z",
            goal=single_goal(
                "30m",
                Requirement(all=[person("ana")]),
                zone="UTC",
                search_window=("2027-06-14T09:00Z", "2027-06-14T11:00Z"),
            ),
            participants=[
                Participant(id="ana", zone="UTC", calendar=[]),
                Participant(id="bob", zone="UTC", calendar=[]),
            ],
            rules=[_hours_scoped_to("ana", "09:00-10:00"), second],
        )

    bob_only = except_who(and_who(shared, {"ids": ["ana", "bob"]}), {"ids": ["ana"]})
    assert engine.find_availability(request_with(bob_only)).offers, (
        "a scope disjoint from ana's carries the same ID without a rejection"
    )

    with pytest.raises(OpportuneError) as raised:
        engine.find_availability(request_with(and_who(shared, {"ids": ["ana", "bob"]})))
    assert raised.value.code == "invalid_request"
    assert [(finding.code, finding.path) for finding in raised.value.errors] == [
        ("rule_id_duplicate", "/rules/1/id")
    ], "a scope overlapping a claimed participant is still a duplicate"


def test_a_pool_wide_rule_still_refuses_to_share_an_id_with_any_rule() -> None:
    """The disjoint scopes never widen what a plain duplicate check catches.

    A rule without an explicit participant scope applies pool-wide, so it collides
    with a scoped rule of the same ID exactly as two unscoped rules always did:
    the new freedom belongs to disjoint scopes, not to a shared ID.
    """
    engine = Engine()
    request = Request(
        now="2027-06-14T08:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T09:00Z", "2027-06-14T11:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
        rules=[
            presets.business_hours("mon-sun", "09:00-11:00", rule_id="hours"),
            _hours_scoped_to("ana", "09:00-10:00"),
        ],
    )

    with pytest.raises(OpportuneError) as raised:
        engine.find_availability(request)

    assert [(finding.code, finding.path) for finding in raised.value.errors] == [
        ("rule_id_duplicate", "/rules/1/id")
    ]


def test_unless_excludes_its_selector_from_an_unconditional_and_a_scoped_rule() -> None:
    """One call composes the exception, and nothing but ``when`` changes."""
    assert unless is presets.unless, "the package re-exports the preset it documents"

    hours = presets.business_hours("mon-fri", "09:00-17:00")
    vip = TagSelector(tag="vip")

    unconditional = unless(hours, vip)
    assert unconditional.when == NotSelector(not_=vip)
    assert unconditional.who == hours.who, "`who` is untouched"
    assert unconditional.id == hours.id, "the ID is untouched"
    assert unconditional.params == hours.params, "the kind is untouched"

    interview = TagSelector(tag="interview")
    scoped = unless(with_updates(hours, when=interview), vip)
    assert scoped.when == AllSelector(all=[interview, NotSelector(not_=vip)]), (
        "a scoped rule keeps its scope and adds the exception"
    )

    kept = scoped.when
    assert kept is not None
    twice = unless(scoped, TagSelector(tag="board"))
    assert twice.when == AllSelector(all=[kept, NotSelector(not_=TagSelector(tag="board"))]), (
        "chaining a second exception nests a new `all` rather than replacing the first"
    )

    # A rule whose `when` was left at the wire's `null` is unconditional too: the
    # model permits it and the engine reads it as `true`.
    unprefixed = WindowRule.model_validate({**hours.model_dump(), "when": None})
    assert unless(unprefixed, vip).when == NotSelector(not_=vip)

    # `True` is the model's own spelling of every booking, and what a rule read back
    # from storage carries: the wire writes `when` on every rule.
    explicitly_all = WindowRule.model_validate({**hours.model_dump(), "when": True})
    assert explicitly_all.when is True
    assert unless(explicitly_all, vip).when == NotSelector(not_=vip)

    # A scope that is itself a negation composes the same way; `not_` is the field
    # `model_dump()` writes and `with_updates` reads back.
    internal = NotSelector(not_=TagSelector(tag="internal"))
    negated = unless(with_updates(hours, when=internal), vip)
    assert negated.when == AllSelector(all=[internal, NotSelector(not_=vip)])


def test_the_excepted_tag_is_exempt_from_the_global_and_group_windows() -> None:
    """The exception loosens both tiers instead of intersecting with them to nothing."""

    def offers(part_tags: list[str]) -> list[str]:
        request = Request(
            now="2027-06-14T00:00Z",
            goal=Goal(
                zone="UTC",
                search_window=("2027-06-14T00:00Z", "2027-06-20T00:00Z"),
                candidates=[
                    "2027-06-14T10:00Z",
                    "2027-06-14T14:00Z",
                    "2027-06-19T10:00Z",
                ],
                parts=[
                    Part(
                        duration="30m",
                        tags=part_tags,
                        requirement=Requirement(all=[person("ana")]),
                    )
                ],
            ),
            participants=[Participant(id="ana", zone="UTC", calendar=[])],
            rules=[
                unless(presets.business_hours(zone="UTC"), {"tag": "vip"}),
                unless(
                    presets.business_hours(
                        "mon-fri",
                        "09:00-12:00",
                        zone="UTC",
                        rule_id="interview_hours",
                        when=TagSelector(tag="interview"),
                    ),
                    {"tag": "vip"},
                ),
            ],
            explain=Explain(limit=100),
        )
        return [offer_start(offer) for offer in find_availability(request).offers]

    assert offers(["interview"]) == ["2027-06-14T10:00Z"], (
        "an ordinary interview gets only the hours both tiers are open"
    )
    assert offers(["interview", "vip"]) == [
        "2027-06-14T10:00Z",
        "2027-06-14T14:00Z",
        "2027-06-19T10:00Z",
    ], "the excepted booking is exempt from both windows"


def test_unless_rejects_a_value_it_could_never_mean() -> None:
    """A rule that is not a model, and a selector the model refuses, are the package's error."""
    hours = presets.business_hours()
    with pytest.raises(OpportuneError) as raised:
        unless({"kind": "window"}, TagSelector(tag="vip"))  # pyright: ignore[reportArgumentType]
    assert raised.value.code == "invalid_argument"
    assert "`rule`" in raised.value.message

    with pytest.raises(OpportuneError) as raised:
        unless(hours, {"idz": ["ana"]})
    assert raised.value.code == "invalid_argument"
    assert "`not_`" in raised.value.message, (
        "the rejection names the selector field the argument became"
    )


def test_unless_rejects_a_model_that_is_not_a_rule() -> None:
    """A generated model that is not a rule is the package's error, not an attribute miss.

    ``unless`` reads ``rule.when``; a model of another shape has no such field, so a
    guard that only asks "is this a pydantic model" lets the read raise
    ``AttributeError`` past the boundary the docstring promises.
    """
    with pytest.raises(OpportuneError) as raised:
        unless(Participant(id="ana", zone="UTC"), TagSelector(tag="vip"))  # pyright: ignore[reportArgumentType]
    assert raised.value.code == "invalid_argument"
    assert "`rule`" in raised.value.message
    assert "Participant" in raised.value.message, "the rejection names the type it got"

    with pytest.raises(OpportuneError) as raised:
        unless(presets.business_hours().params, TagSelector(tag="vip"))  # pyright: ignore[reportArgumentType]
    assert raised.value.code == "invalid_argument"
    assert "`rule`" in raised.value.message


def test_and_who_and_except_who_narrow_the_default_host_selector_without_nesting() -> None:
    """The participant-side twins intersect with ``who`` instead of replacing it.

    Replacing ``who`` is what a selector argument is usually taken to do, and
    replacing the default ``{"role": "host"}`` with ``{"kind": "person"}`` quietly
    widens a host rule to every person — attendees included. These helpers keep the
    host clause beside the new one, and a chain of them appends to the same ``all``
    rather than nesting one inside another.
    """
    assert and_who is presets.and_who, "the package re-exports the preset it documents"
    assert except_who is presets.except_who

    hours = presets.business_hours()
    assert hours.who == RoleSelector(role="host"), "a preset starts from every host"

    people = KindSelector(kind="person")
    narrowed = and_who(hours, people)
    assert isinstance(narrowed, WindowRule), "the runtime rule type is kept"
    assert narrowed.who == AllSelector(all=[RoleSelector(role="host"), people]), (
        "the default host clause survives the narrowing"
    )
    assert narrowed.when == hours.when, "`when` is untouched"
    assert narrowed.params == hours.params, "the kind is untouched"
    assert narrowed.id == hours.id, "the ID is untouched"

    exempt = except_who(narrowed, IdsSelector(ids=["ceo"]))
    assert exempt.who == AllSelector(
        all=[
            RoleSelector(role="host"),
            people,
            NotSelector(not_=IdsSelector(ids=["ceo"])),
        ]
    ), "a chained exception appends to the same `all` instead of nesting one"

    single = with_updates(hours, who=IdsSelector(ids=["ana"]))
    assert and_who(single, people).who == AllSelector(all=[IdsSelector(ids=["ana"]), people]), (
        "a single clause becomes the first of an `all`"
    )

    everyone = with_updates(hours, who=True)
    assert and_who(everyone, {"tag": "vip"}).who == TagSelector(tag="vip"), (
        "an unconditional `who` takes the selector alone"
    )

    # A rule read back from storage can carry the wire's explicit `null`, which the
    # engine reads as the same default: narrowing it starts from the host clause
    # rather than from nothing, which would hand the rule to every attendee too.
    null_who = with_updates(hours, who=None)
    assert and_who(null_who, people).who == AllSelector(all=[RoleSelector(role="host"), people])


def test_and_who_keeps_a_host_rule_off_a_room_and_an_attendee() -> None:
    """``and_who(person)`` narrows a host rule without ever reaching an attendee.

    A ``rest`` rule reaches whoever its ``who`` selects, and everyone here finished
    late on Monday, so the rule's reach is exactly what decides Tuesday's early
    slot. A resource is a host and a person may be an attendee; the intersection
    leaves the room out and keeps the default host clause beside ``kind: person``.
    """
    late = Block(span=("2027-06-14T22:00Z", "2027-06-14T23:30Z"), event_key="late")
    rest = presets.rest(late_after="22:00", not_before="08:00")

    def offered(host: str, participants: list[Participant], rule: Rule) -> list[str]:
        request = Request(
            now="2027-06-14T00:00Z",
            goal=single_goal(
                "30m",
                Requirement(all=[person(host)]),
                zone="UTC",
                search_window=("2027-06-15T07:00Z", "2027-06-15T07:30Z"),
                candidates=["2027-06-15T07:00Z"],
            ),
            participants=participants,
            rules=[rule],
        )
        assert validate(request).errors == [], "the fixture is a valid request"
        return [offer_start(offer) for offer in find_availability(request).offers]

    room = Participant(id="room-4", kind="resource", zone="UTC", calendar=[late])
    assert offered("room-4", [room], rest) == [], (
        "the default `who` is every host, and a room is a host"
    )
    assert offered("room-4", [room], and_who(rest, {"kind": "person"})) == ["2027-06-15T07:00Z"], (
        "`and_who(person)` keeps a resource room out of a host rule"
    )

    ana = Participant(id="ana", zone="UTC", calendar=[])
    tom = Participant(id="tom", role="attendee", zone="UTC", calendar=[late])
    assert offered("ana", [ana, tom], rest) == ["2027-06-15T07:00Z"], (
        "the default `who` never reaches an attendee"
    )
    assert offered("ana", [ana, tom], and_who(rest, {"kind": "person"})) == ["2027-06-15T07:00Z"], (
        "`and_who(person)` keeps the default host clause, so the attendee stays out"
    )
    assert offered("ana", [ana, tom], with_updates(rest, who=KindSelector(kind="person"))) == [], (
        "the twin `with_updates(who=person)` drops the host clause and reaches the attendee"
    )


def test_except_who_exempts_the_named_host_and_leaves_attendees_alone() -> None:
    """``except_who`` narrows ``who`` by ``not(selector)``: every other host is judged.

    The exempt host fits while the ordinary host is still bound by the cap, and the
    default ``Role::Host`` clause is what keeps an attendee out of the judgement.
    """

    def held(id: str, role: Role) -> Participant:
        return Participant(
            id=id,
            role=role,
            zone="UTC",
            calendar=[Block(span=("2027-06-14T09:00Z", "2027-06-14T09:30Z"), tags=["meeting"])],
        )

    def free(id: str) -> Participant:
        return Participant(id=id, zone="UTC", calendar=[])

    def cap() -> Rule:
        return presets.except_who(presets.cap_per_day({"tag": "meeting"}, 1), {"ids": ["ceo"]})

    def offered(host: str, participants: list[Participant], rule: Rule) -> list[str]:
        request = Request(
            now="2027-06-14T00:00Z",
            goal=single_goal(
                "30m",
                Requirement(all=[person(host)]),
                zone="UTC",
                search_window=("2027-06-14T14:00Z", "2027-06-14T14:30Z"),
                candidates=["2027-06-14T14:00Z"],
                tags=["meeting"],
            ),
            participants=participants,
            rules=[rule],
        )
        assert validate(request).errors == [], "the fixture is a valid request"
        return [offer_start(offer) for offer in find_availability(request).offers]

    assert offered("ana", [held("ana", "host"), free("ceo")], cap()) == [], (
        "the cap still binds a host it does not except"
    )
    assert offered("ceo", [held("ceo", "host")], cap()) == ["2027-06-14T14:00Z"], (
        "`except_who` narrows `who`, so the exempt host fits"
    )
    assert offered("ana", [free("ana"), held("tom", "attendee"), free("ceo")], cap()) == [
        "2027-06-14T14:00Z"
    ], "the default `Role::Host` clause keeps an attendee out of the cap"

    reaching_people = presets.except_who(
        with_updates(presets.cap_per_day({"tag": "meeting"}, 1), who=KindSelector(kind="person")),
        {"ids": ["ceo"]},
    )
    assert (
        offered("ana", [free("ana"), held("tom", "attendee"), free("ceo")], reaching_people) == []
    ), "a cap whose `who` is replaced with `kind: person` reaches the attendee"


def test_and_who_and_except_who_reject_a_value_they_could_never_mean() -> None:
    """A rule that is not a model, and a selector the model refuses, are the package's error."""
    hours = presets.business_hours()
    for narrow, field in ((and_who, "`all`"), (except_who, "`not_`")):
        with pytest.raises(OpportuneError) as raised:
            narrow({"kind": "window"}, {"tag": "vip"})  # pyright: ignore[reportArgumentType]
        assert raised.value.code == "invalid_argument"
        assert "`rule`" in raised.value.message

        with pytest.raises(OpportuneError) as raised:
            narrow(hours, {"idz": ["ana"]})
        assert raised.value.code == "invalid_argument"
        assert field in raised.value.message, (
            "the rejection names the selector field the argument became"
        )
        assert "`idz`" in raised.value.message, "and the key the caller wrote"

        with pytest.raises(OpportuneError) as raised:
            narrow(hours.params, {"tag": "vip"})  # pyright: ignore[reportArgumentType]
        assert raised.value.code == "invalid_argument"
        assert "`rule`" in raised.value.message, "a generated model that is not a rule is refused"


def test_unless_keeps_runtime_rule_type_and_horizon_accepts_mapping() -> None:
    """`unless` keeps runtime rule instances; `horizon` accepts mapping forms."""
    capped = unless(presets.cap_per_day({"tag": "interview"}, 2), {"tag": "vip"})
    assert isinstance(capped, CapRule)
    assert capped.params.limit == 2

    policy = unless(
        presets.status_policy([StatusPolicyEntry(status="tentative", effect="ignore")]),
        {"tag": "vip"},
    )
    assert isinstance(policy, StatusPolicyRule)
    assert policy.kind == "status_policy"

    mapped_horizon = presets.horizon({"calendar": "org", "working_days": 3})
    assert mapped_horizon.params.max == WorkingDaysMax(calendar="org", working_days=3)
