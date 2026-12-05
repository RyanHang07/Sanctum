import { create } from "zustand";
import { native } from "../lib/native";
import type { SyncStatus } from "../lib/types";

// Sync's status on this device (decided 2026-12-02): Setup › My Account › This device shows it, and the
// sidebar shows a dot on Setup only when sync needs you (needsYou).

interface SyncStatusStore {
  status: SyncStatus | null;
  load: () => Promise<void>;
  apply: (s: SyncStatus) => void;
}

export const useSyncStatus = create<SyncStatusStore>()((set) => ({
  status: null,
  load: async () => {
    try {
      set({ status: await native.syncStatus() });
    } catch {
      // A build without sync: nothing to show.
    }
  },
  apply: (status) => set({ status }),
}));

/** The dot on Setup: something only you can do (sign in again, catch up, join again). */
export const syncNeedsYou = (s: SyncStatus | null): boolean => !!s?.needsYou;
