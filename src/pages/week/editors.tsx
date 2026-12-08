import { useState } from "react";
import { Button, Kbd } from "../../components/Button";
import { Check, Dialog, Segmented, Switch } from "../../components/controls";
import { DaysField, LengthField, ProfileField, SaveToField, TimeField, TitleInput } from "./fields";
import { usePlanner } from "../../state/planner";
import { useCalendar } from "../../state/calendar";
import { ownProfiles, useStore } from "../../state/store";
import { EVERY_DAY, addDays, fromKey, longTime, todayKey, weekStart } from "../../lib/planner";
import { focusTagText, readFocusTag, writeFocusTag } from "../../lib/calendar";
import { native } from "../../lib/native";
import type { CalEvent, NoteMode, Profile, Routine, Todo } from "../../lib/types";
import { useTrackers } from "../../state/trackers";

// One-time items and routines are created in visibly different places:
// a light card on a day for one-time items, a full editor with weekday chips for routines.

const RepeatGlyph = ({ className = "" }: { className?: string }) => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" className={className}>
    <path d="M17 2l3 3-3 3" />
    <path d="M4 11V9a4 4 0 0 1 4-4h12" />
    <path d="M7 22l-3-3 3-3" />
    <path d="M20 13v2a4 4 0 0 1-4 4H4" />
  </svg>
);
export { RepeatGlyph };

/** Calendars you can add events to from Sanctum (not Sanctum's own, which is for items). */
function useWritableCalendars() {
  const connected = useCalendar((s) => !!s.status?.connected);
  const calendars = useCalendar((s) => s.calendars);
  return connected ? calendars.filter((c) => c.writable && !c.sanctum) : [];
}

const SANCTUM = "sanctum";

const fieldClass = "h-control rounded-control border border-line-input bg-raised px-[10px] text-body text-text [color-scheme:dark] focus:border-sealed";

/**
 * The date, or (Pending) no day yet: parked on this week or next. `week` is the Monday it's
 * parked on, or null when it has a day.
 */
function DateField({ value, onChange, week, onWeek }: { value: string; onChange: (v: string) => void; week?: string | null; onWeek?: (w: string | null) => void }) {
  const thisWeek = weekStart(todayKey(new Date(), useStore.getState().settings.dailyResetTime));
  const nextWeek = addDays(thisWeek, 7);
  return (
    <div className="flex flex-col gap-1">
      <span className="flex items-center justify-between">
        <span className="label">Date</span>
        {onWeek ? (
          <label className="flex cursor-pointer items-center gap-[6px] text-micro text-muted hover:text-text-2">
            <Check checked={week != null} onToggle={() => onWeek(week == null ? (value >= nextWeek ? nextWeek : thisWeek) : null)} />
            No day yet
          </label>
        ) : null}
      </span>
      {week != null && onWeek ? (
        <select aria-label="Week" value={week} onChange={(e) => onWeek(e.target.value)} className={`${fieldClass} cursor-pointer`}>
          {/* An item parked on an older week stays there until you choose. */}
          {week < thisWeek ? <option value={week}>Week of {fromKey(week).toLocaleDateString("en-US", { month: "short", day: "numeric" })}</option> : null}
          <option value={thisWeek}>This week</option>
          <option value={nextWeek}>Next week</option>
        </select>
      ) : (
        <input type="date" aria-label="Date" value={value} onChange={(e) => e.target.value && onChange(e.target.value)} className={fieldClass} />
      )}
    </div>
  );
}

/** Title with the focus tag for `profileId`, keeping an existing tag if the profile didn't change. */
function taggedTitle(title: string, profileId: number | null, profiles: Profile[], original?: { tag: string | null; profileId: number | null }) {
  if (original?.tag && profileId === original.profileId) return `${title.trim()} ${original.tag}`;
  return writeFocusTag(title, profiles.find((p) => p.id === profileId) ?? null);
}

/** New or edit a one-time item, with its date (Week's "+ New", or clicking an item). */
export function OneTimeDialog({ initial, date, onClose }: { initial?: Todo; date: string; onClose: () => void }) {
  const { saveTodo, deleteTodo } = usePlanner();
  const saveEvent = useCalendar((s) => s.saveEvent);
  const profiles = ownProfiles(useStore((s) => s.profiles));
  const calendars = useWritableCalendars();
  const [title, setTitle] = useState(initial?.title ?? "");
  const [due, setDue] = useState(initial?.dueDate ?? date);
  const [time, setTime] = useState(initial?.dueTime ?? null);
  const [length, setLength] = useState(initial?.durationMin ?? null);
  const [profile, setProfile] = useState(initial?.profileId ?? null);
  const [target, setTarget] = useState(SANCTUM);
  // Pending: the Monday it's parked on, or null when it has a day.
  const [week, setWeek] = useState<string | null>(initial?.undated ? initial.dueDate : null);

  const save = async () => {
    if (!title.trim()) return;
    const ok =
      target === SANCTUM
        ? await saveTodo(
            week
              ? { id: initial?.id, title, dueDate: week, dueTime: null, durationMin: length, profileId: profile, undated: true }
              : { id: initial?.id, title, dueDate: due, dueTime: time, durationMin: length, profileId: profile, undated: false },
          )
        : await saveEvent({ calendarId: target, title: taggedTitle(title, profile, profiles), date: due, time, durationMin: time ? length : null });
    if (ok) onClose();
  };

  return (
    <Dialog label={initial ? "Edit item" : "New item"} onClose={onClose} width={440} top={120}>
      <div className="flex flex-col gap-4 px-[18px] pb-4 pt-[18px]">
        <div className="flex items-baseline justify-between">
          <h1 className="m-0 text-[16px] font-semibold tracking-[-0.01em]">{initial ? "Edit item" : "New item"}</h1>
          <span className="text-meta text-muted">Once</span>
        </div>
        {!initial && calendars.length ? (
          <Segmented
            label="Kind"
            value={target === SANCTUM ? "todo" : "event"}
            onChange={(k) => {
              setTarget(k === "todo" ? SANCTUM : calendars[0]!.id);
              if (k === "event") setWeek(null);
            }}
            options={[
              { value: "todo", label: "To-do" },
              { value: "event", label: "Event" },
            ]}
          />
        ) : null}
        <TitleInput value={title} onChange={setTitle} onSubmit={() => void save()} placeholder="Mock interview" />
        <div className="grid grid-cols-2 gap-3">
          <DateField value={due} onChange={setDue} week={week} onWeek={target === SANCTUM ? setWeek : undefined} />
          {week ? <div /> : <TimeField value={time} onChange={setTime} empty={target === SANCTUM ? "Anytime" : "All day"} />}
          <LengthField value={length} onChange={setLength} />
          <ProfileField value={profile} onChange={setProfile} />
          {!initial && target !== SANCTUM && calendars.length > 1 ? (
            <div className="col-span-2">
              <SaveToField value={target} onChange={setTarget} options={calendars.map((c) => ({ value: c.id, label: c.summary }))} />
            </div>
          ) : null}
        </div>
      </div>
      <div className="flex items-center gap-2 border-t border-line bg-panel-footer px-[18px] py-3">
        {initial ? (
          <Button variant="danger-quiet" onClick={() => void deleteTodo(initial.id).then((ok) => ok && onClose())}>
            Delete
          </Button>
        ) : null}
        <Button variant="ghost" className="ml-auto" onClick={onClose}>
          Cancel
        </Button>
        <Button variant="primary" className="gap-[10px]" disabled={!title.trim()} onClick={() => void save()}>
          {initial ? "Save" : "Add"}
          <Kbd onFill>↵</Kbd>
        </Button>
      </div>
    </Dialog>
  );
}

/** New or edit a routine: weekday chips, time, length, and a profile (Routines view). */
export function RoutineDialog({ initial, onClose }: { initial?: Routine; onClose: () => void }) {
  const { saveRoutine, deleteRoutine } = usePlanner();
  const [title, setTitle] = useState(initial?.title ?? "");
  const [mask, setMask] = useState(initial?.daysMask ?? EVERY_DAY);
  const [time, setTime] = useState(initial?.time ?? null);
  const [length, setLength] = useState(initial?.durationMin ?? null);
  const [profile, setProfile] = useState(initial?.profileId ?? null);
  const [active, setActive] = useState(initial?.active ?? true);
  // Routines stay off Google Calendar unless you put one there.
  const connected = useCalendar((s) => !!s.status?.connected);
  const [onCalendar, setOnCalendar] = useState(initial?.onCalendar ?? false);
  // A counter: amounts toward a daily goal, kept in a number tracker of the same name.
  const linked = useTrackers((s) => s.trackers.find((t) => t.id === initial?.trackerId));
  const [counter, setCounter] = useState(initial?.trackerId != null);
  const [goal, setGoal] = useState(initial?.goalAmount != null ? String(initial.goalAmount) : "");
  const [unit, setUnit] = useState(linked?.unit ?? "");
  const [noteMode, setNoteMode] = useState<NoteMode>(initial?.noteMode ?? "optional");
  const [sessionsPerDay, setSessionsPerDay] = useState(String(initial?.sessionsPerDay ?? 1));
  const goalValue = Number(goal);
  const goalOk = !counter || (goal.trim() !== "" && Number.isFinite(goalValue) && goalValue > 0);
  const sessionsValue = Math.max(1, Math.floor(Number(sessionsPerDay) || 1));

  const save = async () => {
    if (!title.trim() || !mask || !goalOk) return;
    const base = { id: initial?.id, title, daysMask: mask, active };
    if (!counter) {
      if (await saveRoutine({ ...base, time, durationMin: length, profileId: profile, trackerId: null, goalAmount: null, noteMode, onCalendar, sessionsPerDay: sessionsValue })) onClose();
      return;
    }
    // Keep the linked tracker's name and unit in step; reuse a number tracker with this name.
    const trackers = useTrackers.getState().trackers;
    const name = title.trim();
    const existing = linked ?? trackers.find((t) => t.kind === "number" && t.name.toLowerCase() === name.toLowerCase());
    const t = await useTrackers.getState().saveTracker({ id: existing?.id, name, unit: unit.trim(), kind: "number", display: existing?.display ?? "both", goal: existing?.goal ?? null });
    if (!t) return;
    const ok = await saveRoutine({ ...base, time: null, durationMin: null, profileId: null, trackerId: t.id, goalAmount: goalValue, noteMode, onCalendar: false, sessionsPerDay: 1 });
    if (ok) onClose();
  };

  return (
    <Dialog label={initial ? "Edit routine" : "New routine"} onClose={onClose} width={460} top={96}>
      <div className="flex flex-col gap-4 px-[18px] pb-4 pt-[18px]">
        <div className="flex items-center gap-2">
          <span className="flex h-7 w-7 items-center justify-center rounded-panel border border-sealed-line bg-sealed-tint text-sealed-text">
            <RepeatGlyph />
          </span>
          <h1 className="m-0 text-[16px] font-semibold tracking-[-0.01em]">{initial ? "Edit routine" : "New routine"}</h1>
          {initial ? (
            <span className="ml-auto flex items-center gap-2 text-meta text-muted">
              Active
              <Switch label="Active" checked={active} onChange={setActive} />
            </span>
          ) : null}
        </div>
        <TitleInput value={title} onChange={setTitle} onSubmit={() => void save()} placeholder="Gym" />
        <DaysField mask={mask} onChange={setMask} />
        <div className="flex items-center justify-between gap-3">
          <span className="flex flex-col">
            <span className="text-body text-text">Counter</span>
            <span className="text-meta text-muted">Add amounts through the day toward a goal, like protein or water.</span>
          </span>
          <Switch label="Counter" checked={counter} onChange={setCounter} />
        </div>
        {counter ? (
          <div className="grid grid-cols-3 gap-3">
            <label className="flex min-w-0 flex-col gap-1">
              <span className="label">Daily goal</span>
              <input aria-label="Daily goal" inputMode="decimal" placeholder="150" value={goal} onChange={(e) => setGoal(e.target.value)} className={`${fieldClass} font-mono`} />
            </label>
            <label className="flex min-w-0 flex-col gap-1">
              <span className="label">Unit</span>
              <input aria-label="Unit" placeholder="g" value={unit} onChange={(e) => setUnit(e.target.value)} className={fieldClass} />
            </label>
            <label className="flex min-w-0 flex-col gap-1">
              <span className="label">Notes</span>
              <select aria-label="Notes" value={noteMode} onChange={(e) => setNoteMode(e.target.value as NoteMode)} className={`${fieldClass} cursor-pointer`}>
                <option value="optional">Optional</option>
                <option value="required">Required</option>
                <option value="off">Off</option>
              </select>
            </label>
          </div>
        ) : (
          <div className="grid grid-cols-3 gap-3">
            <TimeField value={time} onChange={setTime} />
            <LengthField value={length} onChange={setLength} />
            <ProfileField value={profile} onChange={setProfile} />
          </div>
        )}
        {!counter ? (
          <label className="flex max-w-[180px] min-w-0 flex-col gap-1">
            <span className="label">Sessions per day</span>
            <input
              aria-label="Sessions per day"
              type="number"
              min={1}
              step={1}
              inputMode="numeric"
              value={sessionsPerDay}
              onChange={(e) => setSessionsPerDay(e.target.value)}
              className={`${fieldClass} font-mono`}
            />
          </label>
        ) : null}
        {counter ? <p className="m-0 text-meta text-muted">Each amount is logged to the {title.trim() || "counter"} tracker, so Trackers keeps the history.</p> : null}
        {!counter && profile !== null && time ? (
          <p className="m-0 text-meta text-muted">Home suggests this profile when it starts, and offers to enter focus.</p>
        ) : null}
        {connected && !counter && time ? (
          <div className="flex items-center justify-between gap-3">
            <span className="flex flex-col">
              <span className="text-body text-text">Show on Google Calendar</span>
              <span className="text-meta text-muted">A repeating event on your Sanctum calendar. Off, it stays in Sanctum.</span>
            </span>
            <Switch label="Show on Google Calendar" checked={onCalendar} onChange={setOnCalendar} />
          </div>
        ) : null}
      </div>
      <div className="flex items-center gap-2 border-t border-line bg-panel-footer px-[18px] py-3">
        {initial ? (
          <Button variant="danger-quiet" onClick={() => void deleteRoutine(initial.id).then((ok) => ok && onClose())}>
            Delete
          </Button>
        ) : null}
        <Button variant="ghost" className="ml-auto" onClick={onClose}>
          Cancel
        </Button>
        <Button variant="primary" className="gap-[10px]" disabled={!title.trim() || !mask || !goalOk} onClick={() => void save()}>
          <RepeatGlyph />
          {initial ? "Save routine" : "Add routine"}
        </Button>
      </div>
    </Dialog>
  );
}

/**
 * An event on one of your Google calendars (fully editable from Week). Setting a
 * focus profile writes #focus:<profile> into the title, so Google keeps it too.
 */
export function EventDialog({ initial, date, onClose }: { initial: CalEvent; date: string; onClose: () => void }) {
  const { saveEvent, deleteEvent } = useCalendar();
  const profiles = ownProfiles(useStore((s) => s.profiles));
  const homeProfile = useStore((s) => s.selectedProfileId);
  const calendars = useWritableCalendars();
  // A bare #focus uses the profile picked on Home; show that, and keep the bare tag unless changed.
  // None picked on Home reads as no profile, which focuses with None all the same.
  const tag = readFocusTag(initial?.title ?? "", profiles, profiles.some((p) => p.id === homeProfile) ? homeProfile : null);
  const original = { tag: focusTagText(initial?.title ?? ""), profileId: tag.profileId };
  const [title, setTitle] = useState(tag.title);
  const [due, setDue] = useState(initial?.date ?? date);
  const [time, setTime] = useState(initial?.time ?? null);
  const [length, setLength] = useState(initial?.durationMin ?? null);
  const [profile, setProfile] = useState<number | null>(tag.profileId);
  const [calendarId, setCalendarId] = useState(initial?.calendarId ?? calendars[0]?.id ?? "");
  const [confirmDelete, setConfirmDelete] = useState(false);
  const readOnly = !!initial && !initial.writable;
  // A recurring event edits one occurrence or the whole series.
  const inSeries = !!initial?.recurring && !!initial.seriesId && !readOnly;
  const [scope, setScope] = useState<"one" | "all">("one");
  const all = inSeries && scope === "all";
  const heading = readOnly ? initial.calendarName : "Edit event";

  const save = async () => {
    if (!title.trim() || !calendarId || readOnly) return;
    const ok = await saveEvent({
      calendarId,
      eventId: initial?.eventId,
      title: taggedTitle(title, profile, profiles, initial ? original : undefined),
      date: all ? initial!.date : due,
      time,
      durationMin: time ? length : null,
      seriesId: all ? initial!.seriesId : null,
    });
    if (ok) onClose();
  };
  const remove = async () => {
    if (!confirmDelete) return setConfirmDelete(true);
    if (initial && (await deleteEvent(initial, all))) onClose();
  };

  return (
    <Dialog label={heading} onClose={onClose} width={440} top={120}>
      <div className="flex flex-col gap-4 px-[18px] pb-4 pt-[18px]">
        <div className="flex items-baseline justify-between gap-3">
          <h1 className="m-0 text-[16px] font-semibold tracking-[-0.01em]">{heading}</h1>
          <span className="truncate text-meta text-muted">
            {initial ? initial.calendarName : "Google Calendar"}
          </span>
        </div>
        {inSeries ? (
          <div role="radiogroup" aria-label="Apply to" className="flex self-start rounded-control border border-line-input p-[2px]">
            {(
              [
                ["one", "This event"],
                ["all", "All events"],
              ] as const
            ).map(([id, label]) => (
              <button
                key={id}
                type="button"
                role="radio"
                aria-checked={scope === id}
                onClick={() => {
                  setScope(id);
                  setConfirmDelete(false);
                }}
                className={`h-control-sm rounded-[4px] px-3 text-meta transition-colors duration-ui ease-ui ${scope === id ? "bg-line font-medium text-text" : "text-muted hover:text-text-2"}`}
              >
                {label}
              </button>
            ))}
          </div>
        ) : null}
        {readOnly && initial ? (
          <div className="flex flex-col gap-1">
            <span className="text-[15px] font-medium text-text">{tag.title}</span>
            <span className="text-meta text-muted">
              {fromKey(initial.date).toLocaleDateString("en-US", { weekday: "long", month: "long", day: "numeric" })}
              {initial.time ? ` · ${longTime(initial.time)}` : " · All day"}
            </span>
            <span className="text-meta text-muted">This calendar is read-only.</span>
          </div>
        ) : (
          <>
            <TitleInput value={title} onChange={setTitle} onSubmit={() => void save()} placeholder="Mock interview" />
            <div className="grid grid-cols-2 gap-3">
              {all ? (
                <div className="flex min-w-0 flex-col gap-1">
                  <span className="label">Date</span>
                  <span className="flex h-control items-center text-meta text-muted">Repeats as set in Google</span>
                </div>
              ) : (
                <DateField value={due} onChange={setDue} />
              )}
              <TimeField value={time} onChange={setTime} empty="All day" />
              <LengthField value={length} onChange={setLength} />
              <ProfileField value={profile} onChange={setProfile} />
              {!initial && calendars.length > 1 ? (
                <div className="col-span-2">
                  <SaveToField value={calendarId} onChange={setCalendarId} options={calendars.map((c) => ({ value: c.id, label: c.summary }))} />
                </div>
              ) : null}
            </div>
          </>
        )}
      </div>
      <div className="flex items-center gap-2 border-t border-line bg-panel-footer px-[18px] py-3">
        {initial && !readOnly ? (
          <Button variant={confirmDelete ? "danger" : "danger-quiet"} onClick={() => void remove()}>
            {confirmDelete ? (all ? "Delete every occurrence" : "Delete from Google") : all ? "Delete series" : "Delete"}
          </Button>
        ) : null}
        {initial?.htmlLink ? (
          <Button variant="quiet" onClick={() => void native.gcalOpen(initial.htmlLink!)}>
            Open in Google
          </Button>
        ) : null}
        <Button variant="ghost" className="ml-auto" onClick={onClose}>
          {readOnly ? "Close" : "Cancel"}
        </Button>
        {readOnly ? null : (
          <Button variant="primary" className="gap-[10px]" disabled={!title.trim() || !calendarId} onClick={() => void save()}>
            {initial ? "Save" : "Add"}
            <Kbd onFill>↵</Kbd>
          </Button>
        )}
      </div>
    </Dialog>
  );
}
