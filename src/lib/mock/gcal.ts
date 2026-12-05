/** Google Calendar stand-in: a fake account with a few events around today, and the calendar lease. */
import type { CalEvent, EventDraft, GcalCalendar, GcalLeftover, GcalStatus } from "../types";
import { addDays, fromKey, minutesOf, todayKey } from "../planner";
import { bus } from "../bus";
import { EV, state, clone } from "./state";

const MOCK_CALENDARS: GcalCalendar[] = [
  { id: "primary@example.com", summary: "Personal", primary: true, sanctum: false, writable: true, selected: true },
  { id: "sanctum@group.calendar", summary: "Sanctum", primary: false, sanctum: true, writable: true, selected: true },
  { id: "team@group.calendar", summary: "Team", primary: false, sanctum: false, writable: true, selected: false },
  { id: "holidays@group.calendar", summary: "Holidays", primary: false, sanctum: false, writable: false, selected: false },
];

function mockEvent(calendarId: string, eventId: string, title: string, date: string, time: string | null, durationMin: number | null, extra: Partial<CalEvent> = {}): CalEvent {
  const cal = MOCK_CALENDARS.find((c) => c.id === calendarId)!;
  const day = fromKey(date).getTime();
  const startMs = time ? day + minutesOf(time) * 60_000 : day;
  const endDate = extra.endDate ?? date;
  const endMs = time ? startMs + (durationMin ?? 60) * 60_000 : fromKey(addDays(endDate, 1)).getTime();
  return {
    calendarId,
    calendarName: cal.summary,
    eventId,
    title,
    date,
    endDate,
    time,
    durationMin: time ? durationMin ?? 60 : null,
    startMs,
    endMs,
    allDay: !time,
    attendees: 0,
    recurring: false,
    htmlLink: "https://calendar.google.com/calendar/event?eid=mock",
    writable: cal.writable,
    ...extra,
  };
}

function sampleEvents(): CalEvent[] {
  const t = todayKey();
  return [
    mockEvent("primary@example.com", "standup", "Team standup", t, "09:30", 15, { attendees: 4, recurring: true, seriesId: "standup-series" }),
    mockEvent("primary@example.com", "deep", "Deep work #focus", addDays(t, 1), "14:00", 90),
    mockEvent("primary@example.com", "dentist", "Dentist", addDays(t, 2), "16:00", 60),
    mockEvent("primary@example.com", "offsite", "Offsite", addDays(t, 3), null, null, { endDate: addDays(t, 4) }),
    mockEvent("team@group.calendar", "retro", "Sprint retro", addDays(t, 1), "11:00", 60, { attendees: 6 }),
  ];
}

function gcalStatus(): GcalStatus {
  const g = state.gcal;
  const lease = g.lease ?? { syncedBy: null, otherAccount: false, focusOff: false, unchecked: false };
  return { configured: true, connected: !!g.email, email: g.email, needsReconnect: false, syncing: false, connecting: false, lastSyncAt: g.lastSyncAt, error: null, ...lease };
}

function withCalendar(e: CalEvent): CalEvent {
  const cal = state.gcal.calendars.find((c) => c.id === e.calendarId);
  return { ...e, calendarName: cal?.summary ?? e.calendarName, writable: cal?.writable ?? false };
}

export const gcalHandlers: Record<string, (a: any) => unknown> = {
  gcal_status: () => gcalStatus(),
  gcal_connect: () => {
    // Leftovers live in Google, so they outlast a sign-in.
    state.gcal = { email: "you@example.com", lastSyncAt: Date.now(), calendars: clone(MOCK_CALENDARS), events: sampleEvents(), leftovers: state.gcal.leftovers };
    bus.emit(EV.gcal, gcalStatus());
    return gcalStatus();
  },
  gcal_cancel_connect: () => undefined,
  gcal_disconnect: () => {
    state.gcal = { email: null, lastSyncAt: null, calendars: [], events: [], leftovers: state.gcal.leftovers };
    return gcalStatus();
  },
  gcal_remove_calendar: () => {
    if (state.gcal.lease?.syncedBy) throw `${state.gcal.lease.syncedBy} syncs your calendar. Remove it there.`;
    state.gcal.leftovers = [];
    return gcalHandlers.gcal_disconnect!({});
  },
  gcal_calendars: () => clone(state.gcal.calendars),
  gcal_leftovers: () => {
    if (!state.gcal.email) throw "Not connected to Google Calendar.";
    return clone(state.gcal.leftovers);
  },
  gcal_remove_leftovers: ({ ids }: { ids: string[] }) => {
    const before = state.gcal.leftovers.length;
    state.gcal.leftovers = state.gcal.leftovers.filter((l) => !ids.includes(l.id));
    return before - state.gcal.leftovers.length;
  },
  gcal_set_selected: ({ id, selected }) => {
    const c = state.gcal.calendars.find((x) => x.id === id);
    if (c) c.selected = selected;
  },
  gcal_events: ({ from, to }) => {
    const on = new Set(state.gcal.calendars.filter((c) => c.selected).map((c) => c.id));
    return clone(state.gcal.events.filter((e) => on.has(e.calendarId) && e.date <= to && e.endDate >= from).sort((a, b) => a.startMs - b.startMs));
  },
  gcal_sync_now: () => {
    if (state.gcal.email) state.gcal.lastSyncAt = Date.now();
  },
  gcal_save_event: ({ draft }: { draft: EventDraft }) => {
    const title = draft.title.trim();
    if (!title) throw "Give it a name.";
    if (!state.gcal.email) throw "Google Calendar is not connected.";
    if (draft.seriesId) {
      // The whole series: every occurrence takes the name, time, and length; days stay.
      state.gcal.events = state.gcal.events.map((x) =>
        x.calendarId === draft.calendarId && x.seriesId === draft.seriesId
          ? withCalendar(mockEvent(x.calendarId, x.eventId, title, x.date, draft.time, draft.durationMin, { recurring: true, seriesId: x.seriesId, attendees: x.attendees }))
          : x,
      );
      return;
    }
    const prev = state.gcal.events.find((e) => e.calendarId === draft.calendarId && e.eventId === draft.eventId);
    const e = withCalendar(
      mockEvent(draft.calendarId, draft.eventId ?? `ev${state.nextId++}`, title, draft.date, draft.time, draft.durationMin, {
        attendees: prev?.attendees ?? 0,
        recurring: prev?.recurring ?? false,
        seriesId: prev?.seriesId ?? null,
      }),
    );
    state.gcal.events = [...state.gcal.events.filter((x) => x !== prev), e];
  },
  gcal_delete_event: ({ calendarId, eventId, seriesId }) => {
    state.gcal.events = state.gcal.events.filter((e) => !(e.calendarId === calendarId && (seriesId ? e.seriesId === seriesId : e.eventId === eventId)));
  },
  gcal_open: () => undefined,
};

export const gcalControls = {
  /** Who holds the calendar lease, as this device sees it. */
  gcalLease(patch: Partial<{ syncedBy: string | null; otherAccount: boolean; focusOff: boolean; unchecked: boolean }>) {
    state.gcal.lease = { syncedBy: null, otherAccount: false, focusOff: false, unchecked: false, ...state.gcal.lease, ...patch };
    bus.emit(EV.gcal, gcalStatus());
  },
  /** Google Calendar, connected as `email`, can or can't be reached (Start over stops if not). */
  gcalAccount(email: string | null, unreachable = false) {
    state.gcal.email = email;
    state.gcal.unreachable = unreachable;
  },
  /** Events Sanctum made on its calendar that nothing links to (Setup's Clean up). */
  gcalLeftovers(list: GcalLeftover[]) {
    state.gcal.leftovers = list;
  },
  /** A meeting with other people running now, on the connected calendar (In event state). */
  meetingNow(minutesLeft = 30, title = "Mock interview") {
    if (!state.gcal.email) gcalHandlers.gcal_connect!({});
    const now = Date.now();
    const start = new Date(now - 10 * 60_000);
    const time = `${String(start.getHours()).padStart(2, "0")}:${String(start.getMinutes()).padStart(2, "0")}`;
    const e = mockEvent("primary@example.com", `meeting${state.nextId++}`, title, todayKey(start, "00:00"), time, 10 + minutesLeft, { attendees: 2 });
    state.gcal.events.push({ ...e, startMs: now - 10 * 60_000, endMs: now + minutesLeft * 60_000 });
    bus.emit(EV.gcal, gcalStatus());
  },
};
