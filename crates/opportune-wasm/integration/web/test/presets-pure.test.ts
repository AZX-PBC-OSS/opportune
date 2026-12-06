import { describe, expect, it } from "vitest";

import {
  EXTENDED_PROPERTY_EXPAND,
  MARKER_EVENT_KEY,
  MARKER_TAGS,
  OpportuneError,
  VERSION,
  businessHours,
  capPerDay,
  httpStatusForError,
  isKnownStatus,
  offerStart,
  person,
  singleGoal,
  weeklyHours,
} from "opportune/presets";

/**
 * Real browser verification of `opportune/presets` in a fresh realm that never imports
 * `opportune`, `opportune/web`, or WebAssembly.
 *
 * Vite bundles this module for Chromium, Firefox, and WebKit without Node built-ins, so
 * any accidental `node:` import, unresolved bare specifier, or eager WASM dependency in
 * the `opportune/presets` graph fails bundling or execution here directly.
 */
describe("opportune/presets in a pure browser realm", () => {
  it("builds rules, goals, offers, constants, and errors without initializing WASM", () => {
    expect(VERSION).toMatch(/^\d+\.\d+\.\d+/);
    expect(MARKER_TAGS).toBe("opportune.tags");
    expect(MARKER_EVENT_KEY).toBe("opportune.event_key");
    expect(EXTENDED_PROPERTY_EXPAND).toMatch(/^singleValueExtendedProperties\(\$filter=/);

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
    expect(capPerDay({ tag: "interview" }, 2).kind).toBe("cap");

    expect(
      offerStart({
        events: [
          {
            part: "main",
            start: "2027-06-14T09:00Z",
            end: "2027-06-14T10:00Z",
            assignment: [["rich"]],
            eligible: [["rich"]],
            reserve: [],
          },
        ],
        flags: [],
      }),
    ).toBe("2027-06-14T09:00Z");

    expect(isKnownStatus("free")).toBe(true);
    expect(isKnownStatus("tentative")).toBe(true);
    expect(isKnownStatus("busy")).toBe(true);
    expect(isKnownStatus("out_of_office")).toBe(false);

    expect(httpStatusForError(new OpportuneError("invalid_request", "bad"))).toBe(422);
    expect(httpStatusForError(new OpportuneError("wasm_unavailable", "missing"))).toBe(500);

    expect(() => businessHours("mon-fri", null as unknown as string)).toThrowError(OpportuneError);
  });
});
