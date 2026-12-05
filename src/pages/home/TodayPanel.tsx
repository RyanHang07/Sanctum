/** The Today panel: routines beside the day's items and events (or tomorrow's), with the progress strip and next up. */
import { useMemo, useRef } from "react";
import { ChevronIcon, PlusIcon } from "../../components/icons";
import { useStore } from "../../state/store";
import { usePlanner } from "../../state/planner";
import { useNow } from "../../lib/useNow";
import { QuickAddField } from "../../components/QuickAdd";
import { PendingTab } from "../week/Pending";
import { TomorrowList, useDayTab } from "../Tomorrow";
import { useSwap } from "../../lib/useSwap";
import { FADE_WHEN_MORE, useMoreBelow } from "../../lib/useMoreBelow";
import { ItemEditor, useClearSelection } from "../itemSelect";
import { CounterRow } from "../CounterRow";
import { Glide } from "../../lib/motion";
import { addDays, moveId, msUntilReset, openFirst, todayKey, type AgendaItem } from "../../lib/planner";
import { sameTask, useTodayAgenda, useNowKey } from "./hooks";
import { TaskRow, EventRow, type DragKit, useReorder, DayTabs, ColumnHead } from "./rows";
import { NextUpStrip } from "./NextUp";

// --- Panels: collapse to their header (remembered) or hide via Customize ---

/**
 * Today on Home: routines on the left, what belongs to this day on the right (one-time items and
 * calendar events). Timed items run in time order, untimed ones in the order you drag them into,
 * and checked-off items sink to the bottom.
 */
export function TodayPanel({ strip }: { strip: boolean }) {
  const all = useTodayAgenda();
  const dayList = useRef<HTMLDivElement>(null);
  const dayMore = useMoreBelow(dayList);
  const routinesList = useRef<HTMLDivElement>(null);
  const routinesMore = useMoreBelow(routinesList);
  // Tomorrow on Today (a setting, off by default, 2026-11-20): Today | Tomorrow on the list's
  // header; the list swaps like a screen.
  const tomorrowTab = useStore((s) => s.settings.tomorrowTab);
  const dayTab = useDayTab((s) => s.tab);
  const setDayTab = (tab: "today" | "tomorrow") => useDayTab.setState({ tab });
  // Only the dev panel bumps this, to replay the reset refresh without waiting for it.
  const resets = useDayTab((s) => s.resets);
  const tab = tomorrowTab ? dayTab : "today";
  // The day itself is part of the key: at the reset time, tomorrow becomes today and both lists
  // refresh with the same fade and rise (2026-11-20), instead of changing under you.
  const listDay = todayKey(new Date(useNow(30_000)), useStore.getState().settings.dailyResetTime);
  const { ref: daySwap, shown: shownKey } = useSwap<string>(`${tab}|${listDay}|${resets}`, "day-swap");
  const shownTab = shownKey.split("|")[0] as "today" | "tomorrow";
  const { ref: routinesSwap } = useSwap<string>(`${listDay}|${resets}`, "routines-reset");
  const routineList = usePlanner((s) => s.routines);
  const routines = useMemo(() => openFirst(all.filter((i) => i.kind === "routine")), [all]);
  // Counters sit at the top of Routines, in routine order; the rest list below.
  const counterOf = (i: AgendaItem) => routineList.find((r) => r.id === i.id && r.trackerId !== null);
  const counters = useMemo(
    () => all.filter((i) => i.kind === "routine" && counterOf(i)),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [all, routineList],
  );
  const listed = useMemo(() => routines.filter((i) => !counters.includes(i)), [routines, counters]);
  const day = useMemo(() => openFirst(all.filter((i) => i.kind !== "routine")), [all]);
  const tasks = useMemo(() => all.filter((i) => i.kind !== "event"), [all]);
  const profiles = useStore((s) => s.profiles);
  const nowKey = useNowKey(tasks);
  const focusTask = useStore((s) => s.focusTask);
  const canLink = useStore((s) => s.appState === "open" && !s.session);
  const collapsed = useStore((s) => s.settings.homeLayout.collapsed.includes("today"));
  const toggleCollapsed = useStore((s) => s.toggleHomeCollapsed);
  const dailyResetTime = useStore((s) => s.settings.dailyResetTime);
  const now = useNow();
  const resetMs = msUntilReset(new Date(now), dailyResetTime);
  const routinesTitle = resetMs <= 60 * 60_000 ? `Routines reset in ${Math.max(1, Math.ceil(resetMs / 60_000))}m` : "Routines";

  useClearSelection();
  const routineDrag = useReorder(listed, (moved, target, after) => {
    const ids = [...usePlanner.getState().routines].sort((a, b) => a.sort - b.sort).map((r) => r.id);
    void usePlanner.getState().reorderRoutines(moveId(ids, moved.id, target.id, after));
  });
  const dayDrag = useReorder(day, (moved, target, after) => {
    const ids = usePlanner
      .getState()
      .todos.filter((t) => t.dueDate === moved.date)
      .sort((a, b) => a.sort - b.sort)
      .map((t) => t.id);
    void usePlanner.getState().reorderTodos(moveId(ids, moved.id, target.id, after));
  });

  // Each row glides to its new place when the list reorders.
  const row = (t: AgendaItem, drag: DragKit) => (
    <Glide key={t.key}>
      {t.kind === "event" ? (
        <EventRow t={t} now={now} tag={profiles.find((p) => p.id === t.profileId)?.name} />
      ) : (
        <TaskRow
        t={t}
        current={t.key === nowKey}
        linked={canLink && focusTask !== null && sameTask(focusTask, t)}
        canLink={canLink}
        tag={profiles.find((p) => p.id === t.profileId)?.name}
        drag={drag}
      />
      )}
    </Glide>
  );

  return (
    <section aria-label="Today" className={`flex min-h-0 flex-col overflow-hidden rounded-panel border border-line bg-panel ${collapsed ? "" : "h-full"}`}>
      <div className={`grid shrink-0 grid-cols-2 ${collapsed ? "" : "border-b border-line"}`}>
        <ColumnHead
          title={routinesTitle}
          items={routines}
          first={
            <button
              type="button"
              aria-expanded={!collapsed}
              aria-label={collapsed ? "Show Today" : "Collapse Today"}
              onClick={() => toggleCollapsed("today")}
              className="-ml-1 flex h-6 w-6 items-center justify-center rounded-control text-faint transition-colors duration-ui ease-ui hover:bg-raised hover:text-text-2"
            >
              <ChevronIcon size={10} className={`transition-transform duration-ui ease-ui ${collapsed ? "-rotate-90" : ""}`} />
            </button>
          }
        />
        <div className="border-l border-line">
          {tomorrowTab ? (
            <DayTabs
              tab={dayTab}
              onTab={setDayTab}
              today={day}
              todayDate={todayKey(new Date(), dailyResetTime)}
              tomorrow={addDays(todayKey(new Date(), dailyResetTime), 1)}
            />
          ) : (
            <ColumnHead title="Today" items={day} />
          )}
        </div>
      </div>
      {collapsed ? null : (
        <div className="grid min-h-0 grow grid-cols-2">
          <div
            ref={(el) => {
              routinesList.current = el;
              routinesSwap.current = el;
            }}
            data-testid="routines-column"
            data-more={routinesMore || undefined}
            className={`flex min-h-0 flex-col overflow-y-auto pb-3 pt-1 ${FADE_WHEN_MORE}`}
          >
            {routines.length === 0 ? <p className="m-0 px-[14px] py-3 text-meta text-muted">No routines today.</p> : null}
            {counters.map((t) => (
              <Glide key={t.key}>
                <CounterRow item={t} routine={counterOf(t)!} />
              </Glide>
            ))}
            {listed.map((t) => row(t, routineDrag))}
          </div>
          <div data-testid="day-column" data-more={dayMore || undefined} className="group/day flex min-h-0 flex-col border-l border-line">
            <div ref={daySwap} data-testid="day-swap" className="flex min-h-0 grow flex-col">
              {shownTab === "today" ? (
                <QuickAddField
                  date={todayKey(new Date(), dailyResetTime)}
                  label="Add a task for today"
                  placeholder="Add a task for today"
                  prefix={<PlusIcon className="shrink-0 text-faint" />}
                  className="flex h-row shrink-0 cursor-text items-center gap-[10px] border-b border-line px-[14px] transition-colors duration-ui ease-ui hover:bg-raised"
                />
              ) : null}
              {/* With more below than fits, the list fades out at its foot and the dividers under it
                  step aside (2026-11-20), so a tight column keeps its room and still says so. */}
              <div ref={dayList} data-more={dayMore || undefined} className={`flex min-h-0 grow flex-col overflow-y-auto pb-3 pt-1 ${FADE_WHEN_MORE}`}>
                {shownTab === "tomorrow" ? (
                  <TomorrowList date={addDays(todayKey(new Date(), dailyResetTime), 1)} />
                ) : (
                  <>
                    {day.length === 0 ? <p className="m-0 px-[14px] py-3 text-meta text-muted">Nothing else planned today.</p> : null}
                    {day.map((t) => row(t, dayDrag))}
                  </>
                )}
              </div>
            </div>
            <PendingTab />
          </div>
        </div>
      )}
      {strip && !collapsed ? <NextUpStrip /> : null}
      <ItemEditor />
    </section>
  );
}
