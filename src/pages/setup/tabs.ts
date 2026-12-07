import type { SetupTab } from "../../state/store";
import { platform } from "../../lib/platform";

/**
 * Setup's side list, in one place for Setup and the command bar, so a section is called one
 * thing everywhere.
 *
 * Regrouped for sync (decided 2026-12-01): My Account at the top with no group header,
 * holding sign-in, sync, the calendar and your data; App Guard and Browser Extension become
 * Blocking; Sounds joins Appearance; Do not disturb joins Behavior; the Tomorrow options join
 * Goals.
 */

export type TabGroup = "Focus" | "Protection" | "Tracking" | "App" | null;
export type Tab = { id: SetupTab; label: string; blurb: string; group: TabGroup };

export const SETUP_TABS: Tab[] = [
  { id: "account", group: null, label: "My Account", blurb: "Sign-in, sync, your calendar and your data." },
  { id: "profiles", group: "Focus", label: "Profiles", blurb: "What each kind of work opens." },
  { id: "distractions", group: "Focus", label: "Distractions", blurb: "What every seal blocks." },
  { id: "goals", group: "Focus", label: "Goals", blurb: "Your daily goal, streak and tomorrow." },
  { id: "protection", group: "Protection", label: "Blocking", blurb: "App Guard and the browser extension." },
  { id: "partner", group: "Protection", label: "Partner", blurb: "A friend who holds the key." },
  { id: "trackers", group: "Tracking", label: "Trackers", blurb: "What you track, and when." },
  { id: "tracking", group: "Tracking", label: "Activity", blurb: "What Sanctum notices. Only your devices see it." },
  { id: "appearance", group: "App", label: "Appearance", blurb: "Themes and sounds." },
  { id: "behaviour", group: "App", label: "Behavior", blurb: "How Sanctum starts, closes and stays quiet." },
];

/** The line under a tab's name. A Mac has no App Guard until signing (decided 2026-12-06), so
 *  Blocking holds the extension alone there. */
export function blurbOf(t: Tab): string {
  return t.id === "protection" && platform() === "mac" ? "The browser extension." : t.blurb;
}

/** Sections folded into another tab, and the tab each now lives in. */
export const MOVED: Partial<Record<SetupTab, SetupTab>> = { browser: "protection", sounds: "appearance", calendar: "account", devices: "account", data: "account" };

/** The tab a link lands on: a folded section opens the tab that holds it. */
export function tabFor(t: SetupTab): SetupTab {
  return MOVED[t] ?? t;
}

/** True when `t` names a section inside another tab, so that tab scrolls to it. */
export function isFolded(t: SetupTab): boolean {
  return MOVED[t] !== undefined;
}

/** Where a signed-out link sends you to sign in. */
export const SIGN_IN_TAB: { id: SetupTab; label: string } = { id: "account", label: "My Account" };
