// Google Calendar types (src-tauri/src/gcal), moved out of types.ts to keep it under its cap
// (2026-12-07). types.ts re-exports them, so imports stay as they were.

/** Google Calendar connection (src-tauri/src/gcal/mod.rs). */
export interface GcalStatus {
  /** Built with an OAuth client (src-tauri/.env). */
  configured: boolean;
  connected: boolean;
  email: string | null;
  /** The sign-in expired (every 7 days while the Google app is in Testing). */
  needsReconnect: boolean;
  syncing: boolean;
  connecting: boolean;
  lastSyncAt: number | null;
  error: string | null;
  /** Another of your devices writes to Google (it holds the calendar lease): its name. */
  syncedBy: string | null;
  /** This device's Google account isn't the one your other devices sync with. */
  otherAccount: boolean;
  /** Focus and planning doesn't sync: only this device's items reach Google, and Clean up waits. */
  focusOff: boolean;
  /** Couldn't check which device writes to Google (offline, signed out): this one only reads for now. */
  unchecked: boolean;
}

/** An event Sanctum made on its calendar that nothing in Sanctum links to anymore (2026-11-30). */
export interface GcalLeftover {
  id: string;
  title: string;
  /** Local start: "YYYY-MM-DD", and "HH:MM" unless all-day. */
  date: string | null;
  time: string | null;
  repeats: boolean;
}

export interface GcalCalendar {
  id: string;
  summary: string;
  primary: boolean;
  /** Sanctum's own calendar, where timed items and chosen routines go. */
  sanctum: boolean;
  writable: boolean;
  /** Shown in Sanctum. */
  selected: boolean;
}

/** One occurrence of an event on a selected calendar. Dates and times are local. */
export interface CalEvent {
  calendarId: string;
  calendarName: string;
  eventId: string;
  title: string;
  date: string;
  /** Last day it covers (inclusive). */
  endDate: string;
  /** "HH:MM", null when all-day. */
  time: string | null;
  durationMin: number | null;
  startMs: number;
  endMs: number;
  allDay: boolean;
  /** Other people invited (not you, not rooms). */
  attendees: number;
  recurring: boolean;
  /** The recurring series this occurrence belongs to (filled in by the next sync). */
  seriesId?: string | null;
  htmlLink: string | null;
  writable: boolean;
}

export interface EventDraft {
  calendarId: string;
  eventId?: string;
  title: string;
  date: string;
  /** null = all day. */
  time: string | null;
  durationMin: number | null;
  /** Edit every occurrence of this series (the date stays with the series). */
  seriesId?: string | null;
}
