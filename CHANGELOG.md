# Changelog

## [0.4.1](https://github.com/AZX-PBC-OSS/opportune/compare/v0.4.0...v0.4.1) (2026-12-09)


### Bug Fixes

* allow cargo publish to resolve freshly published sibling crates ([#50](https://github.com/AZX-PBC-OSS/opportune/issues/50)) ([0d13d71](https://github.com/AZX-PBC-OSS/opportune/commit/0d13d71ca6579eb45ebc5b07d04c0cbdf837bbec))

## [0.4.0](https://github.com/AZX-PBC-OSS/opportune/compare/v0.3.1...v0.4.0) (2026-12-09)


### ⚠ BREAKING CHANGES

* check_slot / checkSlot now takes a single SlotCheckRequest (embedding proposal and using SlotCheckGoal with only parts and zone) instead of (request, proposal). Search-only fields (search_window, grid, display_zone, limit, cursor, weights, explain, explain_limit) are rejected on confirmation requests; convert an existing search Request with Request::to_slot_check (Rust), toSlotCheckRequest (JS/TS), or to_slot_check_request (Python).
* OfferEvent, WireOfferEvent, and PublicOfferEvent now require event_date and display_date (YYYY-MM-DD). Stored pre-0.4.0 response payloads without those fields must be regenerated, and Rust callers constructing WireOfferEvent literals must supply both fields.

### Features

* add TZDB-derived event_date and display_date to OfferEvent and PublicOfferEvent ([#46](https://github.com/AZX-PBC-OSS/opportune/issues/46)) ([2f54138](https://github.com/AZX-PBC-OSS/opportune/commit/2f541383d0fef8a2c6297423fb76afefbd33f76f))
* default omitted and null travel durations to 0m ([#43](https://github.com/AZX-PBC-OSS/opportune/issues/43)) ([3a5ada6](https://github.com/AZX-PBC-OSS/opportune/commit/3a5ada65e003c430d6c757483f626efd2f9213be))
* export SCHEMA_VERSION and canonical Rust-backed document parsers ([#45](https://github.com/AZX-PBC-OSS/opportune/issues/45)) ([833e53d](https://github.com/AZX-PBC-OSS/opportune/commit/833e53dd468d455f2aa8585ac55c7634ffe76b37))
* take stateless SlotCheckRequest in one-argument check_slot ([#48](https://github.com/AZX-PBC-OSS/opportune/issues/48)) ([bdf444a](https://github.com/AZX-PBC-OSS/opportune/commit/bdf444a76b2021a6d12e453fd938c1516c01bae9))


### Bug Fixes

* harden JS canonical parsing, add cross-midnight golden, and pin CI tools ([#49](https://github.com/AZX-PBC-OSS/opportune/issues/49)) ([57cd198](https://github.com/AZX-PBC-OSS/opportune/commit/57cd198cfbaf500a8d5148d47f0d4baaf3252ae4))

## [0.3.1](https://github.com/AZX-PBC-OSS/opportune/compare/v0.3.0...v0.3.1) (2026-12-05)


### Bug Fixes

* decompose oversized core/wire/test modules and harden CI, Makefile, and JS test gates ([50ddb00](https://github.com/AZX-PBC-OSS/opportune/commit/50ddb00725222fe5d4130cd8364f61a579e43477))

## [0.3.0](https://github.com/AZX-PBC-OSS/opportune/compare/v0.2.2...v0.3.0) (2026-12-05)


### ⚠ BREAKING CHANGES

* `opportune::model::Request` and `opportune_json::WireRequest` gain a public `cursor` field, and `opportune_json::WireResponse` gains a public `next_cursor` field, so Rust exhaustive struct literals and exhaustive struct patterns over those types no longer compile. Wire JSON, Python, TypeScript/WASM, and Rust callers using `Request::new(...).with_*()` or `Response` values are unaffected.

### Features

* add opaque cursor pagination and disjoint participant-scoped rule IDs ([#27](https://github.com/AZX-PBC-OSS/opportune/issues/27)) ([ffbb447](https://github.com/AZX-PBC-OSS/opportune/commit/ffbb4471bbced171ae5ba8507574c11cb2502c11)), closes [#25](https://github.com/AZX-PBC-OSS/opportune/issues/25) [#26](https://github.com/AZX-PBC-OSS/opportune/issues/26)

## [0.2.2](https://github.com/AZX-PBC-OSS/opportune/compare/v0.2.1...v0.2.2) (2026-11-25)


### Bug Fixes

* **deps:** refresh dependency versions ([494ef89](https://github.com/AZX-PBC-OSS/opportune/commit/494ef89c7ab69f1bb35a53b23cc06e8e371eaddd))

## [0.2.1](https://github.com/AZX-PBC-OSS/opportune/compare/v0.2.0...v0.2.1) (2026-11-25)


### Bug Fixes

* correct cap inputs and scheduling contracts ([0c5e56f](https://github.com/AZX-PBC-OSS/opportune/commit/0c5e56fdefcf773e90a50d694c5137cabffb3919))

## [0.2.0](https://github.com/AZX-PBC-OSS/opportune/compare/v0.1.0...v0.2.0) (2026-11-24)


### ⚠ BREAKING CHANGES

* Remove the old browser/edge-light/worker conditions from public exports and add opportune/web for explicit browser and module Web Worker initialization.

### Features

* support Cloudflare Workers, browsers, and module Web Workers in WASM ([3fcdaee](https://github.com/AZX-PBC-OSS/opportune/commit/3fcdaeed2fda6c69bdcb293f819e16e191a185b8))


### Bug Fixes

* reconcile workspace versions during release ([a7d7555](https://github.com/AZX-PBC-OSS/opportune/commit/a7d75557cb3b959ca64d938a53f7a595a6c0f061))
* use release-please for workspace dependency versions ([c1adaab](https://github.com/AZX-PBC-OSS/opportune/commit/c1adaabda37080477428bd97a3d50dc7be44d652))
