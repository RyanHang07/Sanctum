/** Home's hooks: today's agenda, the row a running seal belongs to, and the enter-focus and goal-kept moments. */
import { useEffect, useMemo, useRef, useState } from "react";
import { useStore } from "../../state/store";
import { useAgenda } from "../../state/calendar";
import { DUR, EASE, RISE_FROM, RISE_STAGGER, RISE_TO, gsap, useGSAP } from "../../lib/gsap";
import { getMoment, useMotion } from "../../lib/useMotion";
import { blockTimes, todayKey, type AgendaItem } from "../../lib/planner";
import type { TaskLink } from "../../lib/types";

/** Same task: kind, id, and day. */
export const sameTask = (a: Pick<TaskLink, "kind" | "id" | "date">, b: Pick<AgendaItem, "kind" | "id" | "date">) =>
  a.kind === b.kind && a.id === b.id && a.date === b.date;

/** Today's routines, items, and calendar events. */
export function useTodayAgenda(): AgendaItem[] {
  const dailyResetTime = useStore((s) => s.settings.dailyResetTime);
  const today = todayKey(new Date(), dailyResetTime);
  const days = useMemo(() => [today], [today]);
  return useAgenda(days)[today] ?? [];
}

/** The item a running seal belongs to: its linked task, or a block that is now with the session's profile. */
export function useNowKey(items: AgendaItem[]): string | null {
  const session = useStore((s) => s.session);
  if (!session) return null;
  const task = session.task;
  if (task) return items.find((i) => sameTask(task, i))?.key ?? null;
  const now = Date.now();
  return (
    items.find((i) => {
      const t = blockTimes(i);
      return t && i.profileId === session.profileId && t.startsAt <= now && now < t.endsAt;
    })?.key ?? null
  );
}

/**
 * Entering focus (motion spec §3; "draw the line", 2026-11-17): driven by state, not the click, so
 * Ctrl Enter, the tray and a scheduled start all play it. Nothing travels across the card:
 *   1. the Enter focus fill fades where it was,
 *   2. the card's border and fill warm from Open's to Sealed's,
 *   3. the seal line draws along the bottom edge, left to right,
 *   4. the top slot, then the cells, fade in place, and the headline settles,
 *   5. the line holds a beat, then fades to the real track beneath.
 * The store's subscription runs inside set(), before React swaps the cards, so it can measure the
 * open card. A session resumed at launch never had an open card, so it plays nothing.
 * Leaving a seal straight back to Open (End early) settles in rather than snapping: the open card
 * rises the 6px every screen does, and the headline brightens (viewport audit, 2026-12-03).
 */
export function useEnterFocusMoment(root: React.RefObject<HTMLDivElement | null>, run: ReturnType<typeof useMotion>["run"]) {
  const appState = useStore((s) => s.appState);
  const from = useRef<{ fill: DOMRect | null; border: string; background: string } | null>(null);
  const was = useRef(appState);
  useEffect(
    () =>
      useStore.subscribe((s, p) => {
        if (p.appState !== "sealed" && s.appState === "sealed" && root.current) {
          const card = root.current.querySelector<HTMLElement>("[data-testid=focus-row]");
          if (!card) return;
          const css = getComputedStyle(card);
          from.current = {
            fill: root.current.querySelector("[data-seal-src]")?.getBoundingClientRect() ?? null,
            border: css.borderColor,
            background: css.backgroundColor,
          };
        }
      }),
    [root],
  );
  useGSAP(
    () => {
      const b = from.current;
      from.current = null;
      const before = was.current;
      was.current = appState;
      if (appState !== "sealed") {
        // Leaving mid-moment: finish it first, so nothing is left half-way.
        getMoment("enter-focus")?.progress(1);
        if (before === "sealed" && appState === "open" && root.current?.querySelector("[data-testid=focus-row]")) {
          run(() =>
            gsap
              .timeline({ id: "leave-focus" })
              .fromTo("[data-testid=focus-row]", RISE_FROM, { ...RISE_TO }, 0)
              .fromTo("[data-headline]", { opacity: 0.4 }, { opacity: 1, duration: DUR.state, ease: EASE.ui, clearProps: "opacity" }, 0),
          );
        }
        return;
      }
      const line = root.current?.querySelector("[data-seal-line]");
      const card = root.current?.querySelector("[data-testid=session-bar]");
      if (!b || !line || !card || !root.current) return;
      // Step 1 needs the old fill on screen for a moment: a stand-in where it was.
      let ghost: HTMLElement | null = null;
      if (b.fill) {
        ghost = document.createElement("div");
        ghost.setAttribute("aria-hidden", "true");
        ghost.className = "pointer-events-none fixed z-[3] rounded-control bg-sealed";
        Object.assign(ghost.style, { left: `${b.fill.left}px`, top: `${b.fill.top}px`, width: `${b.fill.width}px`, height: `${b.fill.height}px` });
        root.current.appendChild(ghost);
      }
      const drop = () => ghost?.remove();
      run(() => {
        const tl = gsap.timeline({ id: "enter-focus", onComplete: drop, onInterrupt: drop }).addLabel("seal", 0);
        if (ghost) tl.to(ghost, { opacity: 0, duration: DUR.ui, ease: EASE.exit }, "seal");
        return (
          tl
            .from(card, { borderColor: b.border, backgroundColor: b.background, duration: DUR.state, ease: EASE.ui, clearProps: "borderColor,backgroundColor" }, "seal")
            .fromTo(line, { autoAlpha: 1, transformOrigin: "0 50%", scaleX: 0 }, { scaleX: 1, duration: DUR.glide, ease: EASE.glide }, "seal+=0.05")
            .from("[data-testid=sealed-slot] > *", { opacity: 0, duration: DUR.state, ease: EASE.ui, stagger: RISE_STAGGER, clearProps: "opacity" }, 0.08)
            .from("[data-sealed-cell]", { opacity: 0, duration: DUR.state, ease: EASE.ui, stagger: RISE_STAGGER, clearProps: "opacity" }, 0.14)
            .fromTo("[data-headline]", { opacity: 0.4 }, { opacity: 1, duration: DUR.state, ease: EASE.ui, clearProps: "opacity" }, 0.1)
            .addLabel("line", 0.45)
            .to(line, { autoAlpha: 0, duration: DUR.glide, ease: EASE.exit, clearProps: "transform,opacity,visibility" }, "line+=0.2")
        );
      });
    },
    { scope: root, dependencies: [appState] },
  );
}

/**
 * Goal reached (motion spec §4): the day is kept. Only when the goal is met while Today is on
 * screen; mounting with the goal already met plays nothing, since a late celebration is stale.
 * Ruler, then the goal tick, then the day turns kept, then the streak (its odometer waits).
 */
export function useGoalMoment(root: React.RefObject<HTMLDivElement | null>, run: ReturnType<typeof useMotion>["run"], met: boolean) {
  const wasMet = useRef(met);
  const [justKept, setJustKept] = useState(false);
  useGSAP(
    () => {
      const kept = met && !wasMet.current;
      wasMet.current = met;
      if (!kept || !root.current) return;
      setJustKept(true);
      const has = (sel: string) => root.current!.querySelector(sel) !== null;
      run(() => {
        const tl = gsap.timeline({ id: "goal", defaults: { ease: EASE.drift }, onComplete: () => setJustKept(false) });
        tl.addLabel("flare", 0.3);
        if (has("[data-goal-glow]")) {
          tl.fromTo("[data-goal-glow]", { opacity: 0 }, { opacity: 1, duration: DUR.glide, ease: EASE.settle }, "flare").to("[data-goal-glow]", { opacity: 0.55, duration: DUR.drain, clearProps: "opacity" }, ">");
        }
        if (has("[data-goal-suffix]")) {
          tl.fromTo("[data-goal-suffix]", { clipPath: "inset(0 100% 0 0)" }, { clipPath: "inset(0 0% 0 0)", duration: DUR.state, ease: EASE.ui, clearProps: "clipPath" }, "flare");
        }
        tl.fromTo("[data-headline]", { opacity: 0.4 }, { opacity: 1, duration: DUR.state, ease: EASE.ui, clearProps: "opacity" }, 0.4).addLabel("kept", 0.55);
        if (has("[data-today-cell] [data-cell-kept]")) {
          tl.fromTo("[data-today-cell] [data-cell-kept]", { autoAlpha: 0 }, { autoAlpha: 1, duration: DUR.moment, clearProps: "opacity,visibility" }, "kept");
        }
        if (has("[data-strip-goal-glow]")) {
          tl.fromTo("[data-strip-goal-glow]", { opacity: 0 }, { opacity: 1, duration: DUR.drain, clearProps: "opacity" }, "kept");
        }
        return tl;
      });
    },
    { scope: root, dependencies: [met] },
  );
  return justKept;
}
