// In-memory stand-in for the Rust commands, used outside the Tauri webview
// (`npm run dev` in a browser, and Vitest). Mirrors the validation in profiles.rs closely
// enough to exercise the UI; the Rust tests are the source of truth.
// The domains live in ./mock; this entry puts the handlers and controls together and resets them.
// Builds swap this file for stubs/mockBackend.ts (vite.config.ts), so nothing under ./mock ships.
import { resetMockTrackers, trackerControls, trackerHandlers } from "./mockTrackers";
import { insightControls, insightHandlers, resetMockInsights } from "./mockInsights";
import { state, setState, freshState, resetHooks } from "./mock/state";
import { mockUpdates, mockExtension, mockAccess, mockMacSystem, systemHandlers, systemControls } from "./mock/system";
import { profileHandlers } from "./mock/profiles";
import { mockShares, resetNoteWindows, noteHandlers } from "./mock/notes";
import { mockJournal, mockJournalExport, journalHandlers } from "./mock/journal";
import { cloudHandlers, cloudControls } from "./mock/cloud";
import { deviceHandlers, deviceControls } from "./mock/devices";
import { sessionHandlers, sessionControls } from "./mock/session";
import { clearLadder, ladderHandlers, ladderControls } from "./mock/ladder";
import { statsHandlers, statsControls } from "./mock/stats";
import { plannerHandlers } from "./mock/planner";
import { gcalHandlers, gcalControls } from "./mock/gcal";
export { mockJournal, mockJournalExport } from "./mock/journal";
export { mockUpdates, mockExtension, mockAccess } from "./mock/system";
export { mockShares, mockNoteImageUrl, MOCK_NOTES_CHANNEL } from "./mock/notes";
export { onMockReset } from "./mock/state";
export type { MockAccount } from "./mock/state";

export function resetMockBackend() {
  resetHooks.forEach((fn) => fn());
  if (state?.timer) clearInterval(state.timer);
  clearLadder();
  resetMockTrackers();
  resetMockInsights();
  mockShares.clear();
  mockExtension.theme = null;
  Object.assign(mockUpdates, { available: null, applied: false });
  Object.assign(mockAccess, { trusted: false, lost: false });
  Object.assign(mockMacSystem, { translocated: false, needsApproval: false });
  Object.assign(mockJournal, { days: new Map(), lock: "none", pin: null, unlocked: false });
  Object.assign(mockJournalExport, { name: null, text: null });
  setState(freshState());
  resetNoteWindows();
}
resetMockBackend();

const handlers: Record<string, (a: any) => unknown> = {
  ...systemHandlers,
  ...profileHandlers,
  ...noteHandlers,
  ...journalHandlers,
  ...cloudHandlers,
  ...deviceHandlers,
  ...sessionHandlers,
  ...ladderHandlers,
  ...statsHandlers,
  ...plannerHandlers,
  reset_all: ({ force }: { force?: boolean }) => {
    if (state.session) throw "Starting over waits until the seal ends.";
    if (state.gcal.email && state.gcal.unreachable && !force) throw "calendar-stuck: Google can't be reached.";
    resetMockBackend();
    // A clean slate: no sample profiles, so first-run setup shows.
    state.settings.set("dev_seeded", "1");
  },
};

/** Dev/test helpers: jump the running session forward, simulate a blocked launch, or go idle. */
export const mockControls = {
  ...trackerControls,
  ...insightControls,
  ...cloudControls,
  ...deviceControls,
  ...gcalControls,
  ...ladderControls,
  ...statsControls,
  ...systemControls,
  ...sessionControls,
};

if (import.meta.env.DEV && typeof window !== "undefined") {
  (window as unknown as { __sanctumMock: typeof mockControls }).__sanctumMock = mockControls;
}

export async function mockInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const h = handlers[cmd] ?? gcalHandlers[cmd] ?? trackerHandlers[cmd] ?? insightHandlers[cmd];
  // Window and tray commands have nothing to do outside Tauri.
  if (!h) return undefined as T;
  return h(args ?? {}) as T;
}
