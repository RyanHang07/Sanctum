import { readFileSync } from "node:fs";
import { join } from "node:path";
import conf from "../../src-tauri/tauri.conf.json";

// On Windows, Tauri's native file-drop handler swallows the page's own drag and drop, so drag
// between days, reordering and the Today | Tomorrow tabs need it off (2026-11-20).
describe("window config", () => {
  it("turns off the native file-drop handler on every window", () => {
    for (const w of conf.app.windows) expect(w, w.label).toHaveProperty("dragDropEnabled", false);
  });
});

// Mac support, Slice 0 (2026-12-06). A Mac draws a transparent window as an opaque box unless
// Tauri's private API is on, and the build fails if the config and the Cargo feature disagree.
describe("transparent windows on a Mac", () => {
  const cargo = readFileSync(join(__dirname, "../../src-tauri/Cargo.toml"), "utf8");
  const tauriLine = /^tauri = .*$/m.exec(cargo)?.[0] ?? "";

  it("turns on macOSPrivateApi with tauri's macos-private-api feature, together", () => {
    expect((conf.app as Record<string, unknown>).macOSPrivateApi).toBe(true);
    expect(tauriLine).toMatch(/"macos-private-api"/);
  });

  it("every transparent window is one of the three that need it", () => {
    const transparent = conf.app.windows.filter((w) => (w as { transparent?: boolean }).transparent).map((w) => w.label);
    expect(transparent.sort()).toEqual(["compact", "intercept", "tray-panel"]);
  });

  it("the compact timer and intercept card show on every Space, over full-screen apps too", () => {
    for (const label of ["compact", "intercept"]) {
      const w = conf.app.windows.find((x) => x.label === label) as Record<string, unknown>;
      expect(w, label).toHaveProperty("visibleOnAllWorkspaces", true);
    }
  });
});

// Mac support Slice 8 (2026-12-07): the Login Items switch (SMAppService) needs macOS 13, and the
// site and release notes promise "macOS 13 or later".
describe("the Mac bundle", () => {
  // 13.3: Tailwind 4 needs Safari 16.4 (cascade layers, @property), which WKWebView has from 13.3.
  it("needs macOS 13 Ventura (13.3) or later", () => {
    const mac = (conf.bundle as Record<string, unknown>).macOS as Record<string, unknown> | undefined;
    expect(mac?.minimumSystemVersion).toBe("13.3");
  });
});
