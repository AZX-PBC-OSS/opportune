/**
 * Window presets (`businessHours`, `weeklyHours`, `datedHours`) and stated
 * availability (`availableOnly`): document shape, midnight splitting, ceiling
 * and instant-range guards, prototype safety, and end-to-end engine behavior.
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  OpportuneError,
  availableOnly,
  businessHours,
  datedHours,
  findAvailability,
  person,
  singleGoal,
  validate,
  weeklyHours,
} from "../dist/index.js";
import { hasReason, rejection, starts } from "./helpers/scenario_helpers.mjs";

test("U20: the available-only preset limits the attendee to the stated spans", () => {
  const [candidate, availability] = availableOnly("cand", [
    ["2027-06-14T14:00Z", "2027-06-14T15:00Z"],
    ["2027-06-14T15:30Z", "2027-06-14T16:30Z"],
  ]);
  const request = {
    now: "2027-06-14T00:00Z",
    goal: singleGoal("30m", { all: [person("ana")] }, {
      zone: "UTC",
      searchWindow: ["2027-06-14T13:00Z", "2027-06-14T17:00Z"],
    }),
    participants: [{ id: "ana", zone: "UTC", calendar: [] }, candidate],
    rules: [availability],
    explain: { limit: 100 },
  };

  const response = findAvailability(request);

  assert.deepEqual(starts(response), [
    "2027-06-14T14:00Z",
    "2027-06-14T14:30Z",
    "2027-06-14T15:30Z",
    "2027-06-14T16:00Z",
  ]);
  assert.ok(hasReason(response, "2027-06-14T15:00Z", ["cand", "outside_window", "available_only:cand"]));
});

test("available only coalesces spans and splits them at UTC midnight", () => {
  const [candidate, availability] = availableOnly("cand", [
    ["2027-06-14T23:30Z", "2027-06-15T00:30Z"],
    ["2027-06-15T00:30Z", "2027-06-15T01:00Z"],
  ]);

  assert.deepEqual(availability.who, { ids: ["cand"] }, "the window binds only the attendee");
  assert.deepEqual(availability.params.dates, {
    "2027-06-14": ["23:30-24:00"],
    "2027-06-15": ["00:00-01:00"],
  }, "one coalesced span, split at UTC midnight, the first half ending 24:00");

  const request = {
    now: "2027-06-14T00:00Z",
    goal: singleGoal("30m", { all: [person("ana")] }, {
      zone: "UTC",
      searchWindow: ["2027-06-14T23:00Z", "2027-06-15T01:30Z"],
    }),
    participants: [{ id: "ana", zone: "UTC", calendar: [] }, candidate],
    rules: [availability],
  };

  assert.deepEqual(starts(findAvailability(request)), [
    "2027-06-14T23:30Z",
    "2027-06-15T00:00Z",
    "2027-06-15T00:30Z",
  ]);
});

test("available only ceilings the dated entries of the whole availability", () => {
  // One dated entry is written per UTC day of every span, so the ceiling counts the
  // whole availability rather than one span of it: ten years still models, a minute
  // more does not, and two spans that each fit add up to twice as many entries.
  const [, tenYears] = availableOnly("cand", [["2027-01-01T00:00Z", "2037-01-08T00:00Z"]]);
  assert.equal(
    Object.keys(tenYears.params.dates).length,
    3660,
    "ten years models into one key per UTC day",
  );

  const over = rejection(() =>
    availableOnly("cand", [["2027-01-01T00:00Z", "2037-01-08T00:01Z"]]),
  );
  assert.equal(over.code, "invalid_argument");
  assert.match(over.message, /3661 dated entries/);

  const doubled = rejection(() =>
    availableOnly("cand", [
      ["2027-01-01T00:00Z", "2037-01-08T00:00Z"],
      ["2038-01-01T00:00Z", "2048-01-09T00:00Z"],
    ]),
  );
  assert.equal(doubled.code, "invalid_argument");
  assert.match(doubled.message, /7320 dated entries/);
});

test("the ceiling counts the entries written, not the dates they land on", () => {
  // The ceiling bounds what the preset writes: two disjoint slots on one date are
  // two entries under one key. Counting distinct dates instead would let a caller
  // write an unbounded number of entries before the check, so the entries are what
  // is counted — and the same availability stated as whole-day spans is compact.
  const clock = (minute) =>
    `${String(Math.floor(minute / 60)).padStart(2, "0")}:${String(minute % 60).padStart(2, "0")}`;
  const slots = [];
  for (let day = 1; day <= 6; day += 1) {
    for (let minute = 0; minute < 1222; minute += 2) {
      slots.push([`2027-06-0${day}T${clock(minute)}Z`, `2027-06-0${day}T${clock(minute + 1)}Z`]);
    }
  }
  assert.equal(slots.length, 3666, "611 one-minute slots on each of six days");

  const manySlots = rejection(() => availableOnly("cand", slots));
  assert.equal(manySlots.code, "invalid_argument");
  assert.match(manySlots.message, /3666 dated entries/);

  const [, compact] = availableOnly(
    "cand",
    [1, 2, 3, 4, 5, 6].map((day) => [`2027-06-0${day}T00:00Z`, `2027-06-0${day + 1}T00:00Z`]),
  );
  assert.equal(
    Object.keys(compact.params.dates).length,
    6,
    "the same six days stated as spans is six keys",
  );
});

test("a stated span names an instant the engine holds", () => {
  // A window is written as dates, so an endpoint outside the instants the engine
  // holds has no window the engine could read: written anyway, the rule is silently
  // inert — every day of it unreachable — rather than the mistake it is. The range is
  // the engine's own, and the message names it, so a caller reading the rejection
  // knows what to correct instead of being told that a valid RFC 3339 instant is not
  // one.
  for (const instant of [
    "1974-12-31T23:59Z",
    "2100-01-01T00:01Z",
    "0000-01-01T00:00Z",
    "9999-12-31T23:00-05:00",
  ]) {
    const rejected = rejection(() => availableOnly("ana", [[instant, "2027-06-14T10:00Z"]]));
    assert.ok(rejected instanceof OpportuneError, instant);
    assert.equal(rejected.code, "invalid_argument", instant);
    assert.match(rejected.message, /1975-01-01T00:00Z\.\.=2100-01-01T00:00Z/, instant);
  }

  // The ends of the range are instants the engine holds, so a span touching either
  // is written as the dated window it states.
  assert.deepEqual(Object.entries(availableOnly("ana", [["1975-01-01T00:00Z", "1975-01-02T00:00Z"]])[1].params.dates), [
    ["1975-01-01", ["00:00-24:00"]],
  ]);
  assert.deepEqual(Object.entries(availableOnly("ana", [["2099-12-31T12:00Z", "2100-01-01T00:00Z"]])[1].params.dates), [
    ["2099-12-31", ["12:00-24:00"]],
  ]);
});

test("a stated-availability endpoint is an instant, not the date it is written with", () => {
  // The supported range is the engine's, and the engine holds instants: an endpoint
  // written in another offset is the instant it spells, so 1975-01-01T00:00Z written
  // as `1974-12-31T19:00-05:00` is inside the range and the civil date `1974-12-31`
  // it carries is not what the check reads. A minute before the range written with a
  // date inside it — `1975-01-01T00:59+01:00` — is outside, and refusing it by the
  // date on its face would write a window over an instant the engine cannot hold.
  const [, min] = availableOnly("cand", [
    ["1974-12-31T19:00-05:00", "1975-01-02T00:00Z"],
  ]);
  assert.deepEqual(Object.entries(min.params.dates), [["1975-01-01", ["00:00-24:00"]]]);
  assert.deepEqual(
    validate({
      now: "1975-01-01T00:00Z",
      goal: singleGoal("30m", { all: [person("cand")] }, {
        zone: "UTC",
        searchWindow: ["1975-01-01T00:00Z", "1975-01-02T00:00Z"],
      }),
      participants: [{ id: "cand", zone: "UTC", calendar: [] }],
      rules: [min],
    }).errors,
    [],
    "the engine reads the window at its own earliest instant",
  );

  const before = rejection(() =>
    availableOnly("cand", [["1975-01-01T00:59+01:00", "1975-01-02T00:00Z"]]),
  );
  assert.equal(before.code, "invalid_argument");
  assert.match(before.message, /1975-01-01T00:00Z\.\.=2100-01-01T00:00Z/);
});

test("available only for two attendees composes in one request", () => {
  // Each attendee states different availability, so the offers are the
  // intersection: either rule alone would offer a start the other forbids.
  const anaSpans = [["2027-06-14T10:00Z", "2027-06-14T11:00Z"]];
  const bobSpans = [["2027-06-14T10:30Z", "2027-06-14T11:30Z"]];
  const [ana, anaAvailability] = availableOnly("ana", anaSpans);
  const [bob, bobAvailability] = availableOnly("bob", bobSpans);
  assert.deepEqual(
    [anaAvailability.id, bobAvailability.id],
    ["available_only:ana", "available_only:bob"],
    "the attendee decides the rule ID",
  );

  const [, renamed] = availableOnly("cy", anaSpans, { ruleId: "cy_available" });
  assert.equal(renamed.id, "cy_available", "an explicit ID still wins");

  const request = {
    now: "2027-06-14T00:00Z",
    goal: singleGoal("30m", { all: [person("xx")] }, {
      zone: "UTC",
      searchWindow: ["2027-06-14T09:00Z", "2027-06-14T12:00Z"],
    }),
    participants: [{ id: "xx", zone: "UTC", calendar: [] }, ana, bob],
    rules: [anaAvailability, bobAvailability],
  };

  assert.deepEqual(
    validate(request).errors,
    [],
    "two attendees' availability is two rules, not one ID twice",
  );
  assert.deepEqual(starts(findAvailability(request)), [
    "2027-06-14T10:30Z",
  ], "both attendees' stated availability is in force, not just one of them");
});

test("business hours rejects an argument it could never mean", () => {
  // A pair of clock times is two values, not one range, so the engine would read a
  // rule that closes every day; the preset names the value instead.
  for (const [label, call, expected] of [
    ["two clock times", () => businessHours("mon-fri", ["09:00", "17:00"]), /09:00/],
    ["a list of day keys", () => businessHours(["mon", "tue"]), /days/],
    ["a null not-yet-set hours", () => businessHours("mon-fri", null), /`hours`/],
  ]) {
    const rejected = rejection(call);
    assert.ok(rejected instanceof OpportuneError, label);
    assert.equal(rejected.code, "invalid_argument", label);
    assert.match(rejected.message, expected, label);
  }

  const split = businessHours("mon-fri", ["09:00-12:00", "13:00-17:00", "23:30-24:00"]);
  assert.deepEqual(split.params.weekly, {
    "mon-fri": ["09:00-12:00", "13:00-17:00", "23:30-24:00"],
  });
});

test("dated hours opens a booth only on the conference dates", () => {
  const request = {
    now: "2027-06-14T06:00Z",
    goal: {
      zone: "America/New_York",
      search_window: ["2027-06-14T04:00Z", "2027-06-17T04:00Z"],
      parts: [{ duration: "30m", requirement: { all: [person("team")] } }],
    },
    participants: [{ id: "team", zone: "America/New_York", calendar: [] }],
    rules: [
      businessHours("mon-fri", "08:00-18:00", { ruleId: "hours" }),
      datedHours(
        {
          "2027-06-14": "10:00-16:00",
          "2027-06-15": ["10:00-12:00", "13:00-16:00"],
          "2027-06-16": [],
        },
        { zone: "event" },
      ),
    ],
    explain: { limit: 100 },
  };

  const response = findAvailability(request);

  assert.deepEqual(
    response.dates.map((entry) => `${entry.date}:${entry.offers}`),
    ["2027-06-14:12", "2027-06-15:10", "2027-06-16:0"],
    "the booth's two days, and the conference date its own hours leave closed",
  );
  assert.equal(
    response.offers[0].events[0].start,
    "2027-06-14T14:00Z",
    "10:00 in New York, the booth's opening",
  );
  assert.ok(
    hasReason(response, "2027-06-15T16:00Z", ["team", "outside_window", "dated_hours"]),
    "12:00-13:00 is between the Tuesday sessions",
  );
  assert.ok(
    hasReason(response, "2027-06-16T14:00Z", ["team", "outside_window", "dated_hours"]),
    "a conference date with no hours is closed",
  );
});

test("a window mapping may be built without a prototype, as a caller's own dictionary", () => {
  // `Object.create(null)` is how a caller keeps keys a literal would swallow — the
  // `__proto__` a stored document carries is the case the preset's own comment names
  // — so a mapping with no prototype is a mapping and is read as written. A guard
  // that demanded `Object.prototype` exactly would refuse the dictionary that form
  // exists for and accept only the literal.
  const dictionary = Object.create(null);
  dictionary["2027-06-14"] = "10:00-16:00";
  dictionary["__proto__"] = "09:00-10:00";
  assert.deepEqual(Object.entries(datedHours(dictionary).params.dates), [
    ["2027-06-14", ["10:00-16:00"]],
    ["__proto__", ["09:00-10:00"]],
  ]);
  assert.deepEqual(Object.entries(weeklyHours(dictionary).params.weekly), [
    ["2027-06-14", ["10:00-16:00"]],
    ["__proto__", ["09:00-10:00"]],
  ]);
});

test("preset arguments the models would refuse are the packages error", () => {
  // A shape no rule could mean is rejected where it is written; a value the schema
  // answers with a pointer (a negative limit) is the engine's own `invalid_request`.
  for (const [call, named] of [
    [() => datedHours([["2027-06-14", "10:00-16:00"]]), /dates/],
    [() => datedHours(new Map([["2027-06-14", "10:00-16:00"]])), /map/],
    [() => datedHours(new Set(["2027-06-14"])), /set/],
    [() => datedHours({ "2027-06-14": "10:00" }), /dates\[2027-06-14\]/],
    // An object that is not a plain mapping has no enumerable keys of its own, so
    // reading it as one closed every day of the window instead of saying that the
    // value was never a mapping: a `Date`, a pattern and an instance are the three
    // shapes a caller reaches for by mistake.
    [() => datedHours(new Date()), /dates/],
    [() => datedHours(/a/), /dates/],
    [() => datedHours(new (class Calendar {})()), /dates/],
    [() => weeklyHours(Object.create({ mon: "09:00-17:00" })), /weekly/],
  ]) {
    const rejected = rejection(call);
    assert.ok(rejected instanceof OpportuneError, String(named));
    assert.equal(rejected.code, "invalid_argument", String(named));
    assert.match(rejected.message, named);
  }

  // The type the message names is the one the caller wrote: `object` would say
  // nothing about the `Date` it passed where a mapping belonged.
  assert.match(rejection(() => datedHours(new Date())).message, /\bdate\b/);
  assert.match(rejection(() => datedHours(new (class Calendar {})())).message, /calendar/);
});

/**
 * The U2 schedule: per-weekday hours, a split shift, a midnight-crossing range,
 * a closed date and an override, scoped to one attendee and one kind of booking.
 */
const U2_WEEKLY_HOURS = {
  id: "weekly_hours",
  kind: "window",
  who: { ids: ["ana"] },
  when: { tag: "interview" },
  params: {
    zone: "event",
    weekly: {
      mon: ["09:00-17:00"],
      tue: ["09:00-12:00", "14:00-18:00"],
      wed: ["09:00-17:00"],
      thu: ["10:00-16:00"],
      fri: ["22:00-02:00"],
    },
    dates: { "2027-06-15": ["10:00-12:00"], "2027-12-25": [] },
  },
};

test("weekly hours writes the document every binding reads", () => {
  const rule = weeklyHours(
    {
      mon: "09:00-17:00",
      tue: ["09:00-12:00", "14:00-18:00"],
      wed: "09:00-17:00",
      thu: "10:00-16:00",
      fri: "22:00-02:00",
    },
    {
      zone: "event",
      dates: { "2027-06-15": "10:00-12:00", "2027-12-25": [] },
      who: { ids: ["ana"] },
      when: { tag: "interview" },
    },
  );

  assert.deepEqual(rule, U2_WEEKLY_HOURS);
});

test("U2: weekly hours offers only the days and hours it names", () => {
  const request = {
    now: "2027-06-14T00:00Z",
    goal: singleGoal("30m", { all: [person("ana")] }, {
      zone: "UTC",
      searchWindow: ["2027-06-14T00:00Z", "2027-06-18T00:00Z"],
    }),
    participants: [{ id: "ana", zone: "UTC", calendar: [] }],
    rules: [
      weeklyHours(
        {
          mon: "09:00-17:00",
          tue: ["09:00-12:00", "14:00-18:00"],
          wed: "09:00-17:00",
          thu: "10:00-16:00",
        },
        // The Monday holiday is closed and Wednesday gets its own hours, both
        // overriding the weekday key.
        { dates: { "2027-06-14": [], "2027-06-16": ["13:00-15:00"] }, zone: "UTC" },
      ),
    ],
  };

  const offered = starts(findAvailability(request));

  assert.ok(!offered.includes("2027-06-14T09:00Z"), "the closed date overrides Monday's hours");
  assert.ok(offered.includes("2027-06-15T09:00Z"), "Tuesday's morning session");
  assert.ok(!offered.includes("2027-06-15T13:00Z"), "Tuesday's lunch is closed");
  assert.ok(offered.includes("2027-06-15T14:00Z"), "Tuesday's afternoon session");
  assert.ok(!offered.includes("2027-06-16T09:30Z"), "the date replaces Wednesday's shared hours");
  assert.ok(offered.includes("2027-06-16T13:00Z"), "the date's own hours");
  assert.ok(!offered.includes("2027-06-16T15:00Z"), "and nothing after them");
  assert.ok(!offered.includes("2027-06-17T09:30Z"), "Thursday starts at 10:00");
  assert.ok(offered.includes("2027-06-17T10:00Z"));
  assert.ok(!offered.includes("2027-06-17T16:00Z"), "a 30-minute booking cannot fit at 16:00");
  assert.ok(!offered.some((start) => start.startsWith("2027-06-18")), "Friday has no hours");
});

test("weekly hours rejects a shape it could never mean and leaves overlap to the engine", () => {
  const shape = (call, named) => {
    const rejected = rejection(call);
    assert.ok(rejected instanceof OpportuneError, String(named));
    assert.equal(rejected.code, "invalid_argument", String(named));
    assert.match(rejected.message, named);
  };
  shape(() => weeklyHours(["mon"]), /weekly/);
  shape(() => weeklyHours(new Map([["mon", "09:00-17:00"]])), /map/);
  shape(() => weeklyHours({ mon: "9-5" }), /weekly\[mon\]/);
  shape(() => weeklyHours({}, { dates: { "2027-06-14": "10:00" } }), /dates\[2027-06-14\]/);

  const overlapping = rejection(() =>
    findAvailability({
      now: "2027-06-14T00:00Z",
      goal: singleGoal("30m", { all: [person("ana")] }, {
        zone: "UTC",
        searchWindow: ["2027-06-14T00:00Z", "2027-06-15T00:00Z"],
      }),
      participants: [{ id: "ana", zone: "UTC", calendar: [] }],
      rules: [weeklyHours({ mon: ["09:00-12:00", "11:00-13:00"] }, { zone: "UTC" })],
    }),
  );
  assert.ok(overlapping instanceof OpportuneError);
  assert.equal(overlapping.code, "window_ranges_overlap");
  assert.equal(overlapping.path, "/rules/0/params/weekly/mon");
});

test("a window mapping keeps every key the caller wrote, for the engine to judge", () => {
  // A mapping read from a stored document carries an own `__proto__` key when the
  // document names one. Writing that key into the accumulator would set the
  // accumulator's prototype instead of a member, so the key would vanish: a rule
  // the engine rejects would arrive as a window closed everywhere, silently. Every
  // key the caller wrote has to arrive as written, for the engine to reject.
  const weekly = JSON.parse('{"__proto__": "09:00-17:00"}');
  assert.deepEqual(Object.entries(weeklyHours(weekly, { zone: "UTC" }).params.weekly), [
    ["__proto__", ["09:00-17:00"]],
  ]);
  assert.deepEqual(Object.entries(datedHours(weekly).params.dates), [
    ["__proto__", ["09:00-17:00"]],
  ]);

  const rejected = rejection(() =>
    validate({
      now: "2027-06-14T00:00Z",
      goal: singleGoal("30m", { all: [person("ana")] }, {
        zone: "UTC",
        searchWindow: ["2027-06-14T00:00Z", "2027-06-18T00:00Z"],
      }),
      participants: [{ id: "ana", zone: "UTC", calendar: [] }],
      rules: [weeklyHours(weekly, { zone: "UTC" })],
    }),
  );
  assert.ok(rejected instanceof OpportuneError, String(rejected));
  assert.equal(rejected.code, "weekday_invalid", "the key reaches the engine's own check");
  assert.equal(rejected.path, "/rules/0/params/weekly/__proto__");
});
