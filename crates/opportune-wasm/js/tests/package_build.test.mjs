/**
 * Behavioral verification of the package build and bundling scripts.
 *
 * Each case copies the package build inputs into a disposable directory so the
 * real build scripts (`npm run build` and `bin/bundle-module.mjs`) are exercised
 * without mutating the checkout.
 */

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";

/** The npm package root, one level above `tests/`. */
const JS_PACKAGE = join(import.meta.dirname, "..");

/** Upper bound for local build and bundle child processes. */
const CHILD_TIMEOUT_MS = 30_000;

test("building the package removes stale artifacts a previous build left in dist/", () => {
  const root = mkdtempSync(join(tmpdir(), "opportune-clean-build-"));
  try {
    cpSync(join(JS_PACKAGE, "src"), join(root, "src"), { recursive: true });
    cpSync(join(JS_PACKAGE, "bin"), join(root, "bin"), { recursive: true });
    cpSync(join(JS_PACKAGE, "pkg"), join(root, "pkg"), { recursive: true });
    cpSync(join(JS_PACKAGE, "pkg-node"), join(root, "pkg-node"), { recursive: true });
    for (const file of ["package.json", "tsconfig.json", "tsconfig.build.json"]) {
      copyFileSync(join(JS_PACKAGE, file), join(root, file));
    }
    symlinkSync(join(JS_PACKAGE, "node_modules"), join(root, "node_modules"), "dir");
    const sentinel = join(root, "dist", "stale-glue.cjs");
    mkdirSync(dirname(sentinel), { recursive: true });
    writeFileSync(sentinel, "module.exports = 'stale';\n");

    const run = spawnSync("npm", ["run", "build"], {
      cwd: root,
      encoding: "utf8",
      timeout: CHILD_TIMEOUT_MS,
    });
    assert.equal(run.error, undefined, `npm run build did not finish: ${run.error?.message}`);
    assert.equal(run.status, 0, `the build failed: ${run.stderr}`);
    assert.equal(
      existsSync(sentinel),
      false,
      "a file the build does not generate survived into dist/",
    );
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("the bundle refuses to publish different web and Node Wasm modules", () => {
  const root = mkdtempSync(join(tmpdir(), "opportune-target-drift-"));
  try {
    cpSync(join(JS_PACKAGE, "bin"), join(root, "bin"), { recursive: true });
    cpSync(join(JS_PACKAGE, "pkg"), join(root, "pkg"), { recursive: true });
    cpSync(join(JS_PACKAGE, "pkg-node"), join(root, "pkg-node"), { recursive: true });
    const drifted = join(root, "pkg-node", "opportune_wasm_bg.wasm");
    const original = readFileSync(drifted);
    // Append an empty custom section: valid Wasm with different bytes.
    writeFileSync(drifted, Buffer.concat([original, Buffer.from([0, 1, 0])]));

    const failed = spawnSync(process.execPath, ["bin/bundle-module.mjs"], {
      cwd: root,
      encoding: "utf8",
      timeout: CHILD_TIMEOUT_MS,
    });
    assert.equal(failed.error, undefined, `bundle-module did not finish: ${failed.error?.message}`);
    assert.notEqual(failed.status, 0, `different target modules were accepted:\n${failed.stdout}`);
    assert.match(
      failed.stderr,
      /different modules for the `web` and `nodejs` targets/,
      "the failure names the target drift and its repair",
    );

    writeFileSync(drifted, original);
    const repaired = spawnSync(process.execPath, ["bin/bundle-module.mjs"], {
      cwd: root,
      encoding: "utf8",
      timeout: CHILD_TIMEOUT_MS,
    });
    assert.equal(repaired.error, undefined, `bundle-module did not finish: ${repaired.error?.message}`);
    assert.equal(repaired.status, 0, `the restored targets did not bundle:\n${repaired.stderr}`);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
