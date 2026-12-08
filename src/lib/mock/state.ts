/** The mock backend's shared state: the in-memory data every domain reads and writes, a fresh copy for each reset, the reset hooks, and the event names. */
import type { Profile, SessionView, RemoteSeal, SyncStatus } from "../types";
import { catalogClassRules } from "../catalog";
import type { ActivitySummary, BrowserStatus, CalEvent, Distraction, PartnerStatus, ClassRule, GcalCalendar, GcalLeftover, Routine, RoutineCheck, Todo } from "../types";
import type { Note } from "../types";
import { DEFAULT_QUIET } from "../quiet";
import type { BreakView, PauseConfig, QuietConfig, SessionResult, Suggestion, TaskLink } from "../types";

export const EV = { session: "sanctum://session", tick: "sanctum://tick", held: "sanctum://held", intercept: "sanctum://intercept", gcal: "sanctum://gcal", browser: "sanctum://browser", cloud: "sanctum://cloud" };

export interface MockDay {
  focusMin: number;
  brokenAt?: number | null;
  attempts?: number;
  productiveMin?: number;
  distractingMin?: number;
}

export interface MockState {
  settings: Map<string, string>;
  profiles: Profile[];
  nextId: number;
  running: Set<string>;
  session: SessionView | null;
  /** Idle bookkeeping for the running session (idle extends the seal). */
  idleSince: number | null;
  idleTotal: number;
  classRules: ClassRule[];
  summary: ActivitySummary;
  routines: Routine[];
  todos: Todo[];
  checks: RoutineCheck[];
  timer: ReturnType<typeof setInterval> | null;
  /** [startedAt, focusedMs] of finished sessions. */
  finished: [number, number][];
  /** Extra per-day history for Stats (dev preview and tests). */
  statsDays: Record<string, MockDay>;
  distractions: Distraction[];
  tempted: { what: string; kind: string; count: number }[];
  gcal: {
    email: string | null;
    lastSyncAt: number | null;
    calendars: GcalCalendar[];
    events: CalEvent[];
    leftovers: GcalLeftover[];
    unreachable?: boolean;
    /** The calendar lease, as the status reports it. */
    lease?: { syncedBy: string | null; otherAccount: boolean; focusOff: boolean; unchecked: boolean };
  };
  browsers: BrowserStatus;
  /** The same on a Mac: browsers by bundle id, then Safari, which can't run the extension. */
  macBrowsers: BrowserStatus;
  guard: { installed: boolean; decline: boolean; restarts: number[]; outdated: boolean; lastError: string | null };
  notes: Note[];
  quiet: { config: QuietConfig; pausedUntil: number | null; pauses: string[] };
  backups: { name: string; path: string; bytes: number; modifiedAt: number }[];
  cloud: { email: string | null; partner: PartnerStatus["partner"]; invite: PartnerStatus["invite"]; partnerOf: string[]; invitesEmailed?: string[] };
  /** Accounts on the mock server: one per address, Google and a password both. */
  accounts: Map<string, MockAccount>;
  /** Sync phase 2: this device's vault, the account's, a code on screen, a pairing typed here. */
  devices: {
    syncing: boolean;
    accountSyncs: boolean;
    name: string;
    offer: { polls: number } | null;
    joining: { polls: number } | "ready" | null;
    /** The account's other devices. */
    others: { id: string; name: string; lastSeenAt: string; needsCode: boolean }[];
    /** A vault made before key pairs: the first removal makes a new recovery key. */
    legacyRecovery: boolean;
    sync: SyncStatus;
    /** Other devices' seals, as the last device list read them. */
    remote: RemoteSeal[];
    /** Categories switched off for the account. */
    off: string[];
  };
  /** Pause mode and the break after a seal. */
  pause: { config: PauseConfig; log: { what: string; kind: "app" | "site"; outcome: "went_on" | "turned_back"; ts: number }[] };
  brk: BreakView | null;
  /** The week's target (minutes, or null for the default), reviews, and suggestions. */
  review: { target: number | null; saved: Record<string, { worked: string | null; change: string | null }>; suggestions: Suggestion[] };
  /** The seal's science: each profile's last plan, and finished seals' wrap-ups. */
  focus: {
    plans: Record<number, string>;
    ended: Record<number, { profileId: number | null; task: TaskLink | null; endedAt: number; result: SessionResult | null; rating: number | null; leftOff: string | null }>;
  };
}

/** One account on the mock server. A code is the last one emailed; it works once. */
export interface MockAccount {
  id: string;
  password: string | null;
  google: boolean;
  confirmed: boolean;
  code: { digits: string; purpose: "confirm" | "reset" } | null;
}

export let state: MockState;

export function setState(s: MockState) {
  state = s;
}

/** The state a reset starts from. */
export function freshState(): MockState {
  return {
    settings: new Map([
      ["on_login", "home"],
      ["close_action", "ask"],
      ["daily_reset_time", "04:00"],
      ["checkin_on_startup", "1"],
      ["idle_threshold_min", "3"],
      ["activity_retention_days", "30"],
      ["passive_apps", "zoom.exe, teams.exe, ms-teams.exe, webex.exe, ciscocollabhost.exe"],
      ["private_apps", "1password.exe, bitwarden.exe, keepassxc.exe, keepass.exe"],
      ["allowlist_always_allowed", "claude.exe, spotify.exe, comet.exe, chrome.exe, msedge.exe, brave.exe, firefox.exe, windowsterminal.exe, snippingtool.exe, lightshot.exe, sharex.exe, screenclippinghost.exe, powershell.exe, pwsh.exe, cmd.exe, docker desktop.exe, notepad.exe, calculatorapp.exe, 1password.exe, bitwarden.exe"],
    ]),
    // None, as migration 0037 adds it to every database. Its id sits apart from made ones.
    profiles: [{ id: 900, name: "None", defaultMinutes: 60, workTypes: [], createdAt: 0, rules: [], fixed: true }],
    nextId: 1,
    running: new Set(["code.exe", "discord.exe"]),
    session: null,
    idleSince: null,
    idleTotal: 0,
    classRules: catalogClassRules().map((r, i) => ({ id: 1000 + i, ...r, source: "catalog" as const })),
    summary: { productiveMin: 134, neutralMin: 41, distractingMin: 12, idleMin: 9 },
    routines: [],
    todos: [],
    checks: [],
    timer: null,
    finished: [],
    statsDays: {},
    distractions: [],
    tempted: [],
    gcal: { email: null, lastSyncAt: null, calendars: [], events: [], leftovers: [] },
    cloud: { email: null, partner: null, invite: null, partnerOf: [] },
    accounts: new Map(),
    devices: {
      syncing: false,
      accountSyncs: false,
      name: "DESKTOP-MOCK",
      offer: null,
      joining: null,
      others: [],
      legacyRecovery: false,
      sync: { lastSyncedAt: null, held: 0, needsYou: null, error: null, catchUp: false, skipped: 0 },
      remote: [],
      off: [],
    },
    focus: { plans: {}, ended: {} },
    pause: { config: { mode: "off", daysMask: 127, start: "09:00", end: "17:00" }, log: [] },
    brk: null,
    review: { target: null, saved: {}, suggestions: [] },
    guard: { installed: false, decline: false, restarts: [], outdated: false, lastError: null },
    notes: [],
    quiet: { config: { ...DEFAULT_QUIET }, pausedUntil: null, pauses: [] },
    backups: [],
    browsers: {
      extensionDir: "C:\\Mock\\Sanctum\\extension",
      extensionId: "iiapijigajhpjklfkokmjobdfconijag",
      browsers: [
        { name: "Comet", exe: "comet.exe", installed: true, registered: true, connected: false, version: null, incognito: null, missing: false },
        { name: "Chrome", exe: "chrome.exe", installed: true, registered: true, connected: false, version: null, incognito: null, missing: false },
        { name: "Edge", exe: "msedge.exe", installed: false, registered: false, connected: false, version: null, incognito: null, missing: false },
        { name: "Brave", exe: "brave.exe", installed: false, registered: false, connected: false, version: null, incognito: null, missing: false },
      ],
    },
    macBrowsers: {
      extensionDir: "/Users/mock/Library/Application Support/app.sanctum.desktop/extension",
      extensionId: "iiapijigajhpjklfkokmjobdfconijag",
      browsers: [
        { name: "Comet", exe: "ai.perplexity.comet", installed: false, registered: false, connected: false, version: null, incognito: null, missing: false },
        { name: "Chrome", exe: "com.google.chrome", installed: true, registered: true, connected: true, version: "0.1.0", incognito: true, missing: false },
        { name: "Edge", exe: "com.microsoft.edgemac", installed: false, registered: false, connected: false, version: null, incognito: null, missing: false },
        { name: "Brave", exe: "com.brave.browser", installed: false, registered: false, connected: false, version: null, incognito: null, missing: false },
        { name: "Arc", exe: "company.thebrowser.browser", installed: true, registered: true, connected: false, version: null, incognito: null, missing: false },
        { name: "Chromium", exe: "org.chromium.chromium", installed: false, registered: false, connected: false, version: null, incognito: null, missing: false },
        { name: "Safari", exe: "com.apple.safari", installed: true, registered: false, connected: false, version: null, incognito: null, missing: false },
      ],
    },
  };
}

/** Front-end modules with their own pending work (timers, sets) to forget on a reset. */
export const resetHooks = new Set<() => void>();

export function onMockReset(fn: () => void): void {
  resetHooks.add(fn);
}

export const clone = <T>(v: T): T => structuredClone(v);
