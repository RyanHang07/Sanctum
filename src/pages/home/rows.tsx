/** The Today list's parts: task and event rows, drag to reorder, the Today | Tomorrow tabs and the column heads. */
import { useEffect, useRef, useState, type ReactNode } from "react";
import { useStore } from "../../state/store";
import { usePlanner } from "../../state/planner";
import { Check, HIT, useSlidingIndicator } from "../../components/controls";
import { cutoffLabel, marked, useTomorrowItems } from "../Tomorrow";
import { EventMark } from "../week/marks";
import { canMove, drag as dayDrag, moveTo } from "../week/drag";
import { selectProps, selectable, useSelectedKey } from "../itemSelect";
import { DUR, EASE, gsap } from "../../lib/gsap";
import { useMotion } from "../../lib/useMotion";
import { blockTimes, canReorder, shortTime, type AgendaItem } from "../../lib/planner";
import type { TaskLink } from "../../lib/types";

/** One row: a routine or an item you can check off, focus on, and (untimed) drag into place. */
export function TaskRow({ t, current, linked, canLink, tag, drag }: { t: AgendaItem; current: boolean; linked: boolean; canLink: boolean; tag?: string; drag: DragKit }) {
  const toggle = usePlanner((s) => s.toggle);
  const movable = canReorder(t);
  // In the tabs view, a one-time item can also be dropped on the other day's tab.
  const crossDay = useStore((s) => s.settings.tomorrowTab) && canMove(t);
  const over = drag.over?.key === t.key ? drag.over.after : null;
  const selected = useSelectedKey() === t.key;
  const sel = selectProps(t, selected);
  // A one-time item drags only once it's selected (2026-11-20): a stray press-and-move on
  // another row does nothing. Routines aren't selected; they reorder as before.
  const held = selected || !selectable(t);
  const grabbable = (movable || crossDay) && held;
  return (
    <div
      data-now={current || undefined}
      data-testid="task-row"
      data-key={t.key}
      draggable={grabbable || undefined}
      {...sel}
      onKeyDown={(e) => {
        sel.onKeyDown?.(e);
        // Alt+Up / Alt+Down: the keyboard way to drag.
        if (!movable || !e.altKey || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return;
        e.preventDefault();
        drag.nudge(t, e.key === "ArrowUp" ? -1 : 1);
      }}
      onDragStart={(e) => {
        if (!held) return void e.preventDefault();
        // Also the shared drag, so the other day's tab can take it (2026-11-20).
        if (crossDay) dayDrag.item = t;
        if (movable) drag.start(e, t);
        else if (crossDay) {
          e.dataTransfer.effectAllowed = "move";
          e.dataTransfer.setData("text/plain", t.title);
        }
      }}
      onDragEnd={() => {
        dayDrag.item = null;
        drag.end();
      }}
      onDragOver={(e) => drag.overRow(e, t)}
      onDrop={(e) => drag.drop(e, t)}
      className={`group @container relative flex h-row shrink-0 items-center gap-[10px] border-l-2 px-[14px] transition-colors duration-ui ease-ui hover:bg-raised ${
        current || linked ? "border-l-sealed bg-sealed-tint" : selected ? "border-l-text-2 bg-raised" : "border-l-transparent"
      } ${grabbable && movable ? "cursor-grab active:cursor-grabbing" : grabbable ? "cursor-grab" : ""} ${drag.dragging === t.key ? "opacity-40" : ""}`}
    >
      {over !== null ? <span aria-hidden="true" className={`pointer-events-none absolute inset-x-[14px] h-[2px] rounded-full bg-sealed ${over ? "bottom-0" : "top-0"}`} /> : null}
      {(() => {
        const multi = t.kind === "routine" && (t.sessionsTarget ?? 1) > 1;
        const partial = multi && (t.sessionsDone ?? 0) > 0 && !t.done;
        const label = multi ? `${t.title} (${t.sessionsDone ?? 0} of ${t.sessionsTarget} sessions)` : t.title;
        return (
          <>
            <Check
              checked={multi ? (t.done ? true : partial ? "mixed" : false) : t.done}
              done={t.done}
              partial={partial}
              label={label}
              onToggle={() => void toggle(t)}
            />
            <span title={t.title} className={`min-w-0 grow truncate text-body transition-colors duration-ui ease-ui ${t.done ? "text-muted line-through" : "text-text"}`}>{t.title}</span>
            {multi ? <span className="hidden shrink-0 rounded-[4px] @[220px]:inline border border-line-input px-[6px] py-[1px] font-mono text-micro text-muted">{t.sessionsDone ?? 0}/{t.sessionsTarget}</span> : null}
          </>
        );
      })()}
      {current ? <span className="text-micro font-medium text-sealed-text">Now</span> : null}
      {canLink && !t.done ? (
        // Links the next session to this task (and its profile). Shown on hover, kept while linked.
        <button
          type="button"
          aria-pressed={linked}
          aria-label={linked ? `Unlink ${t.title}` : `Focus on ${t.title}`}
          onClick={() => useStore.getState().setFocusTask(linked ? null : { kind: t.kind as TaskLink["kind"], id: t.id, date: t.date, title: t.title, profileId: t.profileId })}
          className={`${HIT} hidden h-5 shrink-0 items-center rounded-[4px] px-[7px] text-micro font-medium @[340px]:flex transition-[opacity,color,background-color] duration-ui ease-ui focus-visible:opacity-100 ${
            linked ? "bg-sealed text-sealed-on" : "border border-line-input text-text-2 opacity-0 hover:text-text group-hover:opacity-100"
          }`}
        >
          {linked ? "For focus" : "Focus"}
        </button>
      ) : null}
      {/* Narrow rows give the title the room: Focus goes first, then the type, then the time (2026-11-20). */}
      {tag ? <span className="hidden h-5 shrink-0 items-center rounded-[4px] border border-line-input px-[7px] text-micro text-text-2 @[300px]:flex">{tag}</span> : null}
      {/* No time, no time column: the tag sits at the far right. */}
      {t.time ? <span className="hidden w-[46px] shrink-0 text-right font-mono text-micro text-muted @[220px]:block">{shortTime(t.time)}</span> : null}
    </div>
  );
}

export function EventRow({ t, now, tag }: { t: AgendaItem; now: number; tag?: string }) {
  const times = blockTimes(t);
  const past = times ? times.endsAt <= now : false;
  const selected = useSelectedKey() === t.key;
  return (
    <div
      data-kind="event"
      {...selectProps(t, selected)}
      className={`@container flex h-row shrink-0 items-center gap-[10px] border-l-2 px-[14px] transition-colors duration-ui ease-ui hover:bg-raised ${selected ? "border-l-text-2 bg-raised" : "border-l-transparent"}`}
    >
      <EventMark size={16} />
      <span title={t.title} className={`min-w-0 grow truncate text-body ${past ? "text-muted" : "text-text-2"}`}>{t.title}</span>
      {tag ? <span className="hidden shrink-0 rounded-[4px] border border-line-input px-[6px] py-[1px] text-micro text-text-2 @[300px]:inline">{tag}</span> : null}
      <span title={t.event?.calendarName ?? "Calendar"} className="hidden max-w-[120px] shrink-0 truncate @[340px]:inline text-micro text-muted">{t.event?.calendarName ?? "Calendar"}</span>
      <span className="hidden w-[46px] shrink-0 text-right font-mono text-micro text-muted @[220px]:block">{t.time ? shortTime(t.time) : "all day"}</span>
    </div>
  );
}

export interface DragKit {
  dragging: string | null;
  over: { key: string; after: boolean } | null;
  start: (e: React.DragEvent, t: AgendaItem) => void;
  end: () => void;
  overRow: (e: React.DragEvent, t: AgendaItem) => void;
  drop: (e: React.DragEvent, t: AgendaItem) => void;
  /** Moves an item one place up (-1) or down (1) among the ones it can swap with. */
  nudge: (t: AgendaItem, dir: -1 | 1) => void;
}

/**
 * Drag to reorder untimed, open items within one column. `save` gets the moved item, the one it
 * landed on, and whether it went below it.
 */
export function useReorder(items: readonly AgendaItem[], save: (moved: AgendaItem, target: AgendaItem, after: boolean) => void): DragKit {
  // The dragged item lives in a ref too, so drag events between renders see it.
  const held = useRef<AgendaItem | null>(null);
  const [dragging, setDragging] = useState<AgendaItem | null>(null);
  const [over, setOver] = useState<{ key: string; after: boolean } | null>(null);
  const fits = (t: AgendaItem) => held.current !== null && canReorder(t) && t.kind === held.current.kind && t.key !== held.current.key;
  const below = (e: React.DragEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    return e.clientY > r.top + r.height / 2;
  };
  // A row dropped on the other day's tab leaves the list mid-drag, so its own dragend never
  // comes and it would stay dimmed when it returns (2026-11-20). Any drag's end clears it.
  useEffect(() => {
    if (!dragging) return;
    const clear = () => {
      held.current = null;
      setDragging(null);
      setOver(null);
    };
    window.addEventListener("dragend", clear, true);
    window.addEventListener("drop", clear);
    return () => {
      window.removeEventListener("dragend", clear, true);
      window.removeEventListener("drop", clear);
    };
  }, [dragging]);
  return {
    dragging: dragging?.key ?? null,
    over,
    start: (e, t) => {
      held.current = t;
      setDragging(t);
      e.dataTransfer.effectAllowed = "move";
      e.dataTransfer.setData("text/plain", t.title);
    },
    end: () => {
      held.current = null;
      setDragging(null);
      setOver(null);
    },
    overRow: (e, t) => {
      if (!fits(t)) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = "move";
      const after = below(e);
      if (over?.key !== t.key || over.after !== after) setOver({ key: t.key, after });
    },
    nudge: (t, dir) => {
      const peers = items.filter((i) => canReorder(i) && i.kind === t.kind);
      const next = peers[peers.findIndex((i) => i.key === t.key) + dir];
      if (!next) return;
      save(t, next, dir > 0);
      // The row moves in the DOM; keep the keyboard on it.
      requestAnimationFrame(() => document.querySelector<HTMLElement>(`[data-key="${t.key}"] [role="checkbox"]`)?.focus());
    },
    drop: (e, t) => {
      const moved = held.current;
      if (!fits(t) || !moved) return;
      e.preventDefault();
      save(moved, t, below(e));
      held.current = null;
      setDragging(null);
      setOver(null);
    },
  };
}

/**
 * The tabs variant's header (2026-11-20): Today and Tomorrow as the column's own headings, body
 * size, with one underline that slides to the picked day. Tomorrow carries a second-color dot
 * when anything is before noon, from either tab. Each tab takes a dropped item and moves it to
 * its day.
 */
export function DayTabs({ tab, onTab, today, todayDate, tomorrow }: { tab: "today" | "tomorrow"; onTab: (t: "today" | "tomorrow") => void; today: AgendaItem[]; todayDate: string; tomorrow: string }) {
  const next = useTomorrowItems(tomorrow);
  const before = useStore((s) => s.settings.tomorrowMarkBefore);
  // The dot: anything open tomorrow, or (with a cutoff) what starts before it.
  const morning = next.filter((i) => marked(i, before)).length;
  const what = before === null ? "planned" : `before ${cutoffLabel(before)}`;
  const shown = (tab === "today" ? today : next).filter((i) => i.kind !== "event");
  const root = useRef<HTMLDivElement>(null);
  const line = useRef<HTMLSpanElement>(null);
  useSlidingIndicator(root, line, tab);
  // The dot bumps and settles when tomorrow gains something (a day reset, an item added), so the
  // change is noticed; it sits still on first paint (2026-11-20). Reduced motion: it just appears.
  const dot = useRef<HTMLSpanElement>(null);
  const seen = useRef(morning);
  const { run } = useMotion(root);
  // Tomorrow's first load isn't news: until it's in, the dot just takes its place.
  const ready = usePlanner((s) => s.loaded && !!s.range && s.range[1] >= tomorrow);
  const settled = useRef(ready);
  useEffect(() => {
    const was = seen.current;
    seen.current = morning;
    // The render that brings the first load in counts as first paint too.
    const first = !settled.current;
    // Once in, a later reload (a new tomorrow at the reset) is news.
    settled.current ||= ready;
    if (first || !dot.current || morning <= was) return;
    const from = was === 0 ? 0 : 1;
    run(() =>
      gsap
        .timeline({ id: "tomorrow-dot" })
        .fromTo(dot.current, { scale: from }, { scale: 1.6, duration: DUR.ui, ease: EASE.ui })
        .to(dot.current, { scale: 1, duration: DUR.state, ease: EASE.glide, clearProps: "transform" }),
    );
  }, [morning, ready]);
  const [over, setOver] = useState<"today" | "tomorrow" | null>(null);
  const dateOf = (d: "today" | "tomorrow") => (d === "today" ? todayDate : tomorrow);
  const fits = (d: "today" | "tomorrow") => !!dayDrag.item && canMove(dayDrag.item) && dayDrag.item.date !== dateOf(d);
  const tabFor = (d: "today" | "tomorrow", label: string) => (
    <button
      key={d}
      type="button"
      role="tab"
      aria-selected={tab === d}
      data-indicator-item={d}
      onClick={() => onTab(d)}
      onDragOver={(e) => {
        if (!fits(d)) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "move";
        if (over !== d) setOver(d);
      }}
      onDragLeave={() => setOver(null)}
      onDrop={(e) => {
        const item = dayDrag.item;
        setOver(null);
        if (!item || !fits(d)) return;
        e.preventDefault();
        dayDrag.item = null;
        void moveTo(item, dateOf(d));
      }}
      className={`relative flex h-10 items-center gap-[6px] rounded-t-control px-[6px] text-body font-semibold transition-colors duration-ui ease-ui ${
        tab === d ? "text-text" : "text-muted hover:text-text-2"
      } ${over === d ? "bg-sealed-tint text-text" : ""}`}
    >
      {label}
      {d === "tomorrow" && morning ? (
        <span ref={dot} data-tomorrow-dot aria-hidden="true" title={`${morning} ${what}`} className="h-[6px] w-[6px] rounded-full bg-second" />
      ) : null}
      {d === "tomorrow" && morning ? <span className="sr-only">, {morning} {what}</span> : null}
    </button>
  );
  return (
    <div className="flex h-10 shrink-0 items-stretch gap-2 px-[8px]">
      <div ref={root} role="tablist" aria-label="Day" className="relative flex items-stretch gap-1">
        {/* The underline: a 2px bar that slides under the picked day. */}
        <span ref={line} aria-hidden="true" className="pointer-events-none absolute bottom-[-1px] left-0 !h-[2px] rounded-full bg-sealed opacity-0" />
        {tabFor("today", "Today")}
        {tabFor("tomorrow", "Tomorrow")}
      </div>
      <span className="grow" />
      <span className="flex items-center pr-[6px] font-mono text-meta text-muted">
        {shown.filter((t) => t.done).length}/{shown.length}
      </span>
    </div>
  );
}

export function ColumnHead({ title, items, first }: { title: string; items: AgendaItem[]; first?: ReactNode }) {
  const tasks = items.filter((i) => i.kind !== "event");
  return (
    <div className="flex h-10 shrink-0 items-center gap-2 px-[14px]">
      {first}
      <h2 className="m-0 grow text-body font-semibold text-text">{title}</h2>
      <span className="font-mono text-meta text-muted">
        {tasks.filter((t) => t.done).length}/{tasks.length}
      </span>
    </div>
  );
}
