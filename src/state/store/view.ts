/** Navigation and the app's chrome: the active tab and its locked toast, notices, the close dialog, onboarding, the command bar, Setup's tab and Week's open Routines folds. */
import { isTabLocked } from "../appState";
import { native } from "../../lib/native";
import type { Get, Set, Store } from "./types";
import { ownProfiles } from "./profiles";

const TOAST_MS = 3200;
const NOTICE_MS = 4200;

let toastTimer: ReturnType<typeof setTimeout> | undefined;
let noticeTimer: ReturnType<typeof setTimeout> | undefined;

export function viewSlice(set: Set, get: Get) {
  return {
    onboarding: false,
    activeTab: "today",
    lockedToast: null,
    notice: null,
    closeDialogOpen: false,
    weekRoutinesOpen: [],
    commandOpen: false,
    setupTab: "profiles",

    navigate: (tab) => {
      if (isTabLocked(get().appState, tab)) {
        clearTimeout(toastTimer);
        set({ lockedToast: tab, notice: null });
        toastTimer = setTimeout(() => set({ lockedToast: null }), TOAST_MS);
        return false;
      }
      // Clicking Setup again returns to the overview from a profile.
      set({ activeTab: tab, editingProfileId: tab === "setup" && get().activeTab === "setup" ? null : get().editingProfileId });
      return true;
    },

    dismissToast: () => set({ lockedToast: null, notice: null }),
    showNotice: (notice) => {
      clearTimeout(noticeTimer);
      set({ notice, lockedToast: null });
      noticeTimer = setTimeout(() => set({ notice: null }), notice.ms ?? NOTICE_MS);
    },
    openCloseDialog: () => set({ closeDialogOpen: true }),
    closeCloseDialog: () => set({ closeDialogOpen: false }),
    openOnboarding: () => set({ onboarding: true }),
    closeOnboarding: async () => {
      await get().loadSettings();
      await get().loadProfiles();
      set({ onboarding: false, activeTab: "today" });
    },
    checkOnboarding: async () => {
      if ((await native.getSetting("onboarded")) === "1") return;
      // None is on every install, so it doesn't count as set up.
      if (ownProfiles(await native.listProfiles()).length === 0) set({ onboarding: true });
      // Installs from before onboarding already have profiles: count them as set up.
      else await native.setSetting("onboarded", "1");
    },
    toggleWeekRoutines: (date) => {
      const open = get().weekRoutinesOpen;
      set({ weekRoutinesOpen: open.includes(date) ? open.filter((d) => d !== date) : [...open, date] });
    },
    closeWeekRoutines: () => set({ weekRoutinesOpen: [] }),
    openCommand: () => set({ commandOpen: true }),
    closeCommand: () => set({ commandOpen: false }),
    openSetup: (setupTab) => {
      set({ setupTab, editingProfileId: null });
      get().navigate("setup");
    },
  } satisfies Partial<Store>;
}
