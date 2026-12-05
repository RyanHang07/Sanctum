import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
// @ts-expect-error: a plain .mjs script, no types
import { BUDGET, MOCK_MARKERS, check, startupFiles } from "./bundle-check.mjs";

// The window bundle guard (debloat plan, Phase A): CI builds the app and runs this check
// (node scripts/bundle-check.mjs); these tests keep the check itself honest without a build.

const root = join(__dirname, "..");

/** A fake build: a manifest and its chunks, with the given sizes in bytes. */
function fakeBuild(chunks: Record<string, { size: number; imports?: string[]; entry?: boolean; text?: string }>) {
  const dir = mkdtempSync(join(tmpdir(), "sanctum-bundle-test-"));
  mkdirSync(join(dir, ".vite"));
  mkdirSync(join(dir, "assets"));
  const manifest: Record<string, unknown> = {};
  for (const [name, c] of Object.entries(chunks)) {
    const file = `assets/${name}.js`;
    manifest[name] = { file, isEntry: c.entry, imports: c.imports };
    writeFileSync(join(dir, file), (c.text ?? "") + "x".repeat(Math.max(0, c.size - (c.text?.length ?? 0))));
  }
  writeFileSync(join(dir, ".vite", "manifest.json"), JSON.stringify(manifest));
  return dir;
}

describe("bundle check", () => {
  const dirs: string[] = [];
  afterEach(() => dirs.splice(0).forEach((d) => rmSync(d, { recursive: true, force: true })));
  const build = (chunks: Parameters<typeof fakeBuild>[0]) => {
    const d = fakeBuild(chunks);
    dirs.push(d);
    return d;
  };

  it("counts the entry and what it imports statically, not the pages loaded later", () => {
    const manifest = {
      "index.html": { file: "assets/index.js", isEntry: true, imports: ["_a"] },
      _a: { file: "assets/a.js", imports: ["_b"] },
      _b: { file: "assets/b.js", imports: ["_a"] },
      "src/pages/Setup.tsx": { file: "assets/Setup.js", isDynamicEntry: true, imports: ["_a"] },
    };
    expect(startupFiles(manifest)).toEqual({ entry: "assets/index.js", files: ["assets/index.js", "assets/a.js", "assets/b.js"] });
  });

  it("passes a build in budget, and fails one over it", () => {
    const small = build({ index: { size: 1000, entry: true, imports: ["shared"] }, shared: { size: 1000 }, page: { size: 900_000 } });
    expect(check(small).problems).toEqual([]);
    const big = build({ index: { size: (BUDGET.entryKb + 1) * 1000, entry: true } });
    expect(check(big).problems.join("\n")).toMatch(/entry chunk .* over the/);
  });

  it("fails when any chunk carries the mock backend", () => {
    const d = build({ index: { size: 10, entry: true }, page: { size: 10, text: MOCK_MARKERS[0] } });
    expect(check(d).problems.join("\n")).toMatch(/page\.js carries the mock backend/);
  });

  it("looks for strings the mock backend and dev seed really have", () => {
    // The mock's domains live in src/lib/mock (debloat plan, Phase C); mockBackend.ts is their entry.
    const files = ["src/lib/mockBackend.ts", "src/lib/devSeed.ts", ...readdirSync(join(root, "src/lib/mock")).map((f) => `src/lib/mock/${f}`)];
    const mock = files.map((p) => readFileSync(join(root, p), "utf8")).join("\n");
    for (const m of MOCK_MARKERS as string[]) expect(mock, m).toContain(m);
  });
});
