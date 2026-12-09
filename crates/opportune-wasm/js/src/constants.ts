/**
 * The values the package states without loading the compiled module.
 *
 * A caller reads these to stamp and to `$expand` its own tags and event keys and to
 * name the schema version it stores documents with, so the engine's version, the
 * schema version and the marker names are facts about the package rather than answers
 * it computes: importing `opportune` for one of them, or
 * `opportune/adapters/graph` for the `$expand` value, must not instantiate the 1.5 MB
 * WebAssembly module. This module imports nothing at all, so it reaches no loader,
 * and the package entry and both adapters read their copy from here.
 *
 * Each constant mirrors a value the package or the compiled module states, and the
 * test suite verifies they stay in sync across releases.
 */

/**
 * The request/answer schema version this package reads and writes.
 *
 * It is the version `upgradeRule`, `upgradeCalendar` and `upgradeGoal` accept, and
 * the one a response's `meta.schema` carries, so a persistence layer stores the
 * number beside a document without hardcoding it. The parser functions read it from
 * here, and the test suite pins it against the compiled module's own
 * `schema_version`.
 *
 * Before `1.0`, minor releases (such as `0.4.0` adding required `event_date` and
 * `display_date` on `OfferEvent`) may add required response fields under
 * `SCHEMA_VERSION = 1`, so stored pre-`0.4.0` responses must be discarded or keyed
 * by `meta.engine` (while `upgradeRule`, `upgradeCalendar` and `upgradeGoal`
 * migrate stored input documents).
 */
export const SCHEMA_VERSION: number = 1;

/**
 * The version of the `opportune` engine this package was built from, matching
 * `package.json` and the Rust crate version.
 */
export const VERSION: string = "0.3.1"; // x-release-please-version

/** The extended property a caller's own space-separated tags are read from. */
export const MARKER_TAGS: string = "opportune.tags";

/** The extended property carrying a caller's own event key. */
export const MARKER_EVENT_KEY: string = "opportune.event_key";

/** The GUID of opportune's permanent Graph extended-property set. */
export const EXTENDED_PROPERTY_NAMESPACE_GUID: string =
  "a5d0c4e2-7b1f-4c9a-9e3d-2f8b6c1a4e70";

/** The Graph extended-property ID that carries {@link MARKER_TAGS}. */
export const EXTENDED_PROPERTY_TAGS_ID: string =
  `String {${EXTENDED_PROPERTY_NAMESPACE_GUID}} Name ${MARKER_TAGS}`;

/** The Graph extended-property ID that carries {@link MARKER_EVENT_KEY}. */
export const EXTENDED_PROPERTY_EVENT_KEY_ID: string =
  `String {${EXTENDED_PROPERTY_NAMESPACE_GUID}} Name ${MARKER_EVENT_KEY}`;

/** The Graph `$expand` value that fetches both markers with an event. */
export const EXTENDED_PROPERTY_EXPAND: string =
  `singleValueExtendedProperties($filter=id eq '${EXTENDED_PROPERTY_TAGS_ID}' ` +
  `or id eq '${EXTENDED_PROPERTY_EVENT_KEY_ID}')`;
