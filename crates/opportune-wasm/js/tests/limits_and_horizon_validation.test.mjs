/**
 * Engine limits, offer/explain truncation, `horizon` input validation, pooled
 * cap validation, and preset runtime argument guards.
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  Engine,
  OpportuneError,
  availableOnly,
  businessHours,
  capPerDay,
  capPerWeek,
  defaultLimits,
  findAvailability,
  horizon,
  httpStatusForError,
  limitsWith,
  person,
  singleGoal,
  unless,
  validate,
} from "../dist/index.js";
import { calendarViewToBlocks } from "../dist/adapters/graph.js";
import { rejection } from "./helpers/scenario_helpers.mjs";

test("a pooled cap demands the zone it is counted in", () => {
  const error = rejection(() => capPerWeek({ tag: "interview" }, 8, { per: "pooled" }));
  assert.ok(error instanceof OpportuneError);
  assert.equal(error.code, "invalid_argument");
  assert.match(error.message, /zone/);

  const pooled = capPerWeek({ tag: "interview" }, 8, { per: "pooled", zone: "event" });
  assert.deepEqual([pooled.params.per, pooled.params.zone], ["pooled", "event"]);

  const each = capPerDay({ tag: "interview" }, 2);
  assert.deepEqual([each.params.per, each.params.zone], ["each", "participant"],
    "the defaults stay the per-participant cap a single-host rule means");
});

test("the default limits are the engine's own and override cleanly", () => {
  const defaults = defaultLimits();
  assert.deepEqual(defaults, {
    max_participants: 500,
    max_blocks_per_participant: 10_000,
    max_search_window_days: 92,
    max_candidate_starts: 100_000,
    max_explain_limit: 10_000,
    max_rules: 2_500,
    max_occurrences: 50_000,
    max_requirement_slots: 64,
    max_duration_minutes: 10_080,
    max_zone_periods_per_participant: 1_000,
  });

  const overridden = limitsWith({ max_search_window_days: 120 });
  assert.equal(overridden.max_search_window_days, 120);
  assert.equal(overridden.max_participants, defaults.max_participants);

  // The override is a document the native engine parses, not only a value this
  // package carries: an engine built from it enforces the window it names.
  const narrow = new Engine(limitsWith({ max_search_window_days: 1 }));
  const outOfRange = rejection(() =>
    narrow.findAvailability({
      now: "2027-06-14T08:00Z",
      goal: singleGoal("30m", { all: [person("ana")] }, {
        zone: "UTC",
        searchWindow: ["2027-06-14T08:00Z", "2027-06-18T08:00Z"],
      }),
      participants: [{ id: "ana", zone: "UTC", calendar: [] }],
    }),
  );
  assert.ok(outOfRange instanceof OpportuneError);
  assert.deepEqual(
    outOfRange.errors.map((finding) => [finding.code, finding.path]),
    [["search_window_limit", "/goal/search_window"]],
  );

  for (const invalid of [{ max_participants: -1 }, { no_such_limit: 1 }]) {
    assert.throws(() => new Engine(limitsWith(invalid)), OpportuneError);
  }
});

test("an offer limit truncates the list and an explain limit the exclusions", () => {
  const request = {
    now: "2027-06-14T08:00Z",
    goal: singleGoal("30m", { all: [person("ana")] }, {
      zone: "UTC",
      searchWindow: ["2027-06-14T08:00Z", "2027-06-14T13:00Z"],
    }),
    participants: [{ id: "ana", zone: "UTC", calendar: [] }],
    rules: [businessHours("mon-sun", "09:00-12:00")],
    limit: 2,
  };

  const truncated = findAvailability(request);
  assert.equal(truncated.offers.length, 2);
  assert.equal(truncated.truncated, true);
  assert.equal(truncated.dates[0].offers, 6, "the date still reports every offer it had");

  const explained = findAvailability({ ...request, limit: null, explain: { limit: 1 } });
  assert.equal(explained.offers.length, 6);
  assert.equal(explained.excluded.length, 1);
  assert.equal(explained.excluded_truncated, true);
});

test("horizon accepts a duration, a date and a calendar day count", () => {
  assert.deepEqual(horizon("4h").params.max, { duration: "4h" });
  assert.deepEqual(horizon("1h30m").params.max, { duration: "1h30m" });
  assert.deepEqual(horizon("2027-07-01").params.max, { date: "2027-07-01" });
  assert.deepEqual(horizon(7).params.max, { days: 7 });
  assert.deepEqual(
    horizon({ working_days: 3, calendar: "org" }).params.max,
    { working_days: 3, calendar: "org" },
    "a typed form passes through unchanged",
  );

  for (const shorthand of ["14d", "soon", "2027-02-30", -1, 1.5]) {
    const rejected = rejection(() => horizon(shorthand));
    assert.ok(rejected instanceof OpportuneError, String(shorthand));
    assert.equal(rejected.code, "invalid_argument", String(shorthand));
    assert.match(rejected.message, new RegExp(String(shorthand).replace(".", "\\.")), String(shorthand));
  }

  for (const shorthand of ["14d", "soon"]) {
    const rejected = rejection(() => horizon(shorthand));
    assert.match(
      rejected.message,
      /is not a duration such as/,
      "the message says what the value is not, and names the working-days form",
    );
    assert.match(rejected.message, /\{ calendar, working_days \}/, rejected.message);
  }

  const request = {
    now: "2027-06-14T08:00Z",
    goal: singleGoal("30m", { all: [person("ana")] }, {
      zone: "UTC",
      searchWindow: ["2027-06-14T08:00Z", "2027-06-24T08:00Z"],
    }),
    participants: [{ id: "ana", zone: "UTC", calendar: [] }],
    rules: [horizon(2)],
  };

  const bounded = findAvailability(request);
  assert.equal(
    bounded.dates.filter((entry) => entry.offers > 0).at(-1).date,
    "2027-06-16",
    "two calendar days after today is the last date a start may fall on",
  );
});

test("horizon refuses a missing maximum instead of dropping the bound", () => {
  for (const absent of [null, undefined]) {
    const rejected = rejection(() => horizon(absent));
    assert.ok(rejected instanceof OpportuneError, String(absent));
    assert.equal(rejected.code, "invalid_argument", String(absent));
    assert.match(rejected.message, new RegExp(String(absent)), String(absent));
  }
});

test("horizon refuses an object that is no generated form", () => {
  // The four generated forms are the schema's own: a `duration`, a `date`, a `days`
  // count, or `calendar` with `working_days`. Any other object passes the type but
  // has no field the engine reads, so sent as it stands the rule would be rejected
  // with a pointer into a rule the caller never wrote — or, for an object whose own
  // shape happens to look like one, enforce a bound the caller meant differently.
  const bogus = [
    {},
    { duration: "14d" },
    { duration: "4h", days: 7 },
    { duration: "4h", extra: true },
    { date: "2027-02-30" },
    { days: "7" },
    { days: -1 },
    { calendar: "org" },
    { working_days: 3 },
    { calendar: "org", working_days: 3, extra: 1 },
    { days: 7, calendar: "org" },
    ["4h"],
    new Date(),
    true,
  ];
  for (const value of bogus) {
    const rejected = rejection(() => horizon(value));
    assert.ok(rejected instanceof OpportuneError, JSON.stringify(value));
    assert.equal(rejected.code, "invalid_argument", JSON.stringify(value));
    assert.match(rejected.message, /is not a duration such as/, JSON.stringify(value));
  }

  // The forms themselves still pass through unchanged, in either field order.
  assert.deepEqual(horizon({ calendar: "org", working_days: 3 }).params.max, {
    calendar: "org",
    working_days: 3,
  });
  assert.deepEqual(horizon({ duration: "4h" }).params.max, { duration: "4h" });
});

test("the four generated maximum forms are documents the engine reads", () => {
  // A caller may write a `lead_time` maximum as the generated document instead of the
  // shorthand, and the guard above copies rather than forwards it — so every one of
  // the four forms has to be recognised by shape, not only the two the shorthand
  // exercises. A branch that stopped matching `date` or `days` still leaves every
  // shorthand case green while refusing a document the schema states, which is a
  // generated value the caller cannot correct.
  for (const form of [
    { duration: "4h" },
    { date: "2027-07-01" },
    { days: 7 },
    { calendar: "org", working_days: 3 },
    { working_days: 3, calendar: "org" },
  ]) {
    assert.deepEqual(horizon(form).params.max, form, JSON.stringify(form));
    assert.notEqual(horizon(form).params.max, form, "the guard copies the form it accepts");
  }

  // The copy is the wire document, so the engine is what has to read it: a bound the
  // engine refused would be the preset handing back a rule no request can carry.
  const request = {
    now: "2027-06-14T00:00Z",
    goal: singleGoal("30m", { all: [person("ana")] }, {
      zone: "UTC",
      searchWindow: ["2027-06-14T00:00Z", "2027-06-20T00:00Z"],
    }),
    participants: [{ id: "ana", zone: "UTC", calendar: [] }],
    rules: [horizon({ date: "2027-07-01" })],
    calendars: { org: { zone: "UTC", working_days: "mon,tue,wed,thu,fri" } },
  };
  assert.deepEqual(validate(request).errors, [], "the engine reads the copied date document");
});

test("horizon names the object it refuses, not the JavaScript type it arrived as", () => {
  // The rejection exists so a caller reads back what they wrote where the schema reads
  // a form. `{ hours: 4 }` is the mistake this guard is for — `hours` is not a field
  // the wire names, and a message reading `[object Object]` sends its author to the
  // wrong place, which is the diagnostic the pointer into a rule the caller never
  // wrote was already giving them.
  const shown = (value) => rejection(() => horizon(value)).message;
  assert.match(shown({ hours: 4 }), /\{hours: 4\}/, "the message names the member that was written");
  assert.match(shown({ duration: "4h", extra: true }), /extra: true/);

  // A member is shown by the text it has, so the message never names a document the
  // caller did not write: `JSON.stringify` would drop the `undefined` that caused the
  // refusal and write `Infinity` as `null`, and an object that is not a mapping would
  // become `{}` — telling the author of a `Date` or a class instance that they passed
  // an empty object. Each of these is a value a caller has to read back verbatim.
  assert.match(shown({ days: "7" }), /\{days: "7"\}/, "a string and a number are not one member");
  assert.match(shown({ duration: "4h", days: undefined }), /days: undefined/);
  assert.match(shown({ days: Infinity }), /days: Infinity/);
  assert.match(shown(new Map([["duration", "4h"]])), /\bmap\b/);
  assert.match(shown(new (class Calendar {})()), /\bcalendar\b/);

  // The message is built from the caller's own value, so it must not become a second
  // failure or grow with it: a value with no text of its own is still this rejection,
  // and a large object is echoed only far enough to identify it.
  const circular = {};
  circular.self = circular;
  assert.equal(rejection(() => horizon(circular)).code, "invalid_argument");
  const huge = Object.fromEntries(
    Array.from({ length: 4000 }, (_, index) => [`field_${index}`, index]),
  );
  assert.ok(
    shown(huge).length < 300,
    `the message echoes the whole object (${shown(huge).length} characters)`,
  );
});

test("an empty limits document is the engine's own defaults, not a limit of zero", () => {
  // Every cap is optional on the wire, so `{}` has to mean the engine defaults
  // rather than a cap of zero: a partial config must not refuse every request.
  // The same request answers identically from an engine built with `{}` and from
  // one built with no limits at all.
  const request = {
    now: "2027-06-14T08:00Z",
    goal: singleGoal("30m", { all: [person("ana")] }, {
      zone: "UTC",
      searchWindow: ["2027-06-14T09:00Z", "2027-06-14T11:00Z"],
    }),
    participants: [
      { id: "ana", zone: "UTC", calendar: [] },
      { id: "bo", zone: "UTC", calendar: [] },
    ],
  };

  using empty = new Engine({});
  using defaults = new Engine();
  assert.equal(empty.findAvailabilityJson(request), defaults.findAvailabilityJson(request));
  assert.ok(JSON.parse(empty.findAvailabilityJson(request)).offers.length > 0);

  // A cap that is stated still applies, with the rest defaulted.
  using crowded = new Engine({ max_participants: 1 });
  assert.throws(() => crowded.findAvailability(request), OpportuneError);
  assert.equal(defaultLimits().max_participants, 500);
});

test("limitsWith ignores explicit undefined overrides and engine construction classifies limits as 500", () => {
  const defaults = defaultLimits();
  const merged = limitsWith({ max_search_window_days: undefined, max_participants: 42 });
  assert.equal(merged.max_search_window_days, defaults.max_search_window_days);
  assert.equal(merged.max_participants, 42);
  using engine = new Engine(merged);
  assert.equal(typeof engine.tzdbVersion, "string");

  const badLimits = rejection(() => new Engine(limitsWith({ max_participants: -1 })));
  assert.ok(badLimits instanceof OpportuneError);
  assert.equal(badLimits.code, "invalid_limits");
  assert.equal(httpStatusForError(badLimits), 500);
  assert.equal(httpStatusForError(new OpportuneError("invalid_request", "bad")), 422);
  assert.equal(httpStatusForError(new OpportuneError("engine_disposed", "gone")), 500);
});

test("presets runtime guards cover unless, availableOnly id, horizon u32 ceiling, and categoryMap null", () => {
  for (const badRule of [{}, new Date(), new Engine(), { id: "x", params: {} }]) {
    const err = rejection(() => unless(badRule, { tag: "vip" }));
    assert.ok(err instanceof OpportuneError);
    assert.equal(err.code, "invalid_argument");
  }

  for (const badId of [null, undefined, 42]) {
    const err = rejection(() => availableOnly(badId, [["2027-06-14T09:00Z", "2027-06-14T10:00Z"]]));
    assert.ok(err instanceof OpportuneError);
    assert.equal(err.code, "invalid_argument");
    assert.match(err.message, /`id`/);
  }
  const badRuleId = rejection(() =>
    availableOnly("ana", [["2027-06-14T09:00Z", "2027-06-14T10:00Z"]], { ruleId: 5 }),
  );
  assert.equal(badRuleId.code, "invalid_argument");
  assert.match(badRuleId.message, /`ruleId`/);

  assert.deepEqual(horizon(0xffff_ffff).params.max, { days: 0xffff_ffff });
  assert.equal(rejection(() => horizon(0x1_0000_0000)).code, "invalid_argument");
  assert.equal(rejection(() => horizon({ days: 0x1_0000_0000 })).code, "invalid_argument");
  assert.equal(
    rejection(() => horizon({ calendar: "org", working_days: 0x1_0000_0000 })).code,
    "invalid_argument",
  );

  // `categoryMap: null` is treated identically to absent.
  const outcome = calendarViewToBlocks({ value: [] }, "UTC", { categoryMap: null });
  assert.equal(outcome.status, "available");
  assert.deepEqual(outcome.blocks, []);
});
