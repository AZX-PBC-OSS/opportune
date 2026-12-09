/**
 * Enterprise scheduling scenarios built with the package's presets and sugar.
 *
 * Every request is assembled through the public surface — presets for rules,
 * sugar for goals, terms, and proposals — and executed end-to-end against the
 * compiled WASM engine.
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  Engine,
  atLeast,
  buffers,
  businessHours,
  capPerDay,
  capPerMonth,
  capPerWeek,
  checkSlot,
  findAvailability,
  horizon,
  limitsWith,
  minNotice,
  offerAssignedHosts,
  offerCalendarUnknown,
  offerEnd,
  offerReserve,
  offerStart,
  offerToProposal,
  person,
  rest,
  singleGoal,
  statusPolicy,
  toSlotCheckRequest,
  validate,
} from "../dist/index.js";
import { block, hasReason, reasonsAt, rejection, starts } from "./helpers/scenario_helpers.mjs";

test("U1: a personal thirty-minute link takes about ten lines", () => {
  const request = {
    now: "2027-06-14T07:00Z",
    goal: singleGoal("30m", { all: [person("rich")] }, {
      zone: "Europe/London",
      searchWindow: ["2027-06-13T23:00Z", "2027-06-18T23:00Z"],
    }),
    participants: [{ id: "rich", zone: "Europe/London", calendar: [] }],
    rules: [businessHours(), buffers(), minNotice()],
  };

  const response = findAvailability(request);

  assert.equal(offerStart(response.offers[0]), "2027-06-14T11:00Z", "four hours of notice");
  assert.equal(offerEnd(response.offers[0]), "2027-06-14T11:30Z");
  assert.deepEqual(response.offers[0].flags, [], "a supplied calendar is not unknown");
  assert.equal(response.dates[0].offers, 10);
});

test("U17: the booth window narrows the team day in the conference zone", () => {
  const request = {
    now: "2027-06-14T08:00Z",
    goal: {
      zone: "America/Anchorage",
      search_window: ["2027-06-14T16:00Z", "2027-06-15T02:00Z"],
      parts: [
        { duration: "30m", tags: ["booth"], requirement: { all: [person("team")] } },
      ],
    },
    participants: [
      {
        id: "team",
        zone: "UTC",
        calendar: [],
        zone_periods: [
          { from: "2027-06-13T08:00Z", until: "2027-06-15T08:00Z", zone: "America/Anchorage" },
        ],
      },
    ],
    rules: [
      { ...businessHours("mon-sun", "10:00-16:00", { zone: "event", ruleId: "booth" }), when: { tag: "booth" } },
      businessHours("mon-sun", "08:00-18:00", { ruleId: "hours" }),
    ],
    explain: { limit: 100 },
  };

  const response = findAvailability(request);

  assert.deepEqual(starts(response).slice(0, 2), ["2027-06-14T18:00Z", "2027-06-14T18:30Z"],
    "10:00 in Anchorage, the booth's opening, not the team's 08:00");
  assert.equal(response.offers.length, 12, "six booth hours of half-hour slots");
  assert.ok(
    hasReason(response, "2027-06-14T16:00Z", ["team", "outside_window", "booth"]),
    "the team's own day starts before the booth opens",
  );
});

test("U7/U11: the panel respects each interviewer's daily cap", () => {
  const booked = (host, day) => [
    block([`2027-06-${day}T00:15Z`, `2027-06-${day}T00:45Z`], ["interview"], `${host}-${day}-a`),
    block([`2027-06-${day}T00:45Z`, `2027-06-${day}T01:15Z`], ["interview"], `${host}-${day}-b`),
  ];
  const pool = ["ana", "bo", "cy"];
  const request = {
    now: "2027-06-13T18:15Z",
    goal: {
      zone: "Asia/Kathmandu",
      search_window: ["2027-06-14T03:15Z", "2027-06-14T06:15Z"],
      candidates: [
        "2027-06-14T03:15Z",
        "2027-06-14T03:45Z",
        "2027-06-14T04:15Z",
        "2027-06-14T04:45Z",
        "2027-06-14T05:15Z",
        "2027-06-14T05:45Z",
      ],
      parts: [
        { duration: "30m", tags: ["interview"], requirement: { all: [atLeast(1, { tag: "pool/interviewers" })] } },
      ],
    },
    participants: [
      ...pool.map((host) => ({
        id: host,
        zone: "Asia/Kathmandu",
        tags: ["pool/interviewers"],
        calendar: booked(host, "14"),
      })),
      {
        id: "dee",
        zone: "Asia/Kathmandu",
        tags: ["pool/interviewers"],
        calendar: [block(["2027-06-14T04:15Z", "2027-06-14T06:15Z"], [], "dee-block")],
      },
    ],
    rules: [
      businessHours("mon-sun", "09:00-18:00", { ruleId: "hours" }),
      capPerDay({ tag: "interview" }, 2, { ruleId: "each_day" }),
      capPerWeek({ tag: "interview" }, 8, { per: "pooled", zone: "event", ruleId: "pool_week" }),
    ],
    explain: { limit: 100 },
  };

  const response = findAvailability(request);
  assert.deepEqual(response.offers.map(offerAssignedHosts), [["dee"], ["dee"]],
    "ana, bo and cy are at two interviews each; only dee can take the panel");
  assert.deepEqual(
    new Set(
      reasonsAt(response, "2027-06-14T04:15Z")
        .filter(([, , rule]) => rule === "each_day")
        .map(([, code]) => code),
    ),
    new Set(["cap_reached"]),
  );

  // Two interviews each on both days exhausts the pool's eight-interview week.
  const overQuota = {
    ...request,
    participants: [
      ...pool.map((host) => ({
        id: host,
        zone: "Asia/Kathmandu",
        tags: ["pool/interviewers"],
        calendar: [...booked(host, "14"), ...booked(host, "15")],
      })),
      {
        id: "dee",
        zone: "Asia/Kathmandu",
        tags: ["pool/interviewers"],
        calendar: [block(["2027-06-14T04:15Z", "2027-06-14T06:15Z"], [], "dee-block")],
      },
    ],
  };

  const exhausted = findAvailability(overQuota);
  assert.deepEqual(exhausted.offers, [], "the pool has used its eight interviews for the week");
  assert.deepEqual(exhausted.warnings, [], "every counted block carries its own key");
  assert.ok(hasReason(exhausted, "2027-06-14T03:15Z", ["dee", "cap_reached", "pool_week"]));
});

test("U4/U22: weighted round robin offers confirm with check slot", () => {
  const request = {
    now: "2027-06-13T13:30Z",
    goal: {
      zone: "Australia/Lord_Howe",
      search_window: ["2027-06-13T22:30Z", "2027-06-14T01:30Z"],
      parts: [{ duration: "30m", requirement: { all: [atLeast(1, { tag: "team/sales" })] } }],
    },
    participants: [
      {
        id: "ana",
        zone: "Australia/Lord_Howe",
        tags: ["team/sales"],
        calendar: [block(["2027-06-13T23:30Z", "2027-06-14T00:30Z"])],
      },
      {
        id: "bo",
        zone: "Australia/Lord_Howe",
        tags: ["team/sales"],
        calendar: [block(["2027-06-14T00:00Z", "2027-06-14T00:30Z"])],
      },
      {
        id: "cy",
        zone: "Australia/Lord_Howe",
        tags: ["team/sales"],
        calendar: [
          block(["2027-06-13T22:30Z", "2027-06-13T23:30Z"]),
          block(["2027-06-14T00:00Z", "2027-06-14T00:30Z"]),
        ],
      },
    ],
    rules: [businessHours("mon-sun", "09:00-18:00", { ruleId: "hours" })],
    weights: { bo: 2, cy: 5 },
  };

  const response = findAvailability(request);
  assert.deepEqual(response.offers.map(offerAssignedHosts), [["bo"], ["bo"], ["cy"], ["cy"], ["cy"]],
    "the weights decide the rotation");
  assert.equal(offerCalendarUnknown(response.offers[0]), false);

  const proposal = offerToProposal(response.offers[0]);
  const checked = checkSlot(toSlotCheckRequest(request, proposal));
  assert.equal(checked.valid, true, "a returned offer always confirms");
  assert.deepEqual(checked.reasons, []);

  const refused = checkSlot(toSlotCheckRequest(request, {
    ...proposal,
    events: [{ ...proposal.events[0], start: "2027-06-14T00:00Z" }],
  }));
  assert.equal(refused.valid, false, "an offered slot moved onto a busy block no longer confirms");
  assert.ok(refused.reasons.some((reason) => reason.code === "blocked"));
});

test("U14: a short horizon and notice bound the dates offered", () => {
  const request = {
    now: "2027-06-17T02:15Z",
    goal: singleGoal("30m", { all: [person("rich")] }, {
      zone: "Asia/Kathmandu",
      searchWindow: ["2027-06-16T18:15Z", "2027-06-23T18:15Z"],
    }),
    participants: [{ id: "rich", zone: "Asia/Kathmandu", calendar: [] }],
    rules: [
      minNotice("1h"),
      horizon({ working_days: 3, calendar: "org" }),
    ],
    calendars: { org: { zone: "Asia/Kathmandu", working_days: "mon,tue,wed,thu,fri" } },
  };

  const response = findAvailability(request);

  assert.equal(offerStart(response.offers[0]), "2027-06-17T03:15Z", "one hour of notice");
  assert.equal(
    response.dates.filter((date) => date.offers > 0).at(-1).date,
    "2027-06-22",
    "Friday, Monday and Tuesday are the three working days the horizon allows",
  );
  assert.equal(response.dates.at(-1).offers, 0, "the date after the horizon is listed but unbookable");
});

test("U15: rest protects the morning after a late finish", () => {
  const request = {
    now: "2027-06-13T13:30Z",
    goal: singleGoal("30m", { all: [person("ana")] }, {
      zone: "Australia/Lord_Howe",
      searchWindow: ["2027-06-14T19:30Z", "2027-06-15T01:30Z"],
    }),
    participants: [
      {
        id: "ana",
        zone: "Australia/Lord_Howe",
        calendar: [block(["2027-06-14T08:00Z", "2027-06-14T09:30Z"])],
      },
    ],
    rules: [businessHours("mon-sun", "06:00-18:00", { ruleId: "hours" }), rest()],
    explain: { limit: 100 },
  };

  const response = findAvailability(request);

  assert.deepEqual(starts(response), [
    "2027-06-14T23:30Z",
    "2027-06-15T00:00Z",
    "2027-06-15T00:30Z",
    "2027-06-15T01:00Z",
  ], "10:00 in Lord Howe, after the evening that ran past 18:00");
  assert.ok(hasReason(response, "2027-06-14T19:30Z", ["ana", "rest", "rest"]));
});

test("the buffers preset holds the gap after an existing meeting", () => {
  const request = {
    now: "2027-06-14T09:00Z",
    goal: {
      zone: "UTC",
      search_window: ["2027-06-14T10:00Z", "2027-06-14T11:30Z"],
      grid: { step: "10m" },
      parts: [{ duration: "20m", requirement: { all: [person("ana")] } }],
    },
    participants: [
      {
        id: "ana",
        zone: "UTC",
        calendar: [block(["2027-06-14T10:00Z", "2027-06-14T10:40Z"])],
      },
    ],
    rules: [buffers()],
    explain: { limit: 100 },
  };

  const response = findAvailability(request);

  assert.equal(offerStart(response.offers[0]), "2027-06-14T10:50Z", "ten minutes clear first");
  assert.ok(hasReason(response, "2027-06-14T10:40Z", ["ana", "clearance", "buffers"]));
});

/** A tour of 30-minute `sales/demo` bookings for one host, capped weekly in minutes. */
function demoRequest(booked) {
  return {
    now: "2027-06-14T08:00Z",
    goal: {
      zone: "UTC",
      search_window: ["2027-06-14T08:00Z", "2027-06-17T18:00Z"],
      parts: [{ duration: "30m", tags: ["sales/demo"], requirement: { all: [person("ana")] } }],
    },
    participants: [
      {
        id: "ana",
        zone: "UTC",
        calendar: booked.map((span, index) => block(span, ["sales/demo"], `demo/${index}`)),
      },
    ],
    rules: [capPerWeek({ tag: "sales/demo" }, 360, { measure: "minutes" })],
    explain: { limit: 100 },
  };
}

test("U13: a cap measured in minutes bounds the hours of demos", () => {
  const rule = capPerWeek({ tag: "sales/demo" }, 360, { measure: "minutes" });
  assert.deepEqual(
    [rule.params.measure, rule.params.limit, rule.params.period],
    ["minutes", 360, "week"],
  );

  const spent = [
    ["2027-06-14T09:00Z", "2027-06-14T12:00Z"],
    ["2027-06-15T09:00Z", "2027-06-15T12:00Z"],
  ];
  const request = demoRequest(spent);
  assert.deepEqual(validate(request).errors, [], "the engine reads the rule the preset built");

  const exhausted = findAvailability(request);
  assert.deepEqual(exhausted.offers, [], "the week's six hours are already booked");
  assert.ok(hasReason(exhausted, "2027-06-14T08:00Z", ["ana", "cap_reached", "cap_per_week"]));

  const room = findAvailability(
    demoRequest([spent[0], ["2027-06-15T09:00Z", "2027-06-15T11:00Z"]]),
  );
  assert.ok(room.offers.length > 0, "five hours booked leaves an hour of demo time to book");
});

test("buffers min gap keeps two events apart", () => {
  const rule = buffers("0m", "0m", { minGap: "15m" });
  assert.equal(rule.params.min_gap, "15m");

  const request = {
    now: "2027-06-14T08:00Z",
    goal: {
      zone: "UTC",
      search_window: ["2027-06-14T10:30Z", "2027-06-14T12:00Z"],
      candidates: ["2027-06-14T11:00Z", "2027-06-14T11:15Z"],
      parts: [{ duration: "30m", requirement: { all: [person("ana")] } }],
    },
    participants: [
      {
        id: "ana",
        zone: "UTC",
        calendar: [block(["2027-06-14T10:05Z", "2027-06-14T11:00Z"])],
      },
    ],
    rules: [rule],
    explain: { limit: 100 },
  };

  assert.deepEqual(validate(request).errors, []);
  const response = findAvailability(request);

  assert.deepEqual(
    starts(response),
    ["2027-06-14T11:15Z"],
    "five minutes after the meeting is too close; exactly fifteen is enough",
  );
  assert.ok(hasReason(response, "2027-06-14T11:00Z", ["ana", "clearance", "buffers"]));
});

test("a monthly cap rolls at the calendar month", () => {
  const request = {
    now: "2027-06-14T08:00Z",
    goal: {
      zone: "UTC",
      search_window: ["2027-06-14T08:00Z", "2027-07-02T18:00Z"],
      candidates: ["2027-06-16T14:00Z", "2027-07-01T14:00Z"],
      parts: [
        { duration: "30m", tags: ["sales/demo"], requirement: { all: [person("ana")] } },
      ],
    },
    participants: [
      {
        id: "ana",
        zone: "UTC",
        calendar: [
          block(["2027-06-14T09:00Z", "2027-06-14T10:00Z"], ["sales/demo"], "demo/1"),
          block(["2027-06-15T09:00Z", "2027-06-15T10:00Z"], ["sales/demo"], "demo/2"),
        ],
      },
    ],
    rules: [capPerMonth({ tag: "sales/demo" }, 2)],
    explain: { limit: 100 },
  };

  assert.deepEqual(validate(request).errors, [], "the engine reads the rule the preset built");
  const response = findAvailability(request);

  assert.deepEqual(
    starts(response),
    ["2027-07-01T14:00Z"],
    "June's two demos exhaust the month; July's bucket is empty",
  );
  assert.ok(hasReason(response, "2027-06-16T14:00Z", ["ana", "cap_reached", "cap_per_month"]));
});

test("offer reserve returns the travel every event holds", () => {
  // A multi-part offer holds travel per part: reading only the first event's
  // reserve would pass every single-part fixture while dropping the holds a caller
  // writes for the later parts of one visit.
  const toTheVisit = {
    kind: "travel",
    participant: "bob",
    span: ["2027-03-08T20:30Z", "2027-03-08T20:55Z"],
  };
  const toTheFollowUp = {
    kind: "travel",
    participant: "ana",
    span: ["2027-03-08T21:00Z", "2027-03-08T21:20Z"],
  };
  const offer = {
    events: [
      {
        assignment: [["bob"]],
        eligible: [["bob"]],
        end: "2027-03-08T21:00Z",
        part: "visit",
        reserve: [toTheVisit],
        start: "2027-03-08T20:55Z",
      },
      {
        assignment: [["ana"]],
        eligible: [["ana"]],
        end: "2027-03-08T21:50Z",
        part: "follow_up",
        reserve: [toTheFollowUp],
        start: "2027-03-08T21:20Z",
      },
    ],
    flags: [],
  };

  assert.deepEqual(
    offerReserve(offer),
    [toTheVisit, toTheFollowUp],
    "every event's holds, in the order the offer's events are in",
  );
});

test("single goal carries the fields a real booking link needs", () => {
  const travel = {
    before: "15m",
    after: "15m",
    by_participant: { ana: { before: "30m", after: "30m" } },
  };
  const goal = singleGoal("45m", { all: [person("ana")] }, {
    zone: "Europe/London",
    searchWindow: ["2027-06-14T08:00Z", "2027-06-15T08:00Z"],
    displayZone: "America/New_York",
    grid: { step: "15m" },
    partId: "interview",
    tags: ["interview/front-end"],
    travel,
  });

  assert.equal(goal.display_zone, "America/New_York");
  assert.deepEqual(goal.grid, { step: "15m" });
  assert.deepEqual(goal.parts, [{
    id: "interview",
    tags: ["interview/front-end"],
    duration: "45m",
    requirement: { all: [{ person: "ana" }] },
    travel,
  }]);

  const request = {
    now: "2027-06-14T08:00Z",
    goal,
    participants: [{ id: "ana", zone: "Europe/London", calendar: [] }],
  };
  assert.deepEqual(validate(request).errors, []);

  const exact = singleGoal("30m", { all: [person("ana")] }, {
    zone: "UTC",
    searchWindow: ["2027-06-14T08:00Z", "2027-06-15T08:00Z"],
    candidates: ["2027-06-14T09:00Z"],
  });
  assert.deepEqual(exact.candidates, ["2027-06-14T09:00Z"]);
  assert.deepEqual(validate({ ...request, goal: exact }).errors, []);

  const plain = singleGoal("30m", { all: [person("ana")] }, {
    zone: "UTC",
    searchWindow: ["2027-06-14T08:00Z", "2027-06-15T08:00Z"],
  });
  assert.deepEqual(plain, {
    parts: [{ duration: "30m", requirement: { all: [{ person: "ana" }] } }],
    search_window: ["2027-06-14T08:00Z", "2027-06-15T08:00Z"],
    zone: "UTC",
  }, "omitting the new fields keeps the shape the shortcut always built");

  // Single-string shorthand and invalid-type guards match Python's `single_goal`.
  const shorthand = singleGoal("30m", { all: [person("ana")] }, {
    zone: "UTC",
    searchWindow: ["2027-06-14T08:00Z", "2027-06-15T08:00Z"],
    tags: "interview",
    candidates: "2027-06-14T09:00Z",
  });
  assert.deepEqual(shorthand.parts[0].tags, ["interview"]);
  assert.deepEqual(shorthand.candidates, ["2027-06-14T09:00Z"]);
  assert.equal(
    rejection(() =>
      singleGoal("30m", { all: [person("ana")] }, {
        zone: "UTC",
        searchWindow: ["2027-06-14T08:00Z", "2027-06-15T08:00Z"],
        tags: { interview: true },
      }),
    ).code,
    "invalid_argument",
  );
});

test("statusPolicy preset, KindSelector scoping, and status_policy_ignores_resource warning", () => {
  const unscoped = statusPolicy([{ status: "tentative", effect: "ignore" }]);
  assert.equal(unscoped.kind, "status_policy");
  assert.equal(unscoped.id, "status_policy");

  for (const badEntries of [null, "tentative", { status: "tentative" }, [null]]) {
    assert.equal(rejection(() => statusPolicy(badEntries)).code, "invalid_argument");
  }

  const baseRequest = {
    now: "2027-06-14T08:00Z",
    goal: singleGoal("30m", {
      all: [person("ana"), atLeast(1, { kind: "resource" })],
    }, {
      zone: "UTC",
      searchWindow: ["2027-06-14T09:00Z", "2027-06-14T10:00Z"],
    }),
    participants: [
      {
        id: "ana",
        kind: "person",
        zone: "UTC",
        calendar: [
          { span: ["2027-06-14T09:00Z", "2027-06-14T09:30Z"], status: "tentative", tags: [] },
        ],
      },
      {
        id: "room-a",
        kind: "resource",
        zone: "UTC",
        calendar: [
          { span: ["2027-06-14T09:00Z", "2027-06-14T09:30Z"], status: "tentative", tags: [] },
        ],
      },
    ],
    rules: [unscoped],
  };

  // Unscoped policy warns that it ignores tentative holds on resources.
  const diagnostics = validate(baseRequest);
  assert.deepEqual(diagnostics.errors, []);
  assert.ok(
    diagnostics.warnings.some((w) => w.code === "status_policy_ignores_resource" && w.path === "/rules/0"),
    JSON.stringify(diagnostics.warnings),
  );

  // Scoping `who` to `{ kind: "person" }` clears the warning and keeps the room's hold blocking.
  const scoped = statusPolicy([{ status: "tentative", effect: "ignore" }], {
    who: { kind: "person" },
  });
  const safeRequest = { ...baseRequest, rules: [scoped] };
  assert.deepEqual(validate(safeRequest).warnings, []);
  assert.deepEqual(
    starts(findAvailability(safeRequest)),
    ["2027-06-14T09:30Z"],
    "09:00 stays blocked by room-a's tentative hold; 09:30 is open for both",
  );
});

test("exclude_event_keys rescheduling clears old slot, cap, and rest, and validates empty/limit", () => {
  const request = {
    now: "2027-06-14T08:00Z",
    goal: singleGoal("30m", { all: [person("ana")] }, {
      zone: "UTC",
      searchWindow: ["2027-06-14T09:00Z", "2027-06-14T11:00Z"],
      tags: "interview",
    }),
    participants: [
      {
        id: "ana",
        zone: "UTC",
        calendar: [
          block(["2027-06-14T09:00Z", "2027-06-14T09:30Z"], ["interview"], "evt-move"),
        ],
      },
    ],
    rules: [capPerDay({ tag: "interview" }, 1)],
  };

  assert.deepEqual(starts(findAvailability(request)), [], "daily cap of 1 is already used");

  const rescheduled = findAvailability({ ...request, exclude_event_keys: ["evt-move"] });
  assert.ok(
    starts(rescheduled).includes("2027-06-14T09:00Z"),
    "excluding the event being moved frees both its time and its cap slot",
  );
  assert.ok(starts(rescheduled).includes("2027-06-14T10:00Z"));

  const emptyKey = validate({ ...request, exclude_event_keys: ["  "] });
  assert.deepEqual(
    emptyKey.errors.map((e) => [e.code, e.path]),
    [["event_key_empty", "/exclude_event_keys/0"]],
  );

  using narrow = new Engine(limitsWith({ max_occurrences: 1 }));
  const tooMany = narrow.validate({ ...request, exclude_event_keys: ["k1", "k2"] });
  assert.deepEqual(
    tooMany.errors.map((e) => [e.code, e.path]),
    [["exclude_event_keys_limit", "/exclude_event_keys"]],
  );
});

test("all_day blocks do not count toward a cap while still blocking their span", () => {
  const request = {
    now: "2027-06-14T08:00Z",
    goal: singleGoal("30m", { all: [person("ana")] }, {
      zone: "UTC",
      searchWindow: ["2027-06-14T09:00Z", "2027-06-16T10:00Z"],
      candidates: ["2027-06-14T09:00Z", "2027-06-15T09:00Z"],
      tags: "interview",
    }),
    participants: [
      {
        id: "ana",
        zone: "UTC",
        calendar: [
          {
            span: ["2027-06-14T00:00Z", "2027-06-15T00:00Z"],
            status: "busy",
            all_day: true,
            tags: ["interview"],
            event_key: "ooo-monday",
          },
        ],
      },
    ],
    rules: [capPerWeek({ tag: "interview" }, 1)],
  };

  assert.deepEqual(
    starts(findAvailability(request)),
    ["2027-06-15T09:00Z"],
    "Monday is blocked by the all-day event, while Tuesday still has the full weekly cap of 1",
  );
});
