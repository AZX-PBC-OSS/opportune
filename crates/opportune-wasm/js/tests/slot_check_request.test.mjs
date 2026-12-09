/**
 * The stateless confirmation: one document, the fields it reads, and the sugar that
 * builds it.
 *
 * A search request answers "when can this happen?"; a confirmation answers "is this
 * one proposed booking allowed?" and reads none of the search window, grid,
 * candidate starts, display zone, weights, limit, explanation or cursor the search
 * carries. The two are separate documents on the wire, so `checkSlot` takes a
 * `SlotCheckRequest` and a search request is not one: it is rejected for the
 * search field it carries rather than having that field quietly ignored.
 *
 * This suite owns that contract at the package boundary: the stateless document the
 * engine answers, the search-only fields it refuses, the projection that turns a
 * search request plus proposal into one, the pointers a malformed proposal reports,
 * and the pure `opportune/presets` builders that construct one without loading
 * WebAssembly.
 *
 * Run against the built package, so build it first:
 *
 * ```sh
 * make wasm && node --test crates/opportune-wasm/js/tests/slot_check_request.test.mjs
 * ```
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  Engine,
  OpportuneError,
  businessHours,
  capPerDay,
  checkSlot,
  checkSlotJson,
  person,
  singleGoal,
  singleSlotGoal,
  toSlotCheckRequest,
} from "../dist/index.js";
import {
  OpportuneError as PresetError,
  singleSlotGoal as presetSingleSlotGoal,
  toSlotCheckRequest as presetToSlotCheckRequest,
} from "../dist/presets-entry.js";

/** The one-part confirmation goal: no search field is available to state. */
function confirmationGoal() {
  return {
    parts: [{ duration: "30m", requirement: { all: [person("ana")] } }],
    zone: "UTC",
  };
}

/** The confirmation of one 30-minute booking on an empty calendar. */
function confirmation() {
  return {
    now: "2027-03-09T15:00Z",
    goal: confirmationGoal(),
    proposal: {
      events: [{ part: "main", start: "2027-03-09T15:00Z", assignment: [["ana"]] }],
    },
    participants: [{ id: "ana", zone: "UTC", calendar: [] }],
  };
}

/** The value `call` threw, failing when it returned instead. */
function thrown(call) {
  try {
    call();
  } catch (error) {
    return error;
  }
  assert.fail("expected the call to reject");
}

/** `call` rejected with an `OpportuneError` carrying `code` and the pointer `path`. */
function assertRejection(call, code, path) {
  const error = thrown(call);
  assert.ok(error instanceof OpportuneError, `expected an OpportuneError, got ${error}`);
  assert.equal(error.code, code, error.message);
  assert.equal(error.path, path, error.message);
  return error;
}

test("a stateless confirmation answers through every checkSlot entry point", () => {
  const request = confirmation();
  const engine = new Engine();

  const checked = engine.checkSlot(request);
  assert.equal(checked.valid, true, "an empty calendar allows the booking");

  const answered = JSON.parse(engine.checkSlotJson(request));
  assert.deepEqual(answered, JSON.parse(JSON.stringify(checked)));

  // The free functions answer from the shared engine with the same document, so a
  // script that builds no engine reaches the same contract.
  assert.deepEqual(JSON.parse(JSON.stringify(checkSlot(request))), JSON.parse(JSON.stringify(checked)));
  assert.deepEqual(JSON.parse(checkSlotJson(request)), JSON.parse(JSON.stringify(checked)));
});

test("every search-only field on a confirmation is an unknown field", () => {
  // The request-level fields a search reads and a confirmation does not. They are
  // rejected at the document object, naming the key, rather than dropped.
  const requestFields = {
    weights: { ana: 2 },
    limit: 10,
    explain: { limit: 10 },
    cursor: "opaque",
  };
  for (const [key, value] of Object.entries(requestFields)) {
    const document = { ...confirmation(), [key]: value };
    const error = assertRejection(() => checkSlot(document), "unknown_field", null);
    assert.match(error.message, new RegExp(`\\b${key}\\b`), "the failure names the key it refused");
  }

  // The goal-level fields a search reads and a confirmation does not. The pointer
  // names the goal object, which is the object carrying the key.
  const goalFields = {
    search_window: ["2027-03-09T15:00Z", "2027-03-09T18:00Z"],
    grid: { step: "30m" },
    candidates: ["2027-03-09T15:00Z"],
    display_zone: "UTC",
  };
  for (const [key, value] of Object.entries(goalFields)) {
    const document = confirmation();
    document.goal[key] = value;
    const error = assertRejection(() => checkSlot(document), "unknown_field", "/goal");
    assert.match(error.message, new RegExp(`\\b${key}\\b`), "the failure names the key it refused");
  }

  // A search request as a whole is the same rejection: its goal carries the window.
  const searchRequest = {
    ...confirmation(),
    goal: singleGoal("30m", { all: [person("ana")] }, {
      zone: "UTC",
      searchWindow: ["2027-03-09T15:00Z", "2027-03-09T18:00Z"],
    }),
  };
  assertRejection(() => checkSlot(searchRequest), "unknown_field", "/goal");
});

test("toSlotCheckRequest copies the confirmation fields and drops the search ones", () => {
  // The travel recipe's search request: a visit with drive time either side, a
  // candidate list the search reads, and the search-only settings a route sets.
  const request = {
    now: "2027-03-06T12:00Z",
    goal: singleGoal("60m", { all: [person("bob")] }, {
      zone: "America/New_York",
      searchWindow: ["2027-03-08T18:00Z", "2027-03-08T23:00Z"],
      displayZone: "America/New_York",
      grid: { step: "15m" },
      candidates: ["2027-03-08T20:54Z", "2027-03-08T20:55Z"],
      partId: "visit",
      tags: ["job/plumbing"],
      travel: { before: "25m", after: "25m" },
    }),
    participants: [
      {
        id: "bob",
        zone: "America/New_York",
        calendar: [{
          span: ["2027-03-08T18:00Z", "2027-03-08T20:00Z"],
          tags: ["job/plumbing"],
          event_key: "job-101",
          travel_after: "20m",
        }],
      },
      { id: "joe", role: "attendee", zone: "America/New_York", calendar: [] },
    ],
    rules: [
      businessHours("mon-sat", "08:00-18:00"),
      capPerDay({ tag: "interview" }, 2, { ruleId: "daily_limit" }),
      {
        id: "horizon",
        kind: "lead_time",
        params: { min: "0m", max: { working_days: 1, calendar: "org" } },
      },
    ],
    calendars: { org: { zone: "America/New_York", working_days: "mon-fri" } },
    exclude_event_keys: ["evt-rebooked"],
    occurrences: [],
    weights: { bob: 3, joe: 1 },
    limit: 0,
    explain: { limit: 10 },
    cursor: "opaque",
  };
  const proposal = {
    events: [{ part: "visit", start: "2027-03-08T20:55Z", assignment: [["bob"]] }],
  };

  const projected = toSlotCheckRequest(request, proposal);
  assert.deepEqual(projected, {
    now: "2027-03-06T12:00Z",
    goal: {
      parts: [{
        duration: "60m",
        requirement: { all: [{ person: "bob" }] },
        id: "visit",
        tags: ["job/plumbing"],
        travel: { before: "25m", after: "25m" },
      }],
      zone: "America/New_York",
    },
    proposal,
    participants: request.participants,
    rules: request.rules,
    calendars: request.calendars,
    exclude_event_keys: request.exclude_event_keys,
    occurrences: request.occurrences,
  });
  for (const searchOnly of [
    "search_window",
    "display_zone",
    "grid",
    "candidates",
    "weights",
    "limit",
    "explain",
    "cursor",
  ]) {
    assert.ok(!(searchOnly in projected), `the confirmation carries no \`${searchOnly}\``);
    assert.ok(!(searchOnly in projected.goal), `the confirmation goal carries no \`${searchOnly}\``);
  }

  // The projection is the document the engine answers, and the search-only settings
  // on the source request cannot change a verdict, a reason, a warning, a flag or a
  // reserve span.
  const bare = {
    now: request.now,
    goal: {
      parts: request.goal.parts,
      zone: request.goal.zone,
    },
    participants: request.participants,
    rules: request.rules,
    calendars: request.calendars,
    exclude_event_keys: request.exclude_event_keys,
    occurrences: request.occurrences,
  };
  const viaProjection = checkSlot(toSlotCheckRequest(request, proposal));
  const viaBare = checkSlot(toSlotCheckRequest(bare, proposal));
  assert.deepEqual(viaProjection, viaBare);
  assert.equal(viaProjection.valid, true, "the offered visit confirms");
  assert.ok(viaProjection.reasons.length === 0);
  assert.ok(viaProjection.warnings.length > 0, "the unused cap is the request's warning");
  assert.ok(viaProjection.reserve.length > 0, "the visit's travel is what the caller writes");

  // A proposal the rules refuse still answers the same verdict through both
  // documents, so the projection is not dropping a field that changes the outcome.
  const blocked = {
    events: [{ part: "visit", start: "2027-03-08T20:15Z", assignment: [["bob"]] }],
  };
  const refused = checkSlot(toSlotCheckRequest(request, blocked));
  assert.deepEqual(refused, checkSlot(toSlotCheckRequest(bare, blocked)));
  assert.equal(refused.valid, false);
  assert.ok(refused.reasons.some((reason) => reason.code === "blocked"));
});

test("toSlotCheckRequest preserves occurrences and exclusions for caps", () => {
  const request = {
    now: "2027-03-09T08:00Z",
    goal: singleGoal("30m", { all: [person("ana")] }, {
      zone: "UTC",
      searchWindow: ["2027-03-09T09:00Z", "2027-03-09T18:00Z"],
      tags: ["interview"],
    }),
    participants: [{ id: "ana", zone: "UTC", calendar: [] }],
    rules: [capPerDay({ tag: "interview" }, 1, { ruleId: "daily_limit" })],
    occurrences: [{
      event_key: "existing-interview",
      participants: ["ana"],
      span: ["2027-03-09T09:00Z", "2027-03-09T09:30Z"],
      tags: ["interview"],
    }],
  };
  const proposal = {
    events: [{ part: "main", start: "2027-03-09T15:00Z", assignment: [["ana"]] }],
  };

  const capped = checkSlot(toSlotCheckRequest(request, proposal));
  assert.equal(capped.valid, false);
  assert.deepEqual(
    capped.reasons.map((reason) => [reason.code, reason.rule]),
    [["cap_reached", "daily_limit"]],
  );

  const moved = checkSlot(toSlotCheckRequest({
    ...request,
    exclude_event_keys: ["existing-interview"],
  }, proposal));
  assert.equal(moved.valid, true, "the booking being moved does not spend its old cap");
});

test("a malformed proposal reports a pointer into /proposal", () => {
  // A domain rejection: one goal term, two listed hosts.
  const twoHosts = confirmation();
  twoHosts.proposal.events[0].assignment = [["ana"], ["ana"]];
  const domain = assertRejection(
    () => checkSlot(twoHosts),
    "proposal_term_count",
    "/proposal/events/0/assignment",
  );
  assert.match(domain.message, /term/, "the message says what does not fit");

  // A shape rejection the wire parser makes before the domain sees the proposal.
  const unreadable = confirmation();
  unreadable.proposal.events[0].start = "not an instant";
  assertRejection(() => checkSlot(unreadable), "date_invalid", "/proposal/events/0/start");
});

test("singleSlotGoal builds the confirmation goal and rejects malformed options", () => {
  const goal = singleSlotGoal("30m", { all: [person("ana")] }, {
    zone: "Europe/London",
    partId: "visit",
    tags: "job/plumbing",
    travel: { before: "10m" },
  });
  assert.deepEqual(goal, {
    parts: [{
      duration: "30m",
      requirement: { all: [{ person: "ana" }] },
      id: "visit",
      tags: ["job/plumbing"],
      travel: { before: "10m" },
    }],
    zone: "Europe/London",
  });
  assert.ok(!("search_window" in goal), "the confirmation goal states no search window");
  assert.equal(singleSlotGoal("30m", { all: [person("ana")] }, { zone: "UTC" }).parts[0].id, undefined);

  // The engine reads the goal the builder wrote.
  const engine = new Engine();
  const checked = engine.checkSlot({
    now: "2027-03-09T14:00Z",
    goal,
    proposal: {
      events: [{ part: "visit", start: "2027-03-09T16:00Z", assignment: [["ana"]] }],
    },
    participants: [{ id: "ana", zone: "Europe/London", calendar: [] }],
  });
  assert.equal(checked.valid, true, JSON.stringify(checked));

  assertRejection(() => singleSlotGoal("30m", { all: [person("ana")] }, null), "invalid_type", null);
  assertRejection(
    () => singleSlotGoal("30m", { all: [person("ana")] }, { zone: "UTC", tags: 7 }),
    "invalid_argument",
    null,
  );
});

test("toSlotCheckRequest rejects a document it cannot project", () => {
  const proposal = confirmation().proposal;

  assertRejection(() => toSlotCheckRequest(null, proposal), "invalid_type", null);
  assertRejection(() => toSlotCheckRequest({ goal: null }, proposal), "invalid_type", null);
  assertRejection(() => toSlotCheckRequest({ goal: { parts: 7 } }, proposal), "invalid_type", null);
  const request = { now: "2027-03-09T15:00Z", goal: confirmationGoal() };
  assertRejection(() => toSlotCheckRequest(request, null), "invalid_type", null);

  // A request with nothing to project is still a confirmation once the fields the
  // check reads are present; the engine answers for what it lacks.
  assert.deepEqual(toSlotCheckRequest(request, proposal), {
    goal: confirmationGoal(),
    now: request.now,
    proposal,
  });
});

test("the confirmation sugar is the pure presets subpath's own", () => {
  assert.equal(presetSingleSlotGoal, singleSlotGoal);
  assert.equal(presetToSlotCheckRequest, toSlotCheckRequest);
  assert.equal(PresetError, OpportuneError);

  // The subpath builds the same documents without an engine, which is what a
  // browser bundle imports: `presets-entry` pulls in no WASM module and no Node
  // built-in, and the browser lane pins that at the bundle level.
  assert.deepEqual(
    presetSingleSlotGoal("30m", { all: [person("ana")] }, { zone: "UTC" }),
    singleSlotGoal("30m", { all: [person("ana")] }, { zone: "UTC" }),
  );
});

test("toSlotCheckRequest preserves unknown request and goal keys for wire rejection", () => {
  const afterHoursProposal = {
    events: [{ part: "main", start: "2027-03-09T20:00Z", assignment: [["ana"]] }],
  };
  const baseRequest = {
    now: "2027-03-09T15:00Z",
    goal: singleGoal("30m", { all: [person("ana")] }, {
      zone: "UTC",
      searchWindow: ["2027-03-09T15:00Z", "2027-03-09T22:00Z"],
    }),
    participants: [{ id: "ana", zone: "UTC", calendar: [] }],
  };
  const hours = [businessHours("mon-fri", "09:00-17:00")];

  // With the field spelled properly, the rule runs and rejects the after-hours booking.
  const enforced = checkSlot(toSlotCheckRequest({ ...baseRequest, rules: hours }, afterHoursProposal));
  assert.equal(enforced.valid, false);
  assert.ok(
    enforced.reasons.some((finding) => finding.code === "outside_window"),
    "the business hours rule rejects a booking outside the window",
  );

  // With a misspelled `rule` key, the projection leaves it in place so the wire
  // layer reports `unknown_field` instead of silently confirming without the rule.
  const misspelled = toSlotCheckRequest({ ...baseRequest, rule: hours }, afterHoursProposal);
  assert.ok(Object.hasOwn(misspelled, "rule"), "unknown top-level key survives projection");
  const requestError = assertRejection(() => checkSlot(misspelled), "unknown_field", null);
  assert.match(requestError.message, /\brule\b/, "the rejection names the misspelled key");

  // Unknown keys on `goal` likewise reach the wire and fail at `/goal`.
  const withUnknownGoalKey = toSlotCheckRequest(
    { ...baseRequest, goal: { ...baseRequest.goal, bogus: 1 } },
    afterHoursProposal,
  );
  assert.ok(Object.hasOwn(withUnknownGoalKey.goal, "bogus"), "unknown goal key survives projection");
  const goalError = assertRejection(() => checkSlot(withUnknownGoalKey), "unknown_field", "/goal");
  assert.match(goalError.message, /\bbogus\b/, "the rejection names the unknown goal key");
});

test("toSlotCheckRequest preserves own `__proto__` keys on request and goal", () => {
  const proposal = confirmation().proposal;
  const searchGoal = singleGoal("30m", { all: [person("ana")] }, {
    zone: "UTC",
    searchWindow: ["2027-03-09T15:00Z", "2027-03-09T18:00Z"],
  });
  const participants = confirmation().participants;

  const requestBody = JSON.parse(
    `{"now":"2027-03-09T15:00Z","goal":${JSON.stringify(searchGoal)},` +
      `"participants":${JSON.stringify(participants)},"__proto__":{"stray":true}}`,
  );
  assert.ok(Object.hasOwn(requestBody, "__proto__"));
  const projectedRequest = toSlotCheckRequest(requestBody, proposal);
  assert.ok(Object.hasOwn(projectedRequest, "__proto__"), "own __proto__ survives on request");
  assert.ok(!Object.hasOwn({}, "stray"), "projection does not mutate Object.prototype");
  const requestError = assertRejection(() => checkSlot(projectedRequest), "unknown_field", null);
  assert.match(requestError.message, /__proto__/);

  const goalBody = JSON.parse(
    `{"now":"2027-03-09T15:00Z","goal":{"parts":${JSON.stringify(searchGoal.parts)},` +
      `"zone":"UTC","search_window":${JSON.stringify(searchGoal.search_window)},` +
      `"__proto__":{"stray":true}},"participants":${JSON.stringify(participants)}}`,
  );
  assert.ok(Object.hasOwn(goalBody.goal, "__proto__"));
  const projectedGoalRequest = toSlotCheckRequest(goalBody, proposal);
  assert.ok(Object.hasOwn(projectedGoalRequest.goal, "__proto__"), "own __proto__ survives on goal");
  assert.ok(!Object.hasOwn({}, "stray"), "goal projection does not mutate Object.prototype");
  const goalError = assertRejection(() => checkSlot(projectedGoalRequest), "unknown_field", "/goal");
  assert.match(goalError.message, /__proto__/);
});

test("toSlotCheckRequest rejects a stray own `proposal` key on the request", () => {
  const proposal = confirmation().proposal;
  const requestWithProposal = {
    now: "2027-03-09T15:00Z",
    goal: confirmationGoal(),
    participants: confirmation().participants,
    proposal: { events: [] },
  };

  for (const project of [toSlotCheckRequest, presetToSlotCheckRequest]) {
    const error = assertRejection(() => project(requestWithProposal, proposal), "unknown_field", null);
    assert.match(error.message, /\bproposal\b/);
  }
});

test("toSlotCheckRequest wraps throwing getters on request and goal as invalid_json", () => {
  const proposal = confirmation().proposal;

  const rulesFailure = new TypeError("the stored rules could not be read");
  const withThrowingRules = {
    now: "2027-03-09T15:00Z",
    goal: confirmationGoal(),
  };
  Object.defineProperty(withThrowingRules, "rules", {
    enumerable: true,
    get() {
      throw rulesFailure;
    },
  });

  const goalFailure = new TypeError("the stored goal could not be read");
  const withThrowingGoal = {
    now: "2027-03-09T15:00Z",
  };
  Object.defineProperty(withThrowingGoal, "goal", {
    enumerable: true,
    get() {
      throw goalFailure;
    },
  });

  for (const project of [toSlotCheckRequest, presetToSlotCheckRequest]) {
    const rulesError = assertRejection(() => project(withThrowingRules, proposal), "invalid_json", null);
    assert.ok(rulesError instanceof PresetError);
    assert.equal(rulesError.cause, rulesFailure);

    const goalError = assertRejection(() => project(withThrowingGoal, proposal), "invalid_json", null);
    assert.ok(goalError instanceof PresetError);
    assert.equal(goalError.cause, goalFailure);
  }
});
