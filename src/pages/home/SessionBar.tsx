/** The Sealed, Break and In event cards: the Open card's shape, filled with the running session, the break countdown or the meeting. */
import { useMemo } from "react";
import { selectedProfile, useStore } from "../../state/store";
import { meetingLabels } from "../../lib/calendar";
import { useNow } from "../../lib/useNow";
import { native } from "../../lib/native";
import { Button, Kbd } from "../../components/Button";
import { Odometer } from "../../components/Odometer";
import { BREAK_TIPS, pick } from "../headlines";
import { SAMPLE_EVENT } from "../placeholders";
import { countdown } from "../../lib/time";
import { at, SLOT, CHIP, ROW, Field, Track } from "./card";
import { RemoteSealLine } from "./FocusPanel";
import { shortcutLabel } from "../../lib/shortcuts";

export function SessionBar() {
  const session = useStore((s) => s.session);
  // The dev state toggle seals without a session; show the plan instead of a countdown.
  const fallbackProfile = useStore(selectedProfile)?.name ?? "No profile";
  const duration = useStore((s) => s.durationMin);
  const sealedAt = useStore((s) => s.sealedAt);
  const openEndEarly = useStore((s) => s.openEndEarly);

  const planned = session?.plannedMinutes ?? duration;
  const remaining = session?.remainingMs ?? planned * 60_000;
  const elapsedMin = session ? Math.floor(session.elapsedMs / 60_000) : 0;
  const leftMin = Math.max(0, Math.ceil(remaining / 60_000));
  const progress = session ? session.elapsedMs / (planned * 60_000) : 0;
  const ends = session?.endsAt ?? (sealedAt ?? Date.now()) + planned * 60_000;
  const sealed = session?.sealedCount ?? 0;
  const attempts = session?.attempts ?? 0;
  const name = session?.profileName ?? fallbackProfile;

  return (
    <section data-testid="session-bar" aria-label="Sealed session" className="relative flex shrink-0 flex-col gap-[14px] overflow-hidden rounded-dialog border border-sealed-line bg-sealed-tint p-[18px]">
      {/* The same top slot as Open (2026-11-17), with only what the cells below don't show. */}
      <div data-testid="sealed-slot" className={`${SLOT} border-sealed-line bg-panel`}>
        <span className={`${CHIP} bg-sealed text-sealed-on`}>{session?.idle ? "Paused" : "Sealed"}</span>
        {session?.task ? <span title={session.task.title} className="min-w-0 truncate text-body font-medium text-text">{session.task.title}</span> : null}
        {session?.goal && session.goal !== session.task?.title ? <span title={session.goal} className="min-w-0 truncate text-body font-medium text-text">{session.goal}</span> : null}
        <span className="ml-auto shrink-0 truncate pr-2 text-meta text-text-2">
          {session?.broken
            ? "Seal broken, the streak resets"
            : session?.idle
              ? "Idle, the seal extends until you're back"
              : `Ends ${at(ends)} · ${sealed} sealed · ${attempts} ${attempts === 1 ? "attempt" : "attempts"} blocked`}
        </span>
      </div>
      <div className={ROW}>
        <Field label="Profile" cell="sealed">
          <span className="truncate text-[15px] font-semibold text-text">{name}</span>
        </Field>
        <Field label="Time left" cell="sealed">
          <span role="timer" aria-label={`${leftMin} min left`} className="flex items-center gap-[0.35em] font-mono text-[15px] font-medium text-sealed-text">
            <Odometer text={String(leftMin)} direction="down" />
            <span aria-hidden="true">min</span>
          </span>
        </Field>
        <div data-sealed-cell className="flex min-w-0 flex-col gap-[7px]">
          <span className="label truncate">
            <span className="font-mono">{elapsedMin}</span> of <span className="font-mono">{planned}</span> min
          </span>
          {/* Two boxes the size of the fields beside them (decided 2026-11-16). The exit stays
              quiet: neutral text, no accent; ending early is a choice, not the main action. */}
          <div className="grid h-cta grid-cols-2 gap-2">
            <Button size="cell" onClick={openEndEarly} className="w-full text-text-2!">
              End early
            </Button>
            {/* The shortcut shows only while the button has room for it (2026-11-20). */}
            <Button size="cell" onClick={() => void native.showCompact()} className="@container w-full text-text-2!">
              Compact
              <span data-testid="compact-kbd" className="hidden @[150px]:inline">
                <Kbd>{shortcutLabel("compact")}</Kbd>
              </span>
            </Button>
          </div>
        </div>
      </div>
      <RemoteSealLine sealedHere />
      <Track progress={progress} tone="sealed" />
      {/* The seal: Enter focus's fill lands here as a line, holds, then shows the track beneath. */}
      <span data-seal-line aria-hidden="true" className="invisible absolute inset-x-0 bottom-0 z-[2] h-[2px] bg-sealed opacity-0" />
    </section>
  );
}

/** A break after a seal: a calm countdown, your Distractions list still closed, and
 *  the next block one click away. Ending it early is free. */
export function BreakBar() {
  const brk = useStore((s) => s.brk)!;
  const now = useNow(1000);
  const left = Math.max(0, brk.until - now);
  const progress = 1 - left / (brk.minutes * 60_000);
  const profileName = useStore((s) => s.profiles.find((p) => p.id === brk.profileId)?.name);
  return (
    <section data-testid="break-bar" aria-label="Break" className="relative flex flex-col gap-[14px] overflow-hidden rounded-dialog border border-line bg-panel p-[18px]">
      <p className="m-0 h-[18px] shrink-0 truncate text-meta leading-[18px] text-text-2">
        <span className="font-medium text-text">Break</span> · {pick(BREAK_TIPS, brk.until)} · your Distractions list waits too
      </p>
      <div className={ROW}>
        <Field label="Break left">
          <span role="timer" aria-label={`${countdown(left)} of break left`} className="font-mono text-[15px] font-medium text-text">
            {countdown(left)}
          </span>
        </Field>
        <div className="flex min-w-0 flex-col gap-[6px]">
          <Button variant="primary" className="w-full" onClick={() => void useStore.getState().nextBlock(brk)}>
            Next block{profileName ? `: ${profileName}` : ""}
          </Button>
          <Button variant="ghost" className="w-full" onClick={() => void native.breakEnd()}>
            End break
          </Button>
        </div>
      </div>
      <Track progress={progress} tone="open" />
    </section>
  );
}

/** The meeting holding focus (In event): the same card as Open and Sealed, in coral. */
export function EventBar() {
  const meeting = useStore((s) => s.meeting);
  const queued = useStore((s) => s.focusQueued);
  const setQueued = useStore((s) => s.setFocusQueued);
  const profile = useStore(selectedProfile);
  const now = useNow(1_000);
  // The dev toggle has no meeting: a sample 60-minute one, 18 minutes from its end.
  const sample = useMemo(() => ({ startMs: Date.now() - 42 * 60_000, endMs: Date.now() + 18 * 60_000 }), []);
  const e = meeting ? meetingLabels(meeting, now) : SAMPLE_EVENT;
  const { startMs, endMs } = meeting ?? sample;
  const left = Math.max(0, endMs - now);
  // Whole minutes, like the sealed timer.
  const leftMin = Math.ceil(left / 60_000);
  const range = `${at(startMs)} to ${at(endMs)}`;
  const until = at(endMs);
  const progress = endMs > startMs ? (now - startMs) / (endMs - startMs) : 0;
  return (
    <section data-testid="event-bar" aria-label="In event" className="relative flex shrink-0 flex-col gap-[14px] overflow-hidden rounded-dialog border border-event-line bg-panel p-[18px]">
      {/* The same top slot as Open (2026-11-17); the time left is in the cell below. */}
      {/* The chip is tinted with plain text: white on the event fill was 2.3:1. The event color
          is the dot; text on event-tint passes 4.5:1 in every theme (5.5:1 at the least). */}
      <div data-testid="event-slot" className={`${SLOT} border-event-line bg-panel`}>
        <span data-event-chip className={`${CHIP} inline-flex items-center gap-[5px] bg-event-tint text-text`}>
          <span aria-hidden="true" className="h-[6px] w-[6px] rounded-full bg-event" />
          In event
        </span>
        <span title={range} className="min-w-0 truncate font-mono text-meta text-text-2">{range}</span>
        {meeting?.htmlLink ? (
          <Button variant="quiet" size="sm" className="ml-auto" onClick={() => void native.gcalOpen(meeting.htmlLink!)}>
            Open in Google
          </Button>
        ) : null}
      </div>
      <div className={ROW}>
        <Field label="Event">
          <span title={e.title} className="truncate text-[15px] font-semibold text-text">{e.title}</span>
        </Field>
        <Field label="Time left">
          <span role="timer" aria-label={`${leftMin} min left`} className="flex items-center gap-[0.35em] font-mono text-[15px] font-medium text-text">
            <Odometer text={String(leftMin)} direction="down" />
            <span aria-hidden="true">min</span>
          </span>
        </Field>
        <div className="flex min-w-0 flex-col gap-[7px]">
          <span className="label truncate">{queued && profile ? `${profile.name} starts when it ends` : "Focus unlocks when it ends"}</span>
          {queued ? (
            <Button variant="ghost" size="cell" className="w-full" onClick={() => setQueued(false)}>
              Cancel queue
            </Button>
          ) : (
            <Button variant="tint" size="cell" className="w-full" disabled={!profile} onClick={() => setQueued(true)}>
              Queue focus at {until}
            </Button>
          )}
        </div>
      </div>
      <Track progress={progress} tone="event" />
    </section>
  );
}
