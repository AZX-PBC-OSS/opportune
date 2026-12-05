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

  // A rule whose `when` was left at the wire's `null` is unconditional too: the
  // field is nullable and the engine reads it as `true`.
  assert.deepEqual(unless({ ...hours, when: null }, vip).when, { not: vip });

  // `true` is the spelling a rule read back from storage carries: the wire writes
  // `when` on every rule, and `true` is what it writes for every booking.
  assert.deepEqual(unless({ ...hours, when: true }, vip).when, { not: vip });

  // A value that is not a rule object is rejected here rather than composed into
  // one: spreading a list of rules, or a primitive, would build an object with no
  // `kind` that the engine rejects at a rule the caller never wrote.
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
  // A preset leaves `who` off: the wire reads the omitted field as `{ role: "host" }`,
  // which is not `true`.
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

  // `null` is the same omission spelled out, which is what a rule read back from
  // storage may carry.
  assert.deepEqual(andWho({ ...hours, who: null }, people).who, {
    all: [{ role: "host" }, people],
  });

  // `true` is a value the caller wrote, so it keeps meaning every participant.
  assert.deepEqual(andWho({ ...hours, who: true }, people).who, people);

  // An existing `all` gains one clause rather than nesting, so a chain stays flat.
  assert.deepEqual(andWho(andWho(hours, people), { tag: "senior" }).who, {
    all: [{ role: "host" }, people, { tag: "senior" }],
  });

  // Anything else becomes an `all` of the two.
  assert.deepEqual(andWho({ ...hours, who: { ids: ["ana"] } }, people).who, {
    all: [{ ids: ["ana"] }, people],
  });

  // A value that is not a rule object is rejected by the same guard `unless` uses,
  // so spreading a list or a primitive never builds a rule with no `kind`.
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

  // A JavaScript caller is not type-checked, so `who` is whatever the caller's
  // variable held. The narrowing reads `who` with the `in` operator, which throws
  // a raw TypeError on every primitive, so the shape is confirmed before it is
  // read — and a value that is not a selector object is carried through
  // untouched, for the engine's structured validation to reject at the field the
  // caller wrote.
  for (const who of [0, false, "host", 1n, ["vip"]]) {
    for (const narrow of [andWho, exceptWho]) {
      const rule = narrow({ ...hours, who }, people);
      assert.deepEqual(rule.who, who, `${narrow.name} kept the who it was given`);
      assert.equal(rule.kind, "window", `${narrow.name} kept the rule's kind`);
      assert.equal(rule.id, hours.id, `${narrow.name} kept the rule's ID`);
    }
  }

  // A null-prototype object is a selector the caller wrote, not a malformed one:
  // it is read and wrapped like any other.
  const plain = Object.assign(Object.create(null), { ids: ["ana"] });
  assert.deepEqual(andWho({ ...hours, who: plain }, people).who, { all: [plain, people] });
  assert.deepEqual(exceptWho({ ...hours, who: plain }, people).who, {
    all: [plain, { not: people }],
  });

  // The carried value does reach structured validation: the engine rejects the
  // rule with an OpportuneError naming the selector it wanted, not a TypeError
  // from the preset. (BigInt is left to the preset layer above: it does not
  // survive JSON serialization to reach the engine at all.)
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

  // A function or a symbol is the one malformed value the engine can never judge:
  // `JSON.stringify` drops the object member holding it, so the wire reads the absent
  // `who` as its own `{ role: "host" }` default and answers a rule the caller never
  // wrote — the narrowing silently gone, a resource room it was meant to keep out
  // still in, and nothing failing. Both entry points refuse it structurally instead,
  // whichever argument carries it.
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
    // A rule whose own `who` is `true` returns the selector bare, so an unspellable one
    // would vanish the same way and leave the rule at the wire's default.
    const rejected = rejection(() => andWho({ ...hours, who: true }, unspellable));
    assert.ok(rejected instanceof OpportuneError, String(rejected?.constructor?.name));
    assert.equal(rejected.code, "invalid_type", "andWho with an unspellable selector");
    assert.match(rejected.message, /`selector`/, "andWho names the argument it refused");
  }

  // `exceptWho` wraps its selector before `andWho` reads it. A function inside `{ not: }`
  // is written by the wire as `{}` — an object naming no selector — so the wrapped value
  // is now refused at the preset, naming `selector`, rather than being carried to the
  // engine as an empty object. What it must never do is be silently accepted, which the
  // old spelling was one `JSON.stringify` away from.
  const wrapped = rejection(() => exceptWho({ ...hours, who: true }, () => true));
  assert.ok(wrapped instanceof OpportuneError, String(wrapped));
  assert.equal(wrapped.code, "invalid_type", "exceptWho's wrapped selector writes no selector");
  assert.match(wrapped.message, /`selector`/, "exceptWho names the selector it refused");
});

test("a preset refuses a who or when the wire writes as no selector", () => {
  // `who` and `when` are the callers' own selectors, and a rule the preset build leaves
  // them off is read by the engine as its default — every host, every booking. A value
  // the wire writes as no selector at all therefore has to be refused here, because the
  // same rule used to leave the preset with the default the caller meant to override: a
  // personal link that reached every host, or a cap that applied to every booking, with
  // nothing failing. `JSON.stringify` writes no member for a function or a symbol, and
  // writes `{}` for a `Map`, a `Set`, a `RegExp` or an empty object — and `null` for an
  // invalid `Date`, which the wire reads as the default name — so the spelling decides.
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

  // What the wire does carry is still written exactly as the caller gave it. A selector
  // object and the `null` that is the wire's own default reach the rule unchanged, an
  // absent one stays absent, and `true` stays the unconditional selector.
  const hours = businessHours("mon-fri", "09:00-17:00", { who: { ids: ["ana"] } });
  assert.deepEqual(hours.who, { ids: ["ana"] });
  assert.equal(businessHours("mon-fri", "09:00-17:00", { who: null }).who, null);
  assert.equal(businessHours("mon-fri", "09:00-17:00", { who: true }).who, true);
  assert.equal("who" in businessHours(), false, "an absent who is still absent");

  // The check reads the JSON spelling, not the keys: a class instance whose own fields
  // are the members the wire reads is a selector, a boxed boolean spells the `true` the
  // wire reads as unconditional, and an object with a `toJSON` is whatever that returns.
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

  // A `Date` is not silently emptied: a valid one spells its instant, so the rule carries
  // it and the engine rejects it at the field the caller wrote, with the pointer.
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

  // The rule the caller wrote is what the engine evaluates, so a selector carried here
  // is visible in the answer: the rule constrains `ana` alone, and `tom` — a host in a
  // zone whose working day is over at this instant — stays an eligible candidate. A
  // `who` the wire dropped would leave the host default in place, and the same rule
  // would have excluded him.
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
  // Everyone here finished late on Monday, so a `rest` rule's reach is exactly what
  // decides whether Tuesday's 07:00 start is offered: with the default `who` the rule
  // protects the night after any host's late meeting, and narrowing it to people must
  // leave a room's early morning alone without letting the attendee's late meeting in.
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

  // A room is a host, so the default `who` reaches it and the rest rule holds the slot.
  const roomOnly = [late("room-4", { kind: "resource" })];
  assert.deepEqual(starts(findAvailability(booking(roomOnly, [night()]))), []);
  assert.deepEqual(
    starts(findAvailability(booking(roomOnly, [andWho(night(), people)]))),
    ["2027-06-15T07:00Z"],
    "`andWho(person)` keeps a resource room out of a host rule",
  );

  // A human host and an attendee who finished late: the default `who` never reaches
  // the attendee, so the start is offered either way — which is why replacing `who`
  // is the call that changes the answer.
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

  // An ordinary host already holds Monday's one meeting, so the cap reaches her.
  // `ceo` rides along because `who` names her, not because she is judged here.
  const ana = findAvailability(asks("ana", [meeting("ana"), free("ceo")]));
  assert.deepEqual(starts(ana), [], "the cap still binds a host it does not except");
  assert.ok(
    hasReason(ana, "2027-06-14T14:00Z", ["ana", "cap_reached", "cap_per_day"]),
    JSON.stringify(reasonsAt(ana, "2027-06-14T14:00Z")),
  );

  // The excepted host is the same shape, and the cap does not judge her.
  assert.deepEqual(
    starts(findAvailability(asks("ceo", [meeting("ceo")]))),
    ["2027-06-14T14:00Z"],
    "`exceptWho` narrows `who` instead of replacing it, so the exempt host fits",
  );

  // A free host carrying an attendee whose day is full: keeping the default host
  // clause is what leaves the attendee out of the cap's judgement.
  assert.deepEqual(
    starts(
      findAvailability(
        asks("ana", [free("ana"), meeting("tom", { role: "attendee" }), free("ceo")]),
      ),
    ),
    ["2027-06-14T14:00Z"],
    "the default `Role.Host` clause keeps an attendee out of the cap",
  );

  // Reaching people by replacing `who` instead drags the attendee in, which is the
  // footgun `exceptWho` exists to avoid.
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
  // The same local ID on two participants is what a caller writing per-host policies
  // wants, and `andWho` is what scopes it: alice's `weekly_hours` and bob's are two
  // rules with one ID, and the engine judges each host only by her own.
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

  // Both rules carry `weekly_hours`; the engine accepts them because no participant
  // can be judged by both, and each host is booked only inside her own hours.
  assert.deepEqual(scoped.map((rule) => rule.id), ["weekly_hours", "weekly_hours"]);
  assert.deepEqual(new Engine().validate(request(scoped, "alice")).errors, []);

  const alice = findAvailability(request(scoped, "alice"));
  assert.deepEqual(starts(alice), ["2027-06-14T09:00Z", "2027-06-14T10:00Z"]);
  assert.ok(
    hasReason(alice, "2027-06-14T13:00Z", ["alice", "outside_window", "weekly_hours"]),
    JSON.stringify(reasonsAt(alice, "2027-06-14T13:00Z")),
  );

  // Bob's identical ID is his own rule, not alice's: the rejection cites the
  // unprefixed ID beside the participant it judged, and bob is the one judged here.
  const bob = findAvailability(request(scoped, "bob"));
  assert.deepEqual(starts(bob), ["2027-06-14T13:00Z", "2027-06-14T14:00Z"]);
  assert.ok(
    hasReason(bob, "2027-06-14T09:00Z", ["bob", "outside_window", "weekly_hours"]),
    JSON.stringify(reasonsAt(bob, "2027-06-14T09:00Z")),
  );

  // A participant two rules of the same ID both reach is a duplicate, and so is a rule
  // that fits no explicit set: the engine still refuses the document rather than
  // silently applying one of them.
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
