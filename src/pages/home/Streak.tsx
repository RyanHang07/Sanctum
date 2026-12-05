/** The streak chip and its 7-day strip (day cells and the strip's key). Opens Stats. */
import { useStore } from "../../state/store";
import { Odometer } from "../../components/Odometer";
import { useFocusToday } from "../../state/session";
import { minutes } from "../../lib/time";
import type { DayStat, StatsOverview } from "../../lib/types";

/** A day's cell in the strip: 6 by 12, the decided day states. Kept is the second color. */
function DayCell({ d, today, focused, goal, met }: { d: DayStat; today: boolean; focused: number; goal: number; met: boolean }) {
  const base = "relative box-border block h-3 w-[6px] rounded-[2px]";
  if (today && (d.status === "today" || d.status === "kept")) {
    // Today fills with the accent as you focus; at the goal the kept layer crossfades in over it.
    return (
      <span data-status={met ? "kept" : "today"} data-today-cell className={`${base} border border-sealed`}>
        <span
          className="absolute inset-x-0 bottom-0 h-full origin-bottom rounded-[1px] bg-sealed transition-transform duration-glide ease-glide"
          style={{ transform: `scaleY(${Math.min(1, goal > 0 ? focused / goal : 0)})` }}
        />
        {met ? <span data-cell-kept className="absolute -inset-px rounded-[2px] bg-second ring-1 ring-second-line" /> : null}
      </span>
    );
  }
  const look: Partial<Record<DayStat["status"], string>> = {
    kept: "bg-second ring-1 ring-second-line",
    missed: "border border-muted",
    broken: "bg-broken",
    rest: "border border-dashed border-check-line",
  };
  return <span data-status={d.status} className={`${base} ${look[d.status] ?? "bg-line opacity-50"}`} />;
}

/** The days strip's key: shown only while the streak is hovered or focused, beside it, so the chip never moves. */
function StripKey() {
  const swatch = "relative box-border block h-[10px] w-[6px] overflow-hidden rounded-[2px]";
  return (
    <span
      data-testid="streak-key"
      aria-hidden="true"
      className="pointer-events-none absolute right-[calc(100%+8px)] top-[-1px] flex h-control items-center gap-[9px] whitespace-nowrap rounded-control border border-line bg-panel px-[10px] text-micro text-muted opacity-0 transition-[clip-path,opacity] duration-state ease-ui [clip-path:inset(0_0_0_100%)] group-hover:opacity-100 group-hover:delay-150 group-hover:[clip-path:inset(0)] group-focus-visible:opacity-100 group-focus-visible:delay-150 group-focus-visible:[clip-path:inset(0)]"
    >
      <span className="flex items-center gap-1">
        <span className={`${swatch} bg-second ring-1 ring-second-line`} />
        Kept
      </span>
      <span className="flex items-center gap-1">
        <span className={`${swatch} border border-muted`} />
        Missed
      </span>
      <span className="flex items-center gap-1">
        <span className={`${swatch} border border-sealed`}>
          <span className="absolute inset-x-0 bottom-0 h-1/2 bg-sealed" />
        </span>
        Today
      </span>
    </span>
  );
}

/** The streak and the last 7 days. Opens Stats. */
export function StreakChip({ o, delay }: { o: StatsOverview | null; delay: number }) {
  const navigate = useStore((s) => s.navigate);
  const { minutes: focused, goal, met } = useFocusToday();
  const n = o?.currentStreak ?? 0;
  const days = o?.days ?? [];
  const kept = days.filter((d, i) => d.status === "kept" || (i === days.length - 1 && met)).length;
  const label = `${n} day streak, ${kept} of the last ${days.length || 7} days kept${met ? "" : `, today ${minutes(focused)} of ${minutes(goal)}`}. Open Stats`;
  return (
    <button
      type="button"
      data-testid="streak"
      aria-label={label}
      onClick={() => navigate("stats")}
      className="group relative flex h-control shrink-0 items-center gap-[10px] rounded-control border border-line bg-panel px-[10px] text-meta text-text transition-colors duration-ui ease-ui hover:border-line-input"
    >
      <Odometer text={String(n)} delay={delay} className="font-mono font-medium" />
      {/* The dot sits in its own slot, the same gap on each side (2026-11-21). */}
      <span className="flex items-center gap-[6px]">
        <span className="text-muted">day streak</span>
        {/* Never miss twice: yesterday was missed, so today keeps it alive. */}
        {o?.streakAtRisk && o.days.at(-1)?.status === "today" ? (
          <>
            <span data-testid="streak-dot" aria-hidden="true" className="text-muted">
              ·
            </span>
            <span className="text-text-2">keep it today</span>
          </>
        ) : null}
      </span>
      <span className="flex items-center gap-[3px]" aria-hidden="true">
        {days.map((d, i) => (
          <DayCell key={d.date} d={d} today={i === days.length - 1} focused={focused} goal={goal} met={met} />
        ))}
      </span>
      <StripKey />
    </button>
  );
}
