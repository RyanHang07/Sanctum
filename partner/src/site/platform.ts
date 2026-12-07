// Which download to suggest (2026-12-06): Windows, Mac (Apple silicon), or neither. Phones and
// tablets get neither, and so does an iPad that says it is a Mac: a Mac with a touch screen is one.

export type Platform = "windows" | "mac" | "other";

/** The parts of `navigator` this reads, so tests can pass their own. */
export interface NavigatorLike {
  userAgent?: string;
  maxTouchPoints?: number;
  userAgentData?: { platform?: string; mobile?: boolean } | null;
}

export function platformOf(nav: NavigatorLike | undefined): Platform {
  if (!nav) return "other";
  const ua = nav.userAgent ?? "";
  if (nav.userAgentData?.mobile || /iPhone|iPad|iPod|Android/i.test(ua)) return "other";
  const hinted = nav.userAgentData?.platform;
  const name = hinted ? hinted : ua;
  if (/^windows$|Windows NT/i.test(name)) return "windows";
  if (/^macOS$|Macintosh|Mac OS X/i.test(name)) return (nav.maxTouchPoints ?? 0) > 1 ? "other" : "mac";
  return "other";
}

/** This visitor's platform. */
export function visitorPlatform(): Platform {
  return platformOf(typeof navigator === "undefined" ? undefined : (navigator as NavigatorLike));
}
