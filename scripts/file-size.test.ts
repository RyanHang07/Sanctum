import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, relative, sep } from "node:path";

// The file size guard (debloat plan, Phase C): no source file in the app or the site grows past
// MAX_LINES. Files already over are listed with their size today; a listed file fails if it grows,
// and must come off the list once it is split under the limit. Tests don't count.

const root = join(__dirname, "..");
const MAX_LINES = 800;
const DIRS = ["src", "partner/src"];

/** Files allowed over MAX_LINES, at most the lines they have now. */
const ALLOWED: Record<string, { lines: number; why: string }> = {
  "src/theme/opencodeThemes.ts": { lines: 3853, why: "data: the OpenCode theme catalog, one entry per theme" },
  "src/lib/types.ts": { lines: 833, why: "the backend's types, one block per Rust module; split by domain next" },
};

function sources(dir: string): string[] {
  const out: string[] = [];
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) {
      if (e.name !== "node_modules" && e.name !== "test") out.push(...sources(p));
    } else if (/\.tsx?$/.test(e.name) && !/\.test\.tsx?$/.test(e.name)) out.push(p);
  }
  return out;
}

/** Lines as `wc -l` counts them. */
const lineCount = (text: string) => text.split("\n").length - (text.endsWith("\n") ? 1 : 0);

describe("file size guard", () => {
  const sizes = new Map(
    DIRS.flatMap((d) => sources(join(root, d))).map((p) => [relative(root, p).split(sep).join("/"), lineCount(readFileSync(p, "utf8"))] as const),
  );

  it(`keeps every source file at ${MAX_LINES} lines or fewer, outside the list`, () => {
    const over = [...sizes].filter(([f, n]) => n > MAX_LINES && !(f in ALLOWED)).map(([f, n]) => `${f} (${n} lines)`);
    expect(over, `split these by job, or (data only) list them in ALLOWED`).toEqual([]);
  });

  it("lets a listed file shrink but never grow", () => {
    const grew = Object.entries(ALLOWED)
      .filter(([f, a]) => (sizes.get(f) ?? 0) > a.lines)
      .map(([f, a]) => `${f}: ${sizes.get(f)} lines, listed at ${a.lines}`);
    expect(grew).toEqual([]);
  });

  it("drops a listed file from the list once it is under the limit or gone", () => {
    const stale = Object.keys(ALLOWED).filter((f) => !existsSync(join(root, f)) || (sizes.get(f) ?? 0) <= MAX_LINES);
    expect(stale, "remove these from ALLOWED").toEqual([]);
  });
});
