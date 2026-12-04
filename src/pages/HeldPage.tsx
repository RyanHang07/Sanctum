import { useEffect, useId, useRef, useState } from "react";
import { MARK_PATHS } from "../components/AnimatedMark";
import { Button } from "../components/Button";
import { useStore } from "../state/store";
import { play } from "../lib/sound";
import { DUR, EASE, RISE_FROM, RISE_STAGGER, RISE_TO, gsap, useGSAP } from "../lib/gsap";
import { useMotion } from "../lib/useMotion";
import { minutes } from "../lib/time";
import type { HeldStats, Routine, SessionResult, TaskLink } from "../lib/types";
import { usePlanner } from "../state/planner";
import { useTrackers } from "../state/trackers";
import { addToCounter, counterAmount, useCounterDay } from "./CounterRow";
import { native } from "../lib/native";
import { CheckIcon, PlusIcon } from "../components/icons";
import { HEADLINE, brokeLine, heldLine } from "./headlines";
import { addDays, routineDoneOn, todayKey } from "../lib/planner";

// Full-page takeover when a session completes (SPEC 4.0.2, design/gate-canvas/project/Held.dc.html
// and HeldBroken.dc.html). Stays until dismissed. A clean page on the app color (redesign
// 2026-11-16: no backdrop) holding one card: the mark, one headline and one fact line set left,
// a hairline, then a footer row with "Add a note" on the left and Done / Enter again on the
// right. The session review opens inside the card, above the footer, only when asked.

/** A seal's facts in one sentence: "1h of Interview Prep, 3 attempts blocked." */
export function heldFacts(h: Pick<HeldStats, "focusMinutes" | "profileName" | "attempts">): string {
  const what = `${minutes(h.focusMinutes)} of ${h.profileName}`;
  if (h.attempts === 0) return `${what}.`;
  return `${what}, ${h.attempts} ${h.attempts === 1 ? "attempt" : "attempts"} blocked.`;
}

/**
 * The held build's authored beats, in seconds (motion spec §5 and §6). The build is one scene
 * timed by hand, so its lengths sit between the shared tokens; each is named once here.
 */
const HELD_BEAT = {
  /** A gate part settles in: the legs, the beam, the keyhole. */
  part: 0.5,
  /** The nuki, the short crossbar. */
  nuki: DUR.glide,
  /** The crack draws down a broken seal. */
  crack: 0.45,
  /** The rings widen around a held seal. */
  ring: 1.1,
  /** Between the legs, and between the last rows. */
  stagger: 0.08,
  noteStagger: 0.05,
} as const;

/**
 * The held build (motion spec §5 and §6), one timeline that owns sound and motion on one clock.
 * The gate assembles, the keyhole seats, and then either two second-color rings settle around it
 * with the chime (held), or a crack runs down through the second-color keyhole from the nuki as
 * the falling notes play (broken). The text and the actions rise in, and "Add a note" rises
 * last. The DOM's resting state is the final frame, so everything here animates from something.
 */
export function buildHeld(tl: gsap.core.Timeline, { broken }: { broken: boolean }): gsap.core.Timeline {
  tl.addLabel("build", 0)
    .from("[data-part='leg']", { scaleY: 0, transformOrigin: "50% 100%", duration: HELD_BEAT.part, ease: EASE.settle, stagger: HELD_BEAT.stagger }, "build")
    .from("[data-part='beam']", { autoAlpha: 0, y: -4, scaleX: 0.6, transformOrigin: "50% 50%", duration: HELD_BEAT.part, ease: EASE.settle }, 0.35)
    .from("[data-part='nuki']", { scaleX: 0, transformOrigin: "50% 50%", duration: HELD_BEAT.nuki, ease: EASE.settle }, 0.6)
    .addLabel("key", 0.95)
    .from("[data-part='key']", { autoAlpha: 0, y: -5, scale: 0.7, transformOrigin: "50% 50%", duration: HELD_BEAT.part, ease: EASE.seat }, "key");

  if (broken) {
    // The seal splits: a crack (pathLength 1) draws from the nuki down through the keyhole as the
    // broken notes fall. Its dashoffset runs 1 (hidden) to 0 (drawn), the DOM's resting value.
    tl.addLabel("drain", 1.45)
      .call(() => play("broken"), [], "drain")
      .fromTo("[data-crack]", { attr: { "stroke-dashoffset": 1 } }, { attr: { "stroke-dashoffset": 0 }, duration: HELD_BEAT.crack, ease: EASE.settle }, "drain");
  } else {
    tl.addLabel("rings", 1.2)
      .call(() => play("held"), [], "rings")
      .fromTo("[data-ring='1']", { attr: { r: 2.6 }, opacity: 0 }, { attr: { r: 5.2 }, opacity: 0.55, duration: HELD_BEAT.ring, ease: EASE.glide }, "rings")
      .fromTo("[data-ring='2']", { attr: { r: 2.6 }, opacity: 0 }, { attr: { r: 7.6 }, opacity: 0.25, duration: HELD_BEAT.ring, ease: EASE.glide }, "rings+=0.15");
  }
  tl.addLabel("rise", 1.3);
  ([1, 2] as const).forEach((n, i) =>
    tl.from(`[data-rise='${n}']`, { autoAlpha: 0, y: 10, duration: DUR.moment, ease: EASE.glide, clearProps: "transform,opacity,visibility" }, `rise+=${i * 0.15}`),
  );
  // The last beat: "Add a note" (and a broken seal's fix) rise in once the actions have landed.
  tl.addLabel("note", "rise+=0.6").fromTo("[data-rise='note']", RISE_FROM, { ...RISE_TO, stagger: HELD_BEAT.noteStagger }, "note");
  return tl;
}

/** The crack through a broken seal, in the mark's 26-unit box: from inside the nuki, down
 *  through the keyhole's circle and stem to its foot. Jagged, a hairline at 72px. */
export const CRACK_PATH = "M13.5 11L12.8 12.3L13.3 13.4L12.6 14.6L13.5 15.8L12.7 17.1L13.4 18.4L12.6 19.9L13.3 21.5L12.7 23L13.1 24";

/**
 * The torii keyhole for this page, its parts tagged for the build. Path data comes from
 * MARK_PATHS (verbatim from design/logo), so the mark is never redrawn. The gate is `text`.
 * Held: the keyhole in the accent with two second-color rings at rest. Broken: the keyhole in
 * full in the second color, split by a crack in the card's own color so it reads as a gap.
 */
function HeldMark({ broken }: { broken: boolean }) {
  const p = MARK_PATHS;
  const { cx, cy } = p.keyCircle;
  return (
    <svg data-testid="held-mark" width={72} height={72} viewBox="0 0 26 26" fill="none" role="img" aria-label={broken ? "Sanctum, the seal broken" : "Sanctum"} className="shrink-0 overflow-visible">
      <g className="text-text">
        <path data-part="beam" d={p.beam} fill="currentColor" />
        <rect data-part="nuki" {...p.nuki} fill="currentColor" />
        <rect data-part="leg" {...p.legLeft} fill="currentColor" />
        <rect data-part="leg" {...p.legRight} fill="currentColor" />
      </g>
      {broken ? null : (
        <g className="text-second">
          <circle data-ring="1" cx={cx} cy={cy} r={5.2} opacity={0.55} stroke="currentColor" strokeWidth={0.5} />
          <circle data-ring="2" cx={cx} cy={cy} r={7.6} opacity={0.25} stroke="currentColor" strokeWidth={0.5} />
        </g>
      )}
      <g data-part="key" data-key={broken ? "broken" : "sealed"} className={broken ? "text-second" : "text-sealed"}>
        <circle {...p.keyCircle} fill="currentColor" />
        <path d={p.keyStem} fill="currentColor" />
      </g>
      {broken ? (
        <path
          data-crack=""
          d={CRACK_PATH}
          pathLength={1}
          strokeDasharray="1 1"
          strokeDashoffset={0}
          className="text-panel"
          stroke="currentColor"
          strokeWidth={0.42}
          strokeLinejoin="miter"
          strokeLinecap="butt"
        />
      ) : null}
    </svg>
  );
}

/**
 * Checks the session's task off, wherever the held page offers it: a one-time item is done, and
 * a routine gains this one session (2026-11-24). It used to jump a routine to its full count, so
 * one session of "Stretch, 3 a day" checked off all three. A task deleted meanwhile has nothing
 * to check off, so that counts as done too.
 */
async function markTaskDone(task: TaskLink): Promise<void> {
  try {
    if (task.kind === "todo") await native.setTodoDone(task.id, true);
    else {
      const p = usePlanner.getState();
      const r = p.routines.find((x) => x.id === task.id);
      const target = Math.max(1, r?.sessionsPerDay ?? 1);
      const now = p.checks.find((c) => c.routineId === task.id && c.date === task.date)?.completed ?? 0;
      await native.setRoutineProgress(task.id, task.date, Math.min(target, now + 1));
    }
  } catch {
    // Deleted meanwhile.
  }
  await usePlanner.getState().reload();
}

/** The session's routine, when it counts an amount: its day's total decides it, not a check. */
function useCounterOf(task: TaskLink) {
  return usePlanner((p) => (task.kind === "routine" ? p.routines.find((r) => r.id === task.id && r.trackerId !== null && r.goalAmount !== null) : undefined));
}

/**
 * The session's task, checked off from here (v0.1). It sits on the card itself, not behind
 * Add a note, so finishing a session always offers it (2026-11-20). Already done shows as done.
 * A routine of several sessions a day marks this one ("1 of 3"); a counter routine takes an
 * amount instead, since only its total checks it off (2026-11-24).
 */
function TaskDone({ task, marked, mark }: { task: TaskLink; marked: boolean; mark: () => Promise<void> }) {
  const counter = useCounterOf(task);
  const progress = usePlanner((p) => {
    if (task.kind === "todo") return p.todos.some((t) => t.id === task.id && t.done) ? "1/1" : "0/1";
    const r = p.routines.find((x) => x.id === task.id);
    const target = Math.max(1, r?.sessionsPerDay ?? 1);
    const done = p.checks.find((c) => c.routineId === task.id && c.date === task.date)?.completed ?? 0;
    return `${Math.min(done, target)}/${target}`;
  });
  const [busy, setBusy] = useState(false);
  if (counter) return <CounterTask task={task} routine={counter} />;
  const [done, target] = progress.split("/").map(Number) as [number, number];
  const isDone = done >= target;
  // This session is marked (or the task is complete): nothing more to press here.
  const off = isDone || marked || busy;
  const press = async () => {
    setBusy(true);
    await mark();
    setBusy(false);
  };
  const label = isDone
    ? `${task.title} is done`
    : target > 1
      ? marked
        ? `${done} of ${target} ${task.title} sessions done`
        : `Mark this ${task.title} session done, ${done + 1} of ${target}`
      : `Mark ${task.title} done`;
  return (
    <button
      type="button"
      data-testid="held-task"
      disabled={off}
      onClick={() => void press()}
      className={`flex h-9 min-w-0 items-center gap-[10px] rounded-control border px-3 text-left text-body transition-colors duration-ui ease-ui ${
        off ? "border-line text-muted" : "border-line-input text-text enabled:hover:bg-raised"
      }`}
    >
      <span className={`flex h-4 w-4 shrink-0 items-center justify-center rounded-[4px] ${isDone || marked ? "bg-sealed text-sealed-on" : "border-[1.5px] border-line-input"}`}>
        {isDone || marked ? <CheckIcon /> : null}
      </span>
      <span className="truncate">{label}</span>
    </button>
  );
}

/** A counter routine's session: add what it came to, toward the day's goal (2026-11-24). */
function CounterTask({ task, routine }: { task: TaskLink; routine: Routine }) {
  const { loaded, total, goal, met, unit } = useCounterDay(routine, task.date);
  useEffect(() => {
    if (!loaded) void useTrackers.getState().load();
  }, [loaded]);
  const [amount, setAmount] = useState("");
  const [note, setNote] = useState("");
  const [error, setError] = useState<string | null>(null);
  const add = async () => {
    const err = await addToCounter(routine, amount, note);
    if (err === false) return;
    setError(err);
    if (err) return;
    setAmount("");
    setNote("");
  };
  return (
    <form
      data-testid="held-task"
      data-counter
      aria-label={`Add to ${task.title}`}
      className="flex flex-col gap-[6px]"
      onSubmit={(e) => {
        e.preventDefault();
        void add();
      }}
    >
      <div className="flex h-9 min-w-0 items-center gap-[10px] rounded-control border border-line-input pl-3 pr-1">
        <span className={`flex h-4 w-4 shrink-0 items-center justify-center rounded-[4px] ${met ? "bg-sealed text-sealed-on" : "border-[1.5px] border-line-input"}`}>
          {met ? <CheckIcon /> : null}
        </span>
        <span className="min-w-0 grow truncate text-body text-text">{task.title}</span>
        <span data-testid="held-counter-total" className="shrink-0 font-mono text-meta text-text-2">
          {counterAmount(Math.round(total * 10) / 10)} / {counterAmount(goal)}
          {unit}
        </span>
        <input
          aria-label={`Amount for ${task.title}`}
          inputMode="decimal"
          placeholder={`+ ${unit.trim() || "amount"}`}
          title={`+ ${unit.trim() || "amount"}`}
          value={amount}
          onChange={(e) => setAmount(e.target.value)}
          onKeyDown={(e) => e.stopPropagation()}
          className="h-control-sm field-sizing-content min-w-[64px] max-w-[120px] shrink-0 text-ellipsis rounded-control border border-line-input bg-raised px-2 font-mono text-meta text-text placeholder:text-muted focus:border-sealed"
        />
        {routine.noteMode !== "off" ? (
          <input
            aria-label={`Note for ${task.title}`}
            placeholder={routine.noteMode === "required" ? "note (required)" : "note (optional)"}
            value={note}
            onChange={(e) => setNote(e.target.value)}
            onKeyDown={(e) => e.stopPropagation()}
            className="h-control-sm w-[120px] min-w-0 rounded-control border border-line-input bg-raised px-2 text-meta text-text placeholder:text-muted focus:border-sealed"
          />
        ) : null}
        <Button type="submit" variant="primary" size="sm" className="px-3">
          Add
        </Button>
      </div>
      {error ? <p className="m-0 text-meta text-broken-text">{error}</p> : null}
    </form>
  );
}

const RESULTS: [SessionResult, string][] = [
  ["done", "Done"],
  ["partly", "Partly"],
  ["no", "No"],
];

const CHIP = "flex h-8 items-center rounded-control border px-3 text-body transition-colors duration-ui ease-ui";
const chipClass = (on: boolean) => `${CHIP} ${on ? "border-sealed bg-sealed text-sealed-on" : "border-line-input text-text hover:bg-raised"}`;

interface Wrap {
  result: SessionResult | null;
  rating: number | null;
  leftOff: string;
}

const hasWrap = (w: Wrap) => w.result !== null || w.rating !== null || w.leftOff.trim() !== "";

/** How it went (v0.3.1): Done / Partly / No and a 1-5 focus rating (feedback on a specific
 *  goal, Locke & Latham), and where you left off, for the next seal (Leroy 2009). */
function WrapUp({ held, wrap, setWrap, mark }: { held: HeldStats; wrap: Wrap; setWrap: (w: Wrap) => void; mark: () => Promise<void> }) {
  const what = held.goal ?? held.task?.title ?? null;
  return (
    <div data-testid="held-wrap" className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <span className="min-w-0 truncate text-body text-text-2">
          {what ? (
            <>
              Did <span className="font-semibold text-text">{what}</span> get done?
            </>
          ) : (
            "Did it get done?"
          )}
        </span>
        <div role="radiogroup" aria-label="Did it get done?" className="flex gap-[6px]">
          {RESULTS.map(([v, label]) => (
            <button key={v} type="button" role="radio" aria-checked={wrap.result === v} className={chipClass(wrap.result === v)} onClick={() => {
              const result = wrap.result === v ? null : v;
              setWrap({ ...wrap, result });
              // "Done" means the task is done: check it off too (2026-11-20), once per session.
              if (result === "done") void mark();
            }}>
              {label}
            </button>
          ))}
        </div>
      </div>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <span className="text-body text-text-2">Focus, 1 to 5</span>
        <div role="radiogroup" aria-label="Focus, 1 to 5" className="flex gap-[6px]">
          {[1, 2, 3, 4, 5].map((n) => (
            <button
              key={n}
              type="button"
              role="radio"
              aria-checked={wrap.rating === n}
              className={`${chipClass(wrap.rating === n)} w-8 justify-center px-0 font-mono`}
              onClick={() => setWrap({ ...wrap, rating: wrap.rating === n ? null : n })}
            >
              {n}
            </button>
          ))}
        </div>
      </div>
      <input
        value={wrap.leftOff}
        maxLength={200}
        onChange={(e) => setWrap({ ...wrap, leftOff: e.target.value })}
        onKeyDown={(e) => e.stopPropagation()}
        placeholder="Where I left off (shown next time)"
        aria-label="Where I left off"
        className="h-control rounded-control border border-line-input bg-raised px-3 text-body text-text placeholder:text-muted"
      />
    </div>
  );
}

/** Thoughts parked during this seal (v0.3.1): they're tasks for today; keep, move, or drop. */
function Parked({ sessionId }: { sessionId: number }) {
  const all = usePlanner((p) => p.todos);
  const parked = all.filter((t) => t.parkedFrom === sessionId && !t.done);
  if (!parked.length) return null;
  const tomorrow = async (id: number, title: string) => {
    await native.saveTodo({ id, title, dueDate: addDays(todayKey(new Date(), useStore.getState().settings.dailyResetTime), 1), dueTime: null, durationMin: null, profileId: null }).catch(() => undefined);
    void usePlanner.getState().reload();
  };
  const drop = async (id: number) => {
    await native.deleteTodo(id).catch(() => undefined);
    void usePlanner.getState().reload();
  };
  return (
    <div data-testid="held-parked" className="flex flex-col gap-1">
      <span className="label px-1">Parked during the seal, on today's list</span>
      {parked.map((t) => (
        <div key={t.id} className="flex h-9 items-center gap-2 rounded-control border border-line pl-3 pr-1">
          <span className="min-w-0 flex-1 truncate text-body text-text">{t.title}</span>
          <Button variant="quiet" size="sm" onClick={() => void tomorrow(t.id, t.title)}>
            Tomorrow
          </Button>
          <Button variant="danger-plain" size="sm" aria-label={`Delete ${t.title}`} onClick={() => void drop(t.id)}>
            Delete
          </Button>
        </div>
      ))}
    </div>
  );
}

/** The footer's left-hand buttons wear Done's style (decided 2026-11-16): outlined, full text. */
const SIDE = "gap-[10px] text-text";

export function HeldPage({ held }: { held: HeldStats }) {
  const today = useStore((s) => s.focusTodayMin);
  const goal = useStore((s) => s.settings.dailyGoalMin);
  const close = useStore((s) => s.dismissHeld);
  const [wrap, setWrap] = useState<Wrap>({ result: null, rating: null, leftOff: "" });
  const [reviewOpen, setReviewOpen] = useState(false);
  // This session's task is checked off once, whether from its row or from Done: a second press
  // must not count a second session (2026-11-24). A counter is never checked off from here.
  const marking = useRef(false);
  const [marked, setMarked] = useState(false);
  const counter = usePlanner((p) =>
    held.task?.kind === "routine" ? p.routines.some((r) => r.id === held.task!.id && r.trackerId !== null && r.goalAmount !== null) : false,
  );
  const mark = async () => {
    if (!held.task || counter || marking.current) return;
    marking.current = true;
    await markTaskDone(held.task);
    setMarked(true);
  };
  // Closing plays out before the panel unmounts; the button already reads closed.
  const [closing, setClosing] = useState(false);
  const reviewId = useId();
  // Saved a moment after each change, and again on the way out, so leaving any way keeps it.
  const save = (w: Wrap) => void native.focusWrap(held.sessionId, w.result, w.rating, w.leftOff.trim() || null).catch(() => undefined);
  useEffect(() => {
    if (!hasWrap(wrap)) return;
    const t = setTimeout(() => save(wrap), 400);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wrap, held.sessionId]);
  const dismiss = () => {
    if (hasWrap(wrap)) save(wrap);
    close();
  };
  // The streak, for "3 days running." when this session met the goal.
  const [streak, setStreak] = useState<number | null>(null);
  useEffect(() => {
    let live = true;
    const t = todayKey(new Date(), useStore.getState().settings.dailyResetTime);
    native
      .statsOverview(addDays(t, -6), t)
      .then((o) => live && setStreak(o.currentStreak))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [held.sessionId]);
  const broke = held.broken && held.broke ? brokeLine(held.broke) : null;
  const line = broke
    ? broke.line
    : held.broken
      ? heldLine({ sessionId: held.sessionId, broken: true, attempts: held.attempts, focusMinutes: held.focusMinutes, todayMinutes: today, goalMinutes: goal, streak })
      : `${heldFacts(held)} ${heldLine({ sessionId: held.sessionId, broken: false, attempts: held.attempts, focusMinutes: held.focusMinutes, todayMinutes: today, goalMinutes: goal, streak })}`;

  // The build: one timeline, played once per session. Reduced motion or a hidden window lands on
  // the final frame at once (the chime still sounds once).
  const root = useRef<HTMLDivElement>(null);
  const { run, shown } = useMotion(root);
  const tlRef = useRef<gsap.core.Timeline | null>(null);
  useGSAP(
    () => {
      tlRef.current = run(() => buildHeld(gsap.timeline({ id: "held" }), { broken: held.broken }));
    },
    { scope: root, dependencies: [held.sessionId, held.broken] },
  );
  // "Add a note" opens like Pending (decided 2026-11-16): the space grows to its height, then
  // what's inside cascades in. Closing is instant.
  const reviewRef = useRef<HTMLDivElement>(null);
  useGSAP(
    () => {
      const wrap = reviewRef.current;
      const panel = wrap?.firstElementChild;
      if (!reviewOpen || !wrap || !panel) return;
      run(() =>
        gsap
          .timeline({ id: "held-review" })
          .fromTo(wrap, { height: 0 }, { height: "auto", duration: DUR.state, ease: EASE.glide, clearProps: "height" })
          .fromTo(Array.from(panel.children), RISE_FROM, { ...RISE_TO, stagger: RISE_STAGGER }, "-=0.06"),
      );
    },
    { scope: root, dependencies: [reviewOpen] },
  );
  // Closing mirrors opening (decided 2026-11-16): the contents fade out, then the space folds shut.
  const toggleReview = () => {
    if (!reviewOpen) return setReviewOpen(true);
    if (closing) return;
    const wrap = reviewRef.current;
    const panel = wrap?.firstElementChild;
    if (!wrap || !panel) return setReviewOpen(false);
    setClosing(true);
    run(() =>
      gsap
        .timeline({
          id: "held-review-close",
          onComplete: () => {
            setClosing(false);
            setReviewOpen(false);
          },
        })
        .to(Array.from(panel.children), { opacity: 0, y: -4, duration: DUR.ui, ease: EASE.exit, stagger: { each: 0.02, from: "end" } })
        .to(wrap, { height: 0, duration: DUR.state, ease: EASE.glide }, "-=0.04"),
    );
  };

  // Hidden mid-build (minimized, sent to the tray): finish it, so it's whole when you come back.
  useEffect(() => {
    if (!shown) tlRef.current?.progress(1);
  }, [shown]);

  const enterAgain = async () => {
    const s = useStore.getState();
    if (held.profileId !== null && s.profiles.some((p) => p.id === held.profileId)) s.selectProfile(held.profileId);
    s.setDuration(held.plannedMinutes);
    // Another round on the same task, unless it was just checked off.
    const t = held.task;
    const p = usePlanner.getState();
    const done = t && (t.kind === "todo" ? p.todos.some((x) => x.id === t.id && x.done) : routineDoneOn(p.routines, p.checks, t.id, t.date));
    s.setFocusTask(t && !done ? t : null);
    dismiss();
    await s.enterFocus();
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // The close dialog, when it's up over the page, owns Escape and Enter.
      if (useStore.getState().closeDialogOpen) return;
      if (e.key === "Escape") dismiss();
      // Enter on a focused button presses that button instead.
      else if (e.key === "Enter" && !(e.target instanceof HTMLButtonElement)) void enterAgain();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  return (
    <div ref={root} data-testid="held-page" data-broken={held.broken || undefined} className="relative h-full w-full overflow-hidden bg-app font-sans text-text">
      <div className="flex h-full w-full flex-col items-center overflow-y-auto px-10 py-8">
        <article data-testid="held-card" className="my-auto flex w-full max-w-[680px] shrink-0 flex-col rounded-dialog border border-line bg-panel">
          <div className="flex flex-col items-start gap-7 px-10 pb-9 pt-10">
            <HeldMark broken={held.broken} />
            <div data-rise="1" className="flex flex-col items-start gap-[14px] text-left">
              <h1 className="headline m-0 text-held leading-none">{held.broken ? HEADLINE.broken : HEADLINE.held}</h1>
              <p data-testid="held-fact" className="m-0 max-w-[520px] text-[16px] leading-normal text-text-2">
                {line}
              </p>
            </div>
            {held.task ? (
              <div data-rise="note" className="w-full max-w-[520px]">
                <TaskDone task={held.task} marked={marked} mark={mark} />
              </div>
            ) : null}
          </div>
          {reviewOpen ? (
            <div ref={reviewRef} className="overflow-hidden">
              <section id={reviewId} aria-label="Review this session" data-testid="held-review" className="flex flex-col gap-4 border-t border-line px-10 py-6">
                <WrapUp held={held} wrap={wrap} setWrap={setWrap} mark={mark} />
                <Parked sessionId={held.sessionId} />
              </section>
            </div>
          ) : null}
          <div data-testid="held-footer" className="flex flex-wrap items-center justify-between gap-3 border-t border-line px-6 py-4">
            <div className="flex items-center gap-2">
              <Button data-rise="note" variant="ghost" size="lg" className={SIDE} aria-expanded={reviewOpen && !closing} aria-controls={reviewId} onClick={toggleReview}>
                <PlusIcon size={12} className={`transition-transform duration-ui ease-ui ${reviewOpen && !closing ? "rotate-45" : ""}`} />
                Add a note
              </Button>
              {broke?.fix ? (
                <Button
                  data-rise="note"
                  variant="ghost"
                  size="lg"
                  className={SIDE}
                  onClick={() => {
                    const tab = broke.fix!.tab;
                    dismiss();
                    useStore.getState().openSetup(tab);
                  }}
                >
                  {broke.fix.label}
                </Button>
              ) : null}
            </div>
            <div data-rise="2" className="ml-auto flex gap-2">
              <Button variant="ghost" size="lg" className="gap-[10px] text-text" onClick={dismiss}>
                Done<span className="font-mono text-micro text-muted">Esc</span>
              </Button>
              <Button variant="primary" size="lg" className="gap-[10px] px-4" onClick={() => void enterAgain()}>
                Enter again<span aria-hidden="true" className="font-mono text-micro font-medium">↵</span>
              </Button>
            </div>
          </div>
        </article>
      </div>
    </div>
  );
}
