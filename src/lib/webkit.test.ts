import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import config from "../../vite.config";

// Mac support (2026-12-07): on a Mac the UI runs in WKWebView, Safari's engine (macOS 13+, so
// Safari 16+), not WebView2. These keep the CSS that Safari needs from being dropped again.

function files(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) return files(p);
    return /\.tsx?$/.test(name) && !/\.test\.tsx?$/.test(name) ? [p] : [];
  });
}

describe("WebKit", () => {
  it("the build targets Safari 16 as well as WebView2, so the CSS keeps its -webkit- prefixes", () => {
    // With Chrome alone, the minifier drops -webkit-user-select: Safari then lets the whole UI be selected.
    const target = ([] as string[]).concat((config as { build?: { target?: string | string[] } }).build?.target ?? []);
    expect(target).toContain("chrome105");
    expect(target).toContain("safari16");
  });

  it("a scrollbar hidden with scrollbar-width is hidden in Safari too", () => {
    // Safari before 18.2 ignores scrollbar-width; ::-webkit-scrollbar hides it there.
    const missing = files("src").flatMap((f) =>
      readFileSync(f, "utf8")
        .split("\n")
        .filter((line) => line.includes("[scrollbar-width:none]") && !line.includes("[&::-webkit-scrollbar]:hidden"))
        .map((line) => `${f}: ${line.trim().slice(0, 60)}`),
    );
    expect(missing).toEqual([]);
  });
});
