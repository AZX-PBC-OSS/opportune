/**
 * Runtime loader and module-graph verification for the built `dist/` package.
 *
 * Verifies observable runtime module behavior directly against the built artefacts:
 * - each generated wasm-bindgen glue loads in its target module system (ESM vs CJS);
 * - every Node and web entry point loads synchronously through CommonJS `require()`
 *   with no top-level `await` or stray static `.wasm` import;
 * - `#wasm` and `#wasm-glue` resolve to the expected built loader under each
 *   runtime's export conditions (default/Node, browser, worker, and workerd).
 *
 * Build the package first:
 *
 * ```sh
 * make wasm && npm --prefix crates/opportune-wasm/js test
 * ```
 */

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

/** The package root this suite belongs to, and its built `dist/` tree. */
const PACKAGE = join(import.meta.dirname, "..");
const DIST = join(PACKAGE, "dist");
const MANIFEST = JSON.parse(readFileSync(join(PACKAGE, "package.json"), "utf8"));

/** Collects every `.js` target string from a package.json exports/imports map entry. */
function collectJsTargets(node, excludedConditions = new Set()) {
  const targets = [];
  if (typeof node === "string") {
    if (node.endsWith(".js")) {
      targets.push(node);
    }
    return targets;
  }
  if (Array.isArray(node)) {
    for (const item of node) {
      targets.push(...collectJsTargets(item, excludedConditions));
    }
    return targets;
  }
  if (node !== null && typeof node === "object") {
    for (const [key, value] of Object.entries(node)) {
      if (excludedConditions.has(key)) {
        continue;
      }
      targets.push(...collectJsTargets(value, excludedConditions));
    }
  }
  return targets;
}

/** Run Node's own module loader even when the suite is invoked through Bun. */
const NODE = process.versions.bun ? "node" : process.execPath;

const require = createRequire(import.meta.url);

test("each generated glue is the module system its target requires", async () => {
  const webGlue = await import(pathToFileURL(join(DIST, "pkg", "opportune_wasm.js")).href);
  assert.equal(typeof webGlue.WasmEngine, "function", "the web glue exports the engine class");
  assert.equal(
    typeof webGlue.initSync,
    "function",
    "the web glue exports the synchronous initialiser",
  );
  assert.equal(
    typeof webGlue.default,
    "function",
    "the web glue exports the asynchronous initialiser",
  );

  const nodeGlue = require(join(DIST, "pkg", "opportune_wasm.cjs"));
  assert.equal(typeof nodeGlue.WasmEngine, "function", "the node glue exports the engine class");
});

test("every shipped Node and web entry loads synchronously through CommonJS require()", () => {
  // Derive CJS-loadable entries from package.json#exports plus package.json#imports["#wasm"],
  // excluding the `workerd` condition because wasm-workerd.js uses a static `.wasm` import
  // and is verified separately in `workerd_loader.test.mjs` and the Wrangler integration suite.
  const entries = [
    ...new Set([
      ...collectJsTargets(MANIFEST.exports),
      ...collectJsTargets(MANIFEST.imports?.["#wasm"], new Set(["workerd"])),
    ]),
  ];
  assert.ok(entries.length > 0, "package.json declares at least one CJS-loadable JS entry");
  const run = spawnSync(
    NODE,
    [
      "--eval",
      `
        const assert = require("node:assert/strict");
        const entries = ${JSON.stringify(entries)};
        for (const entry of entries) {
          const loaded = require(entry);
          assert.equal(typeof loaded, "object", entry + " did not return a module namespace");
        }
      `,
    ],
    { cwd: PACKAGE, encoding: "utf8", timeout: 10_000 },
  );
  assert.equal(run.error, undefined, `synchronous require check did not finish: ${run.error?.message}`);
  assert.equal(
    run.status,
    0,
    "a shipped entry failed synchronous CommonJS require() (e.g. top-level await or invalid static import):\n" +
      `${run.stdout}${run.stderr}`,
  );
});

test("#wasm and #wasm-glue resolve to the expected built loader under each runtime condition", () => {
  const cases = [
    { conditions: [], specifier: "#wasm", expected: join(DIST, "wasm-node.js") },
    { conditions: ["browser"], specifier: "#wasm", expected: join(DIST, "wasm-web.js") },
    { conditions: ["worker"], specifier: "#wasm", expected: join(DIST, "wasm-web.js") },
    {
      conditions: ["workerd", "browser", "worker"],
      specifier: "#wasm",
      expected: join(DIST, "wasm-workerd.js"),
    },
    { conditions: [], specifier: "#wasm-glue", expected: join(DIST, "pkg", "opportune_wasm.js") },
  ];

  for (const { conditions, specifier, expected } of cases) {
    const run = spawnSync(
      NODE,
      [
        ...conditions.map((condition) => `--conditions=${condition}`),
        "--input-type=module",
        "--eval",
        `console.log(import.meta.resolve(${JSON.stringify(specifier)}));`,
      ],
      { cwd: PACKAGE, encoding: "utf8", timeout: 10_000 },
    );
    assert.equal(
      run.error,
      undefined,
      `condition resolution for ${specifier} (${conditions.join(",") || "default"}) did not finish: ${run.error?.message}`,
    );
    assert.equal(
      run.status,
      0,
      `failed to resolve ${specifier} under [${conditions.join(", ")}]:\n${run.stdout}${run.stderr}`,
    );
    const resolvedPath = fileURLToPath(run.stdout.trim());
    assert.equal(
      resolvedPath,
      expected,
      `${specifier} under [${conditions.join(", ") || "default"}] resolved to ${resolvedPath}`,
    );
    assert.ok(existsSync(resolvedPath), `resolved target ${resolvedPath} does not exist in dist/`);
  }
});
