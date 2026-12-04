import { play } from "../lib/sound";
import type { BreakView } from "../lib/types";
import { brokeFix } from "../pages/headlines";
import { EVENTS, errorText, onNative } from "../lib/native";
import type { CheckinDue, GcalStatus, HeldStats, QuietStatus, SessionView, SyncStatus } from "../lib/types";
import { useCalendar } from "./calendar";
import { usePlanner } from "./planner";
import { useStore } from "./store";
import { reloadSynced } from "./synced";
import { useSyncStatus } from "./syncStatus";
import { useTrackers } from "./trackers";
import { quitSaved } from "./quit";

/** Coming back to the window syncs with Google, at most this often. */
const FOCUS_SYNC_MS = 30_000;

/**
 * Feeds Rust's events into the main window's store. Returns an unsubscribe function.
 * Rust owns the session; the store only mirrors it.
 */
export function connectNativeEvents(): () => void {
  const store = useStore.getState;
  const listeners = [
    onNative(EVENTS.closeRequested, () => store().openCloseDialog()),
    // A quit that fails leaves the window up: say why.
    onNative(EVENTS.quit, () => void quitSaved().catch((e: unknown) => store().showNotice({ lead: errorText(e) }))),
    // From the tray menu, or the tray panel with its own picks.
    onNative<{ profileId: number; minutes: number } | null>(EVENTS.enterFocus, (pick) => {
      store().navigate("today");
      if (pick) {
        store().selectProfile(pick.profileId);
        store().setDuration(pick.minutes);
      }
      void store().enterFocus();
    }),
    onNative<SessionView | null>(EVENTS.session, (s) => store().applySession(s)),
    onNative<SessionView>(EVENTS.tick, (s) => store().applyTick(s)),
    onNative<HeldStats>(EVENTS.held, (h) => store().showHeld(h)),
    onNative(EVENTS.endEarly, () => store().openEndEarly()),
    onNative<GcalStatus>(EVENTS.gcal, (s) => useCalendar.getState().applyStatus(s)),
    // Edits made in Google changed routines or items.
    onNative(EVENTS.planner, () => void usePlanner.getState().reload()),
    onNative<string[]>(EVENTS.synced, (tables) => reloadSynced(Array.isArray(tables) ? tables : [])),
    onNative<SyncStatus>(EVENTS.syncStatus, (s) => useSyncStatus.getState().apply(s)),
    onNative<CheckinDue>(EVENTS.checkin, (d) => void useTrackers.getState().showDue(d)),
    // Quiet hours started, ended, or paused; the tray or the overlay asks for the pause dialog.
    onNative<QuietStatus>(EVENTS.quiet, (q) => store().applyQuiet(q)),
    onNative(EVENTS.quietPause, () => {
      store().navigate("today");
      void store().loadQuiet().then(() => store().openQuietPause());
    }),
    // A break after a seal started or ended (v0.3.1); when it runs out, offer the next block.
    onNative<BreakView | null>(EVENTS.brk, (b) => store().applyBreak(b)),
    onNative<BreakView>(EVENTS.breakOver, (b) => {
      play("held");
      store().showNotice({ lead: "Break's over.", rest: "Next block?", action: { label: "Enter focus", run: () => void store().nextBlock(b) }, ms: 15_000 });
    }),
    // Tampering broke the seal (M12): say why. The seal stays on until its planned end.
    onNative<{ kind: string; detail: string }>(EVENTS.tamper, (t) => {
      play("broken");
      // Plain (v0.3.1). Setup is locked until the seal ends, so the fix waits on the held page.
      const fix = brokeFix(t.kind);
      // No detail (or not a string): the plain sentence alone.
      const detail = typeof t?.detail === "string" ? t.detail.trim() : "";
      const why = detail ? `${detail[0]!.toUpperCase()}${detail.slice(1)}. ` : "";
      store().showNotice({
        lead: "The seal is broken.",
        rest: `${why}It stays on until the planned end${fix ? "; the fix is on the page after" : ""}.`,
        ms: fix ? 9000 : undefined,
      });
    }),
    // The seal's end couldn't be written (a full or read-only disk). Rust ended it anyway and keeps
    // retrying the save; say so once, plainly, so the user knows why (stability audit, 2026-11-17).
    onNative<{ sessionId: number; what: "complete" | "unlock"; message: string }>(EVENTS.sealError, (e) => {
      store().showNotice({
        lead: "The seal ended, but it wasn't saved.",
        rest: `Sanctum keeps trying. ${e.message}`,
        ms: 9000,
      });
    }),
  ];
  // A listener that fails to attach is logged, not left as an unhandled rejection; its unlisten is a no-op.
  const offs = listeners.map((p) =>
    p.catch((e: unknown) => {
      console.error("listen failed", e);
      return () => {};
    }),
  );
  // Check-ins queue while sealed; one that came due shows when the seal ends.
  const offSeal = useStore.subscribe((s, prev) => {
    if (prev.appState === "sealed" && s.appState !== "sealed") void useTrackers.getState().checkPending();
  });
  void useCalendar.getState().load();
  let lastSync = 0;
  const onFocus = () => {
    if (!useCalendar.getState().status?.connected || Date.now() - lastSync < FOCUS_SYNC_MS) return;
    lastSync = Date.now();
    useCalendar.getState().syncNow();
  };
  window.addEventListener("focus", onFocus);
  return () => {
    window.removeEventListener("focus", onFocus);
    offSeal();
    offs.forEach((p) =>
      void p.then((off) => {
        try {
          off();
        } catch (e) {
          console.error("unlisten failed", e);
        }
      }),
    );
  };
}
