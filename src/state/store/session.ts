/** The focus session and what leads into it: the app state, the running seal and the held page, the schedule's suggestion and block prompt, meetings, quiet hours, breaks, the linked task and today's focus total. */
import { isTabLocked } from "../appState";
import { errorText, native } from "../../lib/native";
import { play } from "../../lib/sound";
import { dayBounds, snapMinutes, todayKey } from "../../lib/planner";
import type { Get, Set, Store } from "./types";
import { selectedProfile } from "./profiles";

/** Bumped on every session change, so a slow get_session reply can't overwrite a newer event. */
let sessionEpoch = 0;
/** A start in flight: the tray's enterFocus event can race the button; the second call is a no-op. */
let starting = false;

export function sessionSlice(set: Set, get: Get) {
  return {
    appState: "open",
    sealedAt: null,
    session: null,
    held: null,
    endEarlyOpen: false,
    unlockResult: null,
    focusTodayMin: 0,
    suggestion: null,
    focusOverrideKey: null,
    blockPrompt: null,
    meeting: null,
    focusQueued: false,
    focusTask: null,
    focusLeftOff: null,
    quiet: null,
    brk: null,
    quietPauseOpen: false,

    setAppState: (appState) => {
      // A running session owns the seal; only ending it unseals.
      if (get().session && appState !== "sealed") return;
      // Sealing sends you back to Today; the other tabs lock.
      const activeTab = isTabLocked(appState, get().activeTab) ? "today" : get().activeTab;
      const sealed = appState === "sealed";
      set({
        appState,
        activeTab,
        sealedAt: sealed ? (get().sealedAt ?? Date.now()) : null,
        lockedToast: sealed ? get().lockedToast : null,
        // Leaving the seal closes the ladder, so it can't reopen on the next one.
        endEarlyOpen: sealed ? get().endEarlyOpen : false,
      });
      // Rust mirrors the state for the tray; a failed write there is logged, not shown.
      native.setAppState(appState).catch((e: unknown) => console.error("setAppState", e));
    },

    enterFocus: async () => {
      const s = get();
      const profile = selectedProfile(s);
      if (starting || !profile || s.appState !== "open" || s.session) return false;
      starting = true;
      try {
        // A block that's on now, with its profile and length still in the pickers, is that
        // item's session even without a click on it: it can be checked off after.
        const sug = s.suggestion;
        const scheduled =
          !s.focusTask && sug && sug.state === "now" && (sug.item.kind === "todo" || sug.item.kind === "routine") && !sug.item.done &&
          s.focusOverrideKey !== sug.item.key && s.selectedProfileId === sug.profileId && s.durationMin === sug.minutes
            ? { kind: sug.item.kind, id: sug.item.id, date: sug.item.date, title: sug.item.title }
            : null;
        const session = await native.startSession(profile.id, s.durationMin, s.focusTask ?? scheduled);
        // The plan stays (the profile remembers it); the goal is this seal's alone.
        set({ focusTask: null, focusLeftOff: null });
        get().applySession(session);
      } catch (e) {
        get().showNotice({ lead: errorText(e) });
        return false;
      } finally {
        // The session guards from here on; launching the profile's apps doesn't hold the start.
        starting = false;
      }
      play("enter");
      await get().launchProfile(profile.id);
      if (get().settings.compactOnFocus) void native.showCompact();
      return true;
    },

    loadSession: async () => {
      const epoch = sessionEpoch;
      try {
        const session = await native.getSession();
        if (epoch === sessionEpoch) get().applySession(session);
      } catch (e) {
        // A seal that may be running is worth saying out loud.
        console.error("loadSession", e);
        get().showNotice({ lead: "Couldn't read the current session.", rest: errorText(e) });
      }
    },

    applySession: (session) => {
      sessionEpoch++;
      const cur = get();
      if (session) {
        // A new session starts with the ladder shut; a tick of the same one leaves it as it is.
        const fresh = cur.session?.id !== session.id;
        set({ session, appState: "sealed", sealedAt: session.startedAt, held: null, ...(fresh ? { endEarlyOpen: false } : {}) });
        if (isTabLocked("sealed", cur.activeTab)) set({ activeTab: "today" });
      } else {
        set({ session: null, endEarlyOpen: false, ...(cur.session ? { appState: "open" as const, sealedAt: null } : {}) });
      }
      void get().refreshFocusToday();
    },

    applyTick: (session) => {
      if (get().session) set({ session });
    },

    showHeld: (held) => {
      sessionEpoch++;
      set({ held, session: null, appState: "open", sealedAt: null, activeTab: "today", endEarlyOpen: false });
      void get().refreshFocusToday();
    },
    dismissHeld: () => set({ held: null }),

    openEndEarly: () => set({ endEarlyOpen: true }),
    closeEndEarly: () => set({ endEarlyOpen: false }),
    setUnlockResult: (unlockResult) => {
      if (unlockResult) play("exit");
      set({ unlockResult });
    },

    applySuggestion: (suggestion) => {
      const s = get();
      set({ suggestion });
      if (!suggestion || suggestion.state !== "now" || s.appState !== "open") return;
      if (s.focusOverrideKey === suggestion.item.key) return;
      if (!s.profiles.some((p) => p.id === suggestion.profileId)) return;
      if (s.selectedProfileId !== suggestion.profileId || s.durationMin !== suggestion.minutes) {
        set({ selectedProfileId: suggestion.profileId, durationMin: suggestion.minutes });
      }
    },

    markManualFocus: () => {
      const key = get().suggestion?.item.key;
      if (key) set({ focusOverrideKey: key });
    },

    showBlockPrompt: (blockPrompt) => set({ blockPrompt }),

    enterSuggested: async (s) => {
      // A block from a routine or an item is that task's session.
      const i = s.item;
      const focusTask = i.kind === "todo" || i.kind === "routine" ? { kind: i.kind, id: i.id, date: i.date, title: i.title } : get().focusTask;
      set({ blockPrompt: null, selectedProfileId: s.profileId, durationMin: s.minutes, focusOverrideKey: null, focusTask });
      return get().enterFocus();
    },

    applyMeeting: (e) => {
      const s = get();
      if (e) {
        if (s.meeting?.eventId !== e.eventId || s.meeting.startMs !== e.startMs) set({ meeting: e });
        if (s.appState === "open" && !s.session) get().setAppState("event");
        return;
      }
      if (!s.meeting) return;
      set({ meeting: null });
      if (s.appState !== "event") return;
      get().setAppState("open");
      if (s.focusQueued) {
        set({ focusQueued: false });
        void get().enterFocus();
      }
    },

    setFocusQueued: (focusQueued) => set({ focusQueued }),
    loadQuiet: async () => {
      try {
        get().applyQuiet(await native.quietStatus());
      } catch {
        // Older backends have no quiet hours.
      }
    },
    applyQuiet: (quiet) => set({ quiet }),
    loadBreak: async () => set({ brk: await native.breakStatus().catch(() => null) }),
    applyBreak: (brk) => set({ brk }),
    nextBlock: async (b) => {
      const s = get();
      if (b.profileId !== null && s.profiles.some((p) => p.id === b.profileId)) s.selectProfile(b.profileId);
      if (b.nextMinutes) s.setDuration(b.nextMinutes);
      s.navigate("today");
      await get().enterFocus();
    },
    openQuietPause: () => {
      if (get().quiet?.on) set({ quietPauseOpen: true });
    },
    closeQuietPause: () => set({ quietPauseOpen: false }),
    prepareFocus: async () => {
      const s = get();
      const profile = selectedProfile(s);
      if (!profile) return set({ focusLeftOff: null });
      const prep = await native.focusPrepare(profile.id, s.focusTask).catch(() => null);
      // Answers for a profile or task that's no longer picked are dropped.
      const now = get();
      if (!prep || selectedProfile(now)?.id !== profile.id || now.focusTask !== s.focusTask) return;
      set({ focusLeftOff: prep.leftOff });
    },
    setFocusTask: (t) => {
      if (!t) return set({ focusTask: null });
      const { profileId, durationMin, ...task } = t;
      set({ focusTask: task });
      // The item's profile (None when it has none; left alone when not given), then its length, snapped to what a seal takes.
      const ps = get().profiles;
      const profile = ps.find((p) => p.id === profileId) ?? (profileId === null ? ps.find((p) => p.fixed) : undefined);
      const length = durationMin != null && durationMin > 0 ? snapMinutes(durationMin) : null;
      if (profile) get().selectProfile(profile.id);
      if (length) get().setDuration(length);
      if (profile || length) get().markManualFocus();
    },

    refreshFocusToday: async () => {
      try {
        // From the planner day's start (the daily reset), not midnight.
        const reset = get().settings.dailyResetTime;
        const [from] = dayBounds(todayKey(new Date(), reset), reset);
        set({ focusTodayMin: await native.focusMinutesSince(from) });
      } catch {
        // Keep the last value.
      }
    },
  } satisfies Partial<Store>;
}
