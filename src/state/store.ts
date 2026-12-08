/** The app's one zustand store, put together from its slices in ./store (session, view, profiles, settings). Callers import from here. */
import { create } from "zustand";
import type { Store } from "./store/types";
import { sessionSlice } from "./store/session";
import { viewSlice } from "./store/view";
import { profilesSlice } from "./store/profiles";
import { settingsSlice } from "./store/settings";

export type { HomeLayout, HomePanel, Notice, Settings, SetupTab, Store, UnlockResult, WeekView } from "./store/types";
export { SETTING_KEYS } from "./store/types";
export { launchNotice, ownProfiles, selectedProfile } from "./store/profiles";

/** Local midnight, for "Focus today". */
export const startOfToday = (now = new Date()) => new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();

export const useStore = create<Store>()((set, get) => ({
  ...sessionSlice(set, get),
  ...viewSlice(set, get),
  ...profilesSlice(set, get),
  ...settingsSlice(set, get),
}));

// App-wide state: hot-swapping this module would split it into two copies (the UI reading an
// empty one). Reload the page instead.
import.meta.hot?.accept(() => window.location.reload());
