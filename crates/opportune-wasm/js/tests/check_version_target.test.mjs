/**
 * Behavioral verification of the `make check-version` release and toolchain gate.
 *
 * Each case copies the Makefile and the version/toolchain files into a temporary
 * directory and executes `make check-version` against controlled mutations so that
 * drift in any of the six version sources or the MSRV pin is proven to fail.
 *
 * ```sh
 * node --test crates/opportune-wasm/js/tests/check_version_target.test.mjs
 * ```
 */

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";

/** Repository root, four levels above `crates/opportune-wasm/js/tests`. */
const ROOT = join(import.meta.dirname, "..", "..", "..", "..");

const MANIFEST = "crates/opportune-wasm/js/package.json";
const LOCKFILE = "crates/opportune-wasm/js/package-lock.json";
const CONSTANTS = "crates/opportune-wasm/js/src/constants.ts";

/** The six files `make check-version` compares. */
const VERSION_SOURCES = [
  "Cargo.toml",
  "version.txt",
  ".release-please-manifest.json",
  MANIFEST,
  LOCKFILE,
  CONSTANTS,
];

const read = (path) => readFileSync(join(ROOT, path), "utf8");

/** Reads one key from the workspace manifest's `[workspace.package]` table. */
function workspacePackage(key) {
  const section = read("Cargo.toml").split("[workspace.package]")[1]?.split("\n[")[0];
  const declared = new RegExp(`^${key} = "([^"]+)"$`, "m").exec(section ?? "");
  assert.ok(declared, `the workspace manifest declares ${key}`);
  return declared[1];
}

/** The release version from `version.txt`. */
const version = () => read("version.txt").trim();

/** The next patch above `current`, so a drift case never repeats the committed value. */
function bumped(current) {
  const parts = current.split(".");
  return [...parts.slice(0, -1), String(Number(parts.at(-1)) + 1)].join(".");
}

/** Creates a disposable directory holding copies of the Makefile and version inputs. */
function sandbox() {
  const root = mkdtempSync(join(tmpdir(), "opportune-release-gate-"));
  for (const file of ["Makefile", "rust-toolchain.toml", ...VERSION_SOURCES]) {
    const target = join(root, file);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, read(file));
  }
  return root;
}

/** Upper bound for local `make check-version` invocations. */
const CHILD_TIMEOUT_MS = 30_000;

/** Runs `make check-version` in `root` and returns the completed process. */
function checkVersion(root) {
  const result = spawnSync("make", ["check-version"], {
    cwd: root,
    encoding: "utf8",
    timeout: CHILD_TIMEOUT_MS,
  });
  assert.equal(result.error, undefined, `make check-version ran: ${result.error}`);
  return result;
}

/** Runs `body` against a fresh sandbox, cleaning it up afterwards. */
function inSandbox(body) {
  const root = sandbox();
  try {
    return body(root);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

/** Formats a `rust-toolchain.toml` naming `channel`, or omitting it when empty. */
function toolchainPinning(channel) {
  const declared = channel === "" ? "" : `channel = "${channel}"\n`;
  return `[toolchain]\n${declared}components = ["clippy", "rustfmt"]\nprofile = "minimal"\n`;
}

test("the committed tree passes check-version", () => {
  const result = inSandbox(checkVersion);
  assert.equal(
    result.status,
    0,
    `check-version rejected the committed tree:\n${result.stdout}${result.stderr}`,
  );
  const release = version();
  assert.ok(
    result.stdout.includes(`check-version: ${release}`),
    `check-version did not report ${release}:\n${result.stdout}`,
  );
});

test("a version drifting in any one of the six sources fails check-version", () => {
  const drifted = bumped(version());
  const mutations = {
    "version.txt": (root) => writeFileSync(join(root, "version.txt"), `${drifted}\n`),
    ".release-please-manifest.json": (root) => {
      const path = join(root, ".release-please-manifest.json");
      const manifest = JSON.parse(readFileSync(path, "utf8"));
      manifest["."] = drifted;
      writeFileSync(path, `${JSON.stringify(manifest, null, 2)}\n`);
    },
    [MANIFEST]: (root) => {
      const path = join(root, MANIFEST);
      const manifest = JSON.parse(readFileSync(path, "utf8"));
      manifest.version = drifted;
      writeFileSync(path, `${JSON.stringify(manifest, null, 2)}\n`);
    },
    [`${LOCKFILE}: $.version`]: (root) => {
      const path = join(root, LOCKFILE);
      const lockfile = JSON.parse(readFileSync(path, "utf8"));
      lockfile.version = drifted;
      writeFileSync(path, `${JSON.stringify(lockfile, null, 2)}\n`);
    },
    [`${LOCKFILE}: $.packages[""].version`]: (root) => {
      const path = join(root, LOCKFILE);
      const lockfile = JSON.parse(readFileSync(path, "utf8"));
      lockfile.packages[""].version = drifted;
      writeFileSync(path, `${JSON.stringify(lockfile, null, 2)}\n`);
    },
    [CONSTANTS]: (root) => {
      const path = join(root, CONSTANTS);
      const source = readFileSync(path, "utf8");
      const edited = source.replace(
        `export const VERSION: string = "${version()}";`,
        `export const VERSION: string = "${drifted}";`,
      );
      assert.notEqual(edited, source, "constants.ts states the release version");
      writeFileSync(path, edited);
    },
    "Cargo.toml": (root) => {
      const path = join(root, "Cargo.toml");
      const [head, tail] = readFileSync(path, "utf8").split("[workspace.package]");
      assert.ok(head !== undefined && tail !== undefined, "Cargo.toml has a [workspace.package] table");
      const edited = tail.replace(`version = "${version()}"`, `version = "${drifted}"`);
      assert.notEqual(edited, tail, "the workspace table states the release version");
      writeFileSync(path, `${head}[workspace.package]${edited}`);
    },
  };

  for (const [source, mutate] of Object.entries(mutations)) {
    const result = inSandbox((root) => {
      mutate(root);
      return checkVersion(root);
    });
    const output = `${result.stdout}${result.stderr}`;
    assert.notEqual(result.status, 0, `${source} at ${drifted} passed check-version:\n${output}`);
    assert.match(output, /version drift/, `${source} failed without naming the drift:\n${output}`);
    assert.ok(
      output.includes(drifted),
      `the diagnostic does not name ${drifted}, the value that drifted:\n${output}`,
    );
  }
});

test("the toolchain pin has to name the declared MSRV", () => {
  const msrv = workspacePackage("rust-version");
  const [major, minor] = msrv.split(".");
  const newerSeries = `${major}.${Number(minor) + 1}.0`;
  const cases = [
    [msrv, true, "the declared floor itself"],
    [`${msrv}.0`, true, "the same floor with the patch component rustup names"],
    [`${msrv}.1`, true, "a patch release above the floor"],
    [`${msrv}0.0`, false, "a longer number that merely shares the prefix"],
    [newerSeries, false, "a newer series than the floor"],
    ["stable", false, "an unpinned channel"],
    ["", false, "no channel at all"],
  ];

  for (const [channel, accepted, why] of cases) {
    const result = inSandbox((root) => {
      writeFileSync(join(root, "rust-toolchain.toml"), toolchainPinning(channel));
      return checkVersion(root);
    });
    const output = `${result.stdout}${result.stderr}`;
    assert.equal(
      result.status === 0,
      accepted,
      `channel "${channel}" (${why}) was ${accepted ? "rejected" : "accepted"}:\n${output}`,
    );
    if (!accepted) {
      assert.match(
        output,
        /toolchain drift/,
        `channel "${channel}" (${why}) failed without naming the drift:\n${output}`,
      );
    }
  }
});
