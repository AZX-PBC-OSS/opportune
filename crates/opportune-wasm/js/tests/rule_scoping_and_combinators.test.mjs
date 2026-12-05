/**
 * Rule scoping (`who` / `when`) and combinators (`unless`, `andWho`, `exceptWho`).
 *
 * Verifies selector composition, default host preservation, wire-serialization
 * guards, disjoint per-host rule IDs, and end-to-end engine evaluation.
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  Engine,
  OpportuneError,
  andWho,
  atLeast,
  buffers,
  businessHours,
  capPerDay,
  exceptWho,
  findAvailability,
  minNotice,
  offerStart,
  person,
  rest,
  singleGoal,
  unless,
  weeklyHours,
} from "../dist/index.js";
import { block, hasReason, reasonsAt, rejection, starts } from "./helpers/scenario_helpers.mjs";

test("who and when scope a preset rule", () => {
  const hoursWith = (who) => ({
    now: "2027-06-14T00:00Z",
    goal: {
      zone: "UTC",
      search_window: ["2027-06-14T00:00Z", "2027-06-15T00:00Z"],
      parts: [{ duration: "30m", requirement: { all: [person("ana")] } }],
    },
    participants: [
      { id: "ana", zone: "UTC", calendar: [] },
      { id: "bo", zone: "UTC", calendar: [] },
    ],
    rules: [businessHours("mon-sun", "09:00-17:00", who === undefined ? {} : { who })],
  });

  const everyone = findAvailability(hoursWith(undefined));
  assert.equal(everyone.offers.length, 16, "nine to five in half-hour starts");

  const onlyBo = findAvailability(hoursWith({ ids: ["bo"] }));
  assert.equal(
    onlyBo.offers.length,
    48,
    "ana is the only required host, and the rule constrains bo alone",
  );
  assert.equal(offerStart(onlyBo.offers[0]), "2027-06-14T00:00Z");

  const demoCapped = (when) => ({
    now: "2027-06-14T08:00Z",
    goal: {
      zone: "UTC",
      search_window: ["2027-06-14T08:00Z", "2027-06-15T18:00Z"],
      candidates: ["2027-06-14T14:00Z", "2027-06-15T14:00Z"],
      parts: [
        { duration: "30m", tags: ["sales/demo"], requirement: { all: [person("ana")] } },
      ],
    },
    participants: [
      {
        id: "ana",
        zone: "UTC",
        calendar: [
          block(["2027-06-14T09:00Z", "2027-06-14T09:30Z"], ["sales/demo"], "demo/1"),
        ],
      },
    ],
    rules: [capPerDay({ tag: "sales/demo" }, 1, { when })],
    explain: { limit: 100 },
  });

  const matched = findAvailability(demoCapped({ tag: "sales/demo" }));
  assert.deepEqual(starts(matched), ["2027-06-15T14:00Z"]);

  const unmatched = findAvailability(demoCapped({ tag: "other" }));
  assert.deepEqual(
    starts(unmatched),
    ["2027-06-14T14:00Z", "2027-06-15T14:00Z"],
    "a `when` the part does not match leaves the cap unapplied",
  );
});

test("unless composes the exception into an unconditional and a scoped rule", () => {
  const hours = businessHours("mon-fri", "09:00-17:00", { zone: "UTC" });
  const vip = { tag: "vip" };

  const unconditional = unless(hours, vip);
  assert.deepEqual(unconditional.when, { not: vip });
  assert.deepEqual(unconditional.who, hours.who, "`who` is untouched");
  assert.equal(unconditional.id, hours.id, "the ID is untouched");
  assert.deepEqual(unconditional.params, hours.params, "the kind is untouched");

  const interview = { tag: "interview" };
  const scoped = unless({ ...hours, when: interview }, vip);
  assert.deepEqual(
    scoped.when,
    { all: [interview, { not: vip }] },
    "a scoped rule keeps its scope and adds the exception",
  );

  const twice = unless(scoped, { tag: "board" });
  assert.deepEqual(
    twice.when,
    { all: [scoped.when, { not: { tag: "board" } }] },
    "chaining a second exception nests a new `all` rather than replacing the first",
  );

  assert.deepEqual(unless({ ...hours, when: null }, vip).when, { not: vip });
  assert.deepEqual(unless({ ...hours, when: true }, vip).when, { not: vip });

  for (const [notARule, named] of [
    [null, /null/],
    [[hours], /list/],
    ["business_hours", /string/],
  ]) {
    const rejected = rejection(() => unless(notARule, vip));
    assert.ok(rejected instanceof OpportuneError, String(named));
    assert.equal(rejected.code, "invalid_argument", String(named));
    assert.match(rejected.message, /rule/, String(named));
    assert.match(rejected.message, named);
  }
});

test("andWho narrows the wire's default host selector instead of replacing it", () => {
  const hours = businessHours("mon-fri", "09:00-17:00", { zone: "UTC" });
  assert.equal(hours.who, undefined, "the preset leaves `who` to the wire's default");

  const people = { kind: "person" };
  const narrowed = andWho(hours, people);
  assert.deepEqual(
    narrowed.who,
    { all: [{ role: "host" }, people] },
    "an omitted `who` reads as every host, so narrowing keeps the host clause beside the selector",
  );
  assert.equal(narrowed.kind, "window", "the kind is untouched");
  assert.equal(narrowed.id, hours.id, "the ID is untouched");
  assert.deepEqual(narrowed.params, hours.params, "the parameters are untouched");
  assert.equal(narrowed.when, hours.when, "`when` is untouched");

  assert.deepEqual(andWho({ ...hours, who: null }, people).who, {
    all: [{ role: "host" }, people],
  });
  assert.deepEqual(andWho({ ...hours, who: true }, people).who, people);
  assert.deepEqual(andWho(andWho(hours, people), { tag: "senior" }).who, {
    all: [{ role: "host" }, people, { tag: "senior" }],
  });
  assert.deepEqual(andWho({ ...hours, who: { ids: ["ana"] } }, people).who, {
    all: [{ ids: ["ana"] }, people],
  });

  for (const [notARule, named] of [
    [null, /null/],
    [[hours], /list/],
    ["business_hours", /string/],
    [{ id: "x", params: {} }, /object/],
  ]) {
    const rejected = rejection(() => andWho(notARule, people));
    assert.ok(rejected instanceof OpportuneError, String(named));
    assert.equal(rejected.code, "invalid_argument", String(named));
    assert.match(rejected.message, /rule/, String(named));
    assert.match(rejected.message, named);
  }
});

test("andWho and exceptWho carry a malformed who to the engine instead of throwing", () => {
  const hours = businessHours("mon-fri", "09:00-17:00", { zone: "UTC" });
  const people = { kind: "person" };

  for (const who of [0, false, "host", 1n, ["vip"]]) {
    for (const narrow of [andWho, exceptWho]) {
      const rule = narrow({ ...hours, who }, people);
      assert.deepEqual(rule.who, who, `${narrow.name} kept the who it was given`);
      assert.equal(rule.kind, "window", `${narrow.name} kept the rule's kind`);
      assert.equal(rule.id, hours.id, `${narrow.name} kept the rule's ID`);
    }
  }

  const plain = Object.assign(Object.create(null), { ids: ["ana"] });
  assert.deepEqual(andWho({ ...hours, who: plain }, people).who, { all: [plain, people] });
  assert.deepEqual(exceptWho({ ...hours, who: plain }, people).who, {
    all: [plain, { not: people }],
  });

  const booking = (rules) => ({
    now: "2027-06-14T00:00Z",
    goal: singleGoal("30m", { all: [person("ana")] }, {
      zone: "UTC",
      searchWindow: ["2027-06-15T07:00Z", "2027-06-15T07:30Z"],
      candidates: ["2027-06-15T07:00Z"],
    }),
    participants: [{ id: "ana", zone: "UTC", calendar: [] }],
    rules,
  });
  const cases = [
    [0, "invalid_type"],
    [false, "invalid_value"],
    ["host", "invalid_type"],
    [["vip"], "invalid_type"],
  ];
  for (const [who, code] of cases) {
    const error = rejection(() => findAvailability(booking([{ ...rest("22:00", "08:00"), who }])));
    assert.ok(
      error instanceof OpportuneError,
      `who ${String(who)} reached the engine's structured validation, not a ${error?.constructor?.name}`,
    );
    assert.equal(error.code, code, `who ${String(who)}`);
    assert.match(error.message, /selector/, `who ${String(who)}`);
  }

  for (const unspellable of [() => true, Symbol("vip")]) {
    for (const narrow of [andWho, exceptWho]) {
      const rejected = rejection(() => narrow({ ...hours, who: unspellable }, people));
      assert.ok(
        rejected instanceof OpportuneError,
        `${narrow.name} refused a who the wire cannot carry, not a ${rejected?.constructor?.name}`,
      );
      assert.equal(rejected.code, "invalid_type", `${narrow.name} with an unspellable who`);
      assert.match(rejected.message, /`who`/, `${narrow.name} names the field it refused`);
    }
    const rejected = rejection(() => andWho({ ...hours, who: true }, unspellable));
    assert.ok(rejected instanceof OpportuneError, String(rejected?.constructor?.name));
    assert.equal(rejected.code, "invalid_type", "andWho with an unspellable selector");
    assert.match(rejected.message, /`selector`/, "andWho names the argument it refused");
  }

  const wrapped = rejection(() => exceptWho({ ...hours, who: true }, () => true));
  assert.ok(wrapped instanceof OpportuneError, String(wrapped));
  assert.equal(wrapped.code, "invalid_type", "exceptWho's wrapped selector writes no selector");
  assert.match(wrapped.message, /`selector`/, "exceptWho names the selector it refused");
});

test("a preset refuses a who or when the wire writes as no selector", () => {
  const dropped = [
    ["a function", () => true],
    ["a symbol", Symbol("vip")],
    ["a Map", new Map([["ids", ["ana"]]])],
    ["a Set", new Set(["ana"])],
    ["a RegExp", /ana/],
    ["an empty object", {}],
    ["an invalid Date", new Date(Number.NaN)],
  ];
  for (const [label, unspellable] of dropped) {
    for (const [name, build, field] of [
      ["businessHours", () => businessHours("mon-fri", "09:00-17:00", { who: unspellable }), "who"],
      ["weeklyHours", () => weeklyHours({ mon: "09:00-17:00" }, { when: unspellable }), "when"],
      ["capPerDay", () => capPerDay({ tag: "interview" }, 2, { who: unspellable }), "who"],
      ["rest", () => rest("22:00", "08:00", { when: unspellable }), "when"],
    ]) {
      const rejected = rejection(build);
      assert.ok(
        rejected instanceof OpportuneError,
        `${name} refused ${label} as a ${field}, not a ${rejected?.constructor?.name}`,
      );
      assert.equal(rejected.code, "invalid_type", `${name} with ${label} as ${field}`);
      assert.match(rejected.message, new RegExp(`\`${field}\``), `${name} names the field`);
      assert.match(rejected.message, /wire can carry/, `${name} says why it refused the value`);
    }
  }

  const hours = businessHours("mon-fri", "09:00-17:00", { who: { ids: ["ana"] } });
  assert.deepEqual(hours.who, { ids: ["ana"] });
  assert.equal(businessHours("mon-fri", "09:00-17:00", { who: null }).who, null);
  assert.equal(businessHours("mon-fri", "09:00-17:00", { who: true }).who, true);
  assert.equal("who" in businessHours(), false, "an absent who is still absent");

  class Ids {
    constructor() {
      this.ids = ["ana"];
    }
  }
  for (const [label, value, spelled] of [
    ["a class instance's own fields", new Ids(), { ids: ["ana"] }],
    ["a boxed true", new Boolean(true), true],
    ["an object with a toJSON", { toJSON: () => ({ tag: "vip" }) }, { tag: "vip" }],
  ]) {
    const rule = businessHours("mon-fri", "09:00-17:00", { who: value });
    assert.deepEqual(
      JSON.parse(JSON.stringify(rule)).who,
      spelled,
      `${label} is written as the selector it spells`,
    );
  }

  const asDate = businessHours("mon-fri", "09:00-17:00", {
    who: new Date("2027-06-14T00:00:00Z"),
  });
  assert.equal(
    JSON.parse(JSON.stringify(asDate)).who,
    "2027-06-14T00:00:00.000Z",
    "a valid Date is carried as its spelling rather than read as an empty selector",
  );
  const dated = rejection(() =>
    findAvailability({
      now: "2027-06-14T00:00Z",
      goal: singleGoal("30m", { all: [atLeast(1, { role: "host" })] }, {
        zone: "UTC",
        searchWindow: ["2027-06-15T09:00Z", "2027-06-15T11:00Z"],
      }),
      participants: [{ id: "ana", role: "host", zone: "UTC", calendar: [] }],
      rules: [asDate],
    }),
  );
  assert.equal(dated.code, "invalid_type", "the engine rejects the carried Date at its field");
  assert.match(dated.message, /selector/, "the engine names the selector it wanted");

  const request = {
    now: "2027-06-14T00:00Z",
    goal: singleGoal("30m", { all: [atLeast(1, { role: "host" })] }, {
      zone: "UTC",
      searchWindow: ["2027-06-15T09:00Z", "2027-06-15T11:00Z"],
      candidates: ["2027-06-15T09:00Z"],
    }),
    participants: [
      { id: "ana", role: "host", zone: "UTC", calendar: [] },
      { id: "tom", role: "host", zone: "Asia/Tokyo", calendar: [] },
    ],
    rules: [businessHours("mon-fri", "09:00-17:00", { who: { ids: ["ana"] } })],
  };
  const offered = findAvailability(request);
  assert.equal(offered.offers.length, 1, "the request offers its candidate start");
  assert.deepEqual(
    offered.offers[0].events[0].eligible,
    [["ana", "tom"]],
    "the who the caller wrote reached the engine, so the unconstrained host stays eligible",
  );
});

test("andWho keeps a host rule off a resource room and off an attendee", () => {
  const late = (id, extra) => ({
    id,
    zone: "UTC",
    calendar: [block(["2027-06-14T22:00Z", "2027-06-14T23:30Z"])],
    ...extra,
  });
  const free = (id) => ({ id, zone: "UTC", calendar: [] });
  const booking = (participants, rules) => ({
    now: "2027-06-14T00:00Z",
    goal: singleGoal("30m", { all: [person(participants[0].id)] }, {
      zone: "UTC",
      searchWindow: ["2027-06-15T07:00Z", "2027-06-15T07:30Z"],
      candidates: ["2027-06-15T07:00Z"],
    }),
    participants,
    rules,
    explain: { limit: 100 },
  });
  const night = () => rest("22:00", "08:00");
  const people = { kind: "person" };

  const roomOnly = [late("room-4", { kind: "resource" })];
  assert.deepEqual(starts(findAvailability(booking(roomOnly, [night()]))), []);
  assert.deepEqual(
    starts(findAvailability(booking(roomOnly, [andWho(night(), people)]))),
    ["2027-06-15T07:00Z"],
    "`andWho(person)` keeps a resource room out of a host rule",
  );

  const pair = [free("ana"), late("tom", { role: "attendee" })];
  assert.deepEqual(starts(findAvailability(booking(pair, [night()]))), ["2027-06-15T07:00Z"]);
  assert.deepEqual(
    starts(findAvailability(booking(pair, [andWho(night(), people)]))),
    ["2027-06-15T07:00Z"],
    "`andWho(person)` kept the default `Role.Host` clause, so the attendee stays out",
  );
  assert.deepEqual(
    starts(findAvailability(booking(pair, [rest("22:00", "08:00", { who: people })]))),
    [],
    "the twin call that replaces `who` drops the host clause and reaches the attendee",
  );
});

test("exceptWho exempts the named host and leaves every other participant alone", () => {
  const cap = exceptWho(capPerDay({ tag: "meeting" }, 1), { ids: ["ceo"] });
  assert.deepEqual(
    cap.who,
    { all: [{ role: "host" }, { not: { ids: ["ceo"] } }] },
    "the exception is `not(selector)` intersected with the default host clause",
  );
  assert.equal(cap.kind, "cap", "the rule type is preserved");
  assert.equal(cap.id, "cap_per_day", "the ID is untouched");
  assert.deepEqual(
    exceptWho({ ...cap, who: undefined }, { ids: ["ceo"] }).who,
    { all: [{ role: "host" }, { not: { ids: ["ceo"] } }] },
    "an omitted `who` is still every host, never every participant",
  );

  const meeting = (id, extra = {}) => ({
    id,
    zone: "UTC",
    calendar: [block(["2027-06-14T09:00Z", "2027-06-14T09:30Z"], ["meeting"])],
    ...extra,
  });
  const free = (id) => ({ id, zone: "UTC", calendar: [] });
  const asks = (host, participants) => ({
    now: "2027-06-14T08:00Z",
    goal: singleGoal("30m", { all: [person(host)] }, {
      zone: "UTC",
      searchWindow: ["2027-06-14T14:00Z", "2027-06-14T14:30Z"],
      candidates: ["2027-06-14T14:00Z"],
      tags: ["meeting"],
    }),
    participants,
    rules: [exceptWho(capPerDay({ tag: "meeting" }, 1), { ids: ["ceo"] })],
    explain: { limit: 100 },
  });

  const ana = findAvailability(asks("ana", [meeting("ana"), free("ceo")]));
  assert.deepEqual(starts(ana), [], "the cap still binds a host it does not except");
  assert.ok(
    hasReason(ana, "2027-06-14T14:00Z", ["ana", "cap_reached", "cap_per_day"]),
    JSON.stringify(reasonsAt(ana, "2027-06-14T14:00Z")),
  );

  assert.deepEqual(
    starts(findAvailability(asks("ceo", [meeting("ceo")]))),
    ["2027-06-14T14:00Z"],
    "`exceptWho` narrows `who` instead of replacing it, so the exempt host fits",
  );

  assert.deepEqual(
    starts(
      findAvailability(
        asks("ana", [free("ana"), meeting("tom", { role: "attendee" }), free("ceo")]),
      ),
    ),
    ["2027-06-14T14:00Z"],
    "the default `Role.Host` clause keeps an attendee out of the cap",
  );

  const withoutHostClause = exceptWho(
    capPerDay({ tag: "meeting" }, 1, { who: { kind: "person" } }),
    { ids: ["ceo"] },
  );
  assert.deepEqual(
    starts(
      findAvailability({
        ...asks("ana", [free("ana"), meeting("tom", { role: "attendee" }), free("ceo")]),
        rules: [withoutHostClause],
      }),
    ),
    [],
    "`who: { kind: person }` replaces the host clause, so the attendee is judged",
  );
});

test("two hosts keep their own rule IDs when `andWho` bounds them to disjoint people", () => {
  const host = (id) => ({ id, zone: "UTC", calendar: [] });
  const request = (rules, who) => ({
    now: "2027-06-14T00:00Z",
    goal: singleGoal("1h", { all: [{ person: who }] }, {
      zone: "UTC",
      searchWindow: ["2027-06-14T09:00Z", "2027-06-14T15:00Z"],
      grid: { step: "60m" },
    }),
    participants: [host("alice"), host("bob")],
    rules,
    explain: { limit: 100 },
  });
  const scoped = [
    andWho(weeklyHours({ mon: "09:00-11:00" }, { zone: "UTC" }), { ids: ["alice"] }),
    andWho(weeklyHours({ mon: "13:00-15:00" }, { zone: "UTC" }), { ids: ["bob"] }),
  ];

  assert.deepEqual(scoped.map((rule) => rule.id), ["weekly_hours", "weekly_hours"]);
  assert.deepEqual(new Engine().validate(request(scoped, "alice")).errors, []);

  const alice = findAvailability(request(scoped, "alice"));
  assert.deepEqual(starts(alice), ["2027-06-14T09:00Z", "2027-06-14T10:00Z"]);
  assert.ok(
    hasReason(alice, "2027-06-14T13:00Z", ["alice", "outside_window", "weekly_hours"]),
    JSON.stringify(reasonsAt(alice, "2027-06-14T13:00Z")),
  );

  const bob = findAvailability(request(scoped, "bob"));
  assert.deepEqual(starts(bob), ["2027-06-14T13:00Z", "2027-06-14T14:00Z"]);
  assert.ok(
    hasReason(bob, "2027-06-14T09:00Z", ["bob", "outside_window", "weekly_hours"]),
    JSON.stringify(reasonsAt(bob, "2027-06-14T09:00Z")),
  );

  const overlap = [
    andWho(weeklyHours({ mon: "09:00-11:00" }, { zone: "UTC" }), { ids: ["alice", "bob"] }),
    andWho(weeklyHours({ mon: "13:00-15:00" }, { zone: "UTC" }), { ids: ["bob"] }),
  ];
  assert.deepEqual(
    new Engine().validate(request(overlap, "alice")).errors.map((finding) => [finding.code, finding.path]),
    [["rule_id_duplicate", "/rules/1/id"]],
  );
  const poolWide = [weeklyHours({ mon: "09:00-11:00" }, { zone: "UTC" }), scoped[0]];
  assert.deepEqual(
    new Engine().validate(request(poolWide, "alice")).errors.map((finding) => [finding.code, finding.path]),
    [["rule_id_duplicate", "/rules/1/id"]],
  );
});

test("the excepted tag is exempt from the global and group windows", () => {
  const rules = [
    unless(businessHours("mon-fri", "09:00-17:00", { zone: "UTC" }), { tag: "vip" }),
    unless(
      businessHours("mon-fri", "09:00-12:00", {
        zone: "UTC",
        ruleId: "interview_hours",
        when: { tag: "interview" },
      }),
      { tag: "vip" },
    ),
  ];
  const hours = (partTags) => ({
    now: "2027-06-14T00:00Z",
    goal: {
      zone: "UTC",
      search_window: ["2027-06-14T00:00Z", "2027-06-20T00:00Z"],
      candidates: ["2027-06-14T10:00Z", "2027-06-14T14:00Z", "2027-06-19T10:00Z"],
      parts: [{ duration: "30m", tags: partTags, requirement: { all: [person("ana")] } }],
    },
    participants: [{ id: "ana", zone: "UTC", calendar: [] }],
    rules,
    explain: { limit: 100 },
  });

  assert.deepEqual(
    starts(findAvailability(hours(["interview"]))),
    ["2027-06-14T10:00Z"],
    "an ordinary interview gets only the hours both tiers are open",
  );
  assert.deepEqual(starts(findAvailability(hours(["interview", "vip"]))), [
    "2027-06-14T10:00Z",
    "2027-06-14T14:00Z",
    "2027-06-19T10:00Z",
  ], "the excepted booking is exempt from both windows");
});

test("who and when scope the lead time and clearance presets", () => {
  const notice = (when) => {
    const request = {
      now: "2027-06-14T08:00Z",
      goal: {
        zone: "UTC",
        search_window: ["2027-06-14T08:00Z", "2027-06-14T18:00Z"],
        candidates: ["2027-06-14T09:00Z"],
        parts: [
          { duration: "30m", tags: ["demo"], requirement: { all: [person("ana")] } },
        ],
      },
      participants: [{ id: "ana", zone: "UTC", calendar: [] }],
      rules: [minNotice("4h", { when })],
    };
    return starts(findAvailability(request));
  };

  assert.deepEqual(notice({ tag: "demo" }), [], "the notice binds the matching part");
  assert.deepEqual(
    notice({ tag: "other" }),
    ["2027-06-14T09:00Z"],
    "a `when` the part does not match leaves the notice unapplied",
  );

  const minimumGap = (who) => {
    const request = {
      now: "2027-06-14T08:00Z",
      goal: {
        zone: "UTC",
        search_window: ["2027-06-14T08:00Z", "2027-06-14T18:00Z"],
        candidates: ["2027-06-14T10:00Z", "2027-06-14T11:30Z"],
        parts: [{ duration: "30m", requirement: { all: [person("ana")] } }],
      },
      participants: [
        {
          id: "ana",
          zone: "UTC",
          calendar: [block(["2027-06-14T11:00Z", "2027-06-14T11:30Z"], [], "m1")],
        },
        { id: "bo", zone: "UTC", calendar: [] },
      ],
      rules: [buffers("0m", "0m", { minGap: "45m", who })],
    };
    return starts(findAvailability(request));
  };

  assert.deepEqual(
    minimumGap({ ids: ["ana"] }),
    [],
    "thirty minutes before the meeting and none after are both under the gap",
  );
  assert.deepEqual(
    minimumGap({ ids: ["bo"] }),
    ["2027-06-14T10:00Z", "2027-06-14T11:30Z"],
    "ana's meeting does not constrain a rule scoped to bo",
  );
});
