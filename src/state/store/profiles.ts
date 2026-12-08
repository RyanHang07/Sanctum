/** Profiles and the Distractions list: loading, picking and editing profiles (refused while sealed), the picked length, and launching a profile's apps. */
import { errorText, native } from "../../lib/native";
import type { LaunchReport, Profile } from "../../lib/types";
import type { Get, Notice, Set, Store } from "./types";

/** "Opened LeetCode, NeetCode." + "Focused VS Code. Zoom is not installed." */
export function launchNotice(r: LaunchReport): Notice {
  const parts: string[] = [];
  if (r.focused.length) parts.push(`Focused ${r.focused.join(", ")}.`);
  if (r.missing.length) parts.push(`${r.missing.join(", ")} ${r.missing.length === 1 ? "is" : "are"} not installed.`);
  if (r.failed.length) parts.push(`${r.failed.join(", ")} failed to open.`);
  const lead = r.opened.length ? `Opened ${r.opened.join(", ")}.` : parts.shift() ?? "Nothing to open.";
  return { lead, rest: parts.join(" ") || undefined };
}

/** The profiles someone made: everything but None. */
export const ownProfiles = (ps: Profile[]) => ps.filter((p) => !p.fixed);

export const selectedProfile = (s: Pick<Store, "profiles" | "selectedProfileId">) =>
  s.profiles.find((p) => p.id === s.selectedProfileId) ?? null;

export function profilesSlice(set: Set, get: Get) {
  /** Runs a backend call, surfacing errors as a notice. Profile edits are refused while sealed. */
  async function guarded<T>(fn: () => Promise<T>): Promise<T | null> {
    if (get().appState === "sealed") {
      get().showNotice({ lead: "Profiles are locked while you're sealed." });
      return null;
    }
    try {
      return await fn();
    } catch (e) {
      get().showNotice({ lead: errorText(e) });
      return null;
    }
  }

  const replace = (p: Profile) => set({ profiles: get().profiles.map((x) => (x.id === p.id ? p : x)) });

  return {
    profiles: [],
    profilesLoaded: false,
    selectedProfileId: null,
    editingProfileId: null,
    durationMin: 60,
    distractions: [],

    setDuration: (durationMin) => set({ durationMin }),

    loadProfiles: async () => {
      try {
        const profiles = await native.listProfiles();
        const keep = profiles.some((p) => p.id === get().selectedProfileId);
        const first = profiles[0];
        set({
          profiles,
          profilesLoaded: true,
          ...(keep ? {} : { selectedProfileId: first?.id ?? null, durationMin: first?.defaultMinutes ?? get().durationMin }),
        });
      } catch (e) {
        set({ profilesLoaded: true });
        get().showNotice({ lead: errorText(e) });
      }
    },

    selectProfile: (id) => {
      const p = get().profiles.find((x) => x.id === id);
      if (p) set({ selectedProfileId: id, durationMin: p.defaultMinutes });
    },

    editProfile: (editingProfileId) => set({ editingProfileId }),

    createProfile: (draft = {}) =>
      guarded(async () => {
        const p = await native.createProfile({ name: "New profile", ...draft });
        set({ profiles: [...get().profiles, p], selectedProfileId: get().selectedProfileId ?? p.id });
        return p;
      }),

    updateProfile: (id, patch) =>
      guarded(async () => {
        const p = await native.updateProfile(id, patch);
        replace(p);
        if (get().selectedProfileId === id && patch.defaultMinutes) set({ durationMin: p.defaultMinutes });
        return p;
      }),

    deleteProfile: async (id) =>
      (await guarded(async () => {
        await native.deleteProfile(id);
        const profiles = get().profiles.filter((p) => p.id !== id);
        const sel = get().selectedProfileId === id ? profiles[0] ?? null : selectedProfile(get());
        set({
          profiles,
          selectedProfileId: sel?.id ?? null,
          durationMin: sel?.defaultMinutes ?? get().durationMin,
          editingProfileId: get().editingProfileId === id ? null : get().editingProfileId,
        });
        return true;
      })) ?? false,

    addRule: (profileId, rule) =>
      guarded(async () => {
        const p = await native.addRule(profileId, rule);
        replace(p);
        return p;
      }),

    removeRule: (ruleId) =>
      guarded(async () => {
        const p = await native.removeRule(ruleId);
        replace(p);
        return p;
      }),

    loadDistractions: async () => {
      try {
        set({ distractions: await native.listDistractions() });
      } catch (e) {
        get().showNotice({ lead: errorText(e) });
      }
    },
    flag: async (item) => {
      try {
        set({ distractions: await native.addDistraction(item) });
        return true;
      } catch (e) {
        get().showNotice({ lead: errorText(e) });
        return false;
      }
    },
    unflag: async (id) => {
      try {
        set({ distractions: await native.removeDistraction(id) });
      } catch (e) {
        get().showNotice({ lead: errorText(e) });
      }
    },
    allowPage: async (id, prefix) => {
      try {
        set({ distractions: await native.addDistractionAllow(id, prefix) });
        return true;
      } catch (e) {
        get().showNotice({ lead: errorText(e) });
        return false;
      }
    },
    unallowPage: async (id) => {
      try {
        set({ distractions: await native.removeDistractionAllow(id) });
      } catch (e) {
        get().showNotice({ lead: errorText(e) });
      }
    },

    launchProfile: async (id) => {
      try {
        const report = await native.launchProfile(id);
        get().showNotice(launchNotice(report));
        return report;
      } catch (e) {
        get().showNotice({ lead: errorText(e) });
        return null;
      }
    },
  } satisfies Partial<Store>;
}
