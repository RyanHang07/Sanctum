// Which computer the window runs on (Mac support, Slice 0, 2026-12-06). Read once when this
// module loads, before the first paint, so a Mac never shows Windows copy for a frame. The
// browser dev preview can force one with ?platform=mac or ?platform=windows.

export type OS = "windows" | "mac";

/** The parts of `navigator` this reads, so tests can pass their own. */
export interface NavigatorLike {
  userAgent?: string;
}

/**
 * The OS for this user agent, with a `?platform=` override from the page's query string.
 * WKWebView says "Macintosh; Intel Mac OS X" even on Apple Silicon. Anything else is Windows,
 * the platform Sanctum is built for first.
 */
export function osOf(nav: NavigatorLike | undefined, search = ""): OS {
  const forced = new URLSearchParams(search).get("platform");
  if (forced === "mac" || forced === "windows") return forced;
  return /Macintosh|Mac OS X/.test(nav?.userAgent ?? "") ? "mac" : "windows";
}

let current: OS = typeof navigator === "undefined" ? "windows" : osOf(navigator, typeof location === "undefined" ? "" : location.search);

/** This window's OS. */
export function platform(): OS {
  return current;
}

/** Sets the OS: tests, and the dev preview's override. */
export function setPlatform(os: OS): void {
  current = os;
}
