"""Served FastAPI OpenAPI schema contracts for generated models and envelopes."""

import json
import re

from fastapi.testclient import TestClient

from tests.fastapi_helpers import create_app

# A JSON value: the model schemas this suite reads are nested maps, and the walkers
# below need their keys typed rather than `Any` to stay inside the project's strict
# pyright.
type Json = str | int | float | bool | list["Json"] | dict[str, "Json"] | None


def _defaulted_properties(value: Json, pointer: str, found: dict[str, dict[str, Json]]) -> None:
    """Collects every property schema in `value` that carries a `default`."""
    if isinstance(value, dict):
        for key, inner in value.items():
            if key == "properties" and isinstance(inner, dict):
                for field, schema in inner.items():
                    if isinstance(schema, dict) and "default" in schema:
                        found[f"{pointer}/properties/{field}"] = schema
            _defaulted_properties(inner, f"{pointer}/{key}", found)
    elif isinstance(value, list):
        for index, inner in enumerate(value):
            _defaulted_properties(inner, f"{pointer}/{index}", found)


def _admits_null(schema: dict[str, Json]) -> bool:
    """Whether `schema` admits `null`: a type that names it, or an arm that does."""
    types = schema.get("type")
    if types == "null" or (isinstance(types, list) and "null" in types):
        return True
    for keyword in ("anyOf", "oneOf"):
        arms = schema.get(keyword)
        if isinstance(arms, list) and any(
            _admits_null(arm) for arm in arms if isinstance(arm, dict)
        ):
            return True
    return False


def test_the_openapi_document_describes_the_cursor_the_public_route_serves() -> None:
    """A client generated from the served schema learns the field exists.

    ``next_cursor`` is optional, so its schema states the `null` the bundle gives
    it as its default, beside the prose that says what it is for.
    """
    schema = create_app().openapi()["components"]["schemas"]["PublicResponse"]
    cursor = schema["properties"]["next_cursor"]

    assert cursor.get("description", "").strip(), "the field's prose reaches the document"
    assert _admits_null(cursor), "the served schema admits the `null` a whole list defaults to"


def test_the_served_selector_schema_is_the_wire_documents_any_of() -> None:
    """Which arm validates is a validator's business; the document states the wire.

    The published wire schema — the generated `schema.json` the TypeScript types and
    the engine's own goldens come from — describes a selector as `anyOf` over its
    forms under its own title. Keying the union so one arm reports is a
    validation decision, and a keyed union renders as `oneOf` and drops the alias's
    title, which leaves the served document describing the validator instead of the
    wire and disagreeing with the bundle a client may generate its types from.
    """
    app = create_app()
    with TestClient(app) as client:
        document = client.get("/openapi.json").json()

    selector = document["components"]["schemas"]["Selector"]
    assert "oneOf" not in selector, selector
    assert selector["title"] == "Selector", selector
    assert {entry["$ref"] for entry in selector["anyOf"]} == {
        f"#/components/schemas/{arm}"
        for arm in (
            "MatchAll",
            "TagSelector",
            "AnySelector",
            "AllSelector",
            "NotSelector",
            "IdsSelector",
            "RoleSelector",
            "KindSelector",
        )
    }, selector


def test_the_openapi_document_carries_the_field_prose_the_span_shape_and_the_envelope() -> None:
    """A generated model's schema is the API document, so its prose has to survive.

    A description is not prose when it reaches a client as the docstring's own
    markup: the envelope is this package's model rather than the schema's, so its
    fields state descriptions of their own and none of the source's cross-reference
    markup is served.
    """
    app = create_app()
    with TestClient(app) as client:
        answer = client.get("/openapi.json")

    assert answer.status_code == 200, answer.text
    document = answer.json()
    schemas = document["components"]["schemas"]

    assert schemas["Request"]["properties"]["now"]["description"].strip(), (
        "the current instant's description reaches the served schema"
    )
    span = schemas["Goal"]["properties"]["search_window"]
    assert span["$ref"] == "#/components/schemas/Span"
    assert schemas["Span"]["prefixItems"] == [{"type": "string"}, {"type": "string"}], (
        "a two-instant span is a tuple in the schema, not an unconstrained array"
    )
    assert schemas["Span"]["minItems"] == schemas["Span"]["maxItems"] == 2

    assert set(schemas["ErrorEnvelope"]["properties"]) == {"code", "message", "path", "errors"}
    envelope = schemas["ErrorEnvelope"]
    assert envelope["description"].strip(), "the envelope's own prose reaches the document"
    undescribed = [
        name for name, schema in envelope["properties"].items() if not schema.get("description", "")
    ]
    assert not undescribed, f"these envelope fields describe nothing to a client: {undescribed}"
    markup = re.findall(r":[a-z]+:`[^`]*`", json.dumps(document))
    assert not markup, f"documentation markup reached the served schema: {markup}"
    assert document["paths"]["/availability"]["post"]["responses"]["422"]["content"][
        "application/json"
    ]["schema"] == {"$ref": "#/components/schemas/ErrorEnvelope"}


def test_the_served_openapi_admits_null_wherever_a_field_defaults() -> None:
    """The served document and the published bundle describe one format.

    The bundle marks every field the wire reads an explicit `null` as the default of
    with a null arm, and the models this app serves are generated from that bundle,
    so the served document has to carry the same arm. Otherwise a client generated
    from the API document accepts a document the published bundle rejects, or the
    other way round, and one of the two is the artefact its consumer was told to
    trust. The field set is derived from the served document itself: a `default` is
    what makes a field one the specification defaults.
    """
    schemas = create_app().openapi()["components"]["schemas"]

    defaulted: dict[str, dict[str, Json]] = {}
    for name, schema in schemas.items():
        _defaulted_properties(schema, name, defaulted)
    assert len(defaulted) > 20, f"only {len(defaulted)} defaulted fields were found"

    silent = [pointer for pointer, schema in defaulted.items() if not _admits_null(schema)]
    assert not silent, (
        f"these fields default but their served schema has no null arm: {silent}; "
        "the published bundle states one, so the two documents disagree"
    )

    # One defaulted field pinned by name, so the walk above cannot pass by finding
    # nothing that matters: the served `participants` offers the array a caller writes
    # and the `null` a binding that fills every key writes.
    participants = schemas["Request"]["properties"]["participants"]
    assert participants["anyOf"][0]["type"] == "array", participants
    assert _admits_null(participants), participants


def test_the_served_openapi_states_the_weight_bound_the_models_enforce() -> None:
    """The API document a client generates its request type from states the weight range.

    A weight is constrained at the map's values, so the bound is one level inside the
    field: a served document that stated the value type without its range would let a
    client generated from it build a weight the server refuses, and the client would
    learn the range only from a `422`. The models enforce it either way, so nothing
    else here would notice the two documents disagreeing.
    """
    weights = create_app().openapi()["components"]["schemas"]["Request"]["properties"]["weights"]
    assert any(arm.get("type") == "object" for arm in weights["anyOf"]), weights
    map_arm = next(arm for arm in weights["anyOf"] if arm.get("type") == "object")
    values = map_arm["additionalProperties"]

    assert values["type"] == "integer", values
    assert values["minimum"] == -(2**31), values
    assert values["maximum"] == 2**31 - 1, values


def test_the_confirmation_route_serves_the_single_body_it_reads() -> None:
    """A client generated from the served document sends one confirmation object.

    The route declares one body model, so the document has one body schema: what a
    caller confirming a booking holds, with no search window, grid, candidate list or
    display zone for the schema to advertise. Both input models are closed, so a
    generated client also knows the engine refuses a field it does not describe.
    """
    openapi = create_app().openapi()
    body = openapi["paths"]["/check-slot"]["post"]["requestBody"]["content"]["application/json"]
    assert body["schema"] == {"$ref": "#/components/schemas/SlotCheckRequest"}, body

    schemas = openapi["components"]["schemas"]
    assert set(schemas["SlotCheckGoal"]["properties"]) == {"parts", "zone"}
    assert set(schemas["SlotCheckRequest"]["properties"]) == {
        "calendars",
        "exclude_event_keys",
        "goal",
        "now",
        "occurrences",
        "participants",
        "proposal",
        "rules",
    }
    for model in ("SlotCheckGoal", "SlotCheckRequest"):
        assert schemas[model]["additionalProperties"] is False, model
