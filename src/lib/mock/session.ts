/** The focus session: starting and ticking a seal, idle time, the held page, quiet hours, pause mode, breaks, the seal's plan and wrap-up, and focus minutes. */
import type { HeldStats, Intercept, SessionView } from "../types";
import type { Todo } from "../types";
import { todayKey } from "../planner";
import { bus } from "../bus";
import { QUIET_MIN_REASON, QUIET_PAUSE_MS, mockQuietStatus, quietError } from "../quiet";
import type { PauseConfig, QuietConfig, SessionResult, TaskLink } from "../types";
import { EV, type MockState, state, clone } from "./state";
import { DURATIONS, find } from "./profiles";
import { freshRemote } from "./devices";
import { plannerHandlers } from "./planner";

export function view(): SessionView {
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

export function finishSession() {
  const s = state.session;
  if (!s) return;
  state.focus.ended[s.id] = { profileId: s.profileId, task: s.task ?? null, endedAt: Date.now(), result: null, rating: null, leftOff: null };
  if (state.timer) clearInterval(state.timer);
  state.finished.push([s.startedAt, view().elapsedMs]);
  state.session = null;
  state.timer = null;
}

export function tick() {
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

/** The first break of a seal, like session::first_break: what broke it and how far in. */
const firstBreak = new WeakMap<object, { kind: string; afterMin: number }>();
function brokeOf(s: { plannedMinutes: number }) {
  // A seal broken some other way (a reboot found at startup) reads as killed halfway.
  return firstBreak.get(s) ?? { kind: "killed", afterMin: Math.floor(s.plannedMinutes / 2) };
}

export const sessionHandlers: Record<string, (a: any) => unknown> = {
  get_session: () => (state.session ? view() : null),
  quiet_status: () => mockQuietStatus(state.quiet.config, state.quiet.pausedUntil, !!state.session),
  quiet_save: ({ config }: { config: QuietConfig }) => {
    const err = quietError(config);
    if (err) throw err;
    if (mockQuietStatus(state.quiet.config, state.quiet.pausedUntil, !!state.session).on) throw "The schedule can change after this window ends.";
    state.quiet.config = { ...config };
    return sessionHandlers.quiet_status!({});
  },
  quiet_pause: ({ reason }: { reason: string }) => {
    const s = mockQuietStatus(state.quiet.config, state.quiet.pausedUntil, !!state.session);
    if (!s.on) throw "Quiet hours aren't blocking right now.";
    if (reason.trim().length < QUIET_MIN_REASON) throw "Say why in a sentence.";
    state.quiet.pauses.push(reason.trim());
    state.quiet.pausedUntil = Date.now() + QUIET_PAUSE_MS;
    const next = sessionHandlers.quiet_status!({});
    bus.emit("sanctum://quiet", next);
    return next;
  },
  quiet_resume: () => {
    state.quiet.pausedUntil = null;
    const next = sessionHandlers.quiet_status!({});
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
  pause_status: () => ({ config: clone(state.pause.config), on: state.pause.config.mode === "all" || (state.pause.config.mode === "hours" && !!mockQuietStatus({ enabled: true, daysMask: state.pause.config.daysMask, start: state.pause.config.start, end: state.pause.config.end }, null, false).active) }),
  pause_save: ({ config }: { config: PauseConfig }) => {
    if (!["off", "all", "hours"].includes(config.mode)) throw "Pick off, all day, or set hours.";
    if (config.mode === "hours") {
      const err = quietError({ enabled: true, daysMask: config.daysMask, start: config.start, end: config.end });
      if (err) throw err.replace("Quiet hours need", "Pause hours need");
    }
    state.pause.config = clone(config);
    const s = sessionHandlers.pause_status!({});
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
    const t = plannerHandlers.save_todo!({ draft: { title, dueDate: todayKey(new Date(), state.settings.get("daily_reset_time") ?? "04:00"), dueTime: null, durationMin: null, profileId: null } }) as Todo;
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
};

export const sessionControls = {
  /** Tampering breaks the running seal (clock, guard, extension). */
  tamper(kind: "clock" | "guard" | "extension", detail: string) {
    if (!state.session || state.session.broken) return;
    state.session.broken = true;
    firstBreak.set(state.session, { kind, afterMin: Math.floor(view().elapsedMs / 60_000) });
    bus.emit(EV.tick, view());
    bus.emit("sanctum://tamper", { kind, detail });
  },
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
