import { useCallback, useEffect, useRef, useState } from "react";
import { Button } from "../../components/Button";
import { Switch } from "../../components/controls";
import { EVENTS, errorText, native, onNative } from "../../lib/native";
import type { DevicesStatus, SyncDevice, SyncStatus } from "../../lib/types";
import { useSingleFlight } from "../../lib/useSingleFlight";
import { useSyncStatus } from "../../state/syncStatus";
import { remoteLeftMin, useLiveRemoteSeals } from "../../state/remoteSeals";
import { useStore } from "../../state/store";
import { AddDeviceDialog, useCodeWait } from "./AddDeviceDialog";
import { CatchUpDialog } from "./CatchUpDialog";
import { JoinDialog } from "./JoinDialog";
import { RecoveryKeyDialog } from "./RecoveryKeyDialog";
import { RemoveDialog } from "./RemoveDialog";
import { Row, Section } from "./parts";

// Setup › Devices (sync phase 2, docs/decisions/2026-12-01-cross-device-sync.md): turn sync on,
// add a device with a 6-digit code, join with one, or come back with the recovery key. Each
// dialog lives in its own file; they're the app's own Dialog (scrim, rise-in, focus), and their
// steps swap with useSwap, like Setup's sections.

/** This device's sync standing, reloaded when the account changes or a synced setting lands. */

function useDevices() {
  const [status, setStatus] = useState<DevicesStatus | null>(null);
  const load = useCallback(() => void native.devicesStatus().then(setStatus, () => setStatus(null)), []);
  useEffect(() => {
    load();
    const off = onNative(EVENTS.cloud, load);
    // A switch flipped on another device arrives as a synced setting.
    const synced = onNative<string[]>(EVENTS.synced, (tables) => {
      if (tables.includes("settings")) load();
    });
    return () => {
      void off.then((f) => f());
      void synced.then((f) => f());
    };
  }, [load]);
  return { status, load, setStatus };
}

// --- The section ---

function NameRow({ status, onSaved }: { status: DevicesStatus; onSaved: (s: DevicesStatus) => void }) {
  const [name, setName] = useState(status.thisPc);
  useEffect(() => setName(status.thisPc), [status.thisPc]);
  const save = async () => {
    if (name.trim() === status.thisPc) return;
    try {
      onSaved(await native.devicesRename(name));
    } catch (e) {
      useStore.getState().showNotice({ lead: errorText(e) });
      setName(status.thisPc);
    }
  };
  return (
    <Row label="This device's name" hint="How your other devices list it">
      <input
        aria-label="This device's name"
        value={name}
        maxLength={80}
        onChange={(e) => setName(e.target.value)}
        onBlur={() => void save()}
        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
        className="h-control-sm w-[200px] rounded-control border border-line-input bg-raised px-[10px] text-body text-text transition-colors duration-ui ease-ui hover:border-check-line focus:border-sealed"
      />
    </Row>
  );
}

/** "Today at 10:20 AM", or the date for an older one. */
export function syncedLine(at: number | null, now = Date.now()): string {
  if (at === null) return "Not yet";
  const d = new Date(at);
  const time = d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });
  if (d.toDateString() === new Date(now).toDateString()) return `Today at ${time}`;
  return `${d.toLocaleDateString("en-US", { month: "short", day: "numeric" })} at ${time}`;
}

/** When this device last synced, what waits for the seal, and anything sync needs from you. */
function SyncRows({ sync, syncing, onCatchUp }: { sync: SyncStatus | null; syncing: boolean; onCatchUp: () => void }) {
  if (!sync) return null;
  const held = sync.held === 1 ? "1 change" : `${sync.held} changes`;
  return (
    <>
      {syncing && !sync.catchUp ? (
        <Row label="Last synced" hint={sync.error ?? "With your other devices"} top>
          <span data-testid="last-synced" className="shrink-0 text-right text-meta text-muted">
            {syncedLine(sync.lastSyncedAt)}
          </span>
        </Row>
      ) : null}
      {syncing && sync.held > 0 ? (
        <Row label="Waiting for the seal" hint={`${held} from your other devices land when it ends`}>
          <span />
        </Row>
      ) : null}
      {syncing && sync.skipped > 0 ? (
        <Row label="Skipped changes" hint={`${sync.skipped === 1 ? "1 batch" : `${sync.skipped} batches`} from your other devices couldn't be opened`}>
          <span data-testid="sync-skipped" />
        </Row>
      ) : null}
      {sync.catchUp ? (
        <Row label="Catch up" hint="Away too long to sync change by change">
          <Button variant="primary" size="sm" onClick={onCatchUp}>
            Catch up
          </Button>
        </Row>
      ) : null}
      {sync.needsYou && !sync.catchUp ? (
        <p role="status" data-testid="sync-needs-you" className="m-0 text-meta text-broken-text">
          {sync.needsYou}
        </p>
      ) : null}
    </>
  );
}

function seen(iso: string): string {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? "" : `Seen ${d.toLocaleDateString(undefined, { month: "short", day: "numeric" })}`;
}

// --- What syncs (decided 2026-12-02) ---

/** Each switch, in order. History sits under Focus and planning: it links to their tasks. */
const CATEGORIES: { id: string; label: string; hint: string; under?: string }[] = [
  { id: "focus", label: "Focus and planning", hint: "Profiles, distractions, quiet hours, tasks, routines and trackers" },
  { id: "history", label: "History and stats", hint: "Focus sessions, activity and how it's labeled", under: "focus" },
  { id: "notes", label: "Notes", hint: "Notes and their images" },
  { id: "journal", label: "Journal", hint: "Pages, and the journal's lock and PIN" },
  { id: "goals", label: "Goals", hint: "Daily goal, reset time, rest days and the Tomorrow tab" },
  { id: "appearance", label: "Appearance", hint: "Themes and sounds" },
  { id: "behavior", label: "Behavior", hint: "How Sanctum closes, and Do not disturb" },
];

function WhatSyncs({ off, onChange }: { off: string[]; onChange: (s: DevicesStatus) => void }) {
  const showNotice = useStore((s) => s.showNotice);
  // Shown at once; the stored value follows.
  const [shown, setShown] = useState(off);
  useEffect(() => setShown(off), [off]);
  // One flip per switch at a time; a failed flip puts back only its own switch (G2).
  const inFlight = useRef(new Set<string>());
  const flip = async (id: string, on: boolean) => {
    if (inFlight.current.has(id)) return;
    inFlight.current.add(id);
    const without = (cur: string[]) => cur.filter((c) => c !== id);
    const wasOff = off.includes(id);
    setShown((cur) => (on ? without(cur) : [...without(cur), id]));
    try {
      onChange(await native.devicesSetCategory(id, on));
    } catch (e) {
      setShown((cur) => (wasOff ? [...without(cur), id] : without(cur)));
      showNotice({ lead: errorText(e) });
    } finally {
      inFlight.current.delete(id);
    }
  };
  return (
    <Section title="What syncs">
      {CATEGORIES.map((c) => {
        const parentOff = c.under ? shown.includes(c.under) : false;
        const on = !shown.includes(c.id) && !parentOff;
        const row = (
          <Row key={c.id} label={c.label} hint={parentOff ? "Off while Focus and planning is off" : c.hint}>
            <Switch checked={on} disabled={parentOff} label={c.label} onChange={(v) => void flip(c.id, v)} />
          </Row>
        );
        return c.under ? (
          <div key={c.id} data-testid={`nested-${c.id}`} className="pl-6">
            {row}
          </div>
        ) : (
          row
        );
      })}
      <p className="m-0 border-t border-line-soft px-[14px] py-[10px] text-meta text-muted">
        For all your devices. Turning one off keeps what each device has, and changes made meanwhile sync once it's back on. Your emergency unlock, partner email and
        name always sync.
      </p>
    </Section>
  );
}

export function DevicesSection() {
  const { status, load, setStatus } = useDevices();
  const [dialog, setDialog] = useState<"add" | "join" | "recover" | "catch-up" | null>(null);
  const [recoveryKey, setRecoveryKey] = useState<{ key: string; renewed: boolean } | null>(null);
  const [removing, setRemoving] = useState<SyncDevice | null>(null);
  const sync = useSyncStatus((s) => s.status);
  // Another device sealed right now: its row says so, with its countdown (3.5f).
  const { seals, now } = useLiveRemoteSeals(15_000);
  const sealedHint = (id: string) => {
    const seal = seals.find((x) => x.deviceId === id);
    return seal ? `Sealed, ${remoteLeftMin(seal, now)} min left` : null;
  };
  // Sync can end on its own (this device was removed or cut off): the section follows it.
  const needsYou = sync?.needsYou ?? null;
  useEffect(() => {
    if (needsYou) load();
  }, [needsYou, load]);
  const [busy, setBusy] = useState(false);
  const showNotice = useStore((s) => s.showNotice);
  // Add a device waits out the 30 seconds after a code, as New code does.
  const codeWait = useCodeWait();
  // One start at a time: a second click before the first re-render can't start twice (G4).
  const start = useSingleFlight(async () => {
    setBusy(true);
    try {
      setRecoveryKey({ key: (await native.devicesStartSync()).recoveryKey, renewed: false });
    } catch (e) {
      showNotice({ lead: errorText(e) });
    } finally {
      setBusy(false);
    }
  });
  if (!status) return null;

  return (
    <>
      {/* Signed out, the section is hidden: sign-in is in Account just above (2026-12-03). A device
          whose sign-in was lost (a password reset on another device) keeps it, to say sync is paused. */}
      {status.signedIn || needsYou ? (
        <Section title="This device">
          <NameRow status={status} onSaved={load} />
          {!status.signedIn ? (
            <p role="status" data-testid="sync-needs-you" className="m-0 px-[14px] py-[10px] text-meta text-broken-text">
              {needsYou}
            </p>
          ) : (
            <SyncRows sync={sync} syncing={status.syncing} onCatchUp={() => setDialog("catch-up")} />
          )}
          {!status.signedIn || status.syncing ? null : status.accountSyncs ? (
            <>
              <Row label="Join your synced data" hint="Replaces this device's data, after a backup">
                <Button variant="quiet" size="sm" onClick={() => setDialog("join")}>
                  Join
                </Button>
              </Row>
              <Row label="Use a recovery key" hint="When no other device is left">
                <Button variant="quiet" size="sm" onClick={() => setDialog("recover")}>
                  Enter key
                </Button>
              </Row>
            </>
          ) : (
            <Row label="Turn on sync" hint="This device's data becomes the first copy">
              <Button variant="primary" size="sm" disabled={busy} onClick={() => void start()}>
                Turn on sync
              </Button>
            </Row>
          )}
        </Section>
      ) : null}
      {status.syncing ? (
        <Section
          title="Devices"
          action={
            <Button variant="quiet" size="sm" disabled={codeWait > 0} onClick={() => setDialog("add")}>
              {codeWait > 0 ? `Add a device in ${codeWait}s` : "Add a device"}
            </Button>
          }
        >
          {/* This device first, then the others with Remove (plan 3.3). */}
          {[...status.devices]
            .sort((a, b) => Number(b.id === status.thisId) - Number(a.id === status.thisId))
            .map((d) => (
              <Row key={d.id} label={d.id === status.thisId ? `${d.name} (this device)` : d.name} hint={sealedHint(d.id) ?? seen(d.lastSeenAt)}>
                {d.id === status.thisId ? null : (
                  <Button variant="quiet" size="sm" aria-label={`Remove ${d.name}`} onClick={() => setRemoving(d)}>
                    Remove
                  </Button>
                )}
              </Row>
            ))}
        </Section>
      ) : null}
      {status.syncing ? <WhatSyncs off={status.off} onChange={setStatus} /> : null}
      {status.error ? <p className="m-0 text-meta text-broken-text">{status.error}</p> : null}
      {recoveryKey ? (
        <RecoveryKeyDialog
          recoveryKey={recoveryKey.key}
          renewed={recoveryKey.renewed}
          onDone={() => {
            setRecoveryKey(null);
            load();
          }}
        />
      ) : null}
      {dialog === "add" ? (
        <AddDeviceDialog
          onClose={() => {
            setDialog(null);
            load();
          }}
        />
      ) : null}
      {removing ? (
        <RemoveDialog
          device={removing}
          others={status.devices.filter((d) => d.id !== status.thisId)}
          onClose={() => setRemoving(null)}
          onRemoved={(key) => {
            setRemoving(null);
            if (key) setRecoveryKey({ key, renewed: true });
            load();
          }}
        />
      ) : null}
      {dialog === "catch-up" ? <CatchUpDialog onClose={() => setDialog(null)} /> : null}
      {dialog === "join" || dialog === "recover" ? <JoinDialog recovery={dialog === "recover"} onClose={() => setDialog(null)} /> : null}
    </>
  );
}
