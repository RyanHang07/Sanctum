/** Home (Today): the page entry. Composes the date row, the headline and ruler, the state card and the Today panel from ./home. */
import { useRef } from "react";
import { SearchIcon } from "../components/icons";
import { useStore, type HomePanel } from "../state/store";
import { meetingLabels } from "../lib/calendar";
import { useMotion } from "../lib/useMotion";
import { useFocusToday, useWeekOverview } from "../state/session";
import { useRemoteFocus } from "../state/remoteSeals";
import { DayRuler } from "./DayRuler";
import { homeLine } from "./headlines";
import { SAMPLE_EVENT } from "./placeholders";
import { StreakChip } from "./home/Streak";
import { FocusPanel } from "./home/FocusPanel";
import { SessionBar, BreakBar, EventBar } from "./home/SessionBar";
import { useEnterFocusMoment, useGoalMoment } from "./home/hooks";
import { TodayPanel } from "./home/TodayPanel";
import { CustomizeMenu } from "./home/Customize";
import { shortcutLabel } from "../lib/shortcuts";
export { SLOT } from "./home/card";
export { enterFocus } from "./home/FocusPanel";

function formatDate(d: Date) {
  return d.toLocaleDateString("en-US", { weekday: "long", month: "long", day: "numeric" });
}

export function Home() {
  const root = useRef<HTMLDivElement>(null);
  const { run } = useMotion(root);
  const brk = useStore((s) => s.brk);
  const appState = useStore((s) => s.appState);
  const hidden = useStore((s) => s.settings.homeLayout.hidden);
  const meeting = useStore((s) => s.meeting);
  const finishing = useStore((s) => s.session !== null && s.session.remainingMs < 5 * 60_000);
  const { minutes: focused, goal, met } = useFocusToday();
  // Another device's seal counts on the ruler and total while it runs.
  useRemoteFocus();
  const overview = useWeekOverview();
  // Yesterday was missed and today isn't kept yet: the headline says so.
  const atRisk = !!overview?.streakAtRisk && overview.days.at(-1)?.status === "today";
  const headline = homeLine(appState, meeting ? meetingLabels(meeting, Date.now()) : SAMPLE_EVENT, new Date(), { finishing, goalMet: met, atRisk });
  const show = (p: HomePanel) => !hidden.includes(p);
  const open = appState === "open";
  const sealed = appState === "sealed";
  useEnterFocusMoment(root, run);
  const justKept = useGoalMoment(root, run, met);

  return (
    // Short windows scroll the page: the Today panel keeps its 220px floor rather than clipping.
    <div ref={root} className="flex h-full flex-col gap-[22px] overflow-y-auto overflow-x-hidden px-8 pb-[22px] pt-[26px]">
      <div className="flex min-h-control flex-wrap items-center gap-2 text-meta">
        <span className={`min-w-[160px] flex-1 text-body transition-colors duration-drain ease-ui ${open ? "text-muted" : "text-text"}`}>{formatDate(new Date())}</span>
        {/* Sealed, the streak, search and Customize step aside (decided 2026-11-16) and come back
            when the seal ends, the streak already counting it. An event keeps them. */}
        <div
          data-testid="home-tools"
          data-tools
          inert={sealed}
          aria-hidden={sealed || undefined}
          className={`flex items-center gap-2 transition-[opacity,visibility] ease-ui ${sealed ? "invisible opacity-0 duration-ui" : "visible opacity-100 duration-ui"}`}
        >
          {show("streak") ? <StreakChip o={overview} delay={justKept ? 0.95 : 0} /> : null}
          <button
            type="button"
            onClick={useStore.getState().openCommand}
            className="flex h-control w-[200px] items-center gap-2 rounded-control border border-line bg-panel px-[10px] text-body text-muted transition-colors duration-ui ease-ui hover:border-line-input hover:text-text-2"
          >
            <SearchIcon />
            <span className="grow text-left">Search or command</span>
            <span className="font-mono text-micro">{shortcutLabel("command")}</span>
          </button>
          <CustomizeMenu />
        </div>
      </div>

      <header className="flex flex-col gap-4">
        <h1 data-headline className="headline m-0 text-moment">
          {headline}
        </h1>
        <DayRuler minutes={focused} goal={goal} />
      </header>

      {appState === "open" && (brk ? <BreakBar /> : <FocusPanel />)}
      {appState === "sealed" && <SessionBar />}
      {appState === "event" && <EventBar />}

      {show("today") ? (
        <div className="flex min-h-[220px] grow flex-col">
          <TodayPanel strip={show("progress")} />
        </div>
      ) : null}
    </div>
  );
}
