/** The Open state card: the suggested slot or linked task, the Profile and Length pickers, Enter focus, the seal preview, and the lines under them (where you left off, another device's seal). */
import { useEffect, useMemo, useState } from "react";
import { LockIcon, XIcon } from "../../components/icons";
import { durationsMin } from "../../theme/tokens";
import { selectedProfile, useStore } from "../../state/store";
import { native } from "../../lib/native";
import { profileNote } from "../../lib/rules";
import { BUTTON_SIZES, Button, Kbd } from "../../components/Button";
import { remoteSealLine, useLiveRemoteSeals } from "../../state/remoteSeals";
import { FocusPicker } from "../FocusPicker";
import { OPEN_DONE, OPEN_IDLE, pick } from "../headlines";
import { joinNames } from "../../lib/time";
import { todayKey, type Suggestion } from "../../lib/planner";
import type { TaskLink } from "../../lib/types";
import { at, SLOT, CHIP, ROW } from "./card";
import { shortcutLabel } from "../../lib/shortcuts";

export const enterFocus = () => useStore.getState().enterFocus();

// --- Focus panel (suggested card + two snap wheels + a large Enter) ---

/** Running apps the selected profile would close, refreshed while the focus row is visible. */
function useSealPreview(profileId: number | undefined): string[] {
  const [names, setNames] = useState<string[]>([]);
  useEffect(() => {
    if (profileId === undefined) return setNames([]);
    let live = true;
    // One read at a time: the poll and the window's focus can't stack slow reads.
    let reading = false;
    const load = () => {
      // Hidden (in the tray, minimized): nothing to show, so no process scan; focus reloads it.
      if (reading || document.hidden) return;
      reading = true;
      void native
        .previewSeal(profileId)
        .then((n) => live && setNames(n))
        .catch(() => live && setNames([]))
        .finally(() => {
          reading = false;
        });
    };
    load();
    const t = setInterval(load, 4000);
    window.addEventListener("focus", load);
    return () => {
      live = false;
      clearInterval(t);
      window.removeEventListener("focus", load);
    };
  }, [profileId]);
  return names;
}

function SuggestedCard({ s }: { s: Suggestion | null }) {
  const profiles = useStore((st) => st.profiles);
  const selected = useStore((st) => st.selectedProfileId);
  const duration = useStore((st) => st.durationMin);
  const navigate = useStore((st) => st.navigate);
  const hintHidden = useStore((st) => st.settings.homeLayout.hidden.includes("hint"));
  const setHidden = useStore((st) => st.setHomeHidden);
  const kept = useStore((st) => st.focusTodayMin >= st.settings.dailyGoalMin);
  const reset = useStore((st) => st.settings.dailyResetTime);
  if (!s) {
    const day = todayKey(new Date(), reset);
    // Goal kept: a word for it, and leave to rest or keep going (one line a day).
    if (kept)
      return (
        <div data-testid="suggestion" data-kind="done" className={`${SLOT} border-line-input bg-raised`}>
          <span className={`${CHIP} bg-second-tint text-second-text`}>Kept</span>
          <span className="min-w-0 truncate text-body text-text-2">{pick(OPEN_DONE, day)}</span>
        </div>
      );
    // Dismissable; Customize brings it back. A real block always shows.
    if (hintHidden)
      return (
        <div data-testid="suggestion" data-kind="idle" className={`${SLOT} border-line-input`}>
          <span className="min-w-0 truncate text-body text-muted">{pick(OPEN_IDLE, day)}</span>
        </div>
      );
    return (
      <div data-testid="suggestion" data-kind="hint" className={`${SLOT} border-dashed border-line-input`}>
        <span className="grow truncate text-meta text-muted">No focus block on your schedule. Link a routine or an item to a profile.</span>
        <Button variant="quiet" size="sm" onClick={() => navigate("week")}>
          Open Week
        </Button>
        <Button variant="quiet" size="sm" aria-label="Dismiss" className="w-control-sm px-0" onClick={() => setHidden("hint", true)}>
          <XIcon size={10} />
        </Button>
      </div>
    );
  }
  const profile = profiles.find((p) => p.id === s.profileId);
  const applied = selected === s.profileId && duration === s.minutes;
  // Using a block is choosing its item: the session is for it, so it can be checked off after.
  const use = () => {
    useStore.setState({ selectedProfileId: s.profileId, durationMin: s.minutes, focusOverrideKey: null });
    const i = s.item;
    if (i.kind === "todo" || i.kind === "routine") useStore.getState().setFocusTask({ kind: i.kind, id: i.id, date: i.date, title: i.title });
  };
  return (
    <div data-testid="suggestion" data-kind={s.state} className={`${SLOT} ${s.state === "now" ? "border-sealed bg-sealed-tint" : "border-line-input bg-raised"}`}>
      <span className={`${CHIP} ${s.state === "now" ? "bg-sealed text-sealed-on" : "bg-line text-text-2"}`}>{s.state === "now" ? "Now" : "Next"}</span>
      <span title={s.item.title} className="min-w-0 truncate text-body font-medium text-text">{s.item.title}</span>
      <span className="shrink-0 font-mono text-meta text-muted">{s.state === "now" ? `${at(s.startsAt)} to ${at(s.endsAt)}` : `at ${at(s.startsAt)}`}</span>
      <span className="ml-auto shrink-0 truncate text-meta text-text-2">
        {profile?.name ?? "Unknown profile"} · {s.minutes} min
      </span>
      {applied ? (
        <span className="w-2" />
      ) : (
        <Button variant="tint" size="sm" className="border-sealed!" aria-label={`Use ${profile?.name ?? "this profile"}, ${s.minutes} min`} onClick={use}>
          Use
        </Button>
      )}
    </div>
  );
}

/** The task the next session is for: it takes the suggestion's place until cleared. */
function TaskStrip({ task }: { task: TaskLink }) {
  const clear = () => useStore.getState().setFocusTask(null);
  return (
    <div data-testid="focus-task" className={`${SLOT} border-sealed-line bg-sealed-tint`}>
      <span className={`${CHIP} bg-sealed text-sealed-on`}>For</span>
      <span className="min-w-0 truncate text-body font-medium text-text">{task.title}</span>
      <span className="ml-auto shrink-0 text-meta text-text-2">Check it off when the seal holds</span>
      <Button variant="quiet" size="sm" aria-label="Unlink task" className="w-control-sm px-0" onClick={clear}>
        <XIcon size={10} />
      </Button>
    </div>
  );
}

/** Where you left off last time on this task or profile, when you wrote it down. */
function LeftOffLine() {
  const profileId = useStore(selectedProfile)?.id;
  const task = useStore((s) => s.focusTask);
  const leftOff = useStore((s) => s.focusLeftOff);
  useEffect(() => {
    void useStore.getState().prepareFocus();
  }, [profileId, task]);
  if (!leftOff) return null;
  return (
    <p data-testid="left-off" className="m-0 truncate border-t border-line-soft pt-3 text-meta text-text-2" title={leftOff.text}>
      <span className="text-muted">Last time: </span>
      {leftOff.text}
    </p>
  );
}

/**
 * Another device's seal: above the profile row while this device is open, under the
 * time left while it's sealed too. Show only: Enter focus stays available. Two at once: the one
 * ending last, with "+1".
 */
export function RemoteSealLine({ sealedHere }: { sealedHere: boolean }) {
  const { seals, now } = useLiveRemoteSeals();
  const line = remoteSealLine(seals, now, sealedHere);
  if (!line) return null;
  const others = seals
    .slice(1)
    .map((s) => s.deviceName)
    .join(", ");
  return (
    <p data-testid="remote-seal" className="m-0 flex min-w-0 items-center gap-[6px] text-meta text-text-2">
      <LockIcon size={10} className="shrink-0 text-sealed" />
      <span title={line.text} className="min-w-0 truncate">
        {line.text}
      </span>
      {line.more > 0 ? (
        <span data-testid="remote-seal-more" title={`Also sealed on ${others}`} className={`${CHIP} bg-sealed-tint font-mono text-text-2`}>
          +{line.more}
        </span>
      ) : null}
    </p>
  );
}

export function FocusPanel() {
  const profiles = useStore((s) => s.profiles);
  const profile = useStore(selectedProfile);
  const duration = useStore((s) => s.durationMin);
  const suggestion = useStore((s) => s.suggestion);
  const task = useStore((s) => s.focusTask);
  const closing = useSealPreview(profile?.id);
  const distractionCount = useStore((s) => s.distractions.length);

  const pickProfile = (id: number) => {
    useStore.getState().selectProfile(id);
    useStore.getState().markManualFocus();
  };
  const pickDuration = (m: number) => {
    useStore.getState().setDuration(m);
    useStore.getState().markManualFocus();
  };
  const profileOptions = useMemo(() => profiles.map((p) => ({ value: p.id, label: p.name })), [profiles]);
  const durationOptions = useMemo(() => durationsMin.map((m) => ({ value: m, label: `${m} min` })), []);

  return (
    <section data-testid="focus-row" aria-label="Focus" className="flex shrink-0 flex-col gap-[14px] rounded-dialog border border-line bg-panel p-[18px]">
      {task ? <TaskStrip task={task} /> : <SuggestedCard s={suggestion} />}
      <RemoteSealLine sealedHere={false} />
      {profiles.length === 0 ? (
        <div className="flex h-[120px] items-center justify-center gap-2 rounded-control border border-dashed border-line-input text-body text-muted">
          No profiles yet.
          <button type="button" onClick={() => useStore.getState().openSetup("profiles")} className="text-sealed-text transition-colors duration-ui ease-ui hover:text-sealed-text-hover">
            Create one in Setup
          </button>
        </div>
      ) : (
        <div className={ROW}>
          <FocusPicker label="Profile" options={profileOptions} value={profile?.id ?? null} onChange={pickProfile} />
          <FocusPicker label="Length" options={durationOptions} value={duration} onChange={pickDuration} mono />
          <div data-open-cell className="flex min-w-0 flex-col gap-[7px]">
            {profile && closing.length ? (
              <span data-testid="focus-note" title={profileNote(profile, distractionCount)} className="label flex min-w-0 items-center gap-[6px]">
                <LockIcon size={10} className="shrink-0 text-sealed" />
                <span className="truncate">
                  <span className="text-text-2">{joinNames(closing)}</span> {closing.length === 1 ? "closes" : "close"} when you enter
                </span>
              </span>
            ) : (
              <span data-testid="focus-note" title={profile ? profileNote(profile, distractionCount) : undefined} className="label truncate">
                {profile ? profileNote(profile, distractionCount) : "Focus"}
              </span>
            )}
            {/* The fill is its own layer: entering focus, it collapses into the sealed card's seal line. */}
            <button
              type="button"
              disabled={!profile}
              onClick={() => void enterFocus()}
              className={`relative w-full rounded-control ${BUTTON_SIZES.cta} text-sealed-on transition-[filter] duration-ui ease-ui hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:brightness-100`}
            >
              <span data-seal-src aria-hidden="true" className="absolute inset-0 rounded-control bg-sealed" />
              <span data-testid="enter-label" className="relative flex items-center justify-center gap-[10px] leading-none">
                Enter focus <Kbd onFill>{shortcutLabel("enterFocus")}</Kbd>
              </span>
            </button>
          </div>
        </div>
      )}
      {profiles.length ? <LeftOffLine /> : null}
    </section>
  );
}
