// Bundles the extension into dist/extension.js and copies the wasm module next to it
// (the wasm-pack glue loads it from __dirname).
import * as esbuild from "esbuild";
import { copyFileSync, mkdirSync } from "node:fs";

const production = process.argv.includes("--production");
const watch = process.argv.includes("--watch");

mkdirSync("dist", { recursive: true });
copyFileSync("wasm/jwrap_wasm_bg.wasm", "dist/jwrap_wasm_bg.wasm");

const ctx = await esbuild.context({
  entryPoints: ["src/extension.ts"],
  bundle: true,
  outfile: "dist/extension.js",
  format: "cjs",
  platform: "node",
  target: "node20",
  external: ["vscode"],
  sourcemap: !production,
  minify: production,
  logLevel: "info",
});
if (watch) {
  await ctx.watch();
} else {
  await ctx.rebuild();
  await ctx.dispose();
}
