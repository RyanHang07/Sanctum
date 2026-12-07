import { useEffect } from "react";
import { create } from "zustand";
import { errorText, native } from "../lib/native";
import { onMockReset } from "../lib/mockBackend";
import { useStore } from "./store";

// Accessibility on a Mac (Mac support, Slice 3, 2026-12-07). With it, Sanctum reads window titles
// and minimizes a single window; without it, blocking by app still works. Turning it on in System
// Settings takes effect live, so a screen that shows it re-reads the status every 2 seconds while
// it's open. Windows needs no permission (supported = false): it's read once and never polled.

/** Accessibility on a Mac (src-tauri/src/access.rs). Windows says unsupported and trusted. */
export interface AccessStatus {
  /** This OS asks for the permission (a Mac). */
  supported: boolean;
  /** Window titles and single-window minimize work. */
  trusted: boolean;
  /** Sanctum had it, now doesn't, and the notice wasn't dismissed. */
  lost: boolean;
}

/** How often a screen that shows the status re-reads it. */
export const ACCESS_POLL_MS = 2000;

export interface AccessStore {
  status: AccessStatus | null;
  /** The pane is opening: one open at a time. */
  opening: boolean;
  refresh: () => Promise<AccessStatus | null>;
  /** Asks macOS to list Sanctum and opens Privacy & Security › Accessibility. */
  open: () => Promise<void>;
  /** Hides the lost-permission notice until a later loss. */
  dismissLost: () => Promise<void>;
}

export const useAccess = create<AccessStore>()((set, get) => ({
  status: null,
  opening: false,

  refresh: async () => {
    try {
      const status = await native.accessibilityStatus();
      set({ status });
      return status;
    } catch {
      return null;
    }
  },

  open: async () => {
    if (get().opening) return;
    set({ opening: true });
    try {
      await native.accessibilityOpen();
      await get().refresh();
    } catch (e) {
      useStore.getState().showNotice({ lead: errorText(e) });
    } finally {
      set({ opening: false });
    }
  },

  dismissLost: async () => {
    const status = get().status;
    // Hidden at once; the next read says what's true.
    if (status) set({ status: { ...status, lost: false } });
    try {
      await native.accessibilityDismissLost();
    } catch {
      // Shown again on the next read if it didn't stick.
    }
  },
}));

// One timer for every screen that's watching, however many there are.
let watchers = 0;
let timer: ReturnType<typeof setInterval> | null = null;

function stopTimer() {
  if (timer !== null) clearInterval(timer);
  timer = null;
}

/** Starts watching: reads the status, then re-reads it while anything watches, on a Mac only. */
function watch(): () => void {
  watchers += 1;
  const known = useAccess.getState().status;
  // Windows answered once: nothing changes there, so it isn't asked again.
  if (!known || known.supported) {
    void useAccess
      .getState()
      .refresh()
      .then((s) => {
        if (s?.supported && watchers > 0 && timer === null) timer = setInterval(() => void useAccess.getState().refresh(), ACCESS_POLL_MS);
      });
  }
  return () => {
    watchers -= 1;
    if (watchers <= 0) {
      watchers = 0;
      stopTimer();
    }
  };
}

/**
 * The Accessibility status for a screen that shows it. `live` re-reads every 2 seconds while
 * mounted (a Mac only); off, it's read once on mount.
 */
export function useAccessibility(live = true): AccessStatus | null {
  const status = useAccess((s) => s.status);
  useEffect(() => {
    if (live) return watch();
    const known = useAccess.getState().status;
    if (!known || known.supported) void useAccess.getState().refresh();
    return undefined;
  }, [live]);
  return status;
}

/** Whether a Mac is without Accessibility: Setup's "Needs Accessibility". */
export function needsAccess(status: AccessStatus | null): boolean {
  return !!status?.supported && !status.trusted;
}

/** Tests: forget the status and stop any timer. */
export function resetAccess(): void {
  stopTimer();
  watchers = 0;
  useAccess.setState({ status: null, opening: false });
}
onMockReset(resetAccess);
