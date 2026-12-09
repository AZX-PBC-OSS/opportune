# WASM and TypeScript

`opportune` is also published as an npm package for Node 24+, Bun 1.4.2+, Cloudflare Workers (`workerd`), browsers, and module Web Workers: the same Rust engine compiled to `wasm32-unknown-unknown` with `wasm-bindgen` and wrapped in a strict TypeScript API. The IANA time zone database is bundled inside the module, so calls need no native toolchain and no `TZif` files on disk.

The binding crosses into Rust via the JSON wire format. Request and response documents match the Rust and Python surfaces byte-for-byte, verified against the committed golden corpus in `crates/opportune-testkit/goldens/`. TypeScript definitions are generated directly from the exported JSON Schema (`make codegen-ts`), keeping types in sync with the wire format. The same Draft 2020-12 bundle ships with the package as `opportune/schema.json`, exported from `package.json`, so a consumer that validates a request before sending it — with Ajv, or a provider's own validation — reads the document the engine validates against. `make check-codegen-ts` fails if the shipped file drifts from `export_schema`.

Integer `u64` wire fields are parsed as `u64` on every target, saturating into `usize::MAX` on `wasm32` rather than failing to parse — so large `limit` or `explain.limit` values behave identically on 32-bit WebAssembly and 64-bit native hosts. `max_search_window_days` is a `u32` in the domain and rejects out-of-range values on all targets. Every integer field — `int32`, `uint32` and `uint64` alike — publishes its exact inclusive `minimum`/`maximum` in the JSON Schema the package reads, so a value outside it is an `OpportuneError` rather than a wrapped or silently clamped number.

## Installation

Install the package from npm:

```sh
npm install opportune
```

Requires Node 24 or newer, or Bun 1.4.2 or newer, as `engines` in the manifest states. Cloudflare Workers (`workerd`), browsers, and module Web Workers are also supported through `package.json#imports["#wasm"]` and `opportune/web`, described below. Node 24 is the oldest release line supporting `using` and `Symbol.dispose`; CI tests the packed package on Node 24, Node 26, Bun 1.4.2, Cloudflare `workerd` (via `@cloudflare/vitest-plugin`), and Chromium/Firefox/WebKit plus a real module Web Worker (via Vitest Browser Mode + Playwright).

### Building from source

To build and pack the package from a repository checkout (the first four commands run from the repo root; the last two write outside it to avoid adding an untracked `node_modules/` or root `package-lock.json`):

```sh
wasm-pack build crates/opportune-wasm --target web --out-dir js/pkg --release --locked
wasm-pack build crates/opportune-wasm --target nodejs --out-dir js/pkg-node --release --locked
npm --prefix crates/opportune-wasm/js ci --ignore-scripts
npm --prefix crates/opportune-wasm/js run build
npm pack crates/opportune-wasm/js --pack-destination /tmp --ignore-scripts
npm install --ignore-scripts --prefix /tmp/opportune-consumer /tmp/opportune-*.tgz
```

One crate is built for two targets — `wasm-pack` emits byte-identical `.wasm` files, and the package publishes **one** `.wasm` binary with both generated glues (`opportune_wasm.cjs` for Node/Bun and `opportune_wasm.js` for the Cloudflare Worker and browser/module Web Worker loaders) so each runtime uses `wasm-bindgen`'s own loader without duplicating the binary. `make wasm` runs the first four steps.

### Server runtimes, Cloudflare Workers, Next.js, and browsers

- **Node 24+ and Bun 1.4.2+ (`node`, `default`):** the `#wasm` loader lazily requires the CommonJS glue on the first engine call, keeping `new Engine()` and `require("opportune")` 100% synchronous with zero top-level `await`.
- **Cloudflare Workers (`workerd`):** a Worker has no filesystem and `workerd` refuses runtime `WebAssembly.compile` / `new WebAssembly.Module(bytes)`. Under the `workerd` condition, `#wasm` statically imports `./pkg/opportune_wasm_bg.wasm` (precompiled at bundle time via a `CompiledWasm` rule in `wrangler.jsonc`) and instantiates it lazily via `initSync({ module })` on the first engine call. Build one module-scoped `Engine` per isolate and reuse it across requests. Verified in real `workerd` via `make test-wasm-workerd`.
- **Browsers and module Web Workers (`browser`, `worker`):** call `await init(wasmUrl)` (or `initSync({ module })`) from `opportune/web` once before calling the engine, passing the `.wasm` asset URL (exported as `opportune/opportune_wasm_bg.wasm`, e.g., `import wasmUrl from "opportune/opportune_wasm_bg.wasm?url"` in Vite). Calling the engine before initialization throws `OpportuneError` (`code: "wasm_unavailable"`). Concurrent `init()` calls share one load, failures reset cleanly for retry, and repeat calls after initialization are no-ops. Verified in Chromium, Firefox, WebKit, and a real module Web Worker via `make test-wasm-web`.
- **Next.js App Router:** keep `opportune` on the Node.js runtime (not legacy Edge) and mark it external in `next.config.mjs`:

```js
// next.config.mjs
export default { serverExternalPackages: ["opportune"] };
```

- **Pure builders with zero WebAssembly (`opportune/presets`):** if a bundle only needs rule presets, goal and confirmation sugar (`singleGoal`, `singleSlotGoal`, `toSlotCheckRequest`), `offer*` accessors, `publicResponse`/`publicSlotCheck`, `httpStatusForError`, `isKnownStatus`, marker constants, `OpportuneError`, or generated TypeScript types, import `opportune/presets`. It loads no WebAssembly and no `node:` modules.
- **Not claimed:** Deno, the deprecated Next.js Edge runtime (`edge-light`), and any browser outside the Playwright matrix above are untested and not claimed.

### Cloudflare Workers: compile the module in the bundle

A Worker has no filesystem, so the `.wasm` must arrive as part of the bundle. Wrangler compiles a static `.wasm` import into a `WebAssembly.Module` when a `CompiledWasm` rule matches it (`fallthrough: true` matters only if you declare a second rule of the same `type`, which it keeps eligible; imports of other types are unaffected by it). The three keys beside `rules` are the minimum a deployment needs:

```jsonc
// wrangler.jsonc
{
  "name": "opportune-worker",
  "main": "src/worker.ts",
  "compatibility_date": "2026-11-24",
  "rules": [
    { "type": "CompiledWasm", "globs": ["**/*.wasm"], "fallthrough": true }
  ]
}
```

Then import `opportune` as usual: the `workerd` condition selects the loader that imports the precompiled module and instantiates it on the first engine call.

If you build with the Cloudflare Vite plugin, omit `rules`: the plugin compiles the package's static `.wasm` import itself, and Wrangler's `rules` key is not applicable in that setup.

<!-- snippet: wasm-ts-cloudflare-worker -->
```ts
// src/worker.ts — one engine per isolate, reused across requests
import { Engine, OpportuneError, httpStatusForError } from "opportune";

const engine = new Engine();

export default {
  async fetch(request: Request): Promise<Response> {
    if (request.method !== "POST") {
      return new Response("POST a request document", { status: 405 });
    }
    let document: Parameters<Engine["findAvailabilityJson"]>[0];
    try {
      document = (await request.json()) as Parameters<Engine["findAvailabilityJson"]>[0];
    } catch {
      return Response.json(
        { code: "invalid_json", message: "the request body is not JSON" },
        { status: 422 },
      );
    }

    try {
      return new Response(engine.findAvailabilityJson(document), {
        headers: { "content-type": "application/json" },
      });
    } catch (thrown) {
      if (thrown instanceof OpportuneError && httpStatusForError(thrown) === 422) {
        return Response.json(
          { code: thrown.code, message: thrown.message },
          { status: 422 },
        );
      }
      // The detail stays in the Worker log; the response names no internals.
      console.error(thrown);
      return Response.json(
        { code: "internal_error", message: "the request could not be served" },
        { status: 500 },
      );
    }
  },
};
```

Never call `engine.free()` on the module-scoped engine you serve requests with: it disposes that engine's WASM handle, and every later call through that instance throws `engine_disposed`. Other `Engine` instances, including the free functions' shared engine, keep their own handles.

### Browsers and module Web Workers: initialize once

A browser or module Web Worker must call `init()` from `opportune/web` before the first engine call, passing the `.wasm` asset URL. Calling `new Engine()` first throws `OpportuneError` with code `wasm_unavailable`.

```js
// main.js or worker.js
import { Engine } from "opportune";
import { init } from "opportune/web";
// Vite: resolve the package's .wasm as an asset URL.
import wasmUrl from "opportune/opportune_wasm_bg.wasm?url";

await init(wasmUrl);

const engine = new Engine();
console.log(engine.tzdbVersion);   // requests reuse this one handle
```

`init()` may run concurrently from more than one module: callers share one load, failures reset so a retry can succeed, and repeat calls after initialization are no-ops.

## Quickstart: one person, one meeting

<!-- snippet: wasm-ts-quickstart -->
```ts
import {
  Engine, businessHours, buffers, minNotice, offerStart, person, singleGoal,
} from "opportune";

const request = {
  now: "2027-06-14T07:00Z",
  goal: singleGoal("30m", { all: [person("rich")] }, {
    zone: "Europe/London",
    searchWindow: ["2027-06-13T23:00Z", "2027-06-18T23:00Z"],
  }),
  participants: [{ id: "rich", zone: "Europe/London", calendar: [] }],
  rules: [businessHours(), buffers(), minNotice()],
};

using engine = new Engine();
// The answer twice: as the generated document types, and as the JSON text the
// module already wrote.
const response = engine.findAvailability(request);      // Response
const text = engine.findAvailabilityJson(request);      // the same answer, as JSON
const [earliest] = response.offers;
if (earliest === undefined) throw new Error("the request offers no start");
const start = offerStart(earliest);
if (start !== "2027-06-14T11:00Z") throw new Error(`unexpected earliest start: ${start}`);
console.log(start);                  // the earliest start, from the typed answer
console.log(text);                   // and the same answer as the engine's own bytes
```

`using` releases the engine's WASM handle when the block exits; without `using`, call `engine.free()` manually. **Keep `using` inside a function or request handler** — at ES module top level, `using` disposes as soon as module evaluation finishes, before any exported route handler runs (subsequent calls throw `engine_disposed`). For a long-lived module-scope instance (for example in a Next.js App Router route), declare `const engine = new Engine()` and reuse it across requests, or use the free functions (`findAvailability`, `checkSlot`, `validate`, `requiredRanges`), which share a single lazy engine automatically.

## Requests, answers, and errors

Every query exists in both typed and raw-JSON forms: `findAvailability` / `findAvailabilityJson`, `checkSlot` / `checkSlotJson`, `validate` / `validateJson`, and `requiredRanges` / `requiredRangesJson` (on `Engine` and as module-level free functions). Routes forwarding JSON responses directly should use the `*Json` variant to avoid parsing and re-serializing the output. `checkSlot` and `checkSlotJson` take one `SlotCheckRequest` (the goal, the proposal and the participants, rules, occurrences, excluded event keys and calendars the check reads) rather than a search request; `toSlotCheckRequest(request, proposal)` projects a search request and its proposal down to one.

`requiredRanges` accepts either a `RangesQuery` or a full `Request`, projecting away the seven fields not needed for fetch-range planning (`occurrences`, `exclude_event_keys`, `calendars`, `weights`, `limit`, `explain`, and `cursor`) while still validating unknown keys.

The returned hulls start a two-phase fetch, not a one-pass query: a cap merges every record sharing an event key across all supplied time ranges. **Initial fetch:** fetch every block whose occupied span — its own span widened by its travel — overlaps `calendar`, and every occurrence and block whose own span overlaps `occurrences`; occurrences are request-global, never filtered by the participants they name. **Event-key closure:** collect the event keys observed on their own-span occurrence-range records, fetch every record carrying one of those keys — all-day and otherwise nonmatching records included — on every participant, and evaluate that closed request against a consistent snapshot. A one-pass fetch is key-complete only when every copy of an event has the identical own span, and a one-pass cap fetch can change offers, exclusions and date counts.

**Confirmation outside the search window:** both hulls cover only instants inside the goal's `search_window`, and a confirmation carries no window of its own. Confirming a start outside it needs a new `RangesQuery` whose window contains the proposed start, followed by the same initial fetch and event-key closure; the search's hulls do not travel with the confirmation.

**Exact closure unavailable:** fetch all occurrences and blocks across the full supported time domain with limits raised to cover it (`max_blocks_per_participant` and `max_occurrences`), or fail closed by returning an error rather than evaluating narrowed data.

Every failure throws `OpportuneError` carrying `code`, `message`, RFC 6901 `path`, and per-field `errors`:

<!-- snippet: wasm-ts-errors -->
```ts
import { Engine, OpportuneError, person, singleGoal } from "opportune";

using engine = new Engine();
try {
  // A zone the engine cannot resolve: a structured rejection, never a TypeError.
  engine.findAvailability({
    now: "2027-06-14T07:00Z",
    goal: singleGoal("30m", { all: [person("rich")] }, {
      zone: "Mars/Olympus",
      searchWindow: ["2027-06-14T00:00Z", "2027-06-15T00:00Z"],
    }),
    participants: [{ id: "rich", zone: "Europe/London", calendar: [] }],
    rules: [],
  });
  throw new Error("the invalid zone was accepted");
} catch (thrown) {
  if (!(thrown instanceof OpportuneError)) throw thrown;
  if (thrown.code !== "invalid_request") throw thrown;
  if (!thrown.errors.some((finding) => finding.code === "zone_unknown")) {
    throw new Error("the rejection does not name the unknown zone");
  }
  console.error(thrown.code, thrown.path, thrown.errors);
}
```

Unpaired UTF-16 surrogates, circular objects, unknown zones, and invalid rules all throw `OpportuneError`, so handlers never encounter bare `TypeError`s.

### Paging a long list

A truncated answer carries `next_cursor` and sets `truncated`; the next request
carries the token back as `cursor`. Both spellings — the typed answer and the
`*Json` document — write the same token, and a whole answer omits `next_cursor`.
`limit: 0` returns no offers but still reports the whole window's `dates`, and its
cursor resumes at the first bookable start.

A cursor continues the search rather than narrowing it, so every page reports the
whole window's `dates`, `warnings` and `excluded`, and the pages concatenate to
the unpaginated answer. A booking made or cancelled between pages changes which
offers come back without repeating the last offer or shifting later offsets.
`publicResponse` keeps `next_cursor` so a visitor can fetch the next page, and
`requiredRanges` accepts a request carrying a cursor and plans the same window,
because a cursor is search-only. A token that is not a canonical cursor throws
`OpportuneError` with code `invalid_request` carrying `invalid_cursor` at
`/cursor`; `validate` reports the same finding without throwing.

<!-- snippet: wasm-ts-pagination -->
```ts
import {
  Engine, findAvailabilityJson, offerStart, person, publicResponse, singleGoal,
} from "opportune";
import type { Request } from "opportune";

const request: Request = {
  now: "2027-06-14T08:00Z",
  goal: singleGoal("30m", { all: [person("ana")] }, {
    zone: "UTC",
    searchWindow: ["2027-06-14T09:00Z", "2027-06-14T12:00Z"],
  }),
  participants: [{ id: "ana", zone: "UTC", calendar: [] }],
};

using engine = new Engine();
const whole = engine.findAvailability(request);
const collected: string[] = [];
let page = engine.findAvailability({ ...request, limit: 2 });
for (;;) {
  collected.push(...page.offers.map(offerStart));
  if (JSON.stringify(page.dates) !== JSON.stringify(whole.dates)) {
    throw new Error("a page narrowed the window's date counts");
  }
  if (page.next_cursor === undefined) {
    if (page.truncated) throw new Error("a truncated page named no next cursor");
    break;
  }
  if (!page.truncated) throw new Error("a whole page named a next cursor");
  page = engine.findAvailability({ ...request, limit: 2, cursor: page.next_cursor });
}
if (collected.join() !== whole.offers.map(offerStart).join()) {
  throw new Error("the pages are not the unpaginated answer");
}

// A visitor route serves the projection, which keeps the cursor a visitor needs.
const visitor = publicResponse(engine.findAvailability({ ...request, limit: 2 }));
const nextPage = visitor.next_cursor;
if (nextPage == null) throw new Error("the visitor cannot page on");

// The same token resumes the raw JSON route, and the range planner ignores it.
const document = JSON.parse(
  findAvailabilityJson({ ...request, limit: 2, cursor: nextPage }),
) as { offers: unknown[] };
if (document.offers.length !== 2) throw new Error("the raw route did not resume");
if (
  JSON.stringify(engine.requiredRanges({ ...request, cursor: nextPage })) !==
  JSON.stringify(engine.requiredRanges(request))
) {
  throw new Error("a resumed search planned a different fetch range");
}
console.log(collected, nextPage);
```

### HTTP status, open unions, and known statuses

`httpStatusForError(error)` is the one mapping a server needs: it returns `422`
for a caller-fixable document the engine or wire parser refused
(`invalid_request`, `invalid_json`, wire codes), and `500` for a server,
deployment, integration or package-argument failure (`invalid_limits`,
`payload_invalid`, `invalid_argument`, `argument_not_utf8`,
`unsupported_schema_version`, `serialization_failed`, and the `tzdb_*` / WASM
codes). Express, Hono and Next.js all answer the same pair:

<!-- snippet: wasm-ts-http-errors -->
```ts
import { OpportuneError, httpStatusForError } from "opportune";

function refusal(thrown: unknown): {
  status: 422 | 500;
  body: { code: string; message: string };
} {
  if (thrown instanceof OpportuneError) {
    const status = httpStatusForError(thrown);
    return {
      status,
      body: status === 422
        ? { code: thrown.code, message: thrown.message }
        : { code: "internal_error", message: "the request could not be served" },
    };
  }
  return { status: 500, body: { code: "internal_error", message: "the request could not be served" } };
}

const rejected = refusal(new OpportuneError("invalid_json", "the request is not JSON"));
if (rejected.status !== 422 || rejected.body.code !== "invalid_json") {
  throw new Error("a malformed document was not answered 422");
}
console.log(rejected);

// Express:  app.use((error, _req, res, _next) => { const r = refusal(error); res.status(r.status).json(r.body); })
// Hono:     app.onError((error, c) => { const r = refusal(error); return c.json(r.body, r.status); })
// Next.js:  return NextResponse.json(r.body, { status: r.status })
```

`new Engine(limits)` throws `OpportuneError` with code `invalid_limits` when the
limits document is not one the engine reads; it is classified `500` and chains the
underlying rejection as `.cause`. `undefined` and `null` both mean "use the
defaults", so `new Engine(null)` is valid.

Three unions are deliberately open so a newer engine's value still assigns:

- `BlockStatus` is the three statuses the engine interprets (`free`, `tentative`,
  `busy`) plus any provider string. The wire reads an unknown status as `busy`, so
  use `isKnownStatus(value: unknown)` to narrow to the three before acting on
  `free`.
- `OfferFlag` is `"calendar_unknown"` plus a future flag.
- `OpportuneErrorCode` lists today's codes plus any later one; match on `code`,
  never on `message`.

On generated request and limits documents, `null` for an optional field means
"absent": the wire applies the documented default, and omission or `undefined`
behaves the same. That includes an optional field a builder copies into the
document, such as `displayZone` or `travel`. An options object itself must still
be an object — `null` as the third argument to a builder is `invalid_type`, not
"no options".

### Scaling a synchronous engine

The JavaScript engine call is synchronous. That is fine for ordinary traffic, but
a large search blocks the event loop, and unlike Python there is no `*_async`
binding. Run those calls in a `worker_threads` worker (or one process per core)
and keep the main loop serving; share one engine per worker rather than building
one per request.

Request documents share the exact wire format used by Rust and Python:

- `exclude_event_keys` excludes events being rescheduled from blocking, rest triggers, and cap counts.
- `occurrences` passes a shared event once (its `event_key`, `span`, `participants` and `tags`) so a pooled cap counts it once across calendars. See [counting a shared event once](recipes.md#counting-a-shared-event-once).
- `weights` steers host assignment among eligible candidates: higher `i32` wins, omitted is `0`, ties break by participant ID.
- `{ kind: "person" }` (`KindSelector`) scopes human-only rules away from `kind: "resource"` conference rooms; `validate` warns with `status_policy_ignores_resource` at `/rules/{index}` if an unscoped `ignore` policy applies to a resource.
- `all_day` blocks block the day they cover without counting toward a cap's meeting budget.

Product-model limits apply here too: v1 goals have exactly one part, `statusPolicy`
entries are first-match across policies in request order (most specific first),
`{ kind: "person" }` also matches attendees (combine it with `{ role: "host" }` to
scope host-only rules), `calendar_unknown` is host-only, and multi-seat group
classes belong in the application or as `Resource` seats rather than a `cap`. See
[product-model constraints](api.md#product-model-constraints-in-v1).

### Limits, document parsing, upgrades, and constants

Customize request-size limits starting from the engine's defaults via `limitsWith` or `defaultLimits()`:

<!-- snippet: wasm-ts-limits -->
```ts
import { Engine, limitsWith } from "opportune";

const limits = limitsWith({ max_search_window_days: 120 });
const engine = new Engine(limits);
console.log(engine.tzdbVersion);   // the version a response's `meta.tzdb` reports
```

`defaultLimits()` covers all ten caps: participants, blocks per participant, zone periods per participant (`max_zone_periods_per_participant`), rules, occurrences, requirement slots/terms, search window days, candidate starts, `explain.limit`, and maximum duration. `new Engine(limits)` throws `OpportuneError` with code `invalid_limits` (classified `500`) when the document is not one the engine reads; a field set to `undefined` or `null` reads as the default, including every field of `limitsWith({...})`.

- `parseRule`, `parseCalendar`, and `parseGoal` validate plain objects already known to be at this build's `SCHEMA_VERSION` (such as a current API request body or newly authored configuration) and return the canonical form with the wire layer's own error codes and pointers: domain and semantic validation failures carry exact RFC 6901 field pointers (such as `/params/min`), while serde shape errors inside internally tagged or untagged unions (`Rule`, `Term`, `LeadTimeMax`) point to the enclosing object (`path` is `undefined` at the document root). Strings and non-plain objects are refused with `invalid_type` rather than sniffed. `safeParseRule`, `safeParseCalendar`, and `safeParseGoal` return `{ ok: true, value }` or `{ ok: false, error }` for a document rejected with a `422` error, and still throw when the engine or the module itself failed.
- `upgradeRule`, `upgradeCalendar`, and `upgradeGoal` migrate persisted input documents (rules, calendars, and goals) stored with a recorded schema version. Persisted input documents (whether stored as JSON text or re-serialized from a parsed JSON column) must go through `upgradeRule`, `upgradeCalendar`, or `upgradeGoal` with their stored version so future schema bumps migrate or reject them safely.
- `VERSION`, `SCHEMA_VERSION`, `MARKER_TAGS`, and `MARKER_EVENT_KEY` expose the engine version, the request/answer schema version, and the extended-property marker names without instantiating WebAssembly. Before `1.0`, minor releases (such as `0.4.0`, which added required `event_date` and `display_date` on `OfferEvent`) may add required response fields under `SCHEMA_VERSION = 1`, so stored pre-`0.4.0` responses must be discarded or keyed by `meta.engine`.

## Graph and Google adapters

`opportune/adapters/graph` and `opportune/adapters/google` convert recorded provider payloads into domain blocks and rules with no network or clock access. Per-calendar provider errors — or unreadable single-calendar responses — return an `unavailable` outcome carrying an error code instead of an empty block list (which would falsely read as free time). Unreadable batch payloads (`getSchedule`, `freeBusy`) throw `OpportuneError` with code `payload_invalid`.

For Graph, follow `@odata.nextLink` and pass the concatenated `value` array: a single page is `payload_invalid` because the rest would read as free. Recurring occurrences derive distinct event keys from `originalStart` (`<key>@<utc>`), so a series is not counted once. A `getSchedule` entry with no `scheduleItems` is free only when its `availabilityView` is all free; busy slots without items make that calendar `payload_invalid`. For Google, follow `nextPageToken` before calling `eventsListToBlocks` for the same reason.

Cap closure pages need the same completeness as the initial fetch: follow every page and query by the event keys the initial fetch observed, because a same-key copy outside the returned hulls can change a cap's answer. When the provider has no exact key lookup, fetch the full supported time domain with limits raised to cover it (`max_blocks_per_participant` and `max_occurrences`), or fail closed by returning an error rather than evaluating narrowed data.

<!-- snippet: wasm-ts-adapters -->
```ts
import { businessHours } from "opportune";
import * as graph from "opportune/adapters/graph";

const outcome = graph.calendarViewToBlocks(calendarViewPayload, "Europe/London");
const calendar = outcome.status === "available"
  ? outcome.blocks.map((entry) => entry.block)
  : null;                       // unknown availability, not "free"

const hours = graph.workingHoursToRule(workingHoursPayload, { who: { ids: ["rich"] } });
const request = {
  /* … */
  participants: [
    { id: "rich", zone: "Europe/London", ...(calendar === null ? {} : { calendar }) },
  ],
  rules: hours.status === "available" ? [hours.rule] : [businessHours()],
};
if (request.participants.length !== 1 || request.rules.length !== 1) {
  throw new Error("the adapter request is incomplete");
}
console.log(request.participants.length, request.rules.length);
```

Both submodules accept payloads as JSON strings or parsed objects and re-export `MARKER_TAGS` and `MARKER_EVENT_KEY` (plus the four `EXTENDED_PROPERTY_*` constants on `opportune/adapters/graph`).

```text
calendarViewToBlocks(payload, participantZone, { categoryMap?, engine? })
eventsListToBlocks(payload, participantZone, { engine? })
getScheduleToBlocks(payload, { engine? })
freeBusyToBlocks(payload, { engine? })
workingHoursToRule(payload, { ruleId?, who?, when?, engine? })
```

Pass a custom `Engine` via `{ engine }` when you need zone resolution against a specific engine instance (passing an `Engine` as `categoryMap` throws `OpportuneError` with `invalid_type`).

## Presets and sugar

All builders are exported from both `opportune` and the pure-TypeScript `opportune/presets` subpath (alongside `OpportuneError`, `httpStatusForError`, `isKnownStatus`, the open unions `BlockStatus`/`OfferFlag`/`OpportuneErrorCode`, `publicResponse`/`publicSlotCheck`, constants, and generated types):

- **Goal & offer sugar:** `singleGoal` (`SingleGoalOptions`; supports `displayZone`, `grid`, `candidates`, `partId`, `tags`, and `travel`; `tags` and `candidates` each accept one `string` or a `readonly string[]`), `singleSlotGoal` (`SingleSlotGoalOptions`: `zone`, and optional `partId`, `tags`, and `travel`; a one-part confirmation goal with no search field), `toSlotCheckRequest(request, proposal)` (the search-to-confirmation projection `checkSlot` takes), `person`, `atLeast`, and the `offerStart`, `offerEnd`, `offerEventDate`, `offerDisplayDate`, `offerAssignedHosts`, `offerCalendarUnknown`, `offerReserve`, and `offerToProposal` accessors. The date accessors answer the first event's civil date in the event and display zones, which is what a booking page groups by without the host's own zone database.
- **Rule presets:** `businessHours`, `datedHours`, `weeklyHours` (one rule for multi-range weeks and holiday overrides), `buffers` (supports `minGap`), `minNotice`, `horizon` (accepts a duration string, date string, calendar-day count, or typed `LeadTimeMax` such as `{ calendar: "org", working_days: 4 }`), `rest`, `capPerDay`, `capPerWeek`, `capPerMonth` (pooled caps require an explicit `zone`, e.g., `capPerWeek(selector, 8, { per: "pooled", zone: "event" })`), `statusPolicy` (try the most specific policy first), and `availableOnly`.
- **`statusPolicy(entries, options)`:** Builds a `status_policy` rule from generated `StatusPolicyEntry` objects or wire mappings. Entries are tried first-match across applicable policies in request order, so pass `[hostPolicy, teamPolicy, orgPolicy]` in a tiered product; an unscoped `ignore` entry reaches resource rooms unless `who` is scoped to people.
- **Scoping & layered overrides:** Every preset except `availableOnly` accepts `who` and `when` selectors. Use `unless(rule, selector)` to exclude a narrower tag from a broader rule (wrapping any existing `when` in `{ all: [existing, { not: selector }] }`) so wider exceptions do not intersect to empty — see [layered policies](api.md#layered-policies-global-event-group-and-event-type-overrides).
- **People rather than bookings:** `andWho(rule, selector)` is the participant-side twin of `unless` and intersects into `who` instead of replacing it, so `andWho(businessHours("mon-fri", "09:00-17:00"), { kind: "person" })` keeps the default `role: "host"` clause and reaches human hosts alone — not attendees, not resource rooms. `exceptWho(rule, selector)` narrows by `not(selector)`, so `exceptWho(capPerDay({ tag: "interview" }, 2), { ids: ["ceo"] })` exempts the CEO while every other host stays subject. Passing `who: { kind: "person" }` to a builder instead replaces the default outright and also matches attendees. An explicit `{ ids: [...] }` bound is also what lets two rules share one ID: `andWho(businessHours("mon", "09:00-11:00"), { ids: ["alice"] })` and its Bob twin may both be called `hours`, each is evaluated only for its own host, and a reason cites the unprefixed `hours` beside the participant. A `who` naming no explicit IDs is pool-wide and cannot share its ID; `validate` reports `rule_id_duplicate` at `/rules/{index}/id`.
- **Public route projections:** `publicResponse(response)` and `publicSlotCheck(check)` strip operator-only fields (`warnings`, `excluded`, `excluded_truncated`, `eligible`, `assignment`, `reserve`, and `SlotCheck.reasons`) before serving answers to unauthenticated visitors, and keep `next_cursor` so a visitor can fetch the next page. Each event keeps its `part`, `start`, `end`, `event_date` and `display_date`. A `next_cursor` that is present but not a string is `invalid_type` rather than served as a cursor.
- **Stated external availability:** `availableOnly` returns an `[attendee, rule]` tuple with rule ID `available_only:{id}` (bounded to the same 3,660-day ceiling as Rust and Python):

<!-- snippet: wasm-ts-available-only -->
```ts
import { availableOnly } from "opportune";

const [attendee, rule] = availableOnly("ana", [
  ["2027-06-14T09:00Z", "2027-06-14T11:30Z"],
]);
const request = {
  /* … */
  participants: [attendee],
  rules: [rule],
};
if (request.participants.length !== 1 || request.rules.length !== 1) {
  throw new Error("the availability-only request is incomplete");
}
console.log(request.participants.length, request.rules.length);
```

See [Presets in the API reference](api.md#presets) for complete semantics.

## Bundle size

Most of the WASM binary size comes from the bundled IANA time zone database and calendar adapters. Release builds are optimized with `-Oz` (`wasm-opt`), tracked against a committed gzipped size budget in `crates/opportune-wasm/js/wasm-size-budget.json`:

| Metric | Gzipped (level 9) |
| --- | --- |
| Recorded baseline (`default`, `windows-zones` on) | 606,712 B |
| Enforced CI ceiling (`budgetBytes`) | 640,000 B |

Run `make wasm-size` to print live raw and gzipped sizes beside both figures and fail if the module exceeds the ceiling.

Compiling without `windows-zones` drops the `Unicode-DFS-2016` CLDR dependency
(verified by `deny.minimal.toml`) and produces a smaller module. To weigh that trade
yourself, build both targets without the feature and run the size gate over the result:

```sh
wasm-pack build crates/opportune-wasm --target web --out-dir js/pkg --release \
  --no-default-features
wasm-pack build crates/opportune-wasm --target nodejs --out-dir js/pkg-node --release \
  --no-default-features
npm --prefix crates/opportune-wasm/js run build
node crates/opportune-wasm/js/scripts/check-wasm-size.mjs
```

Without `windows-zones`, calendars naming a Windows time zone return an `unavailable` outcome with `zone_unknown` instead of guessing an offset.

## Running the test suite

```sh
make wasm              # build the release WASM module and dist/
make wasm-size         # check the gzipped bundle-size budget
make test-wasm         # check the budget, run the Node test suite, and run TypeScript doc snippets
make test-wasm-workerd # run the Workers harness suite inside real Cloudflare workerd
make test-wasm-web     # run the Web harness suite in Chromium, Firefox, WebKit, and a module Web Worker
```

The two runtime targets install the packed tarball into their own private harness under
`crates/opportune-wasm/integration/` and run that harness's Vitest suite — golden parity,
adapters, presets, disposal and structured errors inside the real runtime — rather than
re-running the Node suite above. The web harness also covers the loader's initialization
states: pre-init rejection, retry after a failed load, one shared concurrent load, and
repeat calls as no-ops.

`make test-wasm` also type-checks every classified `ts` snippet across the documentation and executes the `run`-mode ones (`make test-docs-snippets-ts` runs that lane alone). Its `node --test` suite runs `publint` and `@arethetypeswrong/cli` (`attw`) against the packed tarball, so a manifest or declaration regression fails the lane a consumer would.

Run the identical suite under Bun without rewriting any tests:

```sh
bun test crates/opportune-wasm/js/tests/
```

Tooling is installed via `npm ci --ignore-scripts` from the committed `package-lock.json` (do not run `bun install` inside `crates/opportune-wasm/js`). CI runs the full suite on Node 26 and Bun 1.4.2; on Node 24 it runs the packed-package suite and the TypeScript snippet lane, which cover packed-tarball install, subpath resolution, CommonJS entrypoints, and TypeScript declaration checks.
