// Shapes shared with the Rust backend (src-tauri/src/profiles.rs, apps.rs, launcher.rs).

/** What a profile opens. What gets sealed is the one Distractions list. */
export type RuleKind = "launch_app" | "launch_url";

export interface Rule {
  id: number;
  profileId: number;
  kind: RuleKind;
  /** launch_app: lowercase exe name. launch_url: absolute URL. */
  value: string;
  label: string | null;
  /** launch_app: last known launch target (.lnk or .exe). */
  path: string | null;
}

/** One entry in the Distractions list (src-tauri/src/distractions.rs): blocked in every seal, counted as distracting. */
export type DistractionKind = "app" | "site" | "keyword";

export interface Distraction {
  id: number;
  kind: DistractionKind;
  /** app: lowercase exe. site: bare host plus optional path. keyword: lowercase text. */
  value: string;
  label: string | null;
  /** app: where it was found, for its icon. */
  path: string | null;
  /** site: pages that stay open ("youtube.com/@mitocw"). */
  allow: { id: number; prefix: string }[];
}

export interface NewDistraction {
  /** "auto" works it out from the text. */
  kind: DistractionKind | "auto";
  value: string;
  label?: string | null;
  path?: string | null;
}

export interface DistractionSuggestion {
  kind: DistractionKind;
  value: string;
  label: string;
  /** Minutes in front over the last week; null for the common distractions. */
  minutes: number | null;
}

/** Setup > Browser Extension (src-tauri/src/browser.rs). */
export interface BrowserInfo {
  name: string;
  exe: string;
  installed: boolean;
  /** The bridge is registered with this browser. */
  registered: boolean;
  connected: boolean;
  version: string | null;
  /** Allowed in private windows. Null until the extension says hello. */
  incognito: boolean | null;
  /** Running without its extension during a seal that needs it. */
  missing: boolean;
}

export interface BrowserStatus {
  extensionDir: string;
  extensionId: string;
  browsers: BrowserInfo[];
}

export interface Profile {
  id: number;
  name: string;
  defaultMinutes: number;
  workTypes: string[];
  createdAt: number;
  rules: Rule[];
}

export interface NewRule {
  kind: RuleKind;
  value: string;
  label?: string | null;
  path?: string | null;
}

export interface ProfileDraft {
  name: string;
  defaultMinutes?: number;
  workTypes?: string[];
  rules?: NewRule[];
}

export interface ProfilePatch {
  name?: string;
  defaultMinutes?: number;
}

export interface InstalledApp {
  name: string;
  /** Lowercase exe name. */
  exe: string;
  /** .lnk or .exe to open. Also used for the icon. */
  launch: string;
  /** Has a window open right now. */
  running: boolean;
}

export interface LaunchReport {
  opened: string[];
  focused: string[];
  missing: string[];
  failed: string[];
}

/** Quiet hours (src-tauri/src/quiet.rs): the Distractions list blocked on a schedule. */
export interface QuietConfig {
  enabled: boolean;
  /** Bit 0 = Sunday ... bit 6 = Saturday: the days a window starts on. */
  daysMask: number;
  /** 'HH:MM'. An end at or before the start runs past midnight. */
  start: string;
  end: string;
}

export interface QuietStatus {
  config: QuietConfig;
  /** Inside a window, paused or not. */
  active: boolean;
  /** Blocking now. */
  on: boolean;
  endsAt: number | null;
  pausedUntil: number | null;
}

/** An export or backup under Documents\Sanctum (src-tauri/src/backup.rs). */
export interface FileInfo {
  name: string;
  path: string;
  bytes: number;
  modifiedAt: number;
}

/** Windows Do Not Disturb while sealed (src-tauri/src/dnd.rs). */
export interface DndStatus {
  /** Also during quiet hours (v0.3.1). */
  quiet?: boolean;
  enabled: boolean;
  /** The internal switch can be read on this Windows. */
  supported: boolean;
  /** Sanctum has it on right now. */
  active: boolean;
}

/** The Today task a session is for (src-tauri/src/session.rs TaskLink). */
export interface TaskLink {
  kind: "todo" | "routine";
  id: number;
  /** 'YYYY-MM-DD': the routine's day, or the item's due date. */
  date: string;
  title: string;
}

/** A running focus session (src-tauri/src/session.rs). */
export interface SessionView {
  id: number;
  profileId: number | null;
  profileName: string;
  plannedMinutes: number;
  startedAt: number;
  endsAt: number;
  remainingMs: number;
  elapsedMs: number;
  attempts: number;
  /** Enforced app and keyword rules. */
  sealedCount: number;
  /** Sanctum was down for more than a minute; the session can't finish as completed. */
  broken: boolean;
  /** Idle right now: the countdown is paused and the end moves later (SPEC 4.8). */
  idle: boolean;
  task?: TaskLink | null;
  /** What will be done (v0.3.1). */
  goal?: string | null;
  /** "If I'm tempted, I'll …": the blank, shown on every catch (v0.3.1). */
  plan?: string | null;
}

/** What the focus row prefills (v0.3.1, src-tauri/src/focus.rs). */
export interface FocusPrep {
  /** The profile's last if-then plan. */
  plan: string | null;
  /** Where you left off last time, on this task or in this profile. */
  leftOff: { text: string; at: number } | null;
}

export type SessionResult = "done" | "partly" | "no";

/** Pause mode (v0.3.1, src-tauri/src/pause.rs): outside seals, flagged apps and sites ask first. */
export interface PauseConfig {
  mode: "off" | "all" | "hours";
  daysMask: number;
  start: string;
  end: string;
}
export interface PauseStatus {
  config: PauseConfig;
  /** Asking right now. */
  on: boolean;
}
export interface PauseSummary {
  paused: number;
  turnedBack: number;
}

/** The week's focus target (v0.3.1, src-tauri/src/review.rs). */
export interface WeekTarget {
  /** This week's Monday. */
  week: string;
  targetMin: number;
  /** Not set by you: the average of the last four weeks (or the daily goal x 5). */
  isDefault: boolean;
  focusMin: number;
}

/** Suggestions from your own history (v0.3.1). */
export type Suggestion =
  | { kind: "length"; line: string; profileId: number | null; minutes: number }
  | { kind: "hours"; line: string; start: string; end: string; profileId: number | null }
  | { kind: "tempted"; line: string; what: string; afterMin: number };

/** A break after a seal (v0.3.1): the Distractions list stays blocked until it ends. */
export interface BreakView {
  until: number;
  minutes: number;
  profileId: number | null;
  /** The length "Next block?" offers. */
  nextMinutes: number;
}

/** What broke a seal and how far in (v0.3.1): the tamper kind and minutes into the seal. */
export interface Broke {
  kind: "clock" | "guard" | "extension" | "shutdown" | "killed" | "closed" | string;
  afterMin: number;
}

/** Shown on the Sanctum held page when a session completes. */
/** Start with Windows (v0.1.4): Windows' own startup entry and its on/off switch. */
export interface StartupStatus {
  enabled: boolean;
  registered: boolean;
}

export interface HeldStats {
  sessionId: number;
  profileId: number | null;
  profileName: string;
  plannedMinutes: number;
  focusMinutes: number;
  attempts: number;
  broken: boolean;
  /** The task the session was for; the held page offers to check it off. */
  task?: TaskLink | null;
  /** What it was meant to get done (v0.3.1). */
  goal?: string | null;
  /** What broke it, for a broken seal (v0.3.1). */
  broke?: Broke | null;
}

/** Payload for the intercept window (src-tauri/src/engine.rs). */
export interface Intercept {
  /** "app" / "allowlist": sealed-app overlay. "title": corner nudge. "welcome": back from idle. */
  kind: "app" | "allowlist" | "title" | "welcome" | "quiet" | "park" | "pause";
  label: string;
  attempts: number;
  profileName: string;
  elapsedMs: number;
  remainingMs: number;
  backTo: string | null;
  keyword: string | null;
  /** "welcome": the window you were on when idle began. */
  title?: string | null;
  idleMs?: number | null;
  /** "welcome": the seal's end after the idle extension. */
  endsAt?: number | null;
  /** The seal's if-then plan, shown on every catch (v0.3.1). */
  plan?: string | null;
}

export type Category = "productive" | "neutral" | "distracting";
export const CATEGORIES: readonly Category[] = ["productive", "neutral", "distracting"];

/** Activity classification rule (src-tauri/src/classify.rs). */
export interface ClassRule {
  id: number;
  matchKind: "exe" | "title" | "domain";
  pattern: string;
  category: Category;
  /** "catalog": seeded default. "user": added or changed in Setup. */
  source: "catalog" | "user";
}

export interface ActivitySummary {
  productiveMin: number;
  neutralMin: number;
  distractingMin: number;
  idleMin: number;
}

/** A recurring item (src-tauri/src/planner.rs). */
export interface Routine {
  id: number;
  title: string;
  sort: number;
  profileId: number | null;
  active: boolean;
  /** Bit 0 = Sunday ... bit 6 = Saturday (Date.getDay order). 127 = every day. */
  daysMask: number;
  /** "HH:MM", or null for anytime. */
  time: string | null;
  durationMin: number | null;
  /** On Google Calendar. Off until you turn it on (v0.3.2). */
  onCalendar: boolean;
  /** A counter (v0.1.4): the number tracker its amounts go to. Null for a checkbox routine. */
  trackerId: number | null;
  /** A counter's daily goal, in the tracker's unit. */
  goalAmount: number | null;
  /** Whether each counter entry asks for a note. */
  noteMode: NoteMode;
  /** Daily sessions required for non-counter checkbox routines (default 1). */
  sessionsPerDay: number;
}

export type NoteMode = "required" | "optional" | "off";

/** Counter fields left out make a plain checkbox routine. */
export type RoutineDraft = Omit<Routine, "id" | "sort" | "trackerId" | "goalAmount" | "noteMode" | "onCalendar" | "sessionsPerDay"> & {
  id?: number;
  /** Left out, an edit keeps what the routine had, and a new routine starts off. */
  onCalendar?: boolean;
  trackerId?: number | null;
  goalAmount?: number | null;
  noteMode?: NoteMode;
  /** Non-counter checkbox routines only (default 1). */
  sessionsPerDay?: number;
};

/** A one-time item on a date. */
export interface Todo {
  id: number;
  title: string;
  /** "YYYY-MM-DD" */
  dueDate: string;
  dueTime: string | null;
  durationMin: number | null;
  profileId: number | null;
  done: boolean;
  /** Order among the day's untimed items (Home's drag order). */
  sort: number;
  /** Pending: no day yet, parked on the week whose Monday is `dueDate`. */
  undated: boolean;
  /** A thought parked mid-seal (v0.3.1): the session it came from. */
  parkedFrom?: number | null;
}

/** `undated`: true parks it on a week (Pending), false gives it its day, left out keeps it as is. */
export type TodoDraft = Omit<Todo, "id" | "done" | "sort" | "undated"> & { id?: number; undated?: boolean };

export interface RoutineCheck {
  routineId: number;
  date: string;
  /** Completed sessions for the day (0..routine.sessionsPerDay). */
  completed: number;
}

/** Google Calendar connection (src-tauri/src/gcal/mod.rs). */
export interface GcalStatus {
  /** Built with an OAuth client (src-tauri/.env). */
  configured: boolean;
  connected: boolean;
  email: string | null;
  /** The sign-in expired (every 7 days while the Google app is in Testing). */
  needsReconnect: boolean;
  syncing: boolean;
  connecting: boolean;
  lastSyncAt: number | null;
  error: string | null;
  /** Another of your devices writes to Google (it holds the calendar lease): its name. */
  syncedBy: string | null;
  /** This device's Google account isn't the one your other devices sync with. */
  otherAccount: boolean;
  /** Focus and planning doesn't sync: only this device's items reach Google, and Clean up waits. */
  focusOff: boolean;
  /** Couldn't check which device writes to Google (offline, signed out): this one only reads for now. */
  unchecked: boolean;
}

/** An event Sanctum made on its calendar that nothing in Sanctum links to anymore (2026-11-30). */
export interface GcalLeftover {
  id: string;
  title: string;
  /** Local start: "YYYY-MM-DD", and "HH:MM" unless all-day. */
  date: string | null;
  time: string | null;
  repeats: boolean;
}

export interface GcalCalendar {
  id: string;
  summary: string;
  primary: boolean;
  /** Sanctum's own calendar, where timed items and chosen routines go. */
  sanctum: boolean;
  writable: boolean;
  /** Shown in Sanctum. */
  selected: boolean;
}

/** One occurrence of an event on a selected calendar. Dates and times are local. */
export interface CalEvent {
  calendarId: string;
  calendarName: string;
  eventId: string;
  title: string;
  date: string;
  /** Last day it covers (inclusive). */
  endDate: string;
  /** "HH:MM", null when all-day. */
  time: string | null;
  durationMin: number | null;
  startMs: number;
  endMs: number;
  allDay: boolean;
  /** Other people invited (not you, not rooms). */
  attendees: number;
  recurring: boolean;
  /** The recurring series this occurrence belongs to (filled in by the next sync). */
  seriesId?: string | null;
  htmlLink: string | null;
  writable: boolean;
}

export interface EventDraft {
  calendarId: string;
  eventId?: string;
  title: string;
  date: string;
  /** null = all day. */
  time: string | null;
  durationMin: number | null;
  /** Edit every occurrence of this series (the date stays with the series). */
  seriesId?: string | null;
}

/** Stats tab (src-tauri/src/stats.rs). */
export type DayStatus = "none" | "kept" | "missed" | "broken" | "rest" | "today" | "future";

export interface DayStat {
  /** YYYY-MM-DD, a planner day (it starts at the daily reset time). */
  date: string;
  status: DayStatus;
  focusMin: number;
  sessions: number;
  attempts: number;
  brokenAt: number | null;
  productiveMin: number;
  distractingMin: number;
}

export interface Tempted {
  /** Exe, site, or “keyword”. */
  what: string;
  kind: string;
  count: number;
}

/** Stats › Sessions (v0.3): a finished session. */
export type SessionOutcome = "completed" | "unlocked_early" | "broken";

export interface SessionRow {
  id: number;
  profileId: number | null;
  profileName: string;
  startedAt: number;
  endedAt: number;
  plannedMin: number;
  focusMin: number;
  idleMin: number;
  outcome: SessionOutcome;
  attempts: number;
  task: string | null;
  /** The seal's intent and how it went (v0.3.1). */
  goal?: string | null;
  plan?: string | null;
  result?: SessionResult | null;
  focusRating?: number | null;
  leftOff?: string | null;
}

export interface SessionDetail {
  session: SessionRow;
  blocked: { what: string; kind: string; count: number }[];
  unlocks: { at: number; what: string }[];
  tamper: { at: number; what: string }[];
}

/** Stats › Activity (v0.3): time in one app or on one site. */
export interface Usage {
  kind: "exe" | "domain";
  key: string;
  seconds: number;
  category: Category;
}

export interface ActivityView {
  apps: Usage[];
  sites: Usage[];
}

/** Stats › Day (v0.3). */
export interface DayView {
  date: string;
  hasActivity: boolean;
  blocks: { start: number; end: number; category: Category; label: string }[];
  sessions: { id: number; start: number; end: number; profileName: string; outcome: SessionOutcome }[];
  top: Usage[];
}

/** The Monday recap (v0.3): last week against the one before. */
export interface Recap {
  week: string;
  focusMin: number;
  previousFocusMin: number;
  kept: number;
  broken: number;
  days: number;
  bestDay: string | null;
  bestDayMin: number;
  mostTempting: string | null;
  sessions: number;
  /** The week's seven days, Monday first, for the week strip. Older builds leave it out. */
  daily?: Pick<DayStat, "date" | "status" | "focusMin">[];
}

export interface StatsOverview {
  from: string;
  to: string;
  goalMin: number;
  restMask: number;
  currentStreak: number;
  longestStreak: number;
  /** Yesterday was missed: one more miss resets the streak (never miss twice, v0.3.1). */
  streakAtRisk: boolean;
  days: DayStat[];
  kept: number;
  broken: number;
  missed: number;
  focusMin: number;
  attempts: number;
  tempted: Tempted[];
  productiveMin: number;
  neutralMin: number;
  distractingMin: number;
  idleMin: number;
}

/** The optional Sanctum account (src-tauri/src/cloud.rs, SPEC 4.6). */
/** A PC on the account (Setup › Devices, sync phase 2). */
export interface SyncDevice {
  id: string;
  name: string;
  createdAt: string;
  lastSeenAt: string;
  /** Removing another PC now would leave this one to join again with a code (no key published yet). */
  needsCode: boolean;
}

/** What Setup shows about sync on this PC (live_run.rs Status, decided 2026-12-02). */
/**
 * Another device's seal, as this device shows it (live_seal.rs, plan 3.5f). Every time is on this
 * device's clock: a skewed clock on either side doesn't move the countdown. Show only.
 */
export interface RemoteSeal {
  deviceId: string;
  deviceName: string;
  syncId: string;
  profileName: string;
  startedAt: number;
  /** Time left when this device read the note; idle holds it still. */
  remainingMs: number;
  /** Focus so far when this device read the note. */
  focusMs: number;
  idle: boolean;
  readAt: number;
  /** When the note was written. Not refreshed in 3 minutes, it's ignored. */
  writtenAt: number;
}

export interface SyncStatus {
  lastSyncedAt: number | null;
  /** Changes from other PCs waiting for this PC's seal or quiet window to end. */
  held: number;
  /** Sync can't go on until you act (sign in again, catch up, join again): the sidebar shows a dot. */
  needsYou: string | null;
  /** A passing problem, such as being offline; the next pass tries again. */
  error: string | null;
  /** Away past compaction: nothing syncs until this PC catches up. */
  catchUp: boolean;
  /** Batches from other devices this one couldn't open and skipped, since Sanctum started. */
  skipped: number;
}

/** After removing a PC. */
export interface RemovedPc {
  /** A vault made before key pairs gets a new recovery key with its first removal, shown once. */
  recoveryKey: string | null;
  /** PCs that didn't get the new key and join again with a code. */
  cutOff: string[];
}

export interface DevicesStatus {
  signedIn: boolean;
  /** This PC holds the account's sync key. */
  syncing: boolean;
  /** The account syncs somewhere, so this PC joins rather than starts. */
  accountSyncs: boolean;
  thisPc: string;
  thisId: string;
  devices: SyncDevice[];
  /** Categories switched off for the whole account, as stored ("focus", "history", ...). */
  off: string[];
  error: string | null;
}

/** What this PC holds now, for the join screen. */
export interface JoinCounts {
  routines: number;
  todos: number;
  trackers: number;
  notes: number;
  journalDays: number;
  sessions: number;
}

export type JoinState = { state: "waiting" } | { state: "ready"; from: string; madeAt: number; counts: JoinCounts; empty: boolean } | { state: "none" };
export type OfferState = { state: "waiting" } | { state: "sent"; name: string } | { state: "wrong"; name: string } | { state: "expired" } | { state: "none" };

/** After an email-and-password call: signed in, or waiting for the 6-digit code (phase 2.5). */
export type PasswordStep = { step: "signedIn" } | { step: "code" };
/** What an emailed code is for: confirming a new account, or setting a new password. */
export type CodePurpose = "confirm" | "reset";

export interface CloudStatus {
  /** The build has a Supabase project (docs/self-hosting.md). */
  configured: boolean;
  signedIn: boolean;
  email: string | null;
  connecting: boolean;
  error: string | null;
}

export interface Partner {
  email: string | null;
  name: string | null;
  status: "active" | "removal_requested";
  since: string;
}

export interface PartnerStatus {
  email: string | null;
  partner: Partner | null;
  invite: { link: string; expiresAt: string } | null;
  /** People who chose you as their partner. */
  partnerOf: string[];
}

/** Break the seal (src-tauri/src/unlock.rs, SPEC 4.5). */
export interface LadderView {
  /** The level being worked on, 1 to 3. */
  level: 1 | 2 | 3;
  reason: string | null;
  waitLeftMs: number | null;
  paragraph: string | null;
  stage: "none" | "partner" | "solo";
  /** The partner's name; null means the solo path. */
  partner: string | null;
  expiresAt: number | null;
  requestedAt: number | null;
  soloLeftMs: number | null;
  outcome: "approved" | "denied" | "expired" | null;
  note: string | null;
  retryAt: number | null;
  notice: string | null;
  /** When the next emergency unlock opens; null means it's available. */
  emergencyNextAt: number | null;
}

/** Trackers and check-ins (SPEC 4.13, src-tauri/src/trackers.rs). */
export type TrackerKind = "number" | "bool" | "scale" | "text";
export type TrackerDisplay = "chart" | "table" | "both";

export interface Tracker {
  id: number;
  name: string;
  unit: string;
  kind: TrackerKind;
  display: TrackerDisplay;
  goal: number | null;
  sort: number;
}

export interface TrackerDraft {
  id?: number;
  name: string;
  unit?: string;
  kind: TrackerKind;
  display?: TrackerDisplay;
  goal?: number | null;
}

export interface TrackerEntry {
  id: number;
  trackerId: number;
  value: number | null;
  text: string | null;
  loggedAt: number;
  source: "checkin" | "manual";
}

export interface NewEntry {
  trackerId: number;
  value?: number | null;
  text?: string | null;
}

export interface Checkin {
  id: number;
  name: string;
  /** "HH:MM", local. */
  time: string;
  /** Bit 0 = Sunday. */
  daysMask: number;
  trackerIds: number[];
  includeGoalReview: boolean;
}

export interface CheckinDue {
  checkinId: number;
  scheduledAt: number;
  date: string;
  missed: boolean;
}

export interface NextCheckin {
  id: number;
  name: string;
  time: string;
}

/** The guard service (M8, src-tauri/src/guard.rs). */
export interface GuardStatus {
  installed: boolean;
  running: boolean;
  /** Sites in the hosts block right now. */
  hostsBlocked: number;
  /** Times the guard brought Sanctum back mid-seal. */
  restarts: number;
  lastRestartAt: number | null;
  /** The guard is from another Sanctum version; installing again updates it (2026-11-17). */
  outdated?: boolean;
  /** The guard's last problem, e.g. a hosts file it couldn't write; null once it works again. */
  lastError?: string | null;
}

/** A newer release on GitHub (src-tauri/src/updates.rs). */
export interface UpdateInfo {
  version: string;
  notes: string | null;
}

/** A free-form note (src-tauri/src/notes.rs). */
export interface Note {
  id: number;
  title: string;
  /** Plain text of the note (search, previews, exports). */
  body: string;
  /** The block document as JSON (v0.2); null for a note that's only been plain text. */
  doc: string | null;
  pinned: boolean;
  createdAt: number;
  updatedAt: number;
  /** The live link while it's shared (v0.2), else null. */
  share?: NoteShare | null;
}

/** The journal (v0.2): one page per day. */
export interface JournalDay {
  date: string;
  doc: string | null;
  body: string;
  updatedAt: number;
}

/** A journal search hit: the page's date and a snippet around the first match. */
export interface JournalHit {
  date: string;
  snippet: string;
}

export interface JournalLock {
  lock: "none" | "hello" | "pin";
  unlocked: boolean;
  helloAvailable: boolean;
}

/** A shared note's link: the URL (key in its #fragment), expiry, key, and images already up. */
export interface NoteShare {
  url: string;
  expiresAt: number;
  key: string;
  imageIds: number[];
}

export interface SharedImage {
  id: number;
  /** The image's encrypted bytes, base64. */
  data: string;
}

export interface NoteDraft {
  id?: number;
  title: string;
  body: string;
  /** Left out: the saved document stays as it is. */
  doc?: string | null;
}
