"""The stateless confirmation: one document, the fields it reads, and its pointers.

A search request answers "when can this happen?"; a confirmation answers "is this one
proposed booking allowed?" and reads none of the search window, grid, candidate
starts, display zone, weights, limit, explanation or cursor a search carries. The two
are separate documents on the wire, so `check_slot` takes a `SlotCheckRequest` and a
search request is not one: it is rejected for the search field it carries rather than
having that field quietly ignored.
"""

import asyncio
import json

import pytest

from opportune import (
    Engine,
    Explain,
    OpportuneError,
    Part,
    Participant,
    Proposal,
    ProposalEvent,
    Request,
    Requirement,
    Rule,
    SlotCheckGoal,
    SlotCheckRequest,
    check_slot,
    check_slot_async,
    check_slot_json,
    check_slot_json_async,
    person,
    presets,
    single_goal,
)


def _confirmation() -> SlotCheckRequest:
    """One 30-minute booking for one participant, with only the fields it reads."""
    return SlotCheckRequest(
        now="2027-03-09T15:00Z",
        goal=SlotCheckGoal(
            parts=[Part(duration="30m", requirement=Requirement(all=[person("ana")]))],
            zone="UTC",
        ),
        proposal=Proposal(
            events=[ProposalEvent(part="main", start="2027-03-09T15:00Z", assignment=[["ana"]])]
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
    )


def test_a_stateless_confirmation_answers_through_every_entry_point() -> None:
    """A confirmation carries what the check reads and nothing a search would.

    The same document answers as the generated model and as the mapping a route
    forwards, through the typed, JSON, awaited and module-level forms, so a caller
    that confirms a booking never names a search field to reach the engine.
    """
    engine = Engine()
    confirmation = _confirmation()
    document = confirmation.model_dump(by_alias=True, exclude_none=True)

    for search_only in ("weights", "limit", "explain", "cursor"):
        assert search_only not in document, "a confirmation carries no request-level search field"
    for search_only in ("search_window", "grid", "candidates", "display_zone"):
        assert search_only not in document["goal"], "a confirmation goal carries no search field"

    checked = engine.check_slot(confirmation)
    assert checked.valid is True, "an empty calendar allows the booking"
    assert checked.reasons == []

    text = engine.check_slot_json(confirmation)
    assert json.loads(text) == json.loads(
        checked.model_dump_json(by_alias=True, exclude_none=True)
    ), "the JSON form is the typed answer's own document"
    assert engine.check_slot(document) == checked, "a mapping is the same document"
    assert engine.check_slot_json(document) == text
    assert asyncio.run(engine.check_slot_async(document)) == checked
    assert asyncio.run(engine.check_slot_json_async(confirmation)) == text

    # The module-level forms answer from the shared engine with the same document.
    assert check_slot(confirmation) == checked
    assert check_slot(document) == checked
    assert check_slot_json(document) == text
    assert asyncio.run(check_slot_async(confirmation)) == checked
    assert asyncio.run(check_slot_json_async(document)) == text


def test_defaulted_confirmation_collections_accept_explicit_null() -> None:
    """A stored document may spell each defaulted collection as `null`.

    The wire format reads those nulls as the same defaults as omitted fields, and the
    generated confirmation model has to preserve that convention through the typed
    mapping boundary just as it does for a search request.
    """
    engine = Engine()
    omitted = _confirmation().model_dump(by_alias=True, exclude_none=True)
    fields = ("participants", "rules", "occurrences", "exclude_event_keys", "calendars")
    for field in fields:
        omitted.pop(field, None)
    with_nulls = {**omitted, **dict.fromkeys(fields)}

    parsed = SlotCheckRequest.model_validate(with_nulls)
    assert all(getattr(parsed, field) is None for field in fields)
    with pytest.raises(OpportuneError) as from_nulls:
        engine.check_slot(with_nulls)
    with pytest.raises(OpportuneError) as from_omissions:
        engine.check_slot(omitted)
    assert from_nulls.value.code == from_omissions.value.code == "invalid_request"
    assert [(finding.code, finding.path) for finding in from_nulls.value.errors] == [
        ("participant_unknown", "/goal/parts/0/requirement/all/0")
    ]
    assert from_nulls.value.errors == from_omissions.value.errors


@pytest.mark.parametrize(
    ("carrier", "field", "value"),
    [
        ("", "weights", {"ana": 2}),
        ("", "limit", 10),
        ("", "explain", {"limit": 10}),
        ("", "cursor", "opaque"),
        ("/goal", "search_window", ["2027-03-09T15:00Z", "2027-03-09T18:00Z"]),
        ("/goal", "grid", {"step": "30m"}),
        ("/goal", "candidates", ["2027-03-09T15:00Z"]),
        ("/goal", "display_zone", "UTC"),
    ],
)
def test_a_search_field_on_a_confirmation_is_refused_at_its_field(
    carrier: str, field: str, value: object
) -> None:
    """A confirmation states no search field at either level.

    The generated models are closed, so a forwarded search request's weights, limit,
    explanation, cursor, search window, grid, candidate starts or display zone is an
    unknown key at the object carrying it rather than a value the engine silently
    ignores.
    """
    document = _confirmation().model_dump(by_alias=True, exclude_none=True)
    selected: dict[str, object] = document["goal"] if carrier else document
    selected[field] = value

    with pytest.raises(OpportuneError) as raised:
        Engine().check_slot(document)

    error = raised.value
    assert error.code == "invalid_request", error.message
    assert [(finding.code, finding.path) for finding in error.errors] == [
        ("extra_forbidden", f"{carrier}/{field}")
    ], error.errors


def test_a_search_request_is_not_a_confirmation() -> None:
    """A caller confirms by projecting its search request, not by handing it over.

    The model is refused as the wrong kind of document, and the mapping it is
    stored as is refused field by field, so the mistake surfaces at the boundary
    rather than as a confirmation built from fields the check never reads.
    """
    engine = Engine()
    request = Request(
        now="2027-03-09T15:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-03-09T15:00Z", "2027-03-09T18:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
        weights={"ana": 2},
        explain=Explain(limit=10),
        cursor="opaque",
    )

    with pytest.raises(OpportuneError) as raised:
        engine.check_slot(request)  # pyright: ignore[reportArgumentType]

    assert raised.value.code == "invalid_request", raised.value.message
    assert "the confirmation is neither a SlotCheckRequest nor a mapping" in (raised.value.message)

    with pytest.raises(OpportuneError) as raised:
        engine.check_slot(request.model_dump(by_alias=True, exclude_none=True))

    error = raised.value
    assert error.code == "invalid_request", error.message
    paths = {finding.path for finding in error.errors}
    assert {
        "/goal/search_window",
        "/weights",
        "/explain",
        "/cursor",
    } <= paths, f"every search field the document carries is named: {paths}"


def test_a_malformed_proposal_reports_a_pointer_into_the_confirmation() -> None:
    """The proposal is embedded, so its pointers name where it sits in the document.

    A domain rejection and a wire parse failure each name the proposal field at
    fault, under the `/proposal` object, so a client resolving the pointer lands on
    the field it has to change in the body it sent.
    """
    engine = Engine()

    two_hosts = _confirmation()
    two_hosts.proposal.events[0].assignment = [["ana"], ["ana"]]
    with pytest.raises(OpportuneError) as raised:
        engine.check_slot(two_hosts)
    assert raised.value.code == "proposal_term_count", raised.value.message
    assert raised.value.path == "/proposal/events/0/assignment"

    unreadable = _confirmation()
    unreadable.proposal.events[0].start = "not an instant"
    with pytest.raises(OpportuneError) as raised:
        engine.check_slot(unreadable)
    assert raised.value.code == "date_invalid", raised.value.message
    assert raised.value.path == "/proposal/events/0/start"


def test_a_confirmation_reads_its_own_goal_and_rules() -> None:
    """The check reads the confirmation's own goal, participants and rules.

    A rule that scopes a participant's hours applies exactly as it does to the
    search that offered the slot: the same booking is valid inside the window and
    refused outside it.
    """
    engine = Engine()
    goal = SlotCheckGoal(
        parts=[Part(duration="30m", requirement=Requirement(all=[person("ana")]))],
        zone="UTC",
    )
    participants = [Participant(id="ana", zone="UTC", calendar=[])]
    rules: list[Rule] = [presets.business_hours("mon-fri", "09:00-17:00", rule_id="hours")]
    inside = SlotCheckRequest(
        now="2027-03-09T09:00Z",
        goal=goal,
        proposal=Proposal(
            events=[ProposalEvent(part="main", start="2027-03-09T10:00Z", assignment=[["ana"]])]
        ),
        participants=participants,
        rules=rules,
    )
    outside = SlotCheckRequest(
        now="2027-03-09T09:00Z",
        goal=goal,
        proposal=Proposal(
            events=[ProposalEvent(part="main", start="2027-03-09T19:00Z", assignment=[["ana"]])]
        ),
        participants=participants,
        rules=rules,
    )

    assert engine.check_slot(inside).valid is True
    refused = engine.check_slot(outside)
    assert refused.valid is False
    assert [(reason.code, reason.rule) for reason in refused.reasons] == [
        ("outside_window", "hours")
    ], refused.reasons
