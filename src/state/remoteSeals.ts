import { useEffect } from "react";
import { create } from "zustand";
import { EVENTS, native, onNative } from "../lib/native";
import { dayBounds, todayKey } from "../lib/planner";
import type { RemoteSeal } from "../lib/types";
import { useNow } from "../lib/useNow";
import { useStore } from "./store";

// Live seals on your other devices (plan 3.5f, decided 2026-12-03). Rust reads them with the
// device list each sync pass; every window that shows one (Home, the sidebar, the tray panel,
// Setup › Devices) follows them here. Show only: nothing here blocks, resumes or ends anything.

/** A note not refreshed in this long is ignored, as Rust does (live_seal::STALE_MS). */
export const STALE_MS = 3 * 60_000;

interface RemoteSealsStore {
  seals: RemoteSeal[];
  /** Focused minutes today with every running seal counted live, overlap once. Set while another
   *  device is sealed and Home is showing; null otherwise. */
  focusLiveMin: number | null;
  load: () => Promise<void>;
  apply: (seals: RemoteSeal[]) => void;
}

export const useRemoteSeals = create<RemoteSealsStore>()((set) => ({
  seals: [],
  focusLiveMin: null,
  load: async () => {
    try {
      const seals = await native.syncRemoteSeals();
      set({ seals: Array.isArray(seals) ? seals : [] });
    } catch {
      // A build without sync: nothing to show.
    }
  },
  apply: (seals) => set({ seals: Array.isArray(seals) ? seals : [] }),
}));

/** Time left at `now`. Idle holds it still, as it does on the device itself. */
export function remoteLeftMs(s: RemoteSeal, now: number): number {
  return s.idle ? s.remainingMs : s.remainingMs - Math.max(0, now - s.readAt);
}

/** Whole minutes left, like this device's own timer. */
export function remoteLeftMin(s: RemoteSeal, now: number): number {
  return Math.max(1, Math.ceil(remoteLeftMs(s, now) / 60_000));
}

/** The seals still running at `now`, ending last first: Home shows the one ending last. */
export function freshSeals(seals: readonly RemoteSeal[], now: number): RemoteSeal[] {
  return seals.filter((s) => now - s.writtenAt <= STALE_MS && remoteLeftMs(s, now) > 0).sort((a, b) => remoteLeftMs(b, now) - remoteLeftMs(a, now));
}

let following = 0;
let unlisten: Promise<() => void> | null = null;

/** Loads the seals and follows them, once per window while something shows them. */
function useRemoteSealsFeed(): void {
  useEffect(() => {
    if (following++ === 0) {
      void useRemoteSeals.getState().load();
      unlisten = onNative<RemoteSeal[]>(EVENTS.remoteSeals, (s) => useRemoteSeals.getState().apply(s)).catch(() => () => {});
    }
    return () => {
      if (--following === 0) {
        void unlisten?.then((off) => off());
        unlisten = null;
      }
    };
  }, []);
}

/** The other devices' seals still running, checked again every `ms`. */
export function useLiveRemoteSeals(ms = 1_000): { seals: RemoteSeal[]; now: number } {
  useRemoteSealsFeed();
  const all = useRemoteSeals((s) => s.seals);
  const now = useNow(ms);
  return { seals: freshSeals(all, now), now };
}

/**
 * Home's and the tray's line (copy from 3.5f): "Sealed on {device} · {profile} · {n} min left",
 * or "Also sealed on {device} · {n} min left" when this device is sealed too. Two others at once:
 * the one ending last, and `more` is how many besides ("+1").
 */
export function remoteSealLine(seals: readonly RemoteSeal[], now: number, sealedHere: boolean): { text: string; more: number } | null {
  const first = seals[0];
  if (!first) return null;
  const n = remoteLeftMin(first, now);
  const text = sealedHere ? `Also sealed on ${first.deviceName} · ${n} min left` : `Sealed on ${first.deviceName} · ${first.profileName} · ${n} min left`;
  return { text, more: seals.length - 1 };
}

/**
 * While another device is sealed, Home's ruler and total count it live with this device's own,
 * overlap once: Rust works it out (focus_minutes_live) and it's read again every 15 seconds and
 * whenever this device's focus moves on a minute. Mounted once, by Home.
 */
export function useRemoteFocus(): void {
  const { seals } = useLiveRemoteSeals(15_000);
  const any = seals.length > 0;
  const elapsedMin = useStore((s) => Math.floor((s.session?.elapsedMs ?? 0) / 60_000));
  const reset = useStore((s) => s.settings.dailyResetTime);
  const done = useStore((s) => s.focusTodayMin);
  useEffect(() => {
    if (!any) {
      useRemoteSeals.setState({ focusLiveMin: null });
      return;
    }
    let live = true;
    const [from] = dayBounds(todayKey(new Date(), reset), reset);
    const load = () =>
      void native
        .focusMinutesLive(from)
        .then((m) => live && useRemoteSeals.setState({ focusLiveMin: m }))
        .catch(() => undefined);
    load();
    const t = setInterval(load, 15_000);
    return () => {
      live = false;
      clearInterval(t);
    };
  }, [any, elapsedMin, reset, done]);
  // Home closed: its own formula again.
  useEffect(() => () => useRemoteSeals.setState({ focusLiveMin: null }), []);
}
