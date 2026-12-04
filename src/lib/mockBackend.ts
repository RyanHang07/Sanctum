// In-memory stand-in for the Rust commands, used outside the Tauri webview
// (`npm run dev` in a browser, and Vitest). Mirrors the validation in profiles.rs closely
// enough to exercise the UI; the Rust tests are the source of truth.
import type { HeldStats, InstalledApp, Intercept, LaunchReport, NewRule, Profile, ProfileDraft, ProfilePatch, Rule, SessionView, RemovedPc, RemoteSeal, SyncStatus } from "./types";
import { guessDistraction, normalizeAllow, normalizeDomain } from "./rules";
import { catalogClassRules, catalogDistractions } from "./catalog";
import type { GuardStatus, ActivitySummary, BrowserStatus, CalEvent, Distraction, DistractionSuggestion, NewDistraction, CloudStatus, LadderView, PartnerStatus, DayStatus, StatsOverview, Category, ClassRule, EventDraft, GcalCalendar, GcalLeftover, GcalStatus, Routine, RoutineCheck, RoutineDraft, Todo, TodoDraft } from "./types";
import { addDays, fromKey, minutesOf, todayKey, weekStart } from "./planner";
import { bus } from "./bus";
import pkg from "../../package.json";
import { resetMockTrackers, trackerControls, trackerHandlers } from "./mockTrackers";
import { insightControls, insightHandlers, resetMockInsights } from "./mockInsights";
import type { Note, NoteDraft } from "./types";
import type { DevicesStatus, JoinState, OfferState } from "./types";
import { dayStatus, streakAtRisk, streaks } from "./stats";
import { DEFAULT_QUIET, QUIET_MIN_REASON, QUIET_PAUSE_MS, mockQuietStatus, quietError } from "./quiet";
import type { BreakView, PauseConfig, QuietConfig, SessionResult, Suggestion, TaskLink } from "./types";
import { journalJson, journalMarkdown, journalSearch } from "./mockJournal";

const EV = { session: "sanctum://session", tick: "sanctum://tick", held: "sanctum://held", intercept: "sanctum://intercept", gcal: "sanctum://gcal", browser: "sanctum://browser", cloud: "sanctum://cloud" };

/** The journal in the preview. */
export const mockJournal = { days: new Map<string, { date: string; doc: string | null; body: string; updatedAt: number }>(), lock: "none" as "none" | "hello" | "pin", pin: null as string | null, unlocked: false };
/** The last journal export the preview wrote (the app writes it to Documents\Sanctum\Exports). */
export const mockJournalExport: { name: string | null; text: string | null } = { name: null, text: null };

/** Shared notes in the preview: token -> the latest ciphertext and the image ids uploaded. */
/** The browser preview's updates (v0.3): what a check finds, and whether one was applied. */
export const mockUpdates: { available: { version: string; notes: string | null } | null; applied: boolean } = { available: null, applied: false };
/** The theme last sent to the extension (v0.3). */
export const mockExtension: { theme: { id: string; scheme: string } | null } = { theme: null };
export const mockShares = new Map<string, { cipher: string; images: number[] }>();

/** Images pasted into notes in the preview: id -> data URL (the app keeps them in SQLite). */
const mockImages = new Map<number, string>();
let mockImageId = 1;
export const mockNoteImageUrl = (id: number) => mockImages.get(id) ?? null;

/** The emergency unlock comes back at the next local midnight (once a day). */
const nextMidnight = (t: number) => {
  const d = new Date(t);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1).getTime();
};

const DURATIONS = [15, 30, 45, 60, 75, 90, 105, 120];

const SAMPLE_APPS: InstalledApp[] = [
  { name: "Discord", exe: "discord.exe", launch: "C:\\Mock\\Discord.lnk", running: true },
  { name: "League of Legends", exe: "leagueclient.exe", launch: "C:\\Riot Games\\LeagueClient.exe", running: true },
  { name: "Notion", exe: "notion.exe", launch: "C:\\Mock\\Notion.lnk", running: false },
  { name: "Spotify", exe: "spotify.exe", launch: "C:\\Mock\\Spotify.lnk", running: false },
  { name: "Steam", exe: "steam.exe", launch: "C:\\Mock\\Steam.lnk", running: false },
  { name: "Visual Studio Code", exe: "code.exe", launch: "C:\\Mock\\Visual Studio Code.lnk", running: true },
  { name: "Zoom", exe: "zoom.exe", launch: "C:\\Mock\\Zoom.lnk", running: false },
];

interface MockDay {
  focusMin: number;
  brokenAt?: number | null;
  attempts?: number;
  productiveMin?: number;
  distractingMin?: number;
}

interface MockState {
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
    /** The calendar lease (3.5d), as the status reports it. */
    lease?: { syncedBy: string | null; otherAccount: boolean; focusOff: boolean; unchecked: boolean };
  };
  browsers: BrowserStatus;
  guard: { installed: boolean; decline: boolean; restarts: number[]; outdated: boolean; lastError: string | null };
  notes: Note[];
  quiet: { config: QuietConfig; pausedUntil: number | null; pauses: string[] };
  backups: { name: string; path: string; bytes: number; modifiedAt: number }[];
  cloud: { email: string | null; partner: PartnerStatus["partner"]; invite: PartnerStatus["invite"]; partnerOf: string[]; invitesEmailed?: string[] };
  /** Accounts on the mock server (phase 2.5): one per address, Google and a password both. */
  accounts: Map<string, MockAccount>;
  /** Sync phase 2: this PC's vault, the account's, a code on screen, a pairing typed here. */
  devices: {
    syncing: boolean;
    accountSyncs: boolean;
    name: string;
    offer: { polls: number } | null;
    joining: { polls: number } | "ready" | null;
    /** The account's other PCs. */
    others: { id: string; name: string; lastSeenAt: string; needsCode: boolean }[];
    /** A vault made before key pairs: the first removal makes a new recovery key. */
    legacyRecovery: boolean;
    sync: SyncStatus;
    /** Other devices' seals, as the last device list read them (3.5f). */
    remote: RemoteSeal[];
    /** Categories switched off for the account. */
    off: string[];
  };
  /** Pause mode and the break after a seal (v0.3.1). */
  pause: { config: PauseConfig; log: { what: string; kind: "app" | "site"; outcome: "went_on" | "turned_back"; ts: number }[] };
  brk: BreakView | null;
  /** The week's target (minutes, or null for the default), reviews, and suggestions (v0.3.1). */
  review: { target: number | null; saved: Record<string, { worked: string | null; change: string | null }>; suggestions: Suggestion[] };
  /** The seal's science (v0.3.1): each profile's last plan, and finished seals' wrap-ups. */
  focus: {
    plans: Record<number, string>;
    ended: Record<number, { profileId: number | null; task: TaskLink | null; endedAt: number; result: SessionResult | null; rating: number | null; leftOff: string | null }>;
  };
}

let state: MockState;
// Declared before resetMockBackend runs at load.
let mockLadder: MockLadder | null = null;

/** Front-end modules with their own pending work (timers, sets) to forget on a reset. */
const resetHooks = new Set<() => void>();
/** One account on the mock server. A code is the last one emailed; it works once. */
export interface MockAccount {
  id: string;
  password: string | null;
  google: boolean;
  confirmed: boolean;
  code: { digits: string; purpose: "confirm" | "reset" } | null;
}

function emailCode(a: MockAccount, purpose: "confirm" | "reset") {
  a.code = { digits: String(100000 + ((state.nextId++ * 7919) % 900000)), purpose };
}

function signInAs(email: string) {
  state.cloud.email = email;
  bus.emit(EV.cloud, null);
}

const checkEmail = (email: string) => {
  const e = email.trim().toLowerCase();
  if (!/^[^\s@]+@[^\s@.][^\s@]*\.[^\s@]+$/.test(e) || /\.$/.test(e)) throw "That doesn't look like an email address.";
  return e;
};
const checkPassword = (p: string) => {
  if ([...p].length < 8) throw "Use at least 8 characters.";
  if (new TextEncoder().encode(p).length > 72) throw "Use at most 72 characters. Accented letters and emoji count as two or more.";
};
const checkCode = (c: string) => {
  const d = c.replace(/[\s-]/g, "");
  if (!/^[0-9]{6}$/.test(d)) throw "Enter the 6-digit code from the email.";
  return d;
};
const WRONG_CODE = "That code is wrong or expired. Send a new one.";

/** This device stops syncing: as the app's `live_run::left`. */
function leftSync() {
  state.devices.syncing = false;
  state.devices.sync = { lastSyncedAt: null, held: 0, needsYou: null, error: null, catchUp: false, skipped: 0 };
}

export function onMockReset(fn: () => void): void {
  resetHooks.add(fn);
}

export function resetMockBackend() {
  resetHooks.forEach((fn) => fn());
  if (state?.timer) clearInterval(state.timer);
  mockLadder = null;
  resetMockTrackers();
  resetMockInsights();
  mockShares.clear();
  mockExtension.theme = null;
  Object.assign(mockUpdates, { available: null, applied: false });
  Object.assign(mockJournal, { days: new Map(), lock: "none", pin: null, unlocked: false });
  Object.assign(mockJournalExport, { name: null, text: null });
  state = {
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
    profiles: [],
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
  };
  mockNoteWindows.clear();
  if (noteWindowPoll) clearInterval(noteWindowPoll);
  noteWindowPoll = null;
  seedNoteCopy();
}

// Notes in their own window, in the preview (2026-11-20). The app opens a Tauri window; here a
// pop-up opens on the same page at #/note/<id>. The mock backend lives per page, so the pop-up
// has its own mock data: it starts with a copy of the note (handed over in localStorage). Each
// save, pin and delete is relayed to the other windows over a BroadcastChannel, which apply it
// to their copy and send sanctum://notes, as the app does between its windows (2026-11-20).
/** id -> the pop-up, or null in tests (jsdom opens no windows). */
const mockNoteWindows = new Map<number, Window | null>();
let noteWindowPoll: ReturnType<typeof setInterval> | null = null;
const NOTE_COPY = "sanctum-mock-note-";
const noteWindowIds = () => [...mockNoteWindows.keys()].sort((a, b) => a - b);
const emitNoteWindows = () => bus.emit("sanctum://note-windows", noteWindowIds());

/** This page's window label, as the app would name it: note-<id> in a pop-up, else main. */
const mockLabel = () => {
  const id = typeof window === "undefined" ? undefined : /^#\/note\/(\d+)$/.exec(window.location.hash)?.[1];
  return id ? `note-${id}` : "main";
};

export const MOCK_NOTES_CHANNEL = "sanctum-mock-notes";
type NoteNews = { kind: "saved" | "created" | "pinned" | "deleted"; id: number; note?: Note; from: string };
const relay = typeof BroadcastChannel === "undefined" ? null : new BroadcastChannel(MOCK_NOTES_CHANNEL);
const tell = (news: Omit<NoteNews, "from">) => relay?.postMessage({ ...news, from: mockLabel() });
if (relay) {
  // Never what keeps a test run (Node) alive.
  (relay as unknown as { unref?: () => void }).unref?.();
  relay.onmessage = (e: MessageEvent<NoteNews>) => {
    const { kind, id, note, from } = e.data;
    // A pop-up holds only its own note; the main window holds them all.
    if (mockLabel() !== "main" && mockLabel() !== `note-${id}`) return;
    if (kind === "deleted") state.notes = state.notes.filter((n) => n.id !== id);
    else if (note) {
      state.notes = [...state.notes.filter((n) => n.id !== id), note];
      state.nextId = Math.max(state.nextId, id + 1);
    }
    bus.emit("sanctum://notes", { id, kind, from });
  };
}

/** A pop-up closed by hand is noticed here (no Destroyed event in a browser). */
function watchNoteWindows() {
  noteWindowPoll ??= setInterval(() => {
    let changed = false;
    for (const [id, w] of mockNoteWindows) {
      if (w?.closed) changed = mockNoteWindows.delete(id) || changed;
    }
    if (changed) emitNoteWindows();
    if (![...mockNoteWindows.values()].some(Boolean) && noteWindowPoll) {
      clearInterval(noteWindowPoll);
      noteWindowPoll = null;
    }
  }, 500);
}

/** In a note pop-up: the note its opener handed over. */
function seedNoteCopy() {
  if (typeof window === "undefined") return;
  const id = Number(/^#\/note\/(\d+)$/.exec(window.location.hash)?.[1]);
  if (!id) return;
  try {
    const n = JSON.parse(localStorage.getItem(NOTE_COPY + id) ?? "null") as Note | null;
    if (!n || n.id !== id) return;
    state.notes.push(n);
    state.nextId = Math.max(state.nextId, id + 1);
  } catch {
    // nothing handed over: the window says the note is gone
  }
}
resetMockBackend();

const clone = <T>(v: T): T => structuredClone(v);

function find(id: number): Profile {
  const p = state.profiles.find((x) => x.id === id);
  if (!p) throw "That profile no longer exists.";
  return p;
}

function normalizeRule(r: NewRule): NewRule {
  const raw = r.value.trim();
  if (!raw) throw "A rule needs a value.";
  let value = raw;
  if ((r.kind as string) === "app" || (r.kind as string) === "domain" || (r.kind as string) === "title") {
    throw "Seals live in Distractions now, for every profile.";
  }
  if (r.kind === "launch_app") {
    value = raw.toLowerCase();
    if (!value.endsWith(".exe")) throw `${raw} is not an app name.`;
  } else if (r.kind === "launch_url" && !/^https?:\/\/.+\..+/i.test(raw)) {
    throw `${raw} is not a URL.`;
  }
  return { ...r, value };
}

function addRuleTo(p: Profile, rule: NewRule) {
  const r = normalizeRule(rule);
  if (p.rules.some((x) => x.kind === r.kind && x.value === r.value)) return;
  const full: Rule = { id: state.nextId++, profileId: p.id, kind: r.kind, value: r.value, label: r.label ?? null, path: r.path ?? null };
  p.rules.push(full);
}

function uniqueName(base: string): string {
  const b = base.trim() || "New profile";
  const taken = (n: string) => state.profiles.some((p) => p.name.toLowerCase() === n.toLowerCase());
  if (!taken(b)) return b;
  for (let i = 2; ; i++) if (!taken(`${b} ${i}`)) return `${b} ${i}`;
}

const handlers: Record<string, (a: any) => unknown> = {
  get_setting: ({ key }) => state.settings.get(key) ?? null,
  set_setting: ({ key, value }) => void state.settings.set(key, value),
  db_status: () => ({ ready: true, schemaVersion: 2, tables: [], path: "(mock)" }),

  list_profiles: () => clone(state.profiles),
  create_profile: ({ draft }: { draft: ProfileDraft }) => {
    const minutes = draft.defaultMinutes ?? 60;
    if (!DURATIONS.includes(minutes)) throw "Focus length must be 15 minutes to 2 hours, in 15-minute steps.";
    const p: Profile = {
      id: state.nextId++,
      name: uniqueName(draft.name),
      defaultMinutes: minutes,
      workTypes: draft.workTypes ?? [],
      createdAt: Date.now(),
      rules: [],
    };
    (draft.rules ?? []).forEach((r) => addRuleTo(p, r));
    state.profiles.push(p);
    return clone(p);
  },
  update_profile: ({ id, patch }: { id: number; patch: ProfilePatch }) => {
    const p = find(id);
    if (patch.name !== undefined) {
      const name = patch.name.trim();
      if (!name) throw "A profile needs a name.";
      if (state.profiles.some((x) => x.id !== id && x.name.toLowerCase() === name.toLowerCase()))
        throw `Another profile is already named ${name}.`;
      p.name = name;
    }
    if (patch.defaultMinutes !== undefined) {
      if (!DURATIONS.includes(patch.defaultMinutes)) throw "Focus length must be 15 minutes to 2 hours, in 15-minute steps.";
      p.defaultMinutes = patch.defaultMinutes;
    }
    return clone(p);
  },
  delete_profile: ({ id }) => {
    find(id);
    state.profiles = state.profiles.filter((p) => p.id !== id);
  },
  add_rule: ({ profileId, rule }: { profileId: number; rule: NewRule }) => {
    const p = find(profileId);
    addRuleTo(p, rule);
    return clone(p);
  },
  remove_rule: ({ ruleId }) => {
    const p = state.profiles.find((x) => x.rules.some((r) => r.id === ruleId));
    if (!p) throw "That profile no longer exists.";
    p.rules = p.rules.filter((r) => r.id !== ruleId);
    return clone(p);
  },
  list_distractions: () => clone(state.distractions),
  add_distraction: ({ item }: { item: NewDistraction }) => {
    const raw = item.value.trim();
    const kind = item.kind === "auto" ? guessDistraction(raw) : item.kind;
    if (!kind) throw "Type an app, a site or link, or a keyword.";
    let value = raw.toLowerCase();
    if (kind === "app" && !value.endsWith(".exe")) throw `${raw} is not an app name.`;
    if (kind === "site") {
      const d = normalizeDomain(raw);
      if (!d) throw `${raw} is not a site or link.`;
      value = d;
    }
    if (kind === "keyword" && value.length < 3) throw "A keyword needs at least 3 characters.";
    const hit = state.distractions.find((d) => d.kind === kind && d.value === value);
    if (hit) hit.label = item.label ?? hit.label;
    else state.distractions.push({ id: state.nextId++, kind, value, label: item.label ?? null, path: item.path ?? null, allow: [] });
    state.distractions.sort((a, b) => a.kind.localeCompare(b.kind) || (a.label ?? a.value).localeCompare(b.label ?? b.value));
    return clone(state.distractions);
  },
  remove_distraction: ({ id }: { id: number }) => {
    if (state.session) throw "Distractions can't be loosened while you're sealed.";
    state.distractions = state.distractions.filter((d) => d.id !== id);
    return clone(state.distractions);
  },
  add_distraction_allow: ({ id, prefix }: { id: number; prefix: string }) => {
    if (state.session) throw "Distractions can't be loosened while you're sealed.";
    const d = state.distractions.find((x) => x.id === id);
    if (!d) throw "That distraction is gone.";
    if (d.kind !== "site") throw "Only sites can keep pages open.";
    const s = normalizeAllow(d.value, prefix);
    if (!s) throw `${prefix.trim()} is not a page on ${d.value}.`;
    if (!d.allow.some((a) => a.prefix === s)) d.allow.push({ id: state.nextId++, prefix: s });
    return clone(state.distractions);
  },
  remove_distraction_allow: ({ id }: { id: number }) => {
    for (const d of state.distractions) d.allow = d.allow.filter((a) => a.id !== id);
    return clone(state.distractions);
  },
  distraction_suggestions: (): DistractionSuggestion[] => {
    const flagged = new Set(state.distractions.map((d) => `${d.kind}:${d.value}`));
    const used: DistractionSuggestion[] = [
      { kind: "app", value: "leagueclient.exe", label: "League of Legends", minutes: 184 },
      { kind: "site", value: "reddit.com", label: "reddit.com", minutes: 96 },
      { kind: "app", value: "spotify.exe", label: "Spotify", minutes: 41 },
    ];
    const common: DistractionSuggestion[] = catalogDistractions().flatMap((g) =>
      g.items.map((i) => ({ kind: i.kind as Distraction["kind"], value: i.value, label: g.label, minutes: null })),
    );
    return [...used, ...common].filter((s) => !flagged.has(`${s.kind}:${s.value}`));
  },
  browser_status: (): BrowserStatus => clone(state.browsers),
  list_notes: () => clone([...state.notes].sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updatedAt - a.updatedAt || b.id - a.id)),
  save_note: ({ draft }: { draft: NoteDraft }) => {
    const now = Math.max(Date.now(), ...state.notes.map((n) => n.updatedAt + 1));
    if (draft.id !== undefined) {
      const n = state.notes.find((x) => x.id === draft.id);
      if (!n) throw "That note no longer exists.";
      Object.assign(n, { title: draft.title.slice(0, 200), body: draft.body, updatedAt: now }, draft.doc != null ? { doc: draft.doc } : {});
      tell({ kind: "saved", id: n.id, note: clone(n) });
      return clone(n);
    }
    const n: Note = { id: state.nextId++, title: draft.title.slice(0, 200), body: draft.body, doc: draft.doc ?? null, pinned: false, createdAt: now, updatedAt: now };
    state.notes.push(n);
    tell({ kind: "created", id: n.id, note: clone(n) });
    return clone(n);
  },
  pin_note: ({ id, pinned }: { id: number; pinned: boolean }) => {
    const n = state.notes.find((x) => x.id === id);
    if (!n) throw "That note no longer exists.";
    n.pinned = pinned;
    tell({ kind: "pinned", id, note: clone(n) });
    return clone(n);
  },
  delete_note: ({ id }: { id: number }) => {
    // A shared note's link comes down with it.
    const n = state.notes.find((x) => x.id === id);
    if (n?.share) mockShares.delete(/\/n\/([0-9a-f]+)#/.exec(n.share.url)![1]!);
    state.notes = state.notes.filter((n) => n.id !== id);
    tell({ kind: "deleted", id });
    // Its window closes with it.
    if (mockNoteWindows.has(id)) handlers.note_window_close!({ id });
  },
  note_window_open: ({ id }: { id: number }) => {
    const n = state.notes.find((x) => x.id === id);
    if (!n) throw "That note no longer exists.";
    if (mockNoteWindows.has(id)) {
      const w = mockNoteWindows.get(id);
      if (!w?.closed) return void w?.focus();
    }
    let w: Window | null = null;
    if (import.meta.env.MODE !== "test") {
      try {
        localStorage.setItem(NOTE_COPY + id, JSON.stringify(n));
      } catch {
        // no storage: the pop-up opens on an empty mock
      }
      w = window.open(`/#/note/${id}`, `note-${id}`, "width=560,height=640");
      if (!w) throw "Allow pop-ups for this page to open a note in its own window.";
      watchNoteWindows();
    }
    mockNoteWindows.set(id, w);
    emitNoteWindows();
  },
  note_window_close: ({ id }: { id: number }) => {
    // Called from the pop-up itself: it closes, a beat later so its last relayed news (a save,
    // or the delete) has left before the page goes.
    if (window.location.hash === `#/note/${id}`) return void setTimeout(() => window.close(), 150);
    const w = mockNoteWindows.get(id);
    if (!mockNoteWindows.delete(id)) return;
    w?.close();
    emitNoteWindows();
  },
  note_window_list: () => noteWindowIds(),
  reset_all: ({ force }: { force?: boolean }) => {
    if (state.session) throw "Starting over waits until the seal ends.";
    if (state.gcal.email && state.gcal.unreachable && !force) throw "calendar-stuck: Google can't be reached.";
    resetMockBackend();
    // A clean slate: no sample profiles, so first-run setup shows.
    state.settings.set("dev_seeded", "1");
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
  save_note_image: ({ data, mime }: { data: string; mime: string }) => {
    if (!["image/png", "image/jpeg", "image/gif", "image/webp"].includes(mime)) throw "Use a PNG, JPEG, GIF, or WebP image.";
    const id = mockImageId++;
    mockImages.set(id, `data:${mime};base64,${data}`);
    return id;
  },
  // The journal (v0.2): pages by date, and the lock (the mock's PIN is kept plain; the app hashes it).
  journal_status: () => ({ lock: mockJournal.lock, unlocked: mockJournal.lock === "none" || mockJournal.unlocked, helloAvailable: true }),
  journal_get: ({ date }: { date: string }) => {
    if (mockJournal.lock !== "none" && !mockJournal.unlocked) throw "The journal is locked.";
    return clone(mockJournal.days.get(date) ?? null);
  },
  journal_save: ({ date, doc, body }: { date: string; doc: string | null; body: string }) => {
    if (mockJournal.lock !== "none" && !mockJournal.unlocked) throw "The journal is locked.";
    if (!body.trim()) {
      mockJournal.days.delete(date);
      return null;
    }
    const prev = mockJournal.days.get(date);
    const day = { date, doc: doc ?? prev?.doc ?? null, body, updatedAt: Date.now() };
    mockJournal.days.set(date, day);
    return clone(day);
  },
  journal_written: ({ from, to }: { from: string; to: string }) => [...mockJournal.days.keys()].filter((d) => d >= from && d <= to).sort(),
  journal_set_lock: ({ kind, pin }: { kind: "none" | "hello" | "pin"; pin: string | null }) => {
    if (mockJournal.lock !== "none" && !mockJournal.unlocked) throw "The journal is locked.";
    if (kind === "pin" && !/^\d{4,8}$/.test(pin ?? "")) throw "Use a PIN of 4 to 8 digits.";
    Object.assign(mockJournal, { lock: kind, pin: kind === "pin" ? pin : null, unlocked: true });
    return handlers.journal_status!({});
  },
  journal_unlock_pin: ({ pin }: { pin: string }) => {
    if (pin !== mockJournal.pin) throw "That isn't the PIN.";
    mockJournal.unlocked = true;
    return handlers.journal_status!({});
  },
  journal_unlock_hello: () => {
    mockJournal.unlocked = true;
    return handlers.journal_status!({});
  },
  journal_lock: () => {
    mockJournal.unlocked = false;
  },
  journal_search: ({ query }: { query: string }) => {
    if (mockJournal.lock !== "none" && !mockJournal.unlocked) throw "The journal is locked.";
    return journalSearch(mockJournal.days.values(), query);
  },
  journal_export: ({ format }: { format: string }) => {
    if (format !== "md" && format !== "json") throw "Export the journal as Markdown or JSON.";
    if (mockJournal.lock !== "none" && !mockJournal.unlocked) throw "The journal is locked.";
    const text = format === "md" ? journalMarkdown(mockJournal.days.values()) : journalJson(mockJournal.days.values());
    const name = `Sanctum journal ${new Date().toISOString().slice(0, 10)}.${format}`;
    Object.assign(mockJournalExport, { name, text });
    return { name, path: `C:\\Mock\\Documents\\Sanctum\\Exports\\${name}`, bytes: new TextEncoder().encode(text).length, modifiedAt: Date.now() };
  },
  // Sharing (v0.2): the mock keeps the latest ciphertext per token, like the server would.
  share_note: ({ id, hours, key }: { id: number; hours: number; key: string }) => {
    if (!state.cloud.email) throw "Sign in first.";
    if (![1, 24, 168].includes(hours)) throw "Share for 1 hour, 1 day, or 7 days.";
    const n = state.notes.find((x) => x.id === id);
    if (!n) throw "That note no longer exists.";
    const token = Array.from(crypto.getRandomValues(new Uint8Array(32)), (b) => b.toString(16).padStart(2, "0")).join("");
    const expiresAt = Date.now() + hours * 3_600_000;
    n.share = { url: `http://localhost:5174/n/${token}#${key}`, expiresAt, key, imageIds: [] };
    mockShares.set(token, { cipher: "", images: [] });
    return { url: n.share.url, expiresAt };
  },
  update_note_share: ({ id, cipher, images }: { id: number; cipher: string; images: { id: number; data: string }[] }) => {
    const n = state.notes.find((x) => x.id === id);
    if (!n?.share) throw "This note isn't shared.";
    const token = /\/n\/([0-9a-f]+)#/.exec(n.share.url)![1]!;
    const s = mockShares.get(token)!;
    s.cipher = cipher;
    for (const img of images) if (!s.images.includes(img.id)) s.images.push(img.id);
    n.share.imageIds = [...s.images];
    return [...s.images];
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
  stop_note_share: ({ id }: { id: number }) => {
    const n = state.notes.find((x) => x.id === id);
    if (n?.share) mockShares.delete(/\/n\/([0-9a-f]+)#/.exec(n.share.url)![1]!);
    if (n) n.share = null;
  },
  startup_status: () => ({ enabled: state.settings.get("mock_startup") !== "0", registered: true }),
  set_startup: ({ on }: { on: boolean }) => {
    state.settings.set("mock_startup", on ? "1" : "0");
    return { enabled: on, registered: true };
  },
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

  cloud_status: (): CloudStatus => ({ configured: true, signedIn: !!state.cloud.email, email: state.cloud.email, connecting: false, error: null }),
  cloud_sign_in_google: () => {
    // Google proves the address, so an account on it (with a password or not) is the same one.
    const email = "you@gmail.com";
    const a = state.accounts.get(email) ?? { id: `user-${state.nextId++}`, password: null, google: false, confirmed: false, code: null };
    a.google = true;
    a.confirmed = true;
    state.accounts.set(email, a);
    signInAs(email);
    return handlers.cloud_status!({});
  },
  cloud_sign_up: ({ email, password }: { email: string; password: string }) => {
    const e = checkEmail(email);
    checkPassword(password);
    const a = state.accounts.get(e);
    // An address that has an account reads the same as a new one, and gets no email.
    if (a?.confirmed) return { step: "code" };
    const next = a ?? { id: `user-${state.nextId++}`, password: null, google: false, confirmed: false, code: null };
    next.password = password;
    emailCode(next, "confirm");
    state.accounts.set(e, next);
    return { step: "code" };
  },
  cloud_sign_in_password: ({ email, password }: { email: string; password: string }) => {
    const e = checkEmail(email);
    if (!password) throw "Enter your password.";
    const a = state.accounts.get(e);
    if (!a || a.password === null || a.password !== password) throw "That email and password don't match.";
    if (!a.confirmed) {
      emailCode(a, "confirm");
      return { step: "code" };
    }
    signInAs(e);
    return { step: "signedIn" };
  },
  cloud_send_code: ({ email, purpose }: { email: string; purpose: "confirm" | "reset" }) => {
    const a = state.accounts.get(checkEmail(email));
    // Sent or not, the reply is the same.
    if (a && (purpose === "reset" || !a.confirmed)) emailCode(a, purpose);
  },
  cloud_confirm: ({ email, code }: { email: string; code: string }) => {
    const e = checkEmail(email);
    const d = checkCode(code);
    const a = state.accounts.get(e);
    const ok = a?.code?.purpose === "confirm" && a.code.digits === d;
    if (a) a.code = null; // a wrong guess burns it
    if (!ok) throw WRONG_CODE;
    a!.confirmed = true;
    signInAs(e);
    return handlers.cloud_status!({});
  },
  cloud_reset_password: ({ email, code, password }: { email: string; code: string; password: string }) => {
    const e = checkEmail(email);
    const d = checkCode(code);
    checkPassword(password);
    const a = state.accounts.get(e);
    const ok = a?.code?.purpose === "reset" && a.code.digits === d;
    if (a) a.code = null;
    if (!ok) throw WRONG_CODE;
    a!.password = password;
    a!.confirmed = true;
    signInAs(e);
    return handlers.cloud_status!({});
  },
  cloud_cancel_sign_in: () => undefined,
  cloud_delete_account: () => {
    if (state.session) throw "Deleting the account waits until the seal ends.";
    if (!state.cloud.email) throw "Sign in first.";
    state.cloud = { email: null, partner: null, invite: null, partnerOf: [] };
    // The synced data went with the account: sync is off here, not paused (review E1).
    leftSync();
    state.devices.accountSyncs = false;
    state.devices.others = [];
    return handlers.cloud_status!({});
  },
  cloud_sign_out: () => {
    // As the app: never while sealed (review E5).
    if (state.session) throw "Signing out waits until the seal ends.";
    state.cloud = { email: null, partner: null, invite: null, partnerOf: [] };
    // Signing out turns sync off here; joining again takes a code (review E2).
    leftSync();
    return handlers.cloud_status!({});
  },
  cloud_partner: (): PartnerStatus => {
    if (!state.cloud.email) throw "Sign in first.";
    const c = state.cloud;
    return clone({ email: c.email, partner: c.partner, invite: c.partner ? null : c.invite, partnerOf: c.partnerOf });
  },
  cloud_create_invite: () => {
    state.cloud.invite = { link: `http://localhost:5174/invite/mock${state.nextId++}`, expiresAt: new Date(Date.now() + 48 * 3_600_000).toISOString() };
    return handlers.cloud_partner!({});
  },
  cloud_email_invite: ({ email }: { email: string }) => {
    if (!state.cloud.invite) throw "Make an invite link first.";
    if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email.trim())) throw "That doesn't look like an email address.";
    state.cloud.invitesEmailed = [...(state.cloud.invitesEmailed ?? []), email.trim()];
    return handlers.cloud_partner!({});
  },
  cloud_cancel_invite: () => {
    state.cloud.invite = null;
    return handlers.cloud_partner!({});
  },
  cloud_request_removal: ({ cancel }: { cancel: boolean }) => {
    if (!cancel && state.session) throw "Partner changes wait until the seal ends.";
    if (state.cloud.partner) state.cloud.partner.status = cancel ? "active" : "removal_requested";
    return handlers.cloud_partner!({});
  },

  get_session: () => (state.session ? view() : null),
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
  devices_status: (): DevicesStatus => {
    const d = state.devices;
    const signedIn = !!state.cloud.email;
    return {
      signedIn,
      syncing: signedIn && d.syncing,
      accountSyncs: signedIn && (d.accountSyncs || d.syncing),
      thisPc: d.name,
      thisId: "0".repeat(32),
      devices:
        signedIn && d.syncing
          ? [
              { id: "0".repeat(32), name: d.name, createdAt: "2026-12-01T09:00:00Z", lastSeenAt: "2026-12-01T09:00:00Z", needsCode: false },
              ...d.others.map((o) => ({ ...o, createdAt: "2026-12-01T09:00:00Z" })),
            ]
          : [],
      off: [...d.off],
      error: null,
    };
  },
  devices_set_category: ({ id, on }: { id: string; on: boolean }) => {
    const order = ["focus", "history", "notes", "journal", "goals", "appearance", "behavior"];
    if (!order.includes(id)) throw "That isn't something Sanctum syncs.";
    const off = state.devices.off.filter((c) => c !== id);
    if (!on) off.push(id);
    state.devices.off = order.filter((c) => off.includes(c));
    return handlers.devices_status!({});
  },
  devices_rename: ({ name }: { name: string }) => {
    if (!name.trim()) throw "Give this device a name.";
    state.devices.name = name.trim().slice(0, 80);
    return handlers.devices_status!({});
  },
  devices_start_sync: () => {
    if (!state.cloud.email) throw "Sign in first.";
    if (state.devices.accountSyncs) throw "Your account already syncs. Join it from Setup › My Account instead.";
    state.devices.syncing = true;
    state.devices.accountSyncs = true;
    return { recoveryKey: "7K2M-Q9XA-4BCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345-6789-ABCD-EFGH-JKM0" };
  },
  devices_remove: ({ id }: { id: string }): RemovedPc => {
    const d = state.devices;
    if (!d.syncing) throw "Turn on sync on this device first.";
    if (id === "0".repeat(32)) throw "This device can't remove itself. Remove it from another device.";
    const target = d.others.find((o) => o.id === id);
    if (!target) throw "That device isn't syncing with this account.";
    const cutOff = d.others.filter((o) => o.id !== id && o.needsCode).map((o) => o.name);
    // A cut-off PC stays on the list (not removed) until it joins again with a code.
    d.others = d.others.filter((o) => o.id !== id);
    const recoveryKey = d.legacyRecovery ? "9Q2M-Q9XA-4BCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345-6789-ABCD-EFGH-JKM0" : null;
    d.legacyRecovery = false;
    return { recoveryKey, cutOff };
  },
  sync_status: (): SyncStatus => clone(state.devices.sync),
  // Fresh ones only, ending last first, as live_seal::fresh.
  sync_remote_seals: (): RemoteSeal[] => clone(freshRemote(Date.now())),
  sync_catch_up: () => {
    if (state.session) throw "This device is sealed. Joining waits until the seal ends.";
    if (!state.devices.sync.catchUp) return;
    state.devices.sync = { ...state.devices.sync, catchUp: false, needsYou: null, lastSyncedAt: Date.now() };
    bus.emit("sanctum://sync-status", clone(state.devices.sync));
  },
  devices_save_recovery_key: () => String.raw`C:\Users\you\Documents\Sanctum\Sanctum recovery key.json`,
  devices_offer: () => {
    if (!state.devices.syncing) throw "Turn on sync on this device first.";
    state.devices.offer = { polls: 0 };
    return { code: "482913", expiresAt: Date.now() + 5 * 60_000 };
  },
  devices_offer_poll: (): OfferState => {
    const o = state.devices.offer;
    if (!o) return { state: "none" };
    o.polls += 1;
    if (o.polls < 2) return { state: "waiting" };
    state.devices.offer = null;
    return { state: "sent", name: "LAPTOP" };
  },
  devices_offer_cancel: () => void (state.devices.offer = null),
  devices_join_code: ({ code }: { code: string }) => {
    const digits = code.replace(/\D/g, "");
    if (digits.length !== 6) throw "The code has 6 digits.";
    if (digits === "000000") throw "That code didn't work. Make a new one on the device that syncs.";
    state.devices.joining = { polls: 0 };
  },
  devices_join_poll: (): JoinState => {
    const j = state.devices.joining;
    if (!j) return { state: "none" };
    if (j !== "ready") {
      j.polls += 1;
      if (j.polls < 2) return { state: "waiting" };
      state.devices.joining = "ready";
    }
    const counts = { routines: state.routines.length, todos: state.todos.length, trackers: 0, notes: state.notes.length, journalDays: 0, sessions: 0 };
    return { state: "ready", from: "DESK", madeAt: Date.now() - 60_000, counts, empty: Object.values(counts).every((n) => n === 0) };
  },
  devices_recover: ({ key }: { key: string }): JoinState => {
    if (key.replace(/[\s-]/g, "").length !== 52) throw "That isn't a recovery key. It has 52 letters and numbers.";
    state.devices.joining = "ready";
    return handlers.devices_join_poll!({}) as JoinState;
  },
  devices_join_cancel: () => void (state.devices.joining = null),
  devices_join_confirm: () => {
    if (state.session) throw "This device is sealed. Joining waits until the seal ends.";
    if (state.devices.joining !== "ready") throw "Enter the code from your other device first.";
    state.devices.joining = null;
    state.devices.syncing = true;
    state.devices.accountSyncs = true;
  },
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
    return handlers.dnd_status!({});
  },
  quiet_status: () => mockQuietStatus(state.quiet.config, state.quiet.pausedUntil, !!state.session),
  quiet_save: ({ config }: { config: QuietConfig }) => {
    const err = quietError(config);
    if (err) throw err;
    if (mockQuietStatus(state.quiet.config, state.quiet.pausedUntil, !!state.session).on) throw "The schedule can change after this window ends.";
    state.quiet.config = { ...config };
    return handlers.quiet_status!({});
  },
  quiet_pause: ({ reason }: { reason: string }) => {
    const s = mockQuietStatus(state.quiet.config, state.quiet.pausedUntil, !!state.session);
    if (!s.on) throw "Quiet hours aren't blocking right now.";
    if (reason.trim().length < QUIET_MIN_REASON) throw "Say why in a sentence.";
    state.quiet.pauses.push(reason.trim());
    state.quiet.pausedUntil = Date.now() + QUIET_PAUSE_MS;
    const next = handlers.quiet_status!({});
    bus.emit("sanctum://quiet", next);
    return next;
  },
  quiet_resume: () => {
    state.quiet.pausedUntil = null;
    const next = handlers.quiet_status!({});
    bus.emit("sanctum://quiet", next);
    return next;
  },
  preview_seal: ({ profileId }) => {
    const p = find(profileId);
    const opens = new Set(p.rules.filter((r) => r.kind === "launch_app").map((r) => r.value));
    return state.distractions
      .filter((d) => d.kind === "app" && state.running.has(d.value) && !opens.has(d.value))
      .map((d) => d.label ?? d.value);
  },
  review_week_target: () => {
    const reset = state.settings.get("daily_reset_time") ?? "04:00";
    const today = todayKey(new Date(), reset);
    const monday = weekStart(today);
    const focus = statsOverview(monday, today).focusMin;
    const goal = Number(state.settings.get("daily_goal_min") ?? 120);
    return { week: monday, targetMin: state.review.target ?? goal * 5, isDefault: state.review.target === null, focusMin: focus };
  },
  review_set_week_target: ({ minutes }: { minutes: number | null }) => {
    if (minutes !== null && (minutes < 30 || minutes > 4800)) throw "A week's target is 30 minutes to 80 hours.";
    state.review.target = minutes;
  },
  review_save: ({ week, worked, change }: { week: string; worked: string | null; change: string | null }) => {
    state.review.saved[week] = { worked: worked?.trim() || null, change: change?.trim() || null };
    return { inJournal: mockJournal.lock === "none" || mockJournal.unlocked };
  },
  review_suggestions: () => clone(state.review.suggestions),
  review_recap_shown: () => undefined,
  dnd_set_quiet: ({ enabled }: { enabled: boolean }) => {
    state.settings.set("dnd_on_quiet", enabled ? "1" : "0");
    return handlers.dnd_status!({});
  },
  pause_status: () => ({ config: clone(state.pause.config), on: state.pause.config.mode === "all" || (state.pause.config.mode === "hours" && !!mockQuietStatus({ enabled: true, daysMask: state.pause.config.daysMask, start: state.pause.config.start, end: state.pause.config.end }, null, false).active) }),
  pause_save: ({ config }: { config: PauseConfig }) => {
    if (!["off", "all", "hours"].includes(config.mode)) throw "Pick off, all day, or set hours.";
    if (config.mode === "hours") {
      const err = quietError({ enabled: true, daysMask: config.daysMask, start: config.start, end: config.end });
      if (err) throw err.replace("Quiet hours need", "Pause hours need");
    }
    state.pause.config = clone(config);
    const s = handlers.pause_status!({});
    bus.emit("sanctum://pause", s);
    return s;
  },
  pause_answer: ({ goOn }: { goOn: boolean }) => {
    state.pause.log.push({ what: "discord.exe", kind: "app", outcome: goOn ? "went_on" : "turned_back", ts: Date.now() });
  },
  pause_summary: () => ({ paused: state.pause.log.length, turnedBack: state.pause.log.filter((l) => l.outcome === "turned_back").length }),
  break_start: ({ minutes, profileId, nextMinutes }: { minutes: number; profileId: number | null; nextMinutes: number }) => {
    if (state.session) throw "A break comes after the seal.";
    if (![5, 10, 15].includes(minutes)) throw "A break is 5, 10, or 15 minutes.";
    state.brk = { until: Date.now() + minutes * 60_000, minutes, profileId, nextMinutes };
    bus.emit("sanctum://break", clone(state.brk));
    return clone(state.brk);
  },
  break_end: () => {
    if (!state.brk) return;
    state.brk = null;
    bus.emit("sanctum://break", null);
  },
  break_status: () => (state.brk && state.brk.until > Date.now() ? clone(state.brk) : null),
  focus_prepare: ({ profileId, task }: { profileId: number; task: TaskLink | null }) => {
    const ended = Object.values(state.focus.ended)
      .filter((e) => e.leftOff)
      .sort((a, b) => b.endedAt - a.endedAt);
    const hit =
      (task && ended.find((e) => e.task?.kind === task.kind && e.task.id === task.id)) || ended.find((e) => e.profileId === profileId && !e.task) || null;
    return { plan: state.focus.plans[profileId] ?? null, leftOff: hit ? { text: hit.leftOff!, at: hit.endedAt } : null };
  },
  focus_set_plan: ({ profileId, plan }: { profileId: number; plan: string | null }) => {
    const line = focusLine(plan);
    if (line) state.focus.plans[profileId] = line;
    else delete state.focus.plans[profileId];
    return line;
  },
  focus_park_hotkey: () => null,
  focus_park: ({ text }: { text: string }) => {
    const title = focusLine(text);
    if (!title) throw "Write the thought first.";
    const t = handlers.save_todo!({ draft: { title, dueDate: todayKey(new Date(), state.settings.get("daily_reset_time") ?? "04:00"), dueTime: null, durationMin: null, profileId: null } }) as Todo;
    const stored = state.todos.find((x) => x.id === t.id)!;
    stored.parkedFrom = state.session?.id ?? null;
    bus.emit("sanctum://planner", null);
    return clone(stored);
  },
  focus_wrap: ({ sessionId, result, rating, leftOff }: { sessionId: number; result: SessionResult | null; rating: number | null; leftOff: string | null }) => {
    const e = state.focus.ended[sessionId];
    if (!e) throw "That session isn't finished.";
    if (result && !["done", "partly", "no"].includes(result)) throw "Pick Done, Partly, or No.";
    if (rating !== null && (rating < 1 || rating > 5)) throw "Rate focus from 1 to 5.";
    Object.assign(e, { result, rating, leftOff: focusLine(leftOff) });
  },
  start_session: ({ profileId, minutes, task }) => {
    if (state.session) throw "A session is already running.";
    if (!DURATIONS.includes(minutes)) throw "Focus length must be 15 minutes to 2 hours, in 15-minute steps.";
    const p = find(profileId);
    const now = Date.now();
    state.session = {
      id: state.nextId++,
      profileId: p.id,
      profileName: p.name,
      plannedMinutes: minutes,
      startedAt: now,
      endsAt: now + minutes * 60_000,
      remainingMs: minutes * 60_000,
      elapsedMs: 0,
      attempts: 0,
      sealedCount: state.distractions.length,
      broken: false,
      idle: false,
      task: task ? { ...task, title: task.title.trim() } : null,
      goal: null,
      plan: state.focus.plans[p.id] ?? null,
    };
    state.idleSince = null;
    state.idleTotal = 0;
    // Sealed apps close at the start.
    state.distractions.filter((d) => d.kind === "app").forEach((d) => state.running.delete(d.value));
    state.timer = setInterval(tick, 1000);
    bus.emit(EV.session, view());
    return view();
  },
  ladder_open: () => {
    const l = ladder();
    if (!l.third) l.partner = state.cloud.email && state.cloud.partner ? (state.cloud.partner.name ?? state.cloud.partner.email) : null;
    return ladderView();
  },
  ladder_view: () => {
    const l = ladder();
    const now = Date.now();
    if (l.approved) {
      const v = ladderView();
      endUnlocked();
      return { ...v, outcome: "approved" };
    }
    if (l.third?.kind === "partner" && now >= l.third.at + 30 * 60_000) refuse("expired", null);
    return ladderView();
  },
  ladder_reason: ({ reason }: { reason: string }) => {
    const l = ladder();
    if (l.level !== 1) throw "You already gave a reason.";
    if (reason.trim().length < 50) throw "Write at least 50 characters.";
    l.reason = reason.trim();
    l.waitStarted = Date.now();
    return ladderView();
  },
  ladder_continue: () => {
    const l = ladder();
    if (l.level !== 1 || l.waitStarted === null || Date.now() < l.waitStarted + 5 * 60_000) throw "The wait isn't over.";
    l.level = 2;
    l.paragraph = MOCK_PARAGRAPH;
    return ladderView();
  },
  ladder_retype: ({ text }: { text: string }) => {
    const l = ladder();
    if (l.level !== 2 || text.trim() !== l.paragraph) throw "Not an exact match. Check it and try again.";
    l.level = 3;
    return ladderView();
  },
  ladder_request: () => {
    const l = ladder();
    if (l.level !== 3) throw "Finish the earlier steps first.";
    if (l.retryAt && l.retryAt > Date.now()) throw `The next request opens in ${Math.ceil((l.retryAt - Date.now()) / 60_000)} min.`;
    l.outcome = null;
    l.note = null;
    // Solo, the session ends here (v0.1.3: no cooldown).
    if (!l.partner) {
      const view = ladderView();
      endUnlocked();
      return { ...view, stage: "solo", outcome: "approved" };
    }
    l.third = { kind: "partner", at: Date.now() };
    return ladderView();
  },
  ladder_finish_solo: () => {
    const l = ladder();
    if (l.third?.kind !== "solo" || Date.now() < l.third.at + 5 * 60_000) throw "The wait isn't over.";
    const view = ladderView();
    endUnlocked();
    return { ...view, outcome: "approved" };
  },
  ladder_cancel: () => {
    ladder().third = null;
  },
  emergency_unlock: ({ reason }: { reason: string }) => {
    const last = Number(state.settings.get("emergency_used_at") ?? 0);
    if (last && Date.now() < nextMidnight(last)) throw "The emergency unlock is back at midnight.";
    if (!reason.trim()) throw "Say what the emergency is.";
    endUnlocked();
    state.settings.set("emergency_used_at", String(Date.now()));
  },
  stats_overview: ({ from, to }: { from: string; to: string }) => statsOverview(from, to),
  // Every running seal counted live, overlap once: in the mock they all run up to now, so the
  // longest focus covers the others.
  focus_minutes_live: ({ since }: { since: number }) => {
    const now = Date.now();
    const done = state.finished.filter(([s]) => s >= since).reduce((a, [, ms]) => a + ms, 0);
    const here = state.session ? view().elapsedMs : 0;
    const there = freshRemote(now).map((r) => r.focusMs + (r.idle ? 0 : Math.max(0, now - r.readAt)));
    return Math.floor((done + Math.max(here, ...there, 0)) / 60_000);
  },
  focus_minutes_since: ({ since }) => {
    // Finished sessions only; the UI adds the running one from its ticks.
    const done = state.finished.filter(([s]) => s >= since).reduce((a, [, ms]) => a + ms, 0);
    return Math.floor(done / 60_000);
  },

  list_class_rules: () => clone(state.classRules),
  add_class_rule: ({ rule }: { rule: Pick<ClassRule, "matchKind" | "pattern" | "category"> }) => {
    let pattern = rule.pattern.trim();
    if (rule.matchKind === "exe") {
      pattern = pattern.toLowerCase();
      if (!pattern.endsWith(".exe")) throw `${pattern} is not an app name.`;
    } else if (rule.matchKind === "domain") {
      const d = normalizeDomain(pattern);
      if (!d) throw `${pattern} is not a site.`;
      pattern = d;
    }
    if (!pattern) throw "A rule needs a value.";
    const existing = state.classRules.find((r) => r.matchKind === rule.matchKind && r.pattern === pattern);
    if (existing) {
      existing.category = rule.category;
      existing.source = "user";
      return clone(existing);
    }
    const r: ClassRule = { id: state.nextId++, matchKind: rule.matchKind, pattern, category: rule.category, source: "user" };
    state.classRules.push(r);
    return clone(r);
  },
  set_class_rule_category: ({ id, category }: { id: number; category: Category }) => {
    const r = state.classRules.find((x) => x.id === id);
    if (r) {
      r.category = category;
      r.source = "user";
    }
  },
  remove_class_rule: ({ id }) => {
    state.classRules = state.classRules.filter((r) => r.id !== id);
  },
  activity_summary: () => clone(state.summary),

  list_routines: () => {
    // Like ON DELETE SET NULL: a counter whose tracker is gone is a plain routine.
    const ids = new Set((trackerHandlers.list_trackers({}) as { id: number }[]).map((t) => t.id));
    for (const r of state.routines) if (r.trackerId !== null && !ids.has(r.trackerId)) Object.assign(r, { trackerId: null, goalAmount: null });
    return clone([...state.routines].sort((a, b) => a.sort - b.sort || a.id - b.id));
  },
  save_routine: ({ draft }: { draft: RoutineDraft }) => {
    const title = draft.title.trim();
    if (!title) throw "Give it a name.";
    if (draft.daysMask < 1 || draft.daysMask > 127) throw "Pick at least one day.";
    const existing = draft.id !== undefined ? state.routines.find((r) => r.id === draft.id) : undefined;
    if (draft.id !== undefined && !existing) throw "That routine no longer exists.";
    const trackerId = draft.trackerId ?? null;
    if (trackerId !== null) {
      const tr = trackerHandlers.list_trackers({}) as { id: number; kind: string }[];
      const k = tr.find((x) => x.id === trackerId)?.kind;
      if (!k) throw "That tracker no longer exists.";
      if (k !== "number") throw "A counter needs a number tracker.";
      if (!(draft.goalAmount && draft.goalAmount > 0)) throw "Set a daily goal above zero.";
    }
    const sessionsPerDay = trackerId !== null ? 1 : Math.max(1, draft.sessionsPerDay ?? existing?.sessionsPerDay ?? 1);
    const r: Routine = {
      id: existing?.id ?? state.nextId++,
      sort: existing?.sort ?? state.routines.length,
      title,
      profileId: draft.profileId,
      active: draft.active,
      daysMask: draft.daysMask,
      time: draft.time,
      durationMin: draft.durationMin,
      onCalendar: draft.onCalendar ?? existing?.onCalendar ?? false,
      trackerId,
      goalAmount: trackerId !== null ? (draft.goalAmount ?? null) : null,
      noteMode: draft.noteMode ?? "optional",
      sessionsPerDay,
    };
    state.routines = [...state.routines.filter((x) => x.id !== r.id), r];
    return clone(r);
  },
  delete_routine: ({ id }) => {
    state.routines = state.routines.filter((r) => r.id !== id);
    state.checks = state.checks.filter((c) => c.routineId !== id);
  },
  list_routine_checks: ({ from, to }) => clone(state.checks.filter((c) => c.date >= from && c.date <= to)),
  set_routine_done: ({ id, date, done }) => {
    const target = (state.routines.find((r) => r.id === id)?.sessionsPerDay ?? 1);
    state.checks = state.checks.filter((c) => !(c.routineId === id && c.date === date));
    if (done) state.checks.push({ routineId: id, date, completed: target });
  },
  set_routine_progress: ({ id, date, completed }) => {
    const target = Math.max(1, state.routines.find((r) => r.id === id)?.sessionsPerDay ?? 1);
    const v = Math.max(0, Math.min(completed, target));
    state.checks = state.checks.filter((c) => !(c.routineId === id && c.date === date));
    if (v > 0) state.checks.push({ routineId: id, date, completed: v });
  },
  list_todos: ({ from, to }) => clone(state.todos.filter((t) => t.dueDate >= from && t.dueDate <= to).sort((a, b) => a.sort - b.sort || a.id - b.id)),
  save_todo: ({ draft }: { draft: TodoDraft }) => {
    const title = draft.title.trim();
    if (!title) throw "Give it a name.";
    const existing = draft.id !== undefined ? state.todos.find((t) => t.id === draft.id) : undefined;
    const sort = existing?.sort ?? Math.max(-1, ...state.todos.filter((x) => x.dueDate === draft.dueDate).map((x) => x.sort)) + 1;
    const undated = draft.undated ?? existing?.undated ?? false;
    const t: Todo = { ...draft, dueTime: undated ? null : draft.dueTime, id: existing?.id ?? state.nextId++, title, done: existing?.done ?? false, sort, undated };
    state.todos = [...state.todos.filter((x) => x.id !== t.id), t];
    return clone(t);
  },
  set_todo_done: ({ id, done }) => {
    const t = state.todos.find((x) => x.id === id);
    if (!t) throw "That item no longer exists.";
    t.done = done;
    return clone(t);
  },
  delete_todo: ({ id }) => {
    state.todos = state.todos.filter((t) => t.id !== id);
  },
  reorder_routines: ({ ids }: { ids: number[] }) => {
    ids.forEach((id, i) => {
      const r = state.routines.find((x) => x.id === id);
      if (r) r.sort = i;
    });
  },
  reorder_todos: ({ ids }: { ids: number[] }) => {
    ids.forEach((id, i) => {
      const t = state.todos.find((x) => x.id === id);
      if (t) t.sort = i;
    });
  },

  list_installed_apps: () => clone(SAMPLE_APPS),
  app_icon: () => null,
  launch_profile: ({ id }): LaunchReport => {
    const report: LaunchReport = { opened: [], focused: [], missing: [], failed: [] };
    for (const r of find(id).rules) {
      const label = r.label ?? r.value;
      if (r.kind === "launch_url") report.opened.push(label);
      else if (r.kind === "launch_app") {
        if (state.running.has(r.value)) report.focused.push(label);
        else if (r.path || SAMPLE_APPS.some((a) => a.exe === r.value)) report.opened.push(label);
        else report.missing.push(label);
      }
    }
    return report;
  },
};


// --- Google Calendar stand-in: a fake account with a few events around today ---

const MOCK_CALENDARS: GcalCalendar[] = [
  { id: "primary@example.com", summary: "Personal", primary: true, sanctum: false, writable: true, selected: true },
  { id: "sanctum@group.calendar", summary: "Sanctum", primary: false, sanctum: true, writable: true, selected: true },
  { id: "team@group.calendar", summary: "Team", primary: false, sanctum: false, writable: true, selected: false },
  { id: "holidays@group.calendar", summary: "Holidays", primary: false, sanctum: false, writable: false, selected: false },
];

function mockEvent(calendarId: string, eventId: string, title: string, date: string, time: string | null, durationMin: number | null, extra: Partial<CalEvent> = {}): CalEvent {
  const cal = MOCK_CALENDARS.find((c) => c.id === calendarId)!;
  const day = fromKey(date).getTime();
  const startMs = time ? day + minutesOf(time) * 60_000 : day;
  const endDate = extra.endDate ?? date;
  const endMs = time ? startMs + (durationMin ?? 60) * 60_000 : fromKey(addDays(endDate, 1)).getTime();
  return {
    calendarId,
    calendarName: cal.summary,
    eventId,
    title,
    date,
    endDate,
    time,
    durationMin: time ? durationMin ?? 60 : null,
    startMs,
    endMs,
    allDay: !time,
    attendees: 0,
    recurring: false,
    htmlLink: "https://calendar.google.com/calendar/event?eid=mock",
    writable: cal.writable,
    ...extra,
  };
}

function sampleEvents(): CalEvent[] {
  const t = todayKey();
  return [
    mockEvent("primary@example.com", "standup", "Team standup", t, "09:30", 15, { attendees: 4, recurring: true, seriesId: "standup-series" }),
    mockEvent("primary@example.com", "deep", "Deep work #focus", addDays(t, 1), "14:00", 90),
    mockEvent("primary@example.com", "dentist", "Dentist", addDays(t, 2), "16:00", 60),
    mockEvent("primary@example.com", "offsite", "Offsite", addDays(t, 3), null, null, { endDate: addDays(t, 4) }),
    mockEvent("team@group.calendar", "retro", "Sprint retro", addDays(t, 1), "11:00", 60, { attendees: 6 }),
  ];
}

function gcalStatus(): GcalStatus {
  const g = state.gcal;
  const lease = g.lease ?? { syncedBy: null, otherAccount: false, focusOff: false, unchecked: false };
  return { configured: true, connected: !!g.email, email: g.email, needsReconnect: false, syncing: false, connecting: false, lastSyncAt: g.lastSyncAt, error: null, ...lease };
}

function withCalendar(e: CalEvent): CalEvent {
  const cal = state.gcal.calendars.find((c) => c.id === e.calendarId);
  return { ...e, calendarName: cal?.summary ?? e.calendarName, writable: cal?.writable ?? false };
}

const gcalHandlers: Record<string, (a: any) => unknown> = {
  gcal_status: () => gcalStatus(),
  gcal_connect: () => {
    // Leftovers live in Google, so they outlast a sign-in.
    state.gcal = { email: "you@example.com", lastSyncAt: Date.now(), calendars: clone(MOCK_CALENDARS), events: sampleEvents(), leftovers: state.gcal.leftovers };
    bus.emit(EV.gcal, gcalStatus());
    return gcalStatus();
  },
  gcal_cancel_connect: () => undefined,
  gcal_disconnect: () => {
    state.gcal = { email: null, lastSyncAt: null, calendars: [], events: [], leftovers: state.gcal.leftovers };
    return gcalStatus();
  },
  gcal_remove_calendar: () => {
    if (state.gcal.lease?.syncedBy) throw `${state.gcal.lease.syncedBy} syncs your calendar. Remove it there.`;
    state.gcal.leftovers = [];
    return gcalHandlers.gcal_disconnect!({});
  },
  gcal_calendars: () => clone(state.gcal.calendars),
  gcal_leftovers: () => {
    if (!state.gcal.email) throw "Not connected to Google Calendar.";
    return clone(state.gcal.leftovers);
  },
  gcal_remove_leftovers: ({ ids }: { ids: string[] }) => {
    const before = state.gcal.leftovers.length;
    state.gcal.leftovers = state.gcal.leftovers.filter((l) => !ids.includes(l.id));
    return before - state.gcal.leftovers.length;
  },
  gcal_set_selected: ({ id, selected }) => {
    const c = state.gcal.calendars.find((x) => x.id === id);
    if (c) c.selected = selected;
  },
  gcal_events: ({ from, to }) => {
    const on = new Set(state.gcal.calendars.filter((c) => c.selected).map((c) => c.id));
    return clone(state.gcal.events.filter((e) => on.has(e.calendarId) && e.date <= to && e.endDate >= from).sort((a, b) => a.startMs - b.startMs));
  },
  gcal_sync_now: () => {
    if (state.gcal.email) state.gcal.lastSyncAt = Date.now();
  },
  gcal_save_event: ({ draft }: { draft: EventDraft }) => {
    const title = draft.title.trim();
    if (!title) throw "Give it a name.";
    if (!state.gcal.email) throw "Google Calendar is not connected.";
    if (draft.seriesId) {
      // The whole series: every occurrence takes the name, time, and length; days stay.
      state.gcal.events = state.gcal.events.map((x) =>
        x.calendarId === draft.calendarId && x.seriesId === draft.seriesId
          ? withCalendar(mockEvent(x.calendarId, x.eventId, title, x.date, draft.time, draft.durationMin, { recurring: true, seriesId: x.seriesId, attendees: x.attendees }))
          : x,
      );
      return;
    }
    const prev = state.gcal.events.find((e) => e.calendarId === draft.calendarId && e.eventId === draft.eventId);
    const e = withCalendar(
      mockEvent(draft.calendarId, draft.eventId ?? `ev${state.nextId++}`, title, draft.date, draft.time, draft.durationMin, {
        attendees: prev?.attendees ?? 0,
        recurring: prev?.recurring ?? false,
        seriesId: prev?.seriesId ?? null,
      }),
    );
    state.gcal.events = [...state.gcal.events.filter((x) => x !== prev), e];
  },
  gcal_delete_event: ({ calendarId, eventId, seriesId }) => {
    state.gcal.events = state.gcal.events.filter((e) => !(e.calendarId === calendarId && (seriesId ? e.seriesId === seriesId : e.eventId === eventId)));
  },
  gcal_open: () => undefined,
};

function guardStatus(): GuardStatus {
  const g = state.guard;
  const on = g.installed && !!state.session;
  const blocked = state.distractions.filter((d) => d.kind === "site" && !d.value.includes("/") && !d.allow.length).length;
  return { installed: g.installed, running: g.installed, hostsBlocked: on ? blocked : 0, restarts: g.restarts.length, lastRestartAt: g.restarts.at(-1) ?? null, outdated: g.installed && g.outdated, lastError: g.installed ? g.lastError : null };
}

function statsOverview(from: string, to: string): StatsOverview {
  const reset = state.settings.get("daily_reset_time") ?? "04:00";
  const today = todayKey(new Date(), reset);
  const goalMin = Number(state.settings.get("daily_goal_min")) || 120;
  const restMask = Number(state.settings.get("rest_days_mask")) || 0;
  const days: Record<string, Required<MockDay> & { sessions: number }> = {};
  const day = (k: string) => (days[k] ??= { focusMin: 0, brokenAt: null, attempts: 0, productiveMin: 0, distractingMin: 0, sessions: 0 });
  for (const [k, d] of Object.entries(state.statsDays)) Object.assign(day(k), { ...d, brokenAt: d.brokenAt ?? null, sessions: d.focusMin ? 1 : 0 });
  for (const [start, ms] of state.finished) {
    const d = day(todayKey(new Date(start), reset));
    d.focusMin += Math.floor(ms / 60_000);
    d.sessions += 1;
  }
  if (state.session) {
    const d = day(today);
    d.focusMin += Math.floor(view().elapsedMs / 60_000);
    d.attempts += state.session.attempts;
    d.sessions += 1;
  }
  const keys = Object.keys(days).filter((k) => days[k]!.sessions > 0).sort();
  const started = keys[0] ?? null;
  const statusOf = (k: string): DayStatus => {
    const d = days[k];
    const rest = (restMask & (1 << fromKey(k).getDay())) !== 0;
    const when = k < today ? -1 : k === today ? 0 : 1;
    return dayStatus(d?.focusMin ?? 0, !!d?.brokenAt, rest, goalMin, when, started === null || k < started);
  };
  const history: DayStatus[] = [];
  for (let k = [started ?? from, from].sort()[0]!; k <= today; k = addDays(k, 1)) history.push(statusOf(k));
  const [currentStreak, longestStreak] = streaks(history);
  const atRisk = currentStreak > 0 && streakAtRisk(history);
  const list: StatsOverview["days"] = [];
  for (let k = from; k <= to; k = addDays(k, 1)) {
    const d = days[k];
    list.push({
      date: k,
      status: statusOf(k),
      focusMin: d?.focusMin ?? 0,
      sessions: d?.sessions ?? 0,
      attempts: d?.attempts ?? 0,
      brokenAt: d?.brokenAt ?? null,
      productiveMin: d?.productiveMin ?? 0,
      distractingMin: d?.distractingMin ?? 0,
    });
  }
  const sum = (f: (x: (typeof list)[number]) => number) => list.reduce((a, x) => a + f(x), 0);
  const count = (s: DayStatus) => list.filter((x) => x.status === s).length;
  const productiveMin = sum((x) => x.productiveMin);
  const distractingMin = sum((x) => x.distractingMin);
  return {
    from,
    to,
    goalMin,
    restMask,
    currentStreak,
    longestStreak,
    streakAtRisk: atRisk,
    days: list,
    kept: count("kept"),
    broken: count("broken"),
    missed: count("missed"),
    focusMin: sum((x) => x.focusMin),
    attempts: sum((x) => x.attempts),
    tempted: clone(state.tempted),
    productiveMin,
    neutralMin: Math.round(productiveMin * 0.4),
    distractingMin,
    idleMin: Math.round(productiveMin * 0.15),
  };
}

const MOCK_PARAGRAPH = "I set this time aside when my head was clear. Leaving now trades that plan for a feeling that will pass in minutes.";

interface MockLadder {
  sessionId: number;
  level: 1 | 2 | 3;
  reason: string | null;
  waitStarted: number | null;
  paragraph: string | null;
  third: { kind: "partner" | "solo"; at: number } | null;
  outcome: LadderView["outcome"];
  note: string | null;
  retryAt: number | null;
  partner: string | null;
  /** The partner approved; the next view ends the session, as the real poll does. */
  approved?: boolean;
}

function ladder(): MockLadder {
  if (!state.session) throw "No session is running.";
  if (mockLadder?.sessionId !== state.session.id) {
    mockLadder = { sessionId: state.session.id, level: 1, reason: null, waitStarted: null, paragraph: null, third: null, outcome: null, note: null, retryAt: null, partner: null };
  }
  return mockLadder;
}

function refuse(outcome: "denied" | "expired", note: string | null) {
  const l = mockLadder!;
  Object.assign(l, { third: null, outcome, note, retryAt: Date.now() + 15 * 60_000, level: 2, paragraph: MOCK_PARAGRAPH });
}

function ladderView(): LadderView {
  const l = mockLadder!;
  const now = Date.now();
  const last = Number(state.settings.get("emergency_used_at") ?? 0);
  return {
    level: l.level,
    reason: l.reason,
    waitLeftMs: l.waitStarted === null ? null : Math.max(0, l.waitStarted + 5 * 60_000 - now),
    paragraph: l.paragraph,
    stage: l.third?.kind ?? "none",
    partner: l.partner,
    expiresAt: l.third?.kind === "partner" ? l.third.at + 30 * 60_000 : null,
    requestedAt: l.third?.kind === "partner" ? l.third.at : null,
    soloLeftMs: l.third?.kind === "solo" ? Math.max(0, l.third.at + 5 * 60_000 - now) : null,
    outcome: l.outcome,
    note: l.note,
    retryAt: l.retryAt && l.retryAt > now ? l.retryAt : null,
    notice: null,
    emergencyNextAt: last && now < nextMidnight(last) ? nextMidnight(last) : null,
  };
}

function endUnlocked() {
  finishSession();
  mockLadder = null;
  bus.emit(EV.session, null);
}

/** The other devices' seals still running at `now` (live_seal::fresh). */
function freshRemote(now: number): RemoteSeal[] {
  const left = (r: RemoteSeal) => (r.idle ? r.remainingMs : r.remainingMs - Math.max(0, now - r.readAt));
  return state.devices.remote.filter((r) => now - r.writtenAt <= 3 * 60_000 && left(r) > 0).sort((a, b) => left(b) - left(a));
}

function view(): SessionView {
  const s = state.session!;
  const now = Date.now();
  const endsAt = s.endsAt + state.idleTotal + (state.idleSince !== null ? now - state.idleSince : 0);
  const remainingMs = Math.max(0, endsAt - now);
  return { ...s, endsAt, remainingMs, elapsedMs: s.plannedMinutes * 60_000 - remainingMs, idle: state.idleSince !== null };
}

/** Mirrors focus::line: trimmed, whitespace folded, at most 200 characters; empty is null. */
function focusLine(s: string | null | undefined): string | null {
  const t = (s ?? "").split(/\s+/).filter(Boolean).join(" ").slice(0, 200);
  return t || null;
}

function finishSession() {
  const s = state.session;
  if (!s) return;
  state.focus.ended[s.id] = { profileId: s.profileId, task: s.task ?? null, endedAt: Date.now(), result: null, rating: null, leftOff: null };
  if (state.timer) clearInterval(state.timer);
  state.finished.push([s.startedAt, view().elapsedMs]);
  state.session = null;
  state.timer = null;
}

function tick() {
  const s = state.session;
  if (!s) return;
  const v = view();
  if (v.remainingMs > 0) return bus.emit(EV.tick, v);
  const held: HeldStats = {
    sessionId: s.id,
    profileId: s.profileId,
    profileName: s.profileName,
    plannedMinutes: s.plannedMinutes,
    focusMinutes: s.plannedMinutes,
    attempts: s.attempts,
    broken: s.broken,
    task: s.task ?? null,
    goal: s.goal ?? null,
    broke: s.broken ? brokeOf(s) : null,
  };
  finishSession();
  bus.emit(EV.session, null);
  bus.emit(EV.held, held);
}

/** Dev/test helpers: jump the running session forward, simulate a blocked launch, or go idle. */
/** The first break of a seal, like session::first_break: what broke it and how far in. */
const firstBreak = new WeakMap<object, { kind: string; afterMin: number }>();
function brokeOf(s: { plannedMinutes: number }) {
  // A seal broken some other way (a reboot found at startup) reads as killed halfway.
  return firstBreak.get(s) ?? { kind: "killed", afterMin: Math.floor(s.plannedMinutes / 2) };
}

export const mockControls = {
  ...trackerControls,
  ...insightControls,
  /** The account on an address, as the mock server holds it. */
  account(email: string): MockAccount | undefined {
    return state.accounts.get(email.trim().toLowerCase());
  },
  /** The last code emailed to an address, as if read from the inbox. */
  emailedCode(email: string): string | null {
    return state.accounts.get(email.trim().toLowerCase())?.code?.digits ?? null;
  },
  accountCount(): number {
    return state.accounts.size;
  },
  /** Another PC on the account's device list. `needsCode`: it hasn't published a key yet. */
  otherPc(name: string, needsCode = false, lastSeenAt = "2026-12-02T08:00:00Z") {
    const id = (state.devices.others.length + 1).toString(16).padStart(32, "a");
    state.devices.others.push({ id, name, lastSeenAt, needsCode });
    return id;
  },
  /** Turns sync on here, as if this PC joined (signed in already). */
  syncing(legacyRecovery = false) {
    state.devices.syncing = true;
    state.devices.accountSyncs = true;
    state.devices.legacyRecovery = legacyRecovery;
  },
  /** The sync loop's status changes, as Rust would report it. */
  /** Who holds the calendar lease, as this device sees it (3.5d). */
  gcalLease(patch: Partial<{ syncedBy: string | null; otherAccount: boolean; focusOff: boolean; unchecked: boolean }>) {
    state.gcal.lease = { syncedBy: null, otherAccount: false, focusOff: false, unchecked: false, ...state.gcal.lease, ...patch };
    bus.emit(EV.gcal, gcalStatus());
  },
  /** Another device's seal, as the next sync pass would read it (3.5f). Returns the list. */
  remoteSeal(deviceName: string, patch: Partial<RemoteSeal> = {}): RemoteSeal[] {
    const now = Date.now();
    const seal: RemoteSeal = {
      deviceId: (state.devices.remote.length + 1).toString(16).padStart(32, "b"),
      deviceName,
      syncId: `remote-${state.devices.remote.length + 1}`,
      profileName: "Deep work",
      startedAt: now - 20 * 60_000,
      remainingMs: 40 * 60_000,
      focusMs: 20 * 60_000,
      idle: false,
      readAt: now,
      writtenAt: now,
      ...patch,
    };
    state.devices.remote = [...state.devices.remote.filter((r) => r.deviceId !== seal.deviceId), seal];
    bus.emit("sanctum://remote-seals", clone(freshRemote(now)));
    return clone(state.devices.remote);
  },
  /** The other devices' seals ended (or went stale). */
  remoteSealsClear() {
    state.devices.remote = [];
    bus.emit("sanctum://remote-seals", []);
  },
  syncStatus(patch: Partial<SyncStatus>) {
    state.devices.sync = { ...state.devices.sync, ...patch };
    bus.emit("sanctum://sync-status", clone(state.devices.sync));
  },
  /** The partner answers the pending unlock request. */
  partnerAnswers(approve: boolean, note: string | null = null) {
    if (mockLadder?.third?.kind !== "partner") return;
    if (approve) mockLadder.approved = true;
    else refuse("denied", note);
  },
  /** Someone accepted the invite. */
  partnerJoins(email = "friend@example.com", name: string | null = "Alex") {
    state.cloud.partner = { email, name, status: "active", since: new Date().toISOString() };
    state.cloud.invite = null;
    bus.emit(EV.cloud, null);
  },
  /** Per-day history for Stats: date key -> focus, a broken seal, attempts, activity. */
  statsDays(days: Record<string, MockDay>, tempted: MockState["tempted"] = []) {
    Object.assign(state.statsDays, days);
    state.tempted = tempted;
  },
  /** Google Calendar, connected as `email`, can or can't be reached (Start over stops if not). */
  gcalAccount(email: string | null, unreachable = false) {
    state.gcal.email = email;
    state.gcal.unreachable = unreachable;
  },
  /** Events Sanctum made on its calendar that nothing links to (Setup's Clean up). */
  gcalLeftovers(list: GcalLeftover[]) {
    state.gcal.leftovers = list;
  },
  /** Tampering breaks the running seal (clock, guard, extension). */
  tamper(kind: "clock" | "guard" | "extension", detail: string) {
    if (!state.session || state.session.broken) return;
    state.session.broken = true;
    firstBreak.set(state.session, { kind, afterMin: Math.floor(view().elapsedMs / 60_000) });
    bus.emit(EV.tick, view());
    bus.emit("sanctum://tamper", { kind, detail });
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
    const b = state.browsers.browsers.find((x) => x.exe === exe);
    if (!b) return;
    Object.assign(b, patch, patch.connected ? { version: "0.1.0" } : patch.connected === false ? { version: null, incognito: null } : {});
    bus.emit(EV.browser, null);
  },
  /** A meeting with other people running now, on the connected calendar (In event state). */
  meetingNow(minutesLeft = 30, title = "Mock interview") {
    if (!state.gcal.email) gcalHandlers.gcal_connect!({});
    const now = Date.now();
    const start = new Date(now - 10 * 60_000);
    const time = `${String(start.getHours()).padStart(2, "0")}:${String(start.getMinutes()).padStart(2, "0")}`;
    const e = mockEvent("primary@example.com", `meeting${state.nextId++}`, title, todayKey(start, "00:00"), time, 10 + minutesLeft, { attendees: 2 });
    state.gcal.events.push({ ...e, startMs: now - 10 * 60_000, endMs: now + minutesLeft * 60_000 });
    bus.emit(EV.gcal, gcalStatus());
  },
  /** Suggestions from your own history, for Stats and the focus row. */
  suggestions(list: Suggestion[]) {
    state.review.suggestions = list;
  },
  /** What the Monday card saved. */
  reviewState: () => state.review,
  /** The break after a seal runs out ("Next block?"). */
  breakOver() {
    const b = state.brk;
    if (!b) return;
    state.brk = null;
    bus.emit("sanctum://break", null);
    bus.emit("sanctum://break-over", b);
  },
  /** Pause mode answers, for Stats. */
  pauseLog(entries: MockState["pause"]["log"]) {
    state.pause.log.push(...entries);
  },
  /** Idle since `ms` ago (the countdown pauses). */
  goIdle(ms = 3 * 60_000) {
    if (!state.session || state.idleSince !== null) return;
    state.idleSince = Date.now() - ms;
    bus.emit(EV.tick, view());
  },
  /** Input resumed: the idle stretch extends the seal, then "Welcome back". */
  comeBack(title = "graph.py - Visual Studio Code") {
    if (!state.session || state.idleSince === null) return;
    const idleMs = Date.now() - state.idleSince;
    state.idleTotal += idleMs;
    state.idleSince = null;
    const v = view();
    bus.emit(EV.tick, v);
    bus.emit(EV.intercept, {
      kind: "welcome",
      label: "Visual Studio Code",
      attempts: v.attempts,
      profileName: v.profileName,
      elapsedMs: v.elapsedMs,
      remainingMs: v.remainingMs,
      backTo: null,
      keyword: null,
      title,
      idleMs,
      endsAt: v.endsAt,
    } satisfies Intercept);
  },
  /** Stops (or restarts) the running session's one-second tick, for the README recordings. */
  pauseTicks(paused: boolean) {
    if (paused) {
      if (state.timer) clearInterval(state.timer);
      state.timer = null;
    } else if (state.session && !state.timer) state.timer = setInterval(tick, 1000);
  },
  fastForward(ms: number) {
    if (!state.session) return;
    state.session.startedAt -= ms;
    state.session.endsAt -= ms;
    tick();
  },
  block(label = "Discord", kind: Intercept["kind"] = "app") {
    // Without a session (e.g. previewing #/intercept on its own), use sample numbers.
    if (state.session) state.session.attempts += 1;
    const v = state.session
      ? view()
      : { attempts: 3, profileName: "Deep Work", elapsedMs: 18 * 60_000, remainingMs: 72 * 60_000 + 14_000 };
    bus.emit(EV.intercept, {
      kind,
      label,
      attempts: v.attempts,
      profileName: v.profileName,
      elapsedMs: v.elapsedMs,
      remainingMs: v.remainingMs,
      backTo: "Figma",
      keyword: kind === "title" ? "shorts" : null,
      // Pause mode's card counts down to Go on; a park card times out like a real one.
      endsAt: kind === "pause" || kind === "park" ? Date.now() + 5_000 : undefined,
    } satisfies Intercept);
    if (state.session) bus.emit(EV.tick, v);
  },
};

if (import.meta.env.DEV && typeof window !== "undefined") {
  (window as unknown as { __sanctumMock: typeof mockControls }).__sanctumMock = mockControls;
}

export async function mockInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const h = handlers[cmd] ?? gcalHandlers[cmd] ?? trackerHandlers[cmd] ?? insightHandlers[cmd];
  // Window and tray commands have nothing to do outside Tauri.
  if (!h) return undefined as T;
  return h(args ?? {}) as T;
}
