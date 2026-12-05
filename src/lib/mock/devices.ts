/** Sync across devices: this device's vault, pairing by code, the other devices and their live seals, and the sync status. */
import type { RemovedPc, RemoteSeal, SyncStatus } from "../types";
import { bus } from "../bus";
import type { DevicesStatus, JoinState, OfferState } from "../types";
import { state, clone } from "./state";

/** This device stops syncing: as the app's `live_run::left`. */
export function leftSync() {
  state.devices.syncing = false;
  state.devices.sync = { lastSyncedAt: null, held: 0, needsYou: null, error: null, catchUp: false, skipped: 0 };
}

/** The other devices' seals still running at `now` (live_seal::fresh). */
export function freshRemote(now: number): RemoteSeal[] {
  const left = (r: RemoteSeal) => (r.idle ? r.remainingMs : r.remainingMs - Math.max(0, now - r.readAt));
  return state.devices.remote.filter((r) => now - r.writtenAt <= 3 * 60_000 && left(r) > 0).sort((a, b) => left(b) - left(a));
}

export const deviceHandlers: Record<string, (a: any) => unknown> = {
  devices_status: (): DevicesStatus => {
    const d = state.devices;
    const signedIn = !!state.cloud.email;
    return {
      signedIn,
      syncing: signedIn && d.syncing,
      accountSyncs: signedIn && (d.accountSyncs || d.syncing),
      thisPc: d.name,
      thisId: "0".repeat(32),
      devices:
        signedIn && d.syncing
          ? [
              { id: "0".repeat(32), name: d.name, createdAt: "2026-12-01T09:00:00Z", lastSeenAt: "2026-12-01T09:00:00Z", needsCode: false },
              ...d.others.map((o) => ({ ...o, createdAt: "2026-12-01T09:00:00Z" })),
            ]
          : [],
      off: [...d.off],
      error: null,
    };
  },
  devices_set_category: ({ id, on }: { id: string; on: boolean }) => {
    const order = ["focus", "history", "notes", "journal", "goals", "appearance", "behavior"];
    if (!order.includes(id)) throw "That isn't something Sanctum syncs.";
    const off = state.devices.off.filter((c) => c !== id);
    if (!on) off.push(id);
    state.devices.off = order.filter((c) => off.includes(c));
    return deviceHandlers.devices_status!({});
  },
  devices_rename: ({ name }: { name: string }) => {
    if (!name.trim()) throw "Give this device a name.";
    state.devices.name = name.trim().slice(0, 80);
    return deviceHandlers.devices_status!({});
  },
  devices_start_sync: () => {
    if (!state.cloud.email) throw "Sign in first.";
    if (state.devices.accountSyncs) throw "Your account already syncs. Join it from Setup › My Account instead.";
    state.devices.syncing = true;
    state.devices.accountSyncs = true;
    return { recoveryKey: "7K2M-Q9XA-4BCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345-6789-ABCD-EFGH-JKM0" };
  },
  devices_remove: ({ id }: { id: string }): RemovedPc => {
    const d = state.devices;
    if (!d.syncing) throw "Turn on sync on this device first.";
    if (id === "0".repeat(32)) throw "This device can't remove itself. Remove it from another device.";
    const target = d.others.find((o) => o.id === id);
    if (!target) throw "That device isn't syncing with this account.";
    const cutOff = d.others.filter((o) => o.id !== id && o.needsCode).map((o) => o.name);
    // A cut-off device stays on the list (not removed) until it joins again with a code.
    d.others = d.others.filter((o) => o.id !== id);
    const recoveryKey = d.legacyRecovery ? "9Q2M-Q9XA-4BCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345-6789-ABCD-EFGH-JKM0" : null;
    d.legacyRecovery = false;
    return { recoveryKey, cutOff };
  },
  sync_status: (): SyncStatus => clone(state.devices.sync),
  // Fresh ones only, ending last first, as live_seal::fresh.
  sync_remote_seals: (): RemoteSeal[] => clone(freshRemote(Date.now())),
  sync_catch_up: () => {
    if (state.session) throw "This device is sealed. Joining waits until the seal ends.";
    if (!state.devices.sync.catchUp) return;
    state.devices.sync = { ...state.devices.sync, catchUp: false, needsYou: null, lastSyncedAt: Date.now() };
    bus.emit("sanctum://sync-status", clone(state.devices.sync));
  },
  devices_save_recovery_key: () => String.raw`C:\Users\you\Documents\Sanctum\Sanctum recovery key.json`,
  devices_offer: () => {
    if (!state.devices.syncing) throw "Turn on sync on this device first.";
    state.devices.offer = { polls: 0 };
    return { code: "482913", expiresAt: Date.now() + 5 * 60_000 };
  },
  devices_offer_poll: (): OfferState => {
    const o = state.devices.offer;
    if (!o) return { state: "none" };
    o.polls += 1;
    if (o.polls < 2) return { state: "waiting" };
    state.devices.offer = null;
    return { state: "sent", name: "LAPTOP" };
  },
  devices_offer_cancel: () => void (state.devices.offer = null),
  devices_join_code: ({ code }: { code: string }) => {
    const digits = code.replace(/\D/g, "");
    if (digits.length !== 6) throw "The code has 6 digits.";
    if (digits === "000000") throw "That code didn't work. Make a new one on the device that syncs.";
    state.devices.joining = { polls: 0 };
  },
  devices_join_poll: (): JoinState => {
    const j = state.devices.joining;
    if (!j) return { state: "none" };
    if (j !== "ready") {
      j.polls += 1;
      if (j.polls < 2) return { state: "waiting" };
      state.devices.joining = "ready";
    }
    const counts = { routines: state.routines.length, todos: state.todos.length, trackers: 0, notes: state.notes.length, journalDays: 0, sessions: 0 };
    return { state: "ready", from: "DESK", madeAt: Date.now() - 60_000, counts, empty: Object.values(counts).every((n) => n === 0) };
  },
  devices_recover: ({ key }: { key: string }): JoinState => {
    if (key.replace(/[\s-]/g, "").length !== 52) throw "That isn't a recovery key. It has 52 letters and numbers.";
    state.devices.joining = "ready";
    return deviceHandlers.devices_join_poll!({}) as JoinState;
  },
  devices_join_cancel: () => void (state.devices.joining = null),
  devices_join_confirm: () => {
    if (state.session) throw "This device is sealed. Joining waits until the seal ends.";
    if (state.devices.joining !== "ready") throw "Enter the code from your other device first.";
    state.devices.joining = null;
    state.devices.syncing = true;
    state.devices.accountSyncs = true;
  },
};

export const deviceControls = {
  /** Another device on the account's device list. `needsCode`: it hasn't published a key yet. */
  otherPc(name: string, needsCode = false, lastSeenAt = "2026-12-02T08:00:00Z") {
    const id = (state.devices.others.length + 1).toString(16).padStart(32, "a");
    state.devices.others.push({ id, name, lastSeenAt, needsCode });
    return id;
  },
  /** Turns sync on here, as if this device joined (signed in already). */
  syncing(legacyRecovery = false) {
    state.devices.syncing = true;
    state.devices.accountSyncs = true;
    state.devices.legacyRecovery = legacyRecovery;
  },
  /** Another device's seal, as the next sync pass would read it. Returns the list. */
  remoteSeal(deviceName: string, patch: Partial<RemoteSeal> = {}): RemoteSeal[] {
    const now = Date.now();
    const seal: RemoteSeal = {
      deviceId: (state.devices.remote.length + 1).toString(16).padStart(32, "b"),
      deviceName,
      syncId: `remote-${state.devices.remote.length + 1}`,
      profileName: "Deep work",
      startedAt: now - 20 * 60_000,
      remainingMs: 40 * 60_000,
      focusMs: 20 * 60_000,
      idle: false,
      readAt: now,
      writtenAt: now,
      ...patch,
    };
    state.devices.remote = [...state.devices.remote.filter((r) => r.deviceId !== seal.deviceId), seal];
    bus.emit("sanctum://remote-seals", clone(freshRemote(now)));
    return clone(state.devices.remote);
  },
  /** The other devices' seals ended (or went stale). */
  remoteSealsClear() {
    state.devices.remote = [];
    bus.emit("sanctum://remote-seals", []);
  },
  /** The sync loop's status changes, as Rust would report it. */
  syncStatus(patch: Partial<SyncStatus>) {
    state.devices.sync = { ...state.devices.sync, ...patch };
    bus.emit("sanctum://sync-status", clone(state.devices.sync));
  },
};
