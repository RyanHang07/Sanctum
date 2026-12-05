// Guards the window bundle (debloat plan, Phase A, 2026-12-04): builds the app the way the
// installer does and fails when what every window loads before its first paint (the entry chunk
// and the chunks it imports statically) grows past the budget, or when the browser preview's
// mock backend or dev seed ships. CI runs it after the unit tests: `node scripts/bundle-check.mjs`.
import { mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { gzipSync } from "node:zlib";
import { fileURLToPath } from "node:url";
import { build } from "vite";

/**
 * About 10% over what Phase A left on 2026-12-04: entry 449 kB; startup 636 kB, 203 kB gzipped
 * (from one 1,566 kB chunk, 472 kB gzipped).
 */
export const BUDGET = { entryKb: 495, startupKb: 700, startupGzipKb: 224 };

/** Strings found only in the mock backend and the dev seed: none may ship. */
export const MOCK_MARKERS = ["sanctum-mock-notes", "__sanctumMock", "Shipped the refactor. Two seals kept."];

/** The entry chunk and every chunk it imports statically, from Vite's manifest. */
export function startupFiles(manifest) {
  const entry = Object.values(manifest).find((c) => c.isEntry);
  if (!entry) throw new Error("no entry chunk in the manifest");
  const files = new Set();
  const visit = (c) => {
    if (files.has(c.file)) return;
    files.add(c.file);
    for (const key of c.imports ?? []) visit(manifest[key]);
  };
  visit(entry);
  return { entry: entry.file, files: [...files] };
}

/** Checks a finished build in `outDir`; returns the problems found (empty when it passes) and the sizes. */
export function check(outDir) {
  const manifest = JSON.parse(readFileSync(join(outDir, ".vite", "manifest.json"), "utf8"));
  const { entry, files } = startupFiles(manifest);
  const read = (f) => readFileSync(join(outDir, f));
  const kb = (n) => Math.round((n / 1000) * 100) / 100;
  const startup = files.reduce((n, f) => n + read(f).length, 0);
  const startupGzip = files.reduce((n, f) => n + gzipSync(read(f)).length, 0);
  const sizes = { entryKb: kb(read(entry).length), startupKb: kb(startup), startupGzipKb: kb(startupGzip), startupChunks: files.length };
  const problems = [];
  if (sizes.entryKb > BUDGET.entryKb) problems.push(`the entry chunk is ${sizes.entryKb} kB, over the ${BUDGET.entryKb} kB budget`);
  if (sizes.startupKb > BUDGET.startupKb) problems.push(`startup chunks are ${sizes.startupKb} kB, over the ${BUDGET.startupKb} kB budget`);
  if (sizes.startupGzipKb > BUDGET.startupGzipKb) problems.push(`startup chunks are ${sizes.startupGzipKb} kB gzipped, over the ${BUDGET.startupGzipKb} kB budget`);
  const assets = join(outDir, "assets");
  for (const f of readdirSync(assets).filter((f) => f.endsWith(".js"))) {
    const text = readFileSync(join(assets, f), "utf8");
    for (const m of MOCK_MARKERS) if (text.includes(m)) problems.push(`assets/${f} carries the mock backend or dev seed ("${m}")`);
  }
  return { problems, sizes };
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const outDir = mkdtempSync(join(tmpdir(), "sanctum-bundle-"));
  try {
    await build({ logLevel: "warn", build: { outDir, emptyOutDir: true, manifest: true } });
    const { problems, sizes } = check(outDir);
    console.log(
      `entry ${sizes.entryKb} kB; startup ${sizes.startupKb} kB (${sizes.startupGzipKb} kB gzipped) in ${sizes.startupChunks} chunks; budget ${BUDGET.entryKb} kB entry, ${BUDGET.startupKb} kB startup (${BUDGET.startupGzipKb} kB gzipped)`,
    );
    if (problems.length) {
      for (const p of problems) console.error(`bundle-check: ${p}`);
      process.exitCode = 1;
    }
  } finally {
    rmSync(outDir, { recursive: true, force: true });
  }
}
