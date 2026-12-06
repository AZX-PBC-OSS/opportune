import { playwright } from "@vitest/browser-playwright";
import { build } from "esbuild";
import { defineConfig } from "vitest/config";

const ALL_BROWSERS = ["chromium", "firefox", "webkit"] as const;
const WASM_LOADER_INPUT = /(?:^|\/)(?:pkg\/|(?:wasm|wasm-node|wasm-web|wasm-workerd|web)\.js$)/;
const selected = process.env.OPPORTUNE_WEB_BROWSERS
  ? process.env.OPPORTUNE_WEB_BROWSERS.split(",").map((b) => b.trim()).filter(Boolean)
  : ALL_BROWSERS;

export default defineConfig({
  server: {
    fs: {
      // The suite reads the goldens and adapter fixtures from their crates beside this
      // harness. Nothing else outside the project root is served.
      allow: ["..", "../../../opportune-testkit", "../../../opportune-adapters"],
    },
  },
  optimizeDeps: {
    exclude: ["opportune"],
  },
  plugins: [
    {
      name: "opportune-worker-bundle",
      async buildStart() {
        await build({
          absWorkingDir: import.meta.dirname,
          entryPoints: ["test/worker.ts"],
          outfile: ".vitest/worker.js",
          bundle: true,
          format: "esm",
          // Neutral excludes esbuild's implicit `browser` condition: the package's
          // declaration order would otherwise select that loader even here.
          platform: "neutral",
          conditions: ["worker"],
          target: "es2024",
          logLevel: "silent",
        });
      },
    },
    {
      name: "opportune-presets-bundle-check",
      async buildStart() {
        const result = await build({
          absWorkingDir: import.meta.dirname,
          stdin: {
            contents: 'export * from "opportune/presets";',
            resolveDir: import.meta.dirname,
            loader: "ts",
          },
          bundle: true,
          write: false,
          format: "esm",
          platform: "browser",
          target: "es2024",
          metafile: true,
          logLevel: "silent",
        });

        const inputs = Object.keys(result.metafile.inputs)
          .map((input) => input.replaceAll("\\", "/"))
          .filter((input) => input !== "<stdin>");

        if (inputs.length === 0) {
          throw new Error(
            'opportune/presets browser bundle check produced no bundled inputs; expected modules under "node_modules/opportune/".',
          );
        }

        const outsidePackage = inputs.filter(
          (input) => !input.startsWith("node_modules/opportune/") || input.split("/").includes(".."),
        );
        if (outsidePackage.length > 0) {
          throw new Error(
            `opportune/presets browser bundle included inputs outside "node_modules/opportune/": ${outsidePackage.join(", ")}`,
          );
        }

        const wasmOrLoader = inputs.filter(
          (input) => input.toLowerCase().endsWith(".wasm") || WASM_LOADER_INPUT.test(input),
        );
        if (wasmOrLoader.length > 0) {
          throw new Error(
            `opportune/presets browser bundle included WASM or loader modules: ${wasmOrLoader.join(", ")}`,
          );
        }
      },
    },
  ],
  test: {
    browser: {
      enabled: true,
      headless: true,
      provider: playwright(),
      instances: selected.map((browser) => ({
        browser: browser as (typeof ALL_BROWSERS)[number],
      })),
    },
  },
});
