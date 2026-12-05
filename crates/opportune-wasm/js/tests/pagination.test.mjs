/**
 * Reading one search a page at a time, through the published package.
 *
 * The domain semantics are pinned in the Rust suites — `crates/opportune/tests/pagination.rs`
 * for the engine and the round trip in `crates/opportune-json` for the wire — so nothing
 * here re-proves them. What only this file can prove is the surface a Node or Bun server
 * touches: the token an answer hands back is a value the next request can carry, the
 * answers a page at a time add up to the unpaginated one, every page keeps the whole
 * window's histogram, the public projection carries the cursor a visitor needs, and a
 * request carrying a cursor still asks for the ranges the search reads.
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
  Engine,
  OpportuneError,
  findAvailabilityJson,
  offerStart,
  person,
  publicResponse,
  singleGoal,
} from "../dist/index.js";

/**
 * A search with six bookable half-hour starts on one UTC morning.
 *
 * The default grid steps by the shorter of the booking and half an hour, so the window
 * below is exactly six candidates and the default offer limit never cuts it short.
 */
const REQUEST = {
  now: "2027-06-14T08:00Z",
  goal: singleGoal("30m", { all: [person("ana")] }, {
    zone: "UTC",
    searchWindow: ["2027-06-14T09:00Z", "2027-06-14T12:00Z"],
  }),
  participants: [{ id: "ana", zone: "UTC", calendar: [] }],
};

/** The starts the whole search offers, in order. */
const STARTS = [
  "2027-06-14T09:00Z",
  "2027-06-14T09:30Z",
  "2027-06-14T10:00Z",
  "2027-06-14T10:30Z",
  "2027-06-14T11:00Z",
  "2027-06-14T11:30Z",
];

/** The value `call` threw, failing when it returned instead. */
function rejection(call) {
  try {
    call();
  } catch (error) {
    return error;
  }
  return assert.fail("expected the call to reject");
}

test("the offers read a page at a time are the unpaginated list", () => {
  const engine = new Engine();
  const whole = engine.findAvailability(REQUEST);
  assert.deepEqual(whole.offers.map(offerStart), STARTS);
  assert.equal(whole.truncated, false, "the default limit keeps every offer");
  assert.equal(whole.next_cursor, undefined, "a whole answer names no cursor");

  const paged = [];
  let page = engine.findAvailability({ ...REQUEST, limit: 2 });
  for (let pages = 1; ; pages += 1) {
    paged.push(...page.offers.map(offerStart));
    // A page is a page of the same search, not a narrower one: the histogram and the
    // warnings are the whole window's on every page.
    assert.deepEqual(page.dates, whole.dates, "page dates");
    assert.deepEqual(page.warnings, whole.warnings, "page warnings");
    if (page.next_cursor == null) {
      assert.equal(page.truncated, false, "the page that ends the search is not truncated");
      break;
    }
    assert.equal(page.truncated, true, "only a truncated page names the next one");
    page = engine.findAvailability({ ...REQUEST, limit: 2, cursor: page.next_cursor });
    assert.ok(pages < STARTS.length, `the cursor stopped advancing after ${pages} pages`);
  }
  assert.deepEqual(paged, STARTS, "the pages are the unpaginated answer");
});

test("the JSON answer carries the token, and the next request document continues from it", () => {
  const engine = new Engine();
  const typed = engine.findAvailability({ ...REQUEST, limit: 2 });
  const document = JSON.parse(findAvailabilityJson({ ...REQUEST, limit: 2 }));
  assert.deepEqual(
    document,
    JSON.parse(JSON.stringify(typed)),
    "the two answer shapes are one document",
  );
  assert.equal(document.truncated, true);
  assert.equal(document.next_cursor, typed.next_cursor, "the text carries the typed token");

  // The token an answer wrote is a request field: the document below is what a caller
  // sends next, as text.
  const resumed = JSON.parse(
    engine.findAvailabilityJson({ ...REQUEST, limit: 2, cursor: document.next_cursor }),
  );
  assert.deepEqual(
    resumed.offers.map((offer) => offer.events[0].start),
    STARTS.slice(2, 4),
    "the request's cursor continued the search where the first page stopped",
  );
});

test("a visitor walks the pages with the cursor the public projection keeps", () => {
  const engine = new Engine();
  const visited = [];
  let request = { ...REQUEST, limit: 2 };
  for (let pages = 1; ; pages += 1) {
    const page = publicResponse(engine.findAvailability(request));
    visited.push(...page.offers.map((offer) => offer.events[0].start));
    if (page.next_cursor == null) {
      assert.equal(page.truncated, false, "the public page that ends the search is whole");
      break;
    }
    assert.equal(page.truncated, true, "a visitor knows there is another page");
    request = { ...request, cursor: page.next_cursor };
    assert.ok(pages < STARTS.length, `the public cursor stopped advancing after ${pages} pages`);
  }
  assert.deepEqual(visited, STARTS, "the visitor read every offer");
});

test("a request carrying a cursor asks for the ranges the search reads", () => {
  const engine = new Engine();
  const first = engine.findAvailability({ ...REQUEST, limit: 2 });
  assert.ok(first.next_cursor !== undefined, "the fixture's first page is truncated");

  // The cursor is search-only, so the range to fetch is the same on every page: a
  // caller resuming a search fetches the whole window rather than a narrower hull.
  assert.deepEqual(
    engine.requiredRanges({ ...REQUEST, cursor: first.next_cursor }),
    engine.requiredRanges(REQUEST),
    "a resumed search needs the same calendar range as the first page",
  );
});

test("a cursor the engine did not write is refused at `/cursor`", () => {
  const engine = new Engine();
  for (const token of ["", "not-a-cursor", "djE6OQ", "MDAwMA"]) {
    const error = rejection(() => engine.findAvailability({ ...REQUEST, cursor: token }));
    assert.ok(error instanceof OpportuneError, token);
    assert.equal(error.code, "invalid_request", token);
    assert.deepEqual(
      error.errors.map((finding) => [finding.code, finding.path]),
      [["invalid_cursor", "/cursor"]],
      token,
    );
  }

  // `validate` answers the same refusal without throwing, which is the surface a route
  // checking a body before evaluating it reads.
  const diagnostics = engine.validate({ ...REQUEST, cursor: "not-a-cursor" });
  assert.deepEqual(
    diagnostics.errors.map((finding) => [finding.code, finding.path]),
    [["invalid_cursor", "/cursor"]],
  );
  assert.deepEqual(diagnostics.warnings, []);
});
