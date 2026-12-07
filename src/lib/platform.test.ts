import { osOf, platform, setPlatform } from "./platform";

// Mac support, Slice 0 (2026-12-06): the window knows its OS before first paint.

const WEBVIEW2 = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";
// WKWebView in a Tauri app: no Safari/ or Version/ token.
const WKWEBVIEW = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)";

afterEach(() => setPlatform("windows"));

describe("the window's OS", () => {
  it("reads Windows from WebView2 and Mac from WKWebView", () => {
    expect(osOf({ userAgent: WEBVIEW2 })).toBe("windows");
    expect(osOf({ userAgent: WKWEBVIEW })).toBe("mac");
  });

  it("an Apple Silicon Mac still says Intel Mac OS X, and is a Mac", () => {
    expect(osOf({ userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit/605.1.15" })).toBe("mac");
  });

  it("anything unknown is Windows, the platform Sanctum is built for first", () => {
    expect(osOf(undefined)).toBe("windows");
    expect(osOf({})).toBe("windows");
    expect(osOf({ userAgent: "Mozilla/5.0 (X11; Linux x86_64)" })).toBe("windows");
  });

  it("?platform= forces one, so the dev preview can show Mac copy on Windows", () => {
    expect(osOf({ userAgent: WEBVIEW2 }, "?platform=mac")).toBe("mac");
    expect(osOf({ userAgent: WKWEBVIEW }, "?platform=windows")).toBe("windows");
    expect(osOf({ userAgent: WEBVIEW2 }, "?tab=week&platform=mac")).toBe("mac");
    // Anything else is ignored.
    expect(osOf({ userAgent: WEBVIEW2 }, "?platform=linux")).toBe("windows");
    expect(osOf({ userAgent: WKWEBVIEW }, "?platform=")).toBe("mac");
  });

  it("can be set, and is Windows in tests unless a test says otherwise", () => {
    expect(platform()).toBe("windows");
    setPlatform("mac");
    expect(platform()).toBe("mac");
  });
});
