/** The app and the machine: settings, version and updates, startup, the guard, Do not disturb, the browser extension's status, exports and backups. */
import type { GuardStatus, BrowserStatus } from "../types";
import type { AccessStatus } from "../../state/accessibility";
import { platform } from "../platform";
import { bus } from "../bus";
import pkg from "../../../package.json";
import { EV, state, clone } from "./state";

/** The browser preview's updates: what a check finds, and whether one was applied. */
export const mockUpdates: { available: { version: string; notes: string | null } | null; applied: boolean } = { available: null, applied: false };
/** Accessibility in the preview (Slice 3): a Mac starts without it. Opening the pane turns it on. */
export const mockAccess: { trusted: boolean; lost: boolean } = { trusted: false, lost: false };
/** Windows needs no permission, so it answers as access.rs does there. */
const accessStatus = (): AccessStatus =>
  platform() === "mac" ? { supported: true, trusted: mockAccess.trusted, lost: mockAccess.lost && !mockAccess.trusted } : { supported: false, trusted: true, lost: false };
/** Slice 7 on a Mac: running from the temporary copy, and the Login Item waiting for approval. */
export const mockMacSystem: { translocated: boolean; needsApproval: boolean } = { translocated: false, needsApproval: false };
/** The theme last sent to the extension. */
export const mockExtension: { theme: { id: string; scheme: string } | null } = { theme: null };

/** The browser list for this window's OS: a Mac's lists bundle ids and Safari (Slice 5). */
const platformBrowsers = (): BrowserStatus => (platform() === "mac" ? state.macBrowsers : state.browsers);

function guardStatus(): GuardStatus {
  const g = state.guard;
  const on = g.installed && !!state.session;
  const blocked = state.distractions.filter((d) => d.kind === "site" && !d.value.includes("/") && !d.allow.length).length;
  return { installed: g.installed, running: g.installed, hostsBlocked: on ? blocked : 0, restarts: g.restarts.length, lastRestartAt: g.restarts.at(-1) ?? null, outdated: g.installed && g.outdated, lastError: g.installed ? g.lastError : null };
}

export const systemHandlers: Record<string, (a: any) => unknown> = {
  get_setting: ({ key }) => state.settings.get(key) ?? null,
  set_setting: ({ key, value }) => void state.settings.set(key, value),
  db_status: () => ({ ready: true, schemaVersion: 2, tables: [], path: "(mock)" }),

  browser_status: (): BrowserStatus => clone(platformBrowsers()),
  accessibility_status: (): AccessStatus => accessStatus(),
  // The real pane is a switch the person turns on; the preview turns it on as it opens.
  accessibility_open: () => {
    if (platform() === "mac") mockAccess.trusted = true;
  },
  accessibility_dismiss_lost: () => {
    mockAccess.lost = false;
  },
  // The About version matches the sidebar's: both read package.json.
  app_version: () => pkg.version,
  // The app opens the site's page in your browser; the preview opens it in a new tab (same pages
  // as the app's list in updates.rs, 2026-11-20).
  open_site: ({ page, scheme }: { page: string; scheme: string }) => {
    const p = page.replace(/^\/+|\/+$/g, "");
    if (!["privacy", "terms", "legal", "docs", "docs/extension", "changelog", "partner"].includes(p)) throw "That page isn't on Sanctum's site.";
    if (import.meta.env.MODE !== "test") window.open(`https://sanctum-desktop.vercel.app/${p}?theme=${scheme === "light" ? "light" : "dark"}`, "_blank", "noopener");
  },
  update_check: () => mockUpdates.available,
  update_ready: () => mockUpdates.available,
  update_apply: () => {
    if (state.session) throw "Updates wait until the seal ends.";
    if (!mockUpdates.available) throw "Sanctum is up to date.";
    mockUpdates.applied = true;
  },
  browser_set_theme: ({ id, scheme }: { id: string; scheme: string }) => {
    mockExtension.theme = { id, scheme };
  },
  startup_status: () => ({ enabled: state.settings.get("mock_startup") !== "0", registered: true, needsApproval: platform() === "mac" && mockMacSystem.needsApproval }),
  set_startup: ({ on }: { on: boolean }) => {
    state.settings.set("mock_startup", on ? "1" : "0");
    return { enabled: on, registered: true, needsApproval: on && platform() === "mac" && mockMacSystem.needsApproval };
  },
  // Always false on Windows, as the Rust command is.
  app_translocated: () => platform() === "mac" && mockMacSystem.translocated,
  play_sound: () => undefined,
  update_install: () => {
    throw "Sanctum is up to date.";
  },
  diagnostics: () => `Sanctum ${pkg.version} (mock)`,
  guard_status: (): GuardStatus => guardStatus(),
  guard_install: (): GuardStatus => {
    if (state.guard.decline) throw "Windows didn't allow it. Protection needs one admin approval.";
    state.guard.installed = true;
    state.guard.outdated = false; // installing writes this version's guard
    return guardStatus();
  },
  guard_uninstall: (): GuardStatus => {
    if (state.session) throw "Protection stays on while you're sealed.";
    state.guard.installed = false;
    return guardStatus();
  },

  export_data: ({ format }: { format: string }) => {
    const name = `Sanctum export ${new Date().toISOString().slice(0, 10)}${format === "json" ? ".json" : ""}`;
    return { name, path: `C:\Mock\Documents\Sanctum\Exports\${name}`, bytes: format === "json" ? 2048 : 0, modifiedAt: Date.now() };
  },
  backup_create: () => {
    const name = `Sanctum backup ${new Date().toISOString().slice(0, 19).replace("T", " ").replace(/:/g, "")}.sanctum`;
    const f = { name, path: `C:\Mock\Documents\Sanctum\Backups\${name}`, bytes: 245_760, modifiedAt: Date.now() + state.backups.length };
    state.backups.unshift(f);
    return f;
  },
  backup_list: () => clone(state.backups),
  backup_restore: ({ path }: { path: string }) => {
    if (state.session) throw "Restoring waits until the seal ends.";
    if (!state.backups.some((b) => b.path === path)) throw "That file isn't a Sanctum backup.";
  },
  guard_close_elevated: ({ enabled }: { enabled: boolean }) => {
    if (!enabled && state.session) throw "This stays on until the seal ends.";
    state.settings.set("guard_close_elevated", enabled ? "1" : "0");
    return enabled;
  },
  dnd_status: () => ({ enabled: state.settings.get("dnd_on_seal") !== "0", quiet: state.settings.get("dnd_on_quiet") === "1", supported: true, active: !!state.session && state.settings.get("dnd_on_seal") !== "0" }),
  dnd_set_enabled: ({ enabled }: { enabled: boolean }) => {
    state.settings.set("dnd_on_seal", enabled ? "1" : "0");
    return systemHandlers.dnd_status!({});
  },
  dnd_set_quiet: ({ enabled }: { enabled: boolean }) => {
    state.settings.set("dnd_on_quiet", enabled ? "1" : "0");
    return systemHandlers.dnd_status!({});
  },
};

export const systemControls = {
  /** Accessibility on a Mac: turned on or off in System Settings, or lost after an update. */
  access(patch: { trusted?: boolean; lost?: boolean }) {
    Object.assign(mockAccess, patch);
  },
  /** A Mac running from Downloads (read once at launch, so set it before the window loads). */
  translocated(on: boolean) {
    mockMacSystem.translocated = on;
  },
  /** A Mac's Login Item waits for approval in System Settings. */
  loginApproval(on: boolean) {
    mockMacSystem.needsApproval = on;
  },
  /** Protection: the next install is declined at the UAC prompt, or the guard brought Sanctum back. */
  guard(patch: { decline?: boolean; restartedAt?: number; outdated?: boolean; lastError?: string | null }) {
    if (patch.decline !== undefined) state.guard.decline = patch.decline;
    if (patch.outdated !== undefined) state.guard.outdated = patch.outdated;
    if (patch.lastError !== undefined) state.guard.lastError = patch.lastError;
    if (patch.restartedAt) state.guard.restarts.push(patch.restartedAt);
  },
  /** The extension connects (or drops) in a browser. */
  extension(exe: string, patch: { connected?: boolean; incognito?: boolean | null; missing?: boolean }) {
    const b = platformBrowsers().browsers.find((x) => x.exe === exe);
    if (!b) return;
    Object.assign(b, patch, patch.connected ? { version: "0.1.0" } : patch.connected === false ? { version: null, incognito: null } : {});
    bus.emit(EV.browser, null);
  },
};
