# Changelog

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
