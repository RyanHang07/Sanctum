import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { platformOf } from "../../partner/src/site/platform";
import { macAsset } from "../../partner/src/site/releases";

// The site's downloads (2026-12-06): the home page suggests the download for the visitor's
// device, the Mac build stays "in testing" until a release carries its .dmg, /download shows
// both with the visitor's marked, and the top bar's Download goes there.

const WIN_UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const MAC_UA = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Safari/605.1.15";
const IPHONE_UA = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1";
const ANDROID_UA = "Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36";
const LINUX_UA = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const asset = (name: string) => ({ name, browser_download_url: `https://github.com/ryanhang07/sanctum/releases/download/v0.6.0/${name}` });
const EXE = asset("Sanctum_0.6.0_x64-setup.exe");
const DMG = asset("Sanctum_0.6.0_aarch64.dmg");

describe("the platform detector", () => {
  it("reads the user agent", () => {
    expect(platformOf({ userAgent: WIN_UA, maxTouchPoints: 0 })).toBe("windows");
    expect(platformOf({ userAgent: MAC_UA, maxTouchPoints: 0 })).toBe("mac");
    expect(platformOf({ userAgent: IPHONE_UA, maxTouchPoints: 5 })).toBe("other");
    expect(platformOf({ userAgent: ANDROID_UA, maxTouchPoints: 5 })).toBe("other");
    expect(platformOf({ userAgent: LINUX_UA })).toBe("other");
    expect(platformOf({})).toBe("other");
    expect(platformOf(undefined)).toBe("other");
  });

  it("counts an iPad that says it is a Mac as other: a touch Mac is an iPad", () => {
    expect(platformOf({ userAgent: MAC_UA, maxTouchPoints: 5 })).toBe("other");
  });

  it("prefers userAgentData's platform, and its mobile flag", () => {
    expect(platformOf({ userAgent: LINUX_UA, userAgentData: { platform: "Windows", mobile: false } })).toBe("windows");
    expect(platformOf({ userAgent: WIN_UA, userAgentData: { platform: "macOS", mobile: false }, maxTouchPoints: 0 })).toBe("mac");
    expect(platformOf({ userAgent: WIN_UA, userAgentData: { platform: "Linux", mobile: false } })).toBe("other");
    expect(platformOf({ userAgent: ANDROID_UA, userAgentData: { platform: "Android", mobile: true } })).toBe("other");
    expect(platformOf({ userAgent: WIN_UA, userAgentData: { platform: "", mobile: false } })).toBe("windows");
  });
});

describe("a release's Mac asset", () => {
  it("is the first .dmg, the Apple silicon one when there are several", () => {
    expect(macAsset([EXE])).toBeNull();
    expect(macAsset([EXE, DMG])).toBe(DMG.browser_download_url);
    expect(macAsset([EXE, asset("Sanctum_0.6.0_x64.dmg"), DMG])).toBe(DMG.browser_download_url);
    expect(macAsset([asset("Sanctum_0.6.0_x64.dmg")])).toBe(asset("Sanctum_0.6.0_x64.dmg").browser_download_url);
  });

  it("is read into each release by fetchReleases", async () => {
    vi.resetModules();
    vi.stubGlobal("fetch", releasesFetch([EXE, DMG]));
    const { fetchReleases } = await import("../../partner/src/site/releases");
    const [latest] = await fetchReleases();
    expect(latest).toMatchObject({ tag: "v0.6.0", installer: EXE.browser_download_url, mac: DMG.browser_download_url });
    vi.unstubAllGlobals();
  });
});

/** GitHub's answer: one release with these assets (or no answer at all). */
function releasesFetch(assets: { name: string; browser_download_url: string }[] | "offline") {
  return (url: string) => {
    if (assets === "offline") return Promise.reject(new Error("offline"));
    if (url.endsWith("/sanctum")) return Promise.resolve(new Response(JSON.stringify({ stargazers_count: 1 })));
    const release = {
      tag_name: "v0.6.0",
      name: "v0.6.0",
      published_at: "2026-12-01T00:00:00Z",
      body: "",
      html_url: "https://github.com/ryanhang07/sanctum/releases/tag/v0.6.0",
      draft: false,
      prerelease: false,
      assets,
    };
    return Promise.resolve(new Response(JSON.stringify([release])));
  };
}

/** Visit `path` as `ua` with GitHub answering `assets`: a fresh site, so the releases are read anew. */
async function visit(path: string, ua: string, assets: Parameters<typeof releasesFetch>[0], touch = 0) {
  Object.defineProperty(navigator, "userAgent", { value: ua, configurable: true });
  Object.defineProperty(navigator, "maxTouchPoints", { value: touch, configurable: true });
  vi.resetModules();
  vi.stubGlobal("fetch", releasesFetch(assets));
  const { App } = await import("../../partner/src/App");
  history.replaceState(null, "", path);
  return render(<App />);
}

afterEach(() => {
  vi.unstubAllGlobals();
  delete (navigator as { userAgent?: string }).userAgent;
  delete (navigator as { maxTouchPoints?: number }).maxTouchPoints;
  history.replaceState(null, "", "/");
});

const hero = () => screen.getByRole("heading", { level: 1 }).closest(".hero-text") as HTMLElement;

describe("the home page suggests the visitor's download", () => {
  it("on Windows: the installer, How to install, and All downloads", async () => {
    await visit("/", WIN_UA, [EXE]);
    await within(hero()).findByText("v0.6.0, free for Windows 10 and 11.");
    expect(within(hero()).getByRole("link", { name: "Download for Windows" })).toHaveAttribute("href", EXE.browser_download_url);
    expect(within(hero()).getByRole("link", { name: "How to install" })).toHaveAttribute("href", "/docs/install");
    expect(within(hero()).getByRole("link", { name: "All downloads" })).toHaveAttribute("href", "/download");
    expect(screen.getByText(/if Windows warns you, choose/)).toBeInTheDocument();
  });

  it("on a Mac with a .dmg out: the Mac download and its first-open step", async () => {
    await visit("/", MAC_UA, [EXE, DMG]);
    await within(hero()).findByRole("link", { name: "Download for Mac" });
    expect(within(hero()).getByRole("link", { name: "Download for Mac" })).toHaveAttribute("href", DMG.browser_download_url);
    expect(within(hero()).queryByRole("link", { name: "Download for Windows" })).toBeNull();
    expect(within(hero()).getByText(/^v0\.6\.0, an early build for Macs with Apple silicon on macOS 13.3 or later\. It isn't signed by Apple yet, so the first open needs System Settings › Privacy & Security › Open Anyway\.$/)).toBeInTheDocument();
    expect(within(hero()).getByRole("link", { name: "All downloads" })).toHaveAttribute("href", "/download");
  });

  it("on a Mac before the Mac build ships: says it is in testing and offers the downloads, no Windows installer", async () => {
    await visit("/", MAC_UA, [EXE]);
    await within(hero()).findByText("Sanctum for Mac is in testing. v0.6.0 is free for Windows 10 and 11.");
    expect(within(hero()).getByRole("link", { name: "All downloads" })).toHaveAttribute("href", "/download");
    expect(within(hero()).queryByRole("link", { name: /Download for/ })).toBeNull();
    expect(screen.queryByText(/if Windows warns you/)).toBeNull();
  });

  it("on a phone, an iPad, or anything else: the downloads page", async () => {
    for (const [ua, touch] of [
      [ANDROID_UA, 5],
      [MAC_UA, 5],
      [LINUX_UA, 0],
    ] as const) {
      const { unmount } = await visit("/", ua, [EXE], touch);
      await within(hero()).findByText("v0.6.0, free for Windows 10 and 11.");
      expect(within(hero()).getByRole("link", { name: "Download Sanctum" })).toHaveAttribute("href", "/download");
      expect(within(hero()).queryByRole("link", { name: /Download for/ })).toBeNull();
      unmount();
    }
  });
});

describe("the downloads page", () => {
  it("shows Windows and Mac, marks the visitor's, and the Mac card is in testing without a .dmg", async () => {
    await visit("/download", WIN_UA, [EXE]);
    expect(await screen.findByRole("heading", { level: 1, name: "Download Sanctum for your device." })).toBeInTheDocument();
    expect(document.title).toBe("Download · Sanctum");
    const win = screen.getByRole("region", { name: "Windows" });
    const mac = screen.getByRole("region", { name: "Mac" });
    await within(win).findByText("v0.6.0");
    expect(win).toHaveAttribute("data-suggested", "true");
    expect(within(win).getByText("For this device")).toBeInTheDocument();
    expect(within(win).getByRole("link", { name: "Download for Windows" })).toHaveAttribute("href", EXE.browser_download_url);
    expect(within(win).getByRole("link", { name: "Download for Windows" })).toHaveClass("primary");
    expect(mac).not.toHaveAttribute("data-suggested");
    expect(within(mac).getByText("In testing")).toBeInTheDocument();
    expect(within(mac).queryByRole("link")).toBeNull();
    expect(screen.getByRole("link", { name: "All releases on GitHub" })).toHaveAttribute("href", "https://github.com/ryanhang07/sanctum/releases");
    expect(screen.getByRole("link", { name: "How to install" })).toHaveAttribute("href", "/docs/install");
  });

  it("on a Mac with a .dmg out: the Mac card is marked and links the .dmg", async () => {
    await visit("/download", MAC_UA, [EXE, DMG]);
    const mac = await screen.findByRole("region", { name: "Mac" });
    const link = await within(mac).findByRole("link", { name: "Download for Mac" });
    expect(link).toHaveAttribute("href", DMG.browser_download_url);
    expect(link).toHaveClass("primary");
    expect(mac).toHaveAttribute("data-suggested", "true");
    expect(within(mac).getByText(/System Settings › Privacy & Security › Open Anyway/)).toBeInTheDocument();
    expect(within(screen.getByRole("region", { name: "Windows" })).getByRole("link", { name: "Download for Windows" })).toHaveClass("ghost");
  });

  it("offline: links go to the latest release on GitHub", async () => {
    await visit("/download", LINUX_UA, "offline");
    await screen.findByText(/Can't reach GitHub right now/);
    const latest = "https://github.com/ryanhang07/sanctum/releases/latest";
    expect(screen.getByRole("link", { name: "Download for Windows" })).toHaveAttribute("href", latest);
    expect(within(screen.getByRole("region", { name: "Mac" })).getByRole("link", { name: "Latest release on GitHub" })).toHaveAttribute("href", latest);
    expect(document.querySelector("[data-suggested]")).toBeNull();
  });
});

describe("the top bar's Download", () => {
  it("goes to the downloads page, inside the site", async () => {
    await visit("/", WIN_UA, [EXE]);
    const bar = await screen.findByRole("banner");
    const download = within(bar).getByRole("link", { name: "Download" });
    expect(download).toHaveAttribute("href", "/download");
    await act(async () => {
      fireEvent.click(download);
    });
    expect(await screen.findByRole("heading", { level: 1, name: "Download Sanctum for your device." }, { timeout: 5000 })).toBeInTheDocument();
    expect(screen.getByRole("banner")).toBe(bar);
  });
});
