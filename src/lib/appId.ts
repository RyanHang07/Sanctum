// What names an app (Mac support, Slice 1, 2026-12-07). Mirrors src-tauri/src/appid.rs:
// Windows names an app by its lowercase exe name, a Mac by its lowercase bundle id, both are
// valid everywhere (they sync), and the catalog links an app's names on the two.

import type { OS } from "./platform";
import catalog from "../data/catalog.json";

/** Which OS an app id belongs to, or null if it isn't one. Expects a normalized id. */
export function osOfApp(id: string): OS | null {
  // ".exe" wins; exe names may have spaces ("Discord PTB.exe"), never a path.
  if (id.endsWith(".exe")) return id.length > 4 && !/[/\\:]/.test(id) && id === id.toLowerCase() ? "windows" : null;
  const parts = id.split(".");
  return id.length <= 255 && parts.length >= 2 && parts.every((p) => /^[a-z0-9_-]+$/.test(p)) ? "mac" : null;
}

/** A typed or reported app id, trimmed and lowercased, if it is one. */
export function normalizeApp(raw: string): string | null {
  const id = raw.trim().toLowerCase();
  return osOfApp(id) ? id : null;
}

interface Group {
  label: string;
  ids: string[];
}

type Item = { label?: string; app?: string; apps?: string[]; macApp?: string; macApps?: string[] };

const GROUPS = new Map<string, Group>();
for (const [key, it] of Object.entries(catalog.items as Record<string, Item>)) {
  const ids = [it.app, it.macApp, ...(it.apps ?? []), ...(it.macApps ?? [])].map((x) => (x ? normalizeApp(x) : null)).filter((x): x is string => !!x);
  if (!ids.length) continue;
  const g = { label: it.label ?? key, ids };
  for (const id of ids) GROUPS.set(id, g);
}

/** Whether two ids are the same app (the catalog links an app's names on both OSes). */
export function sameApp(a: string, b: string): boolean {
  return a === b || !!GROUPS.get(a)?.ids.includes(b);
}

/** The id this OS knows the app by, or null for a custom app from the other OS. */
export function appOnOs(id: string, os: OS): string | null {
  if (osOfApp(id) === os) return id;
  return GROUPS.get(id)?.ids.find((i) => osOfApp(i) === os) ?? null;
}

/** Whether the catalog lists this as a Mac app id. */
export function isCatalogMacId(id: string): boolean {
  return osOfApp(id) === "mac" && GROUPS.has(id);
}

/** A name for people: the catalog's label, else the exe without ".exe" or the bundle id's last segment, capitalized. */
export function appName(id: string): string {
  const known = GROUPS.get(id);
  if (known) return known.label;
  const stem = osOfApp(id) === "mac" ? (id.split(".").pop() ?? id) : id.replace(/\.exe$/, "");
  return stem.charAt(0).toUpperCase() + stem.slice(1);
}
