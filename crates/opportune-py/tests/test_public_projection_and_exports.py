"""Package root export surface and public-projection contracts (`public_response`,
`public_slot_check`)."""

import pytest
from pydantic import ValidationError

import opportune
from opportune import (
    MARKER_EVENT_KEY,
    MARKER_TAGS,
    Engine,
    Explain,
    OpportuneError,
    Participant,
    PublicOffer,
    PublicResponse,
    PublicSlotCheck,
    Request,
    Requirement,
    _models,
    check_slot,
    check_slot_json,
    find_availability,
    find_availability_json,
    offer_to_proposal,
    person,
    presets,
    public_response,
    public_slot_check,
    required_ranges_json,
    single_goal,
    to_slot_check_request,
    validate_json,
)
from opportune.adapters import google, graph


def test_every_generated_model_and_type_alias_is_exported_from_the_package() -> None:
    """The generated module declares its exports, so the check is exhaustive.

    ``_models.__all__`` is written from the generated module's own ``class`` and
    ``type ... =`` lines by the codegen post-pass, so a model or an ``Annotated``
    alias the schema gains is covered the moment the codegen writes it — a
    ``__module__`` walk alone cannot see the aliases. A generated name the package
    root does not re-export is a model a caller can only reach by importing a
    private module.
    """
    assert _models.__all__, "the generated module declares what it defines"

    unexported = sorted(name for name in _models.__all__ if name not in opportune.__all__)
    assert not unexported, f"`opportune` does not export {unexported}"
    assert all(hasattr(opportune, name) for name in _models.__all__), (
        "a name in `__all__` is not reachable as an attribute, so `from opportune import *` "
        "would fail on it"
    )

    defined = {
        name
        for name, value in vars(_models).items()
        if not name.startswith("_") and getattr(value, "__module__", None) == _models.__name__
    }
    assert defined <= set(_models.__all__), (
        f"the declaration misses the models {sorted(defined - set(_models.__all__))}"
    )
    for alias in ("Rule", "Selector", "Span"):
        assert alias in _models.__all__, f"the declaration covers the `{alias}` type alias"


def test_the_sugar_module_is_reachable_from_the_package() -> None:
    """`opportune.sugar` is a submodule a caller reaches through the package.

    Pyright strict accepts `opportune.sugar.person(…)` only when the package declares
    the module, so the export is what makes the sugar helpers reachable under the same
    name a runtime import finds, and what `from opportune import *` carries. The names
    are read off the sugar module's own declaration rather than listed here, so a
    helper it gains is covered the moment the codegen-free module exports it.
    """
    assert "sugar" in opportune.__all__
    assert opportune.sugar.person("ana") == person("ana")
    for name in opportune.sugar.__all__:
        assert name in opportune.__all__, f"`opportune` does not re-export sugar's `{name}`"
        assert getattr(opportune, name) is getattr(opportune.sugar, name), name


def test_the_adapters_marker_constants_are_reachable_from_the_package() -> None:
    assert MARKER_TAGS == graph.MARKER_TAGS == google.MARKER_TAGS == "opportune.tags"
    assert (
        MARKER_EVENT_KEY
        == graph.MARKER_EVENT_KEY
        == google.MARKER_EVENT_KEY
        == ("opportune.event_key")
    )


def test_top_level_json_free_functions_match_engine_methods() -> None:
    """Top-level `*_json` free functions mirror `Engine.*_json` and TypeScript exports."""
    request = Request(
        now="2027-06-14T08:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="UTC",
            search_window=("2027-06-14T09:00Z", "2027-06-14T10:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
    )
    engine = Engine()
    proposal = offer_to_proposal(engine.find_availability(request).offers[0])

    assert find_availability_json(request) == engine.find_availability_json(request)
    assert check_slot_json(to_slot_check_request(request, proposal)) == engine.check_slot_json(
        to_slot_check_request(request, proposal)
    )
    assert validate_json(request) == engine.validate_json(request)
    assert required_ranges_json(request) == engine.required_ranges_json(request)


def test_the_public_projection_is_reachable_and_typed_by_the_package() -> None:
    """A public route's two models and two helpers are the package's own surface.

    The projection is exported from the package root rather than reached through a
    private module, so a route can declare ``PublicResponse``/``PublicSlotCheck`` as
    its ``response_model`` and call the helper that builds one. ``Payload`` is
    exported for the same reason: the adapter signatures name it, so a caller
    annotating the payload it forwards should be able to name it too.
    """
    exported = {
        "Payload",
        "PublicOffer",
        "PublicOfferEvent",
        "PublicResponse",
        "PublicSlotCheck",
        "public_response",
        "public_slot_check",
    }
    missing = sorted(exported - set(opportune.__all__))
    assert not missing, f"`opportune` does not export {missing}"
    assert all(hasattr(opportune, name) for name in exported)
    assert opportune.public_response is public_response
    assert opportune.public_slot_check is public_slot_check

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
    )
    answer = engine.find_availability(request)
    projected = public_response(answer)

    assert isinstance(projected, PublicResponse)
    assert isinstance(projected.offers[0], PublicOffer)
    assert projected.offers[0].events[0].part == "main"
    assert projected.offers[0].events[0].event_date == answer.offers[0].events[0].event_date
    assert projected.offers[0].events[0].display_date == answer.offers[0].events[0].display_date
    assert projected.next_cursor is None, "a whole list has no next page to fetch"
    assert set(projected.model_dump()) == {
        "dates",
        "meta",
        "next_cursor",
        "offers",
        "truncated",
    }
    assert set(answer.model_dump()) == {
        "dates",
        "excluded",
        "excluded_truncated",
        "meta",
        "next_cursor",
        "offers",
        "truncated",
        "warnings",
    }, "the full answer an operator route serves is untouched"

    check = engine.check_slot(
        to_slot_check_request(
            request,
            {"events": [{"part": "main", "start": "2027-06-14T09:00Z", "assignment": [["ana"]]}]},
        )
    )
    verdict = public_slot_check(check)
    assert isinstance(verdict, PublicSlotCheck)
    assert verdict.valid is check.valid
    assert set(verdict.model_dump()) == {"flags", "meta", "valid"}


def test_every_field_the_public_projection_keeps_is_the_answers_own() -> None:
    """A projection is a field-by-field copy, so each field it keeps reads its own.

    The shape tests say which fields a visitor is served; this one says each of them
    still holds what the answer held. The two truncation flags are the pair that
    makes the difference visible: an explanation cut short leaves
    ``excluded_truncated`` true while the offer list is whole, so a projection that
    read the wrong one tells a visitor its list of times is incomplete — or that a
    cut list is every time available — with nothing in the document looking wrong.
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
        # No calendar at all, so every offer is flagged `calendar_unknown`: the one
        # flag the projection keeps is a list a copy could leave behind.
        participants=[Participant(id="ana", zone="UTC")],
        rules=[presets.business_hours("mon-sun", "09:00-17:00")],
        # One exclusion is reported, so the operator's answer says the explanation
        # was cut short while the offer list itself was not.
        explain=Explain(limit=1),
    )
    answer = engine.find_availability(request)
    assert answer.truncated is False and answer.excluded_truncated is True, (
        "the fixture distinguishes the two flags"
    )

    projected = public_response(answer)

    assert projected.truncated is answer.truncated
    assert projected.dates == answer.dates
    assert projected.meta == answer.meta
    assert projected.next_cursor == answer.next_cursor
    assert len(projected.offers) == len(answer.offers)
    for kept, source in zip(projected.offers, answer.offers, strict=True):
        assert kept.flags == source.flags == ["calendar_unknown"]
        assert [
            (event.part, event.start, event.end, event.event_date, event.display_date)
            for event in kept.events
        ] == [
            (event.part, event.start, event.end, event.event_date, event.display_date)
            for event in source.events
        ]

    check = engine.check_slot(
        to_slot_check_request(
            request,
            {"events": [{"part": "main", "start": "2027-03-09T15:00Z", "assignment": [["ana"]]}]},
        )
    )
    verdict = public_slot_check(check)

    assert verdict.valid is check.valid
    assert verdict.flags == check.flags == ["calendar_unknown"]
    assert verdict.meta == check.meta


def test_public_response_preserves_distinct_event_and_display_dates_across_zones() -> None:
    """When event and display zones fall on different civil dates, projection keeps both."""
    engine = Engine()
    request = Request(
        now="2027-06-14T00:00Z",
        goal=single_goal(
            "30m",
            Requirement(all=[person("ana")]),
            zone="America/New_York",
            display_zone="Europe/London",
            search_window=("2027-06-14T23:30Z", "2027-06-15T01:00Z"),
        ),
        participants=[Participant(id="ana", zone="America/New_York", calendar=[])],
    )
    answer = engine.find_availability(request)
    projected = public_response(answer)

    assert answer.offers, "the cross-midnight window offers starts"
    source_event = answer.offers[0].events[0]
    projected_event = projected.offers[0].events[0]
    assert projected_event.event_date == source_event.event_date == "2027-06-14"
    assert projected_event.display_date == source_event.display_date == "2027-06-15"
    assert projected_event.event_date != projected_event.display_date


def test_public_projection_accepts_mappings_and_rejects_malformed_inputs() -> None:
    """`public_response` and `public_slot_check` read models or wire mappings and
    never leak raw AttributeError or ValidationError."""
    request = Request(
        now="2027-06-14T08:00Z",
        goal=single_goal(
            "30m",
            {"all": [person("ana")]},
            zone="UTC",
            search_window=("2027-06-14T09:00Z", "2027-06-14T11:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
    )
    response = find_availability(request)
    response_doc = response.model_dump(by_alias=True, exclude_none=True)
    assert public_response(response_doc) == public_response(response)

    check = check_slot(to_slot_check_request(request, offer_to_proposal(response.offers[0])))
    check_doc = check.model_dump(by_alias=True, exclude_none=True)
    assert public_slot_check(check_doc) == public_slot_check(check)

    # A document written by a newer engine carries fields this build has no name
    # for. The response models are open for exactly that, so the projection reads
    # what it knows and drops the rest rather than failing a rolling deploy.
    assert public_response({**response_doc, "future_field": "v0.2"}) == public_response(response)
    assert public_slot_check({**check_doc, "future_field": "v0.2"}) == public_slot_check(check)

    bad_responses: tuple[object, ...] = (
        None,
        5,
        "not a response",
        {},
        {**response_doc, "dates": "2027-06-14"},
    )
    for bad in bad_responses:
        with pytest.raises(OpportuneError) as raised:
            public_response(bad)  # pyright: ignore[reportArgumentType]
        assert raised.value.code == "invalid_argument", repr(bad)
        assert "`response`" in raised.value.message
        if isinstance(bad, dict):
            assert isinstance(raised.value.__cause__, ValidationError)

    # An answer stored before an offer carried its dates is refused at either
    # missing field rather than projected without it.
    for missing in ("event_date", "display_date"):
        stored = {
            **response_doc,
            "offers": [
                {
                    **response_doc["offers"][0],
                    "events": [
                        {
                            key: value
                            for key, value in response_doc["offers"][0]["events"][0].items()
                            if key != missing
                        }
                    ],
                }
            ],
        }
        with pytest.raises(OpportuneError) as raised:
            public_response(stored)
        assert raised.value.code == "invalid_argument"
        assert missing in raised.value.message

    bad_checks: tuple[object, ...] = (
        None,
        5,
        [],
        {},
        {**check_doc, "valid": "nope"},
    )
    for bad in bad_checks:
        with pytest.raises(OpportuneError) as raised:
            public_slot_check(bad)  # pyright: ignore[reportArgumentType]
        assert raised.value.code == "invalid_argument", repr(bad)
        assert "`check`" in raised.value.message
        if isinstance(bad, dict):
            assert isinstance(raised.value.__cause__, ValidationError)


def _stored_projection_documents() -> tuple[dict[str, object], dict[str, object]]:
    """One answer and one slot check, as the wire documents a deployment stores."""
    request = Request(
        now="2027-06-14T08:00Z",
        goal=single_goal(
            "30m",
            {"all": [person("ana")]},
            zone="UTC",
            search_window=("2027-06-14T09:00Z", "2027-06-14T11:00Z"),
        ),
        participants=[Participant(id="ana", zone="UTC", calendar=[])],
    )
    response = find_availability(request)
    check = check_slot(to_slot_check_request(request, offer_to_proposal(response.offers[0])))
    return (
        response.model_dump(by_alias=True, exclude_none=True),
        check.model_dump(by_alias=True, exclude_none=True),
    )


@pytest.mark.parametrize(
    ("dropped", "changed", "field"),
    [
        ((), {"dates": "2027-06-14"}, "dates"),
        (("offers",), {}, "offers"),
    ],
    ids=["dates-is-text", "offers-missing"],
)
def test_a_refused_response_document_is_rejected_at_the_field_the_model_named(
    dropped: tuple[str, ...], changed: dict[str, object], field: str
) -> None:
    """A stored answer the model refuses names the field that is wrong, not the argument.

    What is at fault is the document's own field — `dates` written as text, an
    answer with no `offers` — so the rejection has to name that field, with the
    model's finding chained for the log or debugger reading a stored document. A
    rejection naming only the helper's own argument, or one with no chained finding,
    leaves an operator holding a document with nowhere to look.

    A key no response names is deliberately not a case: the response models are
    open, because serde reads them without `deny_unknown_fields`, so an older
    deployment has to accept a field a newer engine added. The projection drops it
    instead, which is what makes the additive release safe mid-roll.

    The package's own shape for the class is kept: the argument itself is what the
    error is about, so there is no request field path and no finding list on the
    error, and the model's finding stays on the `__cause__`.
    """
    response_doc, _ = _stored_projection_documents()
    for key in dropped:
        response_doc.pop(key)
    response_doc.update(changed)

    with pytest.raises(OpportuneError) as raised:
        public_response(response_doc)

    assert raised.value.code == "invalid_argument"
    assert f"`{field}`" in raised.value.message, raised.value.message
    assert raised.value.path is None, "the stored document is at fault, not a request field"
    assert raised.value.errors == [], "the model's own findings stay on the cause"
    assert isinstance(raised.value.__cause__, ValidationError)
    assert raised.value.__cause__.errors(include_url=False)[0]["loc"] == (field,), (
        "the chained finding names the field the message names"
    )


@pytest.mark.parametrize(
    ("dropped", "changed", "field"),
    [
        ((), {"valid": "nope"}, "valid"),
        (("flags",), {}, "flags"),
    ],
    ids=["valid-is-text", "flags-missing"],
)
def test_a_refused_slot_check_document_is_rejected_at_the_field_the_model_named(
    dropped: tuple[str, ...], changed: dict[str, object], field: str
) -> None:
    """A stored slot check the model refuses names the verdict's field at fault.

    The confirmation helper reads a stored check as readily as the search helper
    reads a stored answer, so the same contract holds: `valid` given as text, or a
    check with no `flags`, is rejected at that field with the model's finding
    chained, rather than as an `AttributeError` from reading the mapping or a
    `ValidationError` Pydantic raised past the boundary. A key no check names is not
    a case here either: the verdict is open to a newer engine's additive field for
    the same reason the answer is.
    """
    _, check_doc = _stored_projection_documents()
    for key in dropped:
        check_doc.pop(key)
    check_doc.update(changed)

    with pytest.raises(OpportuneError) as raised:
        public_slot_check(check_doc)

    assert raised.value.code == "invalid_argument"
    assert f"`{field}`" in raised.value.message, raised.value.message
    assert raised.value.path is None, "the stored document is at fault, not a request field"
    assert raised.value.errors == [], "the model's own findings stay on the cause"
    assert isinstance(raised.value.__cause__, ValidationError)
    assert raised.value.__cause__.errors(include_url=False)[0]["loc"] == (field,), (
        "the chained finding names the field the message names"
    )
