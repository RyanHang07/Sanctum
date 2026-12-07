/** Stats and activity: the overview and streaks, the weekly review and suggestions, classification rules and the activity summary. */
import { normalizeDomain } from "../rules";
import { normalizeApp } from "../appId";
import type { DayStatus, StatsOverview, Category, ClassRule } from "../types";
import { addDays, fromKey, todayKey, weekStart } from "../planner";
import { dayStatus, streakAtRisk, streaks } from "../stats";
import type { Suggestion } from "../types";
import { type MockDay, type MockState, state, clone } from "./state";
import { mockJournal } from "./journal";
import { view } from "./session";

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

export const statsHandlers: Record<string, (a: any) => unknown> = {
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
  stats_overview: ({ from, to }: { from: string; to: string }) => statsOverview(from, to),
  list_class_rules: () => clone(state.classRules),
  add_class_rule: ({ rule }: { rule: Pick<ClassRule, "matchKind" | "pattern" | "category"> }) => {
    let pattern = rule.pattern.trim();
    if (rule.matchKind === "exe") {
      // An exe name or a Mac bundle id, as appid::normalize takes them.
      const app = normalizeApp(pattern);
      if (!app) throw `${pattern.toLowerCase()} is not an app name.`;
      pattern = app;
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
};

export const statsControls = {
  /** Per-day history for Stats: date key -> focus, a broken seal, attempts, activity. */
  statsDays(days: Record<string, MockDay>, tempted: MockState["tempted"] = []) {
    Object.assign(state.statsDays, days);
    state.tempted = tempted;
  },
  /** Suggestions from your own history, for Stats and the focus row. */
  suggestions(list: Suggestion[]) {
    state.review.suggestions = list;
  },
  /** What the Monday card saved. */
  reviewState: () => state.review,
};
