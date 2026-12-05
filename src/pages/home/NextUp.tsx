/** Next up: the next timed routine, item or event today, at the foot of the Today list. */
import { useStore } from "../../state/store";
import { useAgenda } from "../../state/calendar";
import { useNow } from "../../lib/useNow";
import { Odometer } from "../../components/Odometer";
import { EventMark } from "../week/marks";
import { minutes } from "../../lib/time";
import { nextUp, todayKey } from "../../lib/planner";
import { at } from "./card";

/**
 * Next up (decided 2026-11-16): the ruler above measures the day, so the foot of the list looks
 * ahead instead. The next timed routine, item or event today, with a live countdown, leaving out
 * the block the focus card already suggests.
 */
export function NextUpStrip() {
  const dailyResetTime = useStore((s) => s.settings.dailyResetTime);
  const suggestion = useStore((s) => s.suggestion);
  const now = useNow(15_000);
  const today = todayKey(new Date(now), dailyResetTime);
  const agenda = useAgenda([today]);
  const next = nextUp(agenda[today] ?? [], now, suggestion?.state === "next" ? suggestion.item.key : null);
  return (
    <div data-testid="next-strip" className="flex h-10 shrink-0 items-center gap-[10px] border-t border-line bg-panel-footer px-[14px] text-meta">
      {next ? (
        <>
          {next.item.kind === "event" ? <EventMark /> : <span aria-hidden="true" className="h-[7px] w-[7px] shrink-0 rounded-full bg-sealed" />}
          <span className="shrink-0 text-muted">Next up</span>
          <span title={next.item.title} className="min-w-0 truncate font-medium text-text">{next.item.title}</span>
          <span className="shrink-0 font-mono text-muted">at {at(next.startsAt)}</span>
          <span className="ml-auto shrink-0 text-muted">
            in <Odometer text={minutes(Math.max(1, Math.ceil((next.startsAt - now) / 60_000)))} direction="down" className="font-mono font-medium text-sealed-text" />
          </span>
        </>
      ) : (
        <span className="text-muted">Nothing else on the clock today.</span>
      )}
    </div>
  );
}
