// The extension's service worker against a fake `chrome`: what it does when the browser starts
// with blocking rules left over from a seal (the device went off mid-seal; v0.1.3 fix).

type Rule = { id: number };

function fakeChrome(opts: { stored?: unknown; dnr?: Rule[]; connectFails?: boolean }) {
  let dynamic = [...(opts.dnr ?? [])];
  const local: Record<string, unknown> = opts.stored ? { rules: opts.stored } : {};
  const listeners: Record<string, ((...a: unknown[]) => unknown)[]> = {};
  const posted: Record<string, unknown>[] = [];
  const on = (name: string) => ({ addListener: (f: (...a: unknown[]) => unknown) => (listeners[name] ??= []).push(f) });
  const chrome = {
    runtime: {
      getURL: (p: string) => `chrome-extension://id/${p}`,
      getManifest: () => ({ version: "0.1.3" }),
      connectNative: () => {
        if (opts.connectFails) throw new Error("no host");
        return { onMessage: on("port.message"), onDisconnect: on("port.disconnect"), postMessage: (m: Record<string, unknown>) => void posted.push(m) };
      },
      onMessage: on("runtime.message"),
    },
    extension: { isAllowedIncognitoAccess: async () => false },
    storage: {
      local: { get: async () => ({ ...local }), set: async (v: Record<string, unknown>) => void Object.assign(local, v) },
      session: { get: async () => ({}), set: async () => undefined },
    },
    declarativeNetRequest: {
      getDynamicRules: async () => [...dynamic],
      updateDynamicRules: async ({ removeRuleIds, addRules }: { removeRuleIds: number[]; addRules: Rule[] }) => {
        dynamic = dynamic.filter((r) => !removeRuleIds.includes(r.id)).concat(addRules);
      },
    },
    tabs: { query: async () => [], update: async () => undefined, onUpdated: on("tabs.updated"), onActivated: on("tabs.activated"), onRemoved: on("tabs.removed") },
    windows: { getLastFocused: async () => null, onFocusChanged: on("windows.focus") },
    alarms: { create: () => undefined, onAlarm: on("alarm") },
  };
  return { chrome, dynamic: () => dynamic, local, listeners, posted };
}

async function boot(fake: ReturnType<typeof fakeChrome>) {
  vi.resetModules();
  (globalThis as unknown as { chrome: unknown }).chrome = fake.chrome;
  // @ts-expect-error: plain JS module
  await import("../../extension/background.js");
  // Let the start-up promise chain settle.
  for (let i = 0; i < 10; i++) await Promise.resolve();
  await new Promise((r) => setTimeout(r, 0));
}

const SEALED = (endsAt: number) => ({ sealed: true, sites: [{ domain: "youtube.com" }], keywords: [], endsAt, profile: "Deep Work" });

describe("extension worker after a restart (v0.1.3)", () => {
  afterEach(() => {
    vi.useRealTimers();
    delete (globalThis as { chrome?: unknown }).chrome;
  });

  it("clears blocking rules left behind when nothing is sealed", async () => {
    const fake = fakeChrome({ dnr: [{ id: 1 }, { id: 2 }], connectFails: true });
    await boot(fake);
    expect(fake.dynamic()).toEqual([]);
  });

  it("lifts a seal whose time ran out while the device was off", async () => {
    const fake = fakeChrome({ stored: SEALED(Date.now() - 60 * 60_000), dnr: [{ id: 1 }], connectFails: true });
    await boot(fake);
    expect(fake.dynamic()).toEqual([]);
    expect((fake.local.rules as { sealed: boolean }).sealed).toBe(false);
  });

  it("keeps a seal that's still running, even with Sanctum not up yet", async () => {
    const fake = fakeChrome({ stored: SEALED(Date.now() + 30 * 60_000), connectFails: true });
    await boot(fake);
    expect(fake.dynamic().length).toBeGreaterThan(0);
    expect((fake.local.rules as { sealed: boolean }).sealed).toBe(true);
  });

  it("an offline bridge doesn't count as Sanctum: an expired seal still lifts (v0.1.4)", async () => {
    const fake = fakeChrome({ stored: SEALED(Date.now() + 60_000) });
    await boot(fake);
    const send = (m: unknown) => fake.listeners["port.message"]![0]!(m);
    // Sanctum was there, then quit; the bridge says so.
    await send({ type: "online" });
    await send({ type: "offline" });
    expect(fake.dynamic().length).toBeGreaterThan(0);
    // Past the planned end, the heartbeat lifts it.
    const later = Date.now() + 5 * 60_000;
    vi.spyOn(Date, "now").mockReturnValue(later);
    await fake.listeners["alarm"]![0]!({ name: "heartbeat" });
    for (let i = 0; i < 10; i++) await Promise.resolve();
    expect(fake.dynamic()).toEqual([]);
    vi.restoreAllMocks();
  });

  it("keeps the app's theme for its pages (v0.3)", async () => {
    const fake = fakeChrome({});
    await boot(fake);
    const theme = { type: "theme", id: "nord", scheme: "dark", palette: { app: "#2E3440" } };
    await fake.listeners["port.message"]![0]!(theme);
    expect(fake.local.theme).toEqual(theme);
  });

  it("parks a thought from the sealed page, during a seal only (v0.3.1)", async () => {
    const fake = fakeChrome({});
    await boot(fake);
    const page = (msg: unknown) => fake.listeners["runtime.message"]![0]!(msg, {}) as Promise<boolean>;
    // Quiet hours (no session) can't park.
    await fake.listeners["port.message"]![0]!({ type: "rules", ...SEALED(Date.now() + 60_000) });
    expect(await page({ type: "park", text: "Email Alex" })).toBe(false);
    await fake.listeners["port.message"]![0]!({ type: "rules", ...SEALED(Date.now() + 60_000), session: true, plan: "stand up" });
    // A made-up site on the blocked page never counts as an attempt.
    const sent = fake.posted.length;
    page({ type: "blocked", site: "made-up.example", keyword: null });
    expect(fake.posted.length).toBe(sent);
    const answer = page({ type: "park", text: "  Email Alex  " });
    expect(fake.posted.at(-1)).toEqual({ type: "park", text: "Email Alex" });
    await fake.listeners["port.message"]![0]!({ type: "parked", ok: true });
    expect(await answer).toBe(true);
    expect(await page({ type: "park", text: "   " })).toBe(false);
  });

  it("pause mode: Go on opens the site for a while and tells Sanctum; Not now is logged too (v0.3.1)", async () => {
    const fake = fakeChrome({});
    await boot(fake);
    const settle = () => new Promise((r) => setTimeout(r, 0));
    const port = async (msg: unknown) => {
      await fake.listeners["port.message"]![0]!(msg);
      await settle();
    };
    const page = (msg: unknown) => fake.listeners["runtime.message"]![0]!(msg, {}) as Promise<boolean> | undefined;
    await port({ type: "rules", sealed: false, pause: true, sites: [{ domain: "youtube.com" }], keywords: [] });
    expect(fake.dynamic().some((r) => JSON.stringify(r).includes("pause=1&site=youtube.com"))).toBe(true);
    expect(await page({ type: "pause-go", site: "example.com" })).toBe(false);
    expect(await page({ type: "pause-go", site: "youtube.com" })).toBe(true);
    expect(fake.posted.at(-1)).toEqual({ type: "paused", site: "youtube.com", outcome: "went_on" });
    expect(fake.dynamic().some((r) => JSON.stringify(r).includes("youtube.com"))).toBe(false);
    page({ type: "pause-back", site: "reddit.com" });
    expect(fake.posted.at(-1)).toEqual({ type: "paused", site: "reddit.com", outcome: "turned_back" });
    // Sanctum gone: pause mode lifts, and sites open as usual.
    await port({ type: "rules", sealed: false, pause: true, sites: [{ domain: "reddit.com" }], keywords: [] });
    expect(fake.dynamic().length).toBeGreaterThan(0);
    await port({ type: "offline" });
    expect(fake.dynamic()).toEqual([]);
  });

  it("reloads itself when Sanctum ships a newer copy (v0.3)", async () => {
    const fake = fakeChrome({});
    const reload = vi.fn();
    (fake.chrome.runtime as unknown as { reload: () => void }).reload = reload;
    await boot(fake);
    await fake.listeners["port.message"]![0]!({ type: "reload", version: "0.3.0" });
    expect(reload).toHaveBeenCalledOnce();
  });

  it("paints its pages in the theme, plain colors only, with the right mark (v0.3)", async () => {
    // @ts-expect-error: plain JS module
    const { applyTheme } = await import("../../extension/theme.js");
    const root = document.documentElement;
    applyTheme({ id: "sanctum-light", scheme: "light", palette: { app: "#F7F8FA", "sealed-on": "#FFFFFF", text: "red;x:y", scrim: "rgba(0,0,0,.3)", "Bad Name": "#000000" } });
    expect(root.style.getPropertyValue("--app")).toBe("#F7F8FA");
    // tokens.css calls the text on the accent --on-sealed.
    expect(root.style.getPropertyValue("--on-sealed")).toBe("#FFFFFF");
    expect(root.style.getPropertyValue("--text")).toBe("");
    expect(root.style.getPropertyValue("--scrim")).toBe("");
    expect(root.style.colorScheme).toBe("light");
    applyTheme(null);
    expect(root.style.getPropertyValue("--app")).toBe("#F7F8FA");
  });

  it("draws the mark inline, so its keyhole takes the theme's accent (v0.3.3)", async () => {
    const { readFileSync } = await import("node:fs");
    for (const page of ["popup.html", "blocked.html"]) {
      const html = readFileSync(`extension/${page}`, "utf8");
      expect(html).not.toContain("data-mark");
      expect(html).toMatch(/<svg class="mark"[^>]*>.*class="key"/);
      expect(readFileSync(`extension/${page.replace(".html", ".css")}`, "utf8")).toMatch(/\.mark \.key \{ fill: var\(--sealed\); \}/);
    }
  });

  it("tints the toolbar icon's tile, keeping the torii readable on it (v0.3.3)", async () => {
    const fake = fakeChrome({ connectFails: true });
    await boot(fake);
    // @ts-expect-error: plain JS module
    const { tintIcon } = await import("../../extension/background.js");
    // A cobalt tile pixel, a white torii pixel, a transparent keyhole pixel.
    const d = new Uint8ClampedArray([0x2f, 0x5b, 0xff, 255, 255, 255, 255, 255, 0, 0, 0, 0]);
    tintIcon(d, [0xff, 0x67, 0x67], [0x15, 0x14, 0x1b]);
    expect([...d]).toEqual([0xff, 0x67, 0x67, 255, 0x15, 0x14, 0x1b, 255, 0, 0, 0, 0]);
  });

  it("draws the torii white in a dark theme and in the theme's dark ink in a light one (2026-11-20)", async () => {
    const fake = fakeChrome({ connectFails: true });
    await boot(fake);
    // @ts-expect-error: plain JS module
    const { toriiInk } = await import("../../extension/background.js");
    // A dark theme with a light accent: its sealed-on is near-black, but the arch stays white.
    expect(toriiInk({ scheme: "dark", palette: { sealed: "#FF8A6B", "sealed-on": "#15141B" } })).toBe("#FFFFFF");
    expect(toriiInk({ scheme: "light", palette: { sealed: "#2F5BFF", "sealed-on": "#0B0D12" } })).toBe("#0B0D12");
    expect(toriiInk({ scheme: "light", palette: {} })).toBe("#FFFFFF");
    expect(toriiInk(undefined)).toBe("#FFFFFF");
  });

  it("the blocked page's Open re-syncs before navigating", async () => {
    const fake = fakeChrome({ connectFails: true });
    await boot(fake);
    // A stale rule appears after start-up (e.g. restored by the browser late).
    await fake.chrome.declarativeNetRequest.updateDynamicRules({ removeRuleIds: [], addRules: [{ id: 9 }] });
    const reply = await fake.listeners["runtime.message"]![0]!({ type: "resync" }, {});
    expect(reply).toMatchObject({ sealed: false });
    expect(fake.dynamic()).toEqual([]);
  });
});
