import { describe, expect, it } from "vitest";

import {
  EXTENDED_PROPERTY_EXPAND,
  MARKER_EVENT_KEY,
  MARKER_TAGS,
  OpportuneError,
  SCHEMA_VERSION,
  VERSION,
  businessHours,
  capPerDay,
  httpStatusForError,
  isKnownStatus,
  offerStart,
  person,
  singleGoal,
  singleSlotGoal,
  toSlotCheckRequest,
  weeklyHours,
} from "opportune/presets";

/**
 * Real browser verification of `opportune/presets` in a fresh realm that never imports
 * `opportune`, `opportune/web`, or WebAssembly.
 *
 * Bundle purity is enforced at the artifact level by the `opportune-presets-bundle-check`
 * esbuild plugin in `vitest.config.ts`, which bundles `opportune/presets` for `platform: "browser"`
 * and asserts zero Node built-ins, zero external bare specifiers, and zero WASM or loader
 * modules in the bundled graph. The Vitest Browser Mode cases below execute that subpath in
 * real Chromium, Firefox, and WebKit without initializing WebAssembly.
 */
describe("opportune/presets in a pure browser realm", () => {
  it("builds rules, goals, and offer helpers without initializing WASM", () => {
    const goal = singleGoal(
      "30m",
      { all: [person("rich")] },
      { zone: "Europe/London", searchWindow: ["2027-06-13T23:00Z", "2027-06-18T23:00Z"] },
    );
    expect(goal.parts).toEqual([{ duration: "30m", requirement: { all: [{ person: "rich" }] } }]);

    expect(businessHours("mon-fri", "09:00-17:00").params.weekly).toEqual({
      "mon-fri": ["09:00-17:00"],
    });
    expect(weeklyHours({ mon: "09:00-17:00" }, { dates: { "2027-12-25": [] } })).toEqual({
      id: "weekly_hours",
      kind: "window",
      params: { zone: "participant", weekly: { mon: ["09:00-17:00"] }, dates: { "2027-12-25": [] } },
    });
    expect(capPerDay({ tag: "interview" }, 2)).toEqual({
      id: "cap_per_day",
      kind: "cap",
      params: {
        count: { tag: "interview" },
        limit: 2,
        measure: "count",
        per: "each",
        period: "day",
        zone: "participant",
        week_starts: "mon",
      },
    });

    expect(
      offerStart({
        events: [
          {
            part: "main",
            start: "2027-06-14T09:00Z",
            end: "2027-06-14T10:00Z",
            event_date: "2027-06-14",
            display_date: "2027-06-14",
            assignment: [["rich"]],
            eligible: [["rich"]],
            reserve: [],
          },
        ],
        flags: [],
      }),
    ).toBe("2027-06-14T09:00Z");
  });

  it("exposes constants and status guards without initializing WASM", () => {
    expect(VERSION).toMatch(/^\d+\.\d+\.\d+/);
    expect(SCHEMA_VERSION).toBe(1);
    expect(MARKER_TAGS).toBe("opportune.tags");
    expect(MARKER_EVENT_KEY).toBe("opportune.event_key");
    expect(EXTENDED_PROPERTY_EXPAND).toMatch(/^singleValueExtendedProperties\(\$filter=/);

    expect(isKnownStatus("free")).toBe(true);
    expect(isKnownStatus("tentative")).toBe(true);
    expect(isKnownStatus("busy")).toBe(true);
    expect(isKnownStatus("out_of_office")).toBe(false);
  });

  it("builds a stateless confirmation and projects a search request without WASM", () => {
    const goal = singleSlotGoal(
      "30m",
      { all: [person("rich")] },
      { zone: "Europe/London", partId: "visit", tags: "job/plumbing", travel: { before: "10m" } },
    );
    expect(goal).toEqual({
      parts: [
        {
          duration: "30m",
          requirement: { all: [{ person: "rich" }] },
          id: "visit",
          tags: ["job/plumbing"],
          travel: { before: "10m" },
        },
      ],
      zone: "Europe/London",
    });

    const search = {
      now: "2027-06-14T07:00Z",
      goal: singleGoal("30m", { all: [person("rich")] }, {
        zone: "Europe/London",
        searchWindow: ["2027-06-13T23:00Z", "2027-06-18T23:00Z"],
        partId: "visit",
      }),
      participants: [{ id: "rich", zone: "Europe/London", calendar: [] }],
      weights: { rich: 2 },
      limit: 3,
      explain: { limit: 10 },
      cursor: "opaque",
    };
    const proposal = {
      events: [{ part: "visit", start: "2027-06-14T09:00Z", assignment: [["rich"]] }],
    };

    expect(toSlotCheckRequest(search, proposal)).toEqual({
      now: "2027-06-14T07:00Z",
      goal: {
        parts: [{ duration: "30m", requirement: { all: [{ person: "rich" }] }, id: "visit" }],
        zone: "Europe/London",
      },
      participants: [{ id: "rich", zone: "Europe/London", calendar: [] }],
      proposal,
    });
    expect(() => toSlotCheckRequest(null as unknown as typeof search, proposal)).toThrowError(
      OpportuneError,
    );
  });

  it("classifies and throws OpportuneError without initializing WASM", () => {
    expect(httpStatusForError(new OpportuneError("invalid_request", "bad"))).toBe(422);
    expect(httpStatusForError(new OpportuneError("wasm_unavailable", "missing"))).toBe(500);

    expect(() => businessHours("mon-fri", null as unknown as string)).toThrowError(OpportuneError);
  });
});
