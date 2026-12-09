/**
 * Reading a rule, a working calendar and a goal as the canonical documents the Rust
 * wire layer writes, and pinning the schema version those documents carry.
 *
 * The parsers validate documents already known to be at this build's schema version
 * (such as an API request body or newly authored configuration) with the engine's own
 * validation and canonical spelling, instead of a second validator written in
 * TypeScript. Every case here therefore pins what a caller can observe: the defaults
 * the wire layer resolves, the normalization a spelling receives, the code and RFC
 * 6901 pointer of a refused document, and the fact that strings and non-plain objects
 * are refused rather than sniffed. The first case pins the version a response is
 * written with against the constant the package states.
 *
 * The `safeParse*` wrappers are the non-throwing half: a document the wire layer
 * refused comes back as `{ ok: false }`, while a failure of this package or its module
 * stays an exception. The rethrow of an infrastructure failure is proved where that
 * failure is reachable, in `module_load_failure.test.mjs`.
 *
 * Run against the built package, so build it first:
 *
 * ```sh
 * npm --prefix crates/opportune-wasm/js test
 * ```
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  SCHEMA_VERSION,
  findAvailability,
  httpStatusForError,
  OpportuneError,
  parseCalendar,
  parseGoal,
  parseRule,
  safeParseCalendar,
  safeParseGoal,
  safeParseRule,
} from "../dist/index.js";

/** One bookable half hour, so the answer below carries the schema version it was written with. */
const REQUEST = {
  now: "2027-06-14T08:00Z",
  goal: {
    zone: "UTC",
    search_window: ["2027-06-14T08:00Z", "2027-06-14T12:00Z"],
    parts: [{ id: "main", duration: "30m", requirement: { all: [{ person: "ana" }] } }],
  },
  participants: [{ id: "ana", zone: "UTC", calendar: [] }],
};

/** A rule as a caller would have persisted it, with the defaults left to the wire. */
const STORED_RULE = { id: "r_min", kind: "lead_time", params: { min: "4h" } };

/** A working calendar in the day-range spelling the wire normalizes to a day list. */
const STORED_CALENDAR = { zone: "Europe/London", working_days: "mon-fri" };

/** A goal with its part id, travel and display zone left to the wire defaults. */
const STORED_GOAL = {
  parts: [{ duration: "45m", requirement: { all: [{ person: "ana" }] } }],
  search_window: ["2027-03-09T15:00Z", "2027-03-10T15:00Z"],
  zone: "UTC",
};

/** The canonical rule {@link STORED_RULE} means. */
const CANONICAL_RULE = {
  kind: "lead_time",
  id: "r_min",
  who: { role: "host" },
  when: true,
  params: { min: "4h" },
};

/** The canonical calendar {@link STORED_CALENDAR} means. */
const CANONICAL_CALENDAR = {
  zone: "Europe/London",
  working_days: "mon,tue,wed,thu,fri",
  holidays: [],
};

/** The canonical goal {@link STORED_GOAL} means. */
const CANONICAL_GOAL = {
  parts: [
    {
      id: "main",
      tags: [],
      duration: "45m",
      requirement: { all: [{ person: "ana" }] },
      travel: { before: "0h", after: "0h", by_participant: {} },
    },
  ],
  search_window: ["2027-03-09T15:00Z", "2027-03-10T15:00Z"],
  zone: "UTC",
  display_zone: "UTC",
};

/** The value `call` threw, failing when it returned instead. */
function thrown(call) {
  try {
    call();
  } catch (error) {
    return error;
  }
  assert.fail("expected the call to reject");
}

/** `call` rejected with an `OpportuneError` whose `code` and `path` are as given. */
function assertRejection(call, code, path) {
  const error = thrown(call);
  assert.ok(
    error instanceof OpportuneError,
    `expected OpportuneError, got ${error?.constructor?.name}: ${error?.message}`,
  );
  assert.equal(error.code, code, error.message);
  assert.equal(error.path, path, "the rejection points at the field at fault");
  assert.notEqual(error.message, "", "the rejection says what it could not read");
  return error;
}

test("the schema version the package states is the one every answer is written with", () => {
  assert.equal(
    findAvailability(REQUEST).meta.schema,
    SCHEMA_VERSION,
    "a response's meta.schema is the package's own schema version",
  );
});

test("a parsed rule is the wire layer's canonical rule, not the value passed in", () => {
  const stored = { id: "r_min", kind: "lead_time", params: { min: "4h" } };
  const parsed = parseRule(stored);

  assert.deepEqual(parsed, CANONICAL_RULE, "the defaults are materialized by the wire layer");
  assert.notEqual(parsed, stored, "the answer is a fresh document");
  stored.params.min = "9h";
  assert.equal(parsed.params.min, "4h", "the answer shares nothing with the argument");
  assert.deepEqual(parseRule(parsed), parsed, "the canonical form is a fixed point");
});

test("a parsed calendar is the wire layer's canonical calendar", () => {
  const parsed = parseCalendar(STORED_CALENDAR);

  assert.deepEqual(parsed, CANONICAL_CALENDAR, "the day range is written as its days");
  assert.notEqual(parsed, STORED_CALENDAR);
  assert.deepEqual(parseCalendar(parsed), parsed, "the canonical form is a fixed point");
});

test("a parsed goal is the wire layer's canonical goal", () => {
  const parsed = parseGoal(STORED_GOAL);

  assert.deepEqual(parsed, CANONICAL_GOAL, "every default the wire resolves is present");
  assert.notEqual(parsed, STORED_GOAL);
  assert.deepEqual(parseGoal(parsed), parsed, "the canonical form is a fixed point");
});

test("a document the wire layer refuses carries its code and RFC 6901 pointer", () => {
  // The codes and pointers the Rust upgrade suite pins, read here through the public
  // parsers: a caller acts on the pointer, so a document that fails must name the field.
  assertRejection(
    () => parseRule({ id: "r_min", kind: "lead_time", params: { min: "1d" } }),
    "duration_contains_days",
    "/params/min",
  );
  assertRejection(
    () => parseCalendar({ zone: "UTC", holidays: ["2027-01-01", "2027-02-29"] }),
    "date_invalid",
    "/holidays/1",
  );
  assertRejection(
    () =>
      parseGoal({
        parts: [{ duration: "45m", requirement: { all: [{ person: "ana" }] } }],
        candidates: ["2027-03-09T15:00:30Z"],
        search_window: ["2027-03-09T15:00Z", "2027-03-10T15:00Z"],
        zone: "UTC",
      }),
    "instant_not_aligned",
    "/candidates/0",
  );
});

test("a value held as JSON text is refused rather than read as a document", () => {
  // A caller holding stored text with a recorded schema version has `upgradeRule`
  // and its siblings. Strings are rejected up front with `invalid_type` rather than
  // sniffed as JSON.
  for (const parse of [parseRule, parseCalendar, parseGoal]) {
    const error = assertRejection(() => parse(JSON.stringify(STORED_RULE)), "invalid_type", null);
    assert.equal(httpStatusForError(error), 422);
  }
});

test("non-plain objects and strings are rejected with invalid_type rather than missing_field", () => {
  const nonPlainInputs = [
    new Map([["kind", "lead_time"]]),
    JSON.stringify(STORED_RULE),
  ];

  for (const input of nonPlainInputs) {
    for (const parse of [parseRule, parseCalendar, parseGoal]) {
      const error = assertRejection(() => parse(input), "invalid_type", null);
      assert.equal(httpStatusForError(error), 422);
    }

    for (const safeParse of [safeParseRule, safeParseCalendar, safeParseGoal]) {
      const result = safeParse(input);
      assert.equal(result.ok, false);
      assert.equal(result.error.code, "invalid_type");
      assert.equal(result.error.path, null);
      assert.equal(httpStatusForError(result.error), 422);
    }
  }
});

test("safeParse returns the canonical document, or the rejection it earned", () => {
  assert.deepEqual(safeParseRule(STORED_RULE), { ok: true, value: CANONICAL_RULE });
  assert.deepEqual(safeParseCalendar(STORED_CALENDAR), { ok: true, value: CANONICAL_CALENDAR });
  assert.deepEqual(safeParseGoal(STORED_GOAL), { ok: true, value: CANONICAL_GOAL });

  const refused = safeParseRule({ id: "r_min", kind: "lead_time", params: { min: "1d" } });
  assert.equal(refused.ok, false);
  assert.equal(refused.error.code, "duration_contains_days");
  assert.equal(refused.error.path, "/params/min");
  assert.equal(httpStatusForError(refused.error), 422, "a refused document is the client's to fix");

  const notText = safeParseCalendar(JSON.stringify(STORED_CALENDAR));
  assert.equal(notText.ok, false);
  assert.equal(notText.error.code, "invalid_type", "a string is refused, not sniffed");
});
