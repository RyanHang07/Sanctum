/** The planner: routines, their checks and progress, and one-time items. */
import type { Routine, RoutineDraft, Todo, TodoDraft } from "../types";
import { trackerHandlers } from "../mockTrackers";
import { state, clone } from "./state";

export const plannerHandlers: Record<string, (a: any) => unknown> = {
  list_routines: () => {
    // Like ON DELETE SET NULL: a counter whose tracker is gone is a plain routine.
    const ids = new Set((trackerHandlers.list_trackers({}) as { id: number }[]).map((t) => t.id));
    for (const r of state.routines) if (r.trackerId !== null && !ids.has(r.trackerId)) Object.assign(r, { trackerId: null, goalAmount: null });
    return clone([...state.routines].sort((a, b) => a.sort - b.sort || a.id - b.id));
  },
  save_routine: ({ draft }: { draft: RoutineDraft }) => {
    const title = draft.title.trim();
    if (!title) throw "Give it a name.";
    if (draft.daysMask < 1 || draft.daysMask > 127) throw "Pick at least one day.";
    const existing = draft.id !== undefined ? state.routines.find((r) => r.id === draft.id) : undefined;
    if (draft.id !== undefined && !existing) throw "That routine no longer exists.";
    const trackerId = draft.trackerId ?? null;
    if (trackerId !== null) {
      const tr = trackerHandlers.list_trackers({}) as { id: number; kind: string }[];
      const k = tr.find((x) => x.id === trackerId)?.kind;
      if (!k) throw "That tracker no longer exists.";
      if (k !== "number") throw "A counter needs a number tracker.";
      if (!(draft.goalAmount && draft.goalAmount > 0)) throw "Set a daily goal above zero.";
    }
    const sessionsPerDay = trackerId !== null ? 1 : Math.max(1, draft.sessionsPerDay ?? existing?.sessionsPerDay ?? 1);
    const r: Routine = {
      id: existing?.id ?? state.nextId++,
      sort: existing?.sort ?? state.routines.length,
      title,
      profileId: draft.profileId,
      active: draft.active,
      daysMask: draft.daysMask,
      time: draft.time,
      durationMin: draft.durationMin,
      onCalendar: draft.onCalendar ?? existing?.onCalendar ?? false,
      trackerId,
      goalAmount: trackerId !== null ? (draft.goalAmount ?? null) : null,
      noteMode: draft.noteMode ?? "optional",
      sessionsPerDay,
    };
    state.routines = [...state.routines.filter((x) => x.id !== r.id), r];
    return clone(r);
  },
  delete_routine: ({ id }) => {
    state.routines = state.routines.filter((r) => r.id !== id);
    state.checks = state.checks.filter((c) => c.routineId !== id);
  },
  list_routine_checks: ({ from, to }) => clone(state.checks.filter((c) => c.date >= from && c.date <= to)),
  set_routine_done: ({ id, date, done }) => {
    const target = (state.routines.find((r) => r.id === id)?.sessionsPerDay ?? 1);
    state.checks = state.checks.filter((c) => !(c.routineId === id && c.date === date));
    if (done) state.checks.push({ routineId: id, date, completed: target });
  },
  set_routine_progress: ({ id, date, completed }) => {
    const target = Math.max(1, state.routines.find((r) => r.id === id)?.sessionsPerDay ?? 1);
    const v = Math.max(0, Math.min(completed, target));
    state.checks = state.checks.filter((c) => !(c.routineId === id && c.date === date));
    if (v > 0) state.checks.push({ routineId: id, date, completed: v });
  },
  list_todos: ({ from, to }) => clone(state.todos.filter((t) => t.dueDate >= from && t.dueDate <= to).sort((a, b) => a.sort - b.sort || a.id - b.id)),
  save_todo: ({ draft }: { draft: TodoDraft }) => {
    const title = draft.title.trim();
    if (!title) throw "Give it a name.";
    const existing = draft.id !== undefined ? state.todos.find((t) => t.id === draft.id) : undefined;
    const sort = existing?.sort ?? Math.max(-1, ...state.todos.filter((x) => x.dueDate === draft.dueDate).map((x) => x.sort)) + 1;
    const undated = draft.undated ?? existing?.undated ?? false;
    const t: Todo = { ...draft, dueTime: undated ? null : draft.dueTime, id: existing?.id ?? state.nextId++, title, done: existing?.done ?? false, sort, undated };
    state.todos = [...state.todos.filter((x) => x.id !== t.id), t];
    return clone(t);
  },
  set_todo_done: ({ id, done }) => {
    const t = state.todos.find((x) => x.id === id);
    if (!t) throw "That item no longer exists.";
    t.done = done;
    return clone(t);
  },
  delete_todo: ({ id }) => {
    state.todos = state.todos.filter((t) => t.id !== id);
  },
  reorder_routines: ({ ids }: { ids: number[] }) => {
    ids.forEach((id, i) => {
      const r = state.routines.find((x) => x.id === id);
      if (r) r.sort = i;
    });
  },
  reorder_todos: ({ ids }: { ids: number[] }) => {
    ids.forEach((id, i) => {
      const t = state.todos.find((x) => x.id === id);
      if (t) t.sort = i;
    });
  },
};
