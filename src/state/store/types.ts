/** The store's shape: the Store interface, its settings and the types callers name, plus the plain-string setting keys. */
import type { StateCreator } from "zustand";
import type { AppState, CloseAction, OnLogin, TabId } from "../appState";
import type { BreakView, CalEvent, Distraction, FocusPrep, HeldStats, LaunchReport, NewDistraction, NewRule, Profile, ProfileDraft, ProfilePatch, QuietStatus, SessionView, TaskLink } from "../../lib/types";
import type { Cue, Style, Styles } from "../../lib/sound";
import type { Suggestion } from "../../lib/planner";

export interface Notice {
  lead: string;
  rest?: string;
  /** A button on the toast ("Undo"). */
  action?: { label: string; run: () => void };
  /** How long it stays, if not the default. */
  ms?: number;
}

/** How an early exit ended: the partner approved, the solo cooldown ran out, or the emergency unlock. */
export interface UnlockResult {
  kind: "approved" | "solo" | "emergency";
  partner: string | null;
}

export type SetupTab =
  | "account"
  | "profiles"
  | "distractions"
  | "goals"
  | "protection"
  | "browser"
  | "partner"
  | "trackers"
  | "tracking"
  | "calendar"
  | "appearance"
  | "sounds"
  | "behaviour"
  | "devices"
  | "data";

export interface Settings {
  closeAction: CloseAction;
  onLogin: OnLogin;
  displayName: string;
  compactOnFocus: boolean;
  /** Today's list gets a Today | Tomorrow switch. Off by default. */
  tomorrowTab: boolean;
  /** "HH:MM": the Tomorrow tab's mark counts items before this time; null marks anything. */
  tomorrowMarkBefore: string | null;
  sounds: boolean;
  /** 0 to 100. */
  soundVolume: number;
  /** The style chosen for each cue (Setup › Sound and Alerts). */
  soundStyles: Styles;
  dailyGoalMin: number;
  /** Planned rest days, a weekday mask (bit 0 = Sunday). Never break the streak. */
  restDaysMask: number;
  /** When the planner day and routines roll over (HH:mm, local). */
  dailyResetTime: string;
  /** Minutes without input before you count as idle. */
  idleThresholdMin: number;
  /** Days of raw activity kept. */
  retentionDays: number;
  /** Apps that count as present while in front (calls). Comma-separated exe names. */
  passiveApps: string;
  /** Apps whose window titles are stored as "(private)". */
  privateApps: string;
  /** Sidebar shows as an icon rail. */
  sidebarCollapsed: boolean;
  /** Home panels folded to their headers, and panels hidden via Customize. */
  homeLayout: HomeLayout;
  /** The Week tab reopens on the last view used. */
  weekView: WeekView;
}

export type WeekView = "week" | "list" | "month" | "routines";

/** "hint": the "No focus block on your schedule" card above the wheels. */
export type HomePanel = "today" | "schedule" | "progress" | "streak" | "hint";
export interface HomeLayout {
  collapsed: HomePanel[];
  hidden: HomePanel[];
}

/** Settings stored as plain strings in SQLite, keyed by their setting name. */
export const SETTING_KEYS = {
  idleThresholdMin: "idle_threshold_min",
  retentionDays: "activity_retention_days",
  passiveApps: "passive_apps",
  privateApps: "private_apps",
} as const;
type TextSetting = keyof typeof SETTING_KEYS;

export interface Store {
  appState: AppState;
  /** When the current seal started. Only used by the dev state toggle, which seals without a session. */
  sealedAt: number | null;
  /** The running focus session (Rust is the source of truth; updated by events). */
  session: SessionView | null;
  /** Set when a session completes: shows the Sanctum held page. */
  held: HeldStats | null;
  /** First-run setup is showing. */
  onboarding: boolean;
  endEarlyOpen: boolean;
  focusTodayMin: number;
  /** What the schedule points at right now (Home's suggested card). */
  suggestion: Suggestion | null;
  /** A block you changed the pickers for; auto-fill leaves it alone until the next block. */
  focusOverrideKey: string | null;
  /** "Interview Prep starts now": shown when a profile-linked block begins. */
  blockPrompt: Suggestion | null;
  /** The meeting behind the In event state, when the calendar put us there. */
  meeting: CalEvent | null;
  /** Enter focus as soon as the meeting ends ("Queue focus at 3:00"). */
  focusQueued: boolean;
  /** The Today task the next session is for, picked from the list. */
  focusTask: TaskLink | null;
  /** Where you left off last time on this task or profile, shown above Enter focus. */
  focusLeftOff: FocusPrep["leftOff"];
  /** Quiet hours: the schedule and whether it's blocking now. */
  quiet: QuietStatus | null;
  /** A break after a seal, while it runs. */
  brk: BreakView | null;
  quietPauseOpen: boolean;
  activeTab: TabId;
  /** Tab whose locked toast is showing. */
  lockedToast: TabId | null;
  /** General toast (launch results, errors). */
  notice: Notice | null;
  closeDialogOpen: boolean;

  profiles: Profile[];
  profilesLoaded: boolean;
  selectedProfileId: number | null;
  /** Profile open in Setup's detail view. */
  editingProfileId: number | null;
  durationMin: number;

  settings: Settings;

  setAppState: (s: AppState) => void;
  /** Returns false (and shows the locked toast) when the tab is locked. */
  navigate: (tab: TabId) => boolean;
  dismissToast: () => void;
  showNotice: (n: Notice) => void;
  setDuration: (m: number) => void;
  openCloseDialog: () => void;
  closeCloseDialog: () => void;
  setCloseAction: (a: CloseAction) => void;
  setOnLogin: (v: OnLogin) => void;
  setCompactOnFocus: (v: boolean) => void;
  setTomorrowTab: (v: boolean) => void;
  setTomorrowMarkBefore: (v: string | null) => void;
  setSounds: (v: boolean) => void;
  setSoundVolume: (v: number) => void;
  setSoundStyle: (cue: Cue, style: Style) => void;
  /** Saves one of the activity settings in SETTING_KEYS. */
  setActivitySetting: <K extends TextSetting>(key: K, value: Settings[K]) => void;
  setDailyGoal: (min: number) => void;
  setDailyResetTime: (time: string) => Promise<void>;
  openOnboarding: () => void;
  /** Reloads what setup changed and returns to Home. */
  closeOnboarding: () => Promise<void>;
  /** Opens setup on a first run: never finished, and no profiles yet. */
  checkOnboarding: () => Promise<void>;
  setRestDays: (mask: number) => void;
  toggleSidebar: () => void;
  setWeekView: (v: WeekView) => void;
  /** The days whose Routines fold is open in Week: kept across tabs, closed on a new week. */
  weekRoutinesOpen: string[];
  toggleWeekRoutines: (date: string) => void;
  closeWeekRoutines: () => void;
  toggleHomeCollapsed: (panel: HomePanel) => void;
  setHomeHidden: (panel: HomePanel, hidden: boolean) => void;
  loadSettings: () => Promise<void>;

  /** Starts a session with the selected profile: seal, open the launch set, play the cue. */
  enterFocus: () => Promise<boolean>;
  loadSession: () => Promise<void>;
  applySession: (s: SessionView | null) => void;
  applyTick: (s: SessionView) => void;
  showHeld: (h: HeldStats) => void;
  dismissHeld: () => void;
  openEndEarly: () => void;
  closeEndEarly: () => void;
  /** How the last early exit went, shown until dismissed (the session is already over). */
  unlockResult: UnlockResult | null;
  setUnlockResult: (r: UnlockResult | null) => void;
  refreshFocusToday: () => Promise<void>;
  /** Follows the schedule: records the suggestion and pre-fills the pickers during a block. */
  applySuggestion: (s: Suggestion | null) => void;
  /** Called when you pick a profile or length yourself. */
  markManualFocus: () => void;
  showBlockPrompt: (s: Suggestion | null) => void;
  /** Uses the suggestion's profile and length, then enters focus. */
  enterSuggested: (s: Suggestion) => Promise<boolean>;
  /** Follows the calendar: In event while a meeting runs, back to open (and any queued focus) after. */
  applyMeeting: (e: CalEvent | null) => void;
  setFocusQueued: (v: boolean) => void;
  loadQuiet: () => Promise<void>;
  applyQuiet: (q: QuietStatus) => void;
  loadBreak: () => Promise<void>;
  applyBreak: (b: BreakView | null) => void;
  /** "Next block?": the profile and length the break offered, sealed now. */
  nextBlock: (b: Pick<BreakView, "profileId" | "nextMinutes">) => Promise<void>;
  openQuietPause: () => void;
  closeQuietPause: () => void;
  /** Links the next session to a task and picks its profile and length, where it has them. */
  setFocusTask: (t: (TaskLink & { profileId?: number | null; durationMin?: number | null }) | null) => void;
  /** Prefills the plan and "where I left off" for the picked profile and task. */
  prepareFocus: () => Promise<void>;

  loadProfiles: () => Promise<void>;
  selectProfile: (id: number) => void;
  editProfile: (id: number | null) => void;
  createProfile: (draft?: Partial<ProfileDraft>) => Promise<Profile | null>;
  updateProfile: (id: number, patch: ProfilePatch) => Promise<Profile | null>;
  deleteProfile: (id: number) => Promise<boolean>;
  addRule: (profileId: number, rule: NewRule) => Promise<Profile | null>;
  removeRule: (ruleId: number) => Promise<Profile | null>;
  /** The one list every seal blocks (Setup > Distractions). */
  distractions: Distraction[];
  loadDistractions: () => Promise<void>;
  /** Flags something; returns false (with a notice) when it's refused. */
  flag: (item: NewDistraction) => Promise<boolean>;
  unflag: (id: number) => Promise<void>;
  allowPage: (id: number, prefix: string) => Promise<boolean>;
  unallowPage: (id: number) => Promise<void>;
  setupTab: SetupTab;
  openSetup: (tab: SetupTab) => void;
  /** The Ctrl K command bar. */
  commandOpen: boolean;
  openCommand: () => void;
  closeCommand: () => void;
  launchProfile: (id: number) => Promise<LaunchReport | null>;
}

/** What each slice gets from zustand: set and get on the whole store. */
export type Set = Parameters<StateCreator<Store>>[0];
export type Get = Parameters<StateCreator<Store>>[1];
