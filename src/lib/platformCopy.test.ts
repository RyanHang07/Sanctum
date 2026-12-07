import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { copyFor } from "./platformCopy";

// Mac support, Slice 0 (2026-12-06): copy that names the OS lives in one module, and a Mac
// never reads "Windows".

describe("copy that names the OS", () => {
  it("Windows reads as it does today", () => {
    const w = copyFor("windows");
    expect(w.followSystem).toBe("Follow Windows");
    expect(w.startAtLogin).toBe("Start with Windows");
    expect(w.helloName).toBe("Windows Hello");
    expect(w.protectionWaiting).toBe("Waiting for Windows…");
  });

  it("a Mac never reads Windows", () => {
    for (const [k, v] of Object.entries(copyFor("mac"))) {
      expect(v, k).not.toMatch(/Windows/);
      expect(v.trim(), k).not.toBe("");
    }
  });

  it("a Mac uses the Mac's own names", () => {
    const m = copyFor("mac");
    expect(m.followSystem).toBe("Follow macOS");
    expect(m.startAtLogin).toBe("Open at login");
    expect(m.helloName).toBe("Touch ID");
    expect(m.unlockWithHello).toBe("Unlock with Touch ID");
    expect(m.onboardingDoneSub).toBe("Sanctum opens at login and starts on Today. Change anything in Setup.");
  });

  it("labels stay in sentence case, with no question marks", () => {
    for (const os of ["windows", "mac"] as const) {
      for (const [k, v] of Object.entries(copyFor(os))) {
        expect(v, `${os} ${k}`).not.toMatch(/\?/);
        expect(v, `${os} ${k}`).not.toMatch(/\b[A-Z]{2,}\b(?<!\bID)(?<!\bPIN)/);
      }
    }
  });
});

/** Screens, windows and state: everything the user reads, minus tests. */
function screenFiles(): string[] {
  const root = join(__dirname, "..");
  const out: string[] = [];
  const walk = (dir: string) => {
    for (const name of readdirSync(dir)) {
      const p = join(dir, name);
      if (statSync(p).isDirectory()) walk(p);
      else if (/\.tsx?$/.test(name) && !/\.test\.tsx?$/.test(name)) out.push(p);
    }
  };
  for (const d of ["components", "pages", "windows", "state"]) walk(join(root, d));
  return out;
}

/** Source with comments taken out, so a note about Windows behavior isn't flagged. */
function withoutComments(src: string): string {
  return src
    .replace(/\r\n/g, "\n")
    .replace(/\{\/\*[\s\S]*?\*\/\}/g, "")
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .split("\n")
    .map((l) => l.replace(/(^|[^:"'`])\/\/.*$/, "$1"))
    .join("\n");
}

describe("no screen names Windows itself", () => {
  it("every string naming Windows comes from platformCopy", () => {
    const found: string[] = [];
    for (const f of screenFiles()) {
      const lines = withoutComments(readFileSync(f, "utf8")).split("\n");
      lines.forEach((l, i) => {
        if (/\bWindows\b/.test(l)) found.push(`${relative(join(__dirname, ".."), f)}:${i + 1}: ${l.trim()}`);
      });
    }
    expect(found).toEqual([]);
  });

  // Slice 4 found ".exe" examples the scan for "Windows" missed.
  it("no placeholder names an .exe", () => {
    const found: string[] = [];
    for (const f of screenFiles()) {
      withoutComments(readFileSync(f, "utf8"))
        .split("\n")
        .forEach((l, i) => {
          if (/placeholder="[^"]*\.exe/i.test(l)) found.push(`${relative(join(__dirname, ".."), f)}:${i + 1}: ${l.trim()}`);
        });
    }
    expect(found).toEqual([]);
  });
});
