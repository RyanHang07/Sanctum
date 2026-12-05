/** Preferences: the settings object with its defaults, each setter (saved at once, put back if the save fails), and loading them all at launch. */
import { errorText, native } from "../../lib/native";
import { DEFAULT_STYLES, parseStyles, setSoundStyles, setSoundsEnabled, setSoundVolume } from "../../lib/sound";
import { SETTING_KEYS, type Get, type HomeLayout, type Set, type Settings, type Store, type WeekView } from "./types";

const WEEK_VIEWS: readonly WeekView[] = ["week", "list", "month", "routines"];
const EMPTY_LAYOUT: HomeLayout = { collapsed: [], hidden: [] };

function parseLayout(raw: string | null): HomeLayout {
  try {
    const v = JSON.parse(raw ?? "") as Partial<HomeLayout>;
    return { collapsed: Array.isArray(v.collapsed) ? v.collapsed : [], hidden: Array.isArray(v.hidden) ? v.hidden : [] };
  } catch {
    return EMPTY_LAYOUT;
  }
}

export function settingsSlice(set: Set, get: Get) {
  /**
   * Changes settings at once and saves one of them. If the save fails, the change is put back
   * (unless something changed it again since) and a notice says so. `apply` runs the side effects
   * (sound) for the settings now in force, both ways.
   */
  function change(patch: Partial<Settings>, key: string, value: string, apply?: (s: Settings) => void) {
    const before = get().settings;
    const keys = Object.keys(patch) as (keyof Settings)[];
    const prev = Object.fromEntries(keys.map((k) => [k, before[k]])) as Partial<Settings>;
    set({ settings: { ...before, ...patch } });
    apply?.(get().settings);
    native.setSetting(key, value).catch((e: unknown) => {
      const now = get().settings;
      if (keys.every((k) => now[k] === patch[k])) {
        set({ settings: { ...now, ...prev } });
        apply?.(get().settings);
      }
      get().showNotice({ lead: "Not saved.", rest: errorText(e) });
    });
  }

  return {
    settings: {
      closeAction: "ask",
      onLogin: "home",
      displayName: "",
      compactOnFocus: false,
      tomorrowTab: false,
      tomorrowMarkBefore: null,
      sounds: true,
      soundVolume: 70,
      soundStyles: { ...DEFAULT_STYLES },
      dailyGoalMin: 120,
      restDaysMask: 0,
      dailyResetTime: "04:00",
      idleThresholdMin: 3,
      retentionDays: 30,
      passiveApps: "",
      privateApps: "",
      sidebarCollapsed: false,
      homeLayout: EMPTY_LAYOUT,
      weekView: "week",
    },

    setCloseAction: (closeAction) => change({ closeAction }, "close_action", closeAction),
    setOnLogin: (onLogin) => change({ onLogin }, "on_login", onLogin),
    setCompactOnFocus: (compactOnFocus) => change({ compactOnFocus }, "compact_on_focus", compactOnFocus ? "1" : "0"),
    setTomorrowTab: (tomorrowTab) => change({ tomorrowTab }, "tomorrow_tab", tomorrowTab ? "1" : "0"),
    setTomorrowMarkBefore: (tomorrowMarkBefore) => change({ tomorrowMarkBefore }, "tomorrow_mark_before", tomorrowMarkBefore ?? ""),

    setSoundVolume: (soundVolume) =>
      change({ soundVolume }, "sound_volume", String(soundVolume), (s) => setSoundVolume(s.soundVolume / 100)),
    setSoundStyle: (cue, style) => {
      const soundStyles = { ...get().settings.soundStyles, [cue]: style };
      change({ soundStyles }, "sound_styles", JSON.stringify(soundStyles), (s) => setSoundStyles(s.soundStyles));
    },
    setSounds: (sounds) => change({ sounds }, "sounds", sounds ? "1" : "0", (s) => setSoundsEnabled(s.sounds)),
    setDailyGoal: (dailyGoalMin) => change({ dailyGoalMin }, "daily_goal_min", String(dailyGoalMin)),
    setRestDays: (restDaysMask) => change({ restDaysMask }, "rest_days_mask", String(restDaysMask)),
    setDailyResetTime: async (time) => {
      const t = (time || "").trim();
      const m = /^(\d{2}):(\d{2})$/.exec(t);
      if (!m) return;
      const h = Number(m[1]);
      const min = Number(m[2]);
      if (h < 0 || h > 23 || min < 0 || min > 59) return;
      const value = `${String(h).padStart(2, "0")}:${String(min).padStart(2, "0")}`;
      const prev = get().settings.dailyResetTime;
      set({ settings: { ...get().settings, dailyResetTime: value } });
      try {
        await native.setSetting("daily_reset_time", value);
      } catch (e) {
        // Put the old time back (unless it changed again since) and say the save failed.
        if (get().settings.dailyResetTime === value) set({ settings: { ...get().settings, dailyResetTime: prev } });
        get().showNotice({ lead: "Not saved.", rest: errorText(e) });
        return;
      }
      const { usePlanner } = await import("../planner");
      await Promise.all([usePlanner.getState().reload(), usePlanner.getState().loadPending()]);
    },
    toggleHomeCollapsed: (panel) => {
      const l = get().settings.homeLayout;
      const collapsed = l.collapsed.includes(panel) ? l.collapsed.filter((p) => p !== panel) : [...l.collapsed, panel];
      const homeLayout = { ...l, collapsed };
      change({ homeLayout }, "home_layout", JSON.stringify(homeLayout));
    },
    setHomeHidden: (panel, hide) => {
      const l = get().settings.homeLayout;
      const hidden = hide ? [...new Set([...l.hidden, panel])] : l.hidden.filter((p) => p !== panel);
      const homeLayout = { ...l, hidden };
      change({ homeLayout }, "home_layout", JSON.stringify(homeLayout));
    },
    setWeekView: (weekView) => change({ weekView }, "week_view", weekView),
    toggleSidebar: () => {
      const sidebarCollapsed = !get().settings.sidebarCollapsed;
      change({ sidebarCollapsed }, "sidebar_collapsed", sidebarCollapsed ? "1" : "0");
    },
    setActivitySetting: (key, value) => change({ [key]: value }, SETTING_KEYS[key], String(value)),

    loadSettings: async () => {
      const [close, onLogin, name, compact, sounds, goal, idle, retention, passive, priv, collapsed, layout, weekView, rest, volume, soundStyleRaw, resetTime, tomorrowTab, markBefore] = await Promise.all([
        native.getSetting("close_action"),
        native.getSetting("on_login"),
        native.getSetting("display_name"),
        native.getSetting("compact_on_focus"),
        native.getSetting("sounds"),
        native.getSetting("daily_goal_min"),
        native.getSetting(SETTING_KEYS.idleThresholdMin),
        native.getSetting(SETTING_KEYS.retentionDays),
        native.getSetting(SETTING_KEYS.passiveApps),
        native.getSetting(SETTING_KEYS.privateApps),
        native.getSetting("sidebar_collapsed"),
        native.getSetting("home_layout"),
        native.getSetting("week_view"),
        native.getSetting("rest_days_mask"),
        native.getSetting("sound_volume"),
        native.getSetting("sound_styles"),
        native.getSetting("daily_reset_time"),
        native.getSetting("tomorrow_tab"),
        native.getSetting("tomorrow_mark_before"),
      ]);
      setSoundsEnabled(sounds !== "0");
      const soundVolume = volume === null || volume === undefined || Number.isNaN(Number(volume)) ? 70 : Math.min(100, Math.max(0, Number(volume)));
      const soundStyles = parseStyles(soundStyleRaw ?? null);
      setSoundVolume(soundVolume / 100);
      setSoundStyles(soundStyles);
      set({
        settings: {
          closeAction: close === "tray" || close === "quit" ? close : "ask",
          onLogin: onLogin === "tray" ? "tray" : "home",
          displayName: name ?? "",
          compactOnFocus: compact === "1",
          tomorrowTab: tomorrowTab === "1",
          tomorrowMarkBefore: /^([01]\d|2[0-3]):[0-5]\d$/.test(markBefore ?? "") ? markBefore! : null,
          sounds: sounds !== "0",
          dailyGoalMin: Number(goal) || 120,
          restDaysMask: Number(rest) || 0,
          dailyResetTime: /^([01]\d|2[0-3]):([0-5]\d)$/.test(resetTime ?? "") ? resetTime! : "04:00",
          soundVolume,
          soundStyles,
          idleThresholdMin: Number(idle) || 3,
          retentionDays: Number(retention) || 30,
          passiveApps: passive ?? "",
          privateApps: priv ?? "",
          sidebarCollapsed: collapsed === "1",
          homeLayout: parseLayout(layout),
          weekView: WEEK_VIEWS.includes(weekView as WeekView) ? (weekView as WeekView) : "week",
        },
      });
    },
  } satisfies Partial<Store>;
}
