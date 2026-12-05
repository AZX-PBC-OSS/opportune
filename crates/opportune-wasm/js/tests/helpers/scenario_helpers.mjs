/** Shared helpers for preset and enterprise scenario test suites. */

import assert from "node:assert/strict";

import { offerStart } from "../../dist/index.js";

/** One calendar block: a span, its tags, and an optional caller event key. */
export function block(span, tags = [], key = undefined) {
  const value = { span, tags };
  if (key !== undefined) {
    value.event_key = key;
  }
  return value;
}

/** All failing `[participant, code, rule]` triples the response excluded at `start`. */
export function reasonsAt(response, start) {
  const excluded = response.excluded.find((entry) => entry.start === start);
  assert.ok(excluded !== undefined, `the response excludes no start at ${start}`);
  return excluded.reasons.map((reason) => [reason.participant, reason.code, reason.rule]);
}

/** The value `call` threw, failing when it returned instead. */
export function rejection(call) {
  try {
    call();
  } catch (thrown) {
    return thrown;
  }
  assert.fail("expected the call to reject");
}

/** Whether the reasons at `start` include the `[participant, code, rule]` triple. */
export function hasReason(response, start, expected) {
  const [participant, code, rule] = expected;
  return reasonsAt(response, start).some(
    ([at, found, named]) => at === participant && found === code && named === rule,
  );
}

/** The offer starts, in the order the engine returned them. */
export function starts(response) {
  return response.offers.map(offerStart);
}
