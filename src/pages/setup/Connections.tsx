import { useEffect, useState } from "react";
import { Button } from "../../components/Button";
import { Dialog, Switch } from "../../components/controls";
import { useCalendar } from "../../state/calendar";
import { useStore } from "../../state/store";
import { syncedAgo } from "../../lib/calendar";
import { errorText, native } from "../../lib/native";
import { fromKey, shortTime } from "../../lib/planner";
import { useNow } from "../../lib/useNow";
import type { GcalLeftover, GcalStatus } from "../../lib/types";
import { Row, Section } from "./parts";
import { StatusLine, useCascade, type ConnectionTone } from "./status";

// Setup > Connections (design/screens/Setup.dc.html): Google Calendar sign-in and the
// calendars Sanctum reads (SPEC 4.3).

export function calendarTone(s: GcalStatus | null): ConnectionTone {
  if (!s?.connected && !s?.needsReconnect) return "off";
  return s.needsReconnect || s.error || s.otherAccount ? "attention" : "ok";
}

/** For the side list's dot: connected, needing a reconnect or showing an error, or not connected. */
export function useCalendarStatus(): ConnectionTone {
  return calendarTone(useCalendar((s) => s.status));
}

function CalendarStatus({ status }: { status: GcalStatus }) {
  const { connect, cancelConnect, syncNow } = useCalendar();
  const tone = calendarTone(status);
  if (!status.configured) return <StatusLine tone="off" testId="calendar-status">Not set up in this build.</StatusLine>;
  if (status.connecting) {
    return (
      <StatusLine
        tone="off"
        testId="calendar-status"
        action={
          <Button variant="quiet" size="sm" onClick={cancelConnect}>
            Cancel
          </Button>
        }
      >
        Finish signing in in your browser.
      </StatusLine>
    );
  }
  if (status.needsReconnect) {
    return (
      <StatusLine
        tone={tone}
        testId="calendar-status"
        action={
          <Button variant="primary" size="sm" onClick={() => void connect()}>
            Reconnect
          </Button>
        }
      >
        Google sign-in expired.
      </StatusLine>
    );
  }
  if (!status.connected) {
    return (
      <StatusLine
        tone={tone}
        testId="calendar-status"
        action={
          <Button variant="primary" size="sm" onClick={() => void connect()}>
            Connect
          </Button>
        }
      >
        Not connected to Google Calendar.
      </StatusLine>
    );
  }
  return (
    <StatusLine
      tone={tone}
      testId="calendar-status"
      action={
        <Button variant="quiet" size="sm" disabled={status.syncing} onClick={syncNow}>
          Sync now
        </Button>
      }
    >
      {status.error ??
        (status.otherAccount
          ? "Your other devices sync with a different Google account."
          : status.unchecked
            ? "Connected. Can't check which device writes to Google, so this one only reads for now."
            : "Connected to Google Calendar.")}
    </StatusLine>
  );
}

function CalendarList() {
  const calendars = useCalendar((s) => s.calendars);
  const setSelected = useCalendar((s) => s.setSelected);
  if (!calendars.length) return null;
  return (
    <div className="border-b border-line-soft py-1">
      <span className="block px-[14px] pb-1 pt-2 label">Show in Sanctum</span>
      {calendars.map((c) => (
        <div key={c.id} className="flex h-9 items-center gap-[10px] px-[14px]">
          <span className="min-w-0 grow truncate text-body text-text">
            {c.summary}
            {c.primary ? <span className="text-muted"> · main</span> : null}
            {c.sanctum ? <span className="text-muted"> · where Sanctum writes</span> : null}
            {!c.writable ? <span className="text-muted"> · read-only</span> : null}
          </span>
          <Switch label={`Show ${c.summary}`} checked={c.selected} onChange={(v) => void setSelected(c.id, v)} />
        </div>
      ))}
    </div>
  );
}

function RemoveDialog({ onClose }: { onClose: () => void }) {
  const removeCalendar = useCalendar((s) => s.removeCalendar);
  const [busy, setBusy] = useState(false);
  return (
    <Dialog label="Remove the Sanctum calendar" alert onClose={onClose} width={420}>
      <div className="flex flex-col gap-2 px-[18px] pb-4 pt-[18px]">
        <h1 className="m-0 text-[16px] font-semibold tracking-[-0.01em]">This removes the Sanctum calendar.</h1>
        <p className="m-0 text-body text-muted">Deletes it from Google and disconnects. Your routines and items stay in Sanctum.</p>
      </div>
      <div className="flex items-center justify-end gap-2 border-t border-line bg-panel-footer px-[18px] py-3">
        <Button variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button
          variant="danger"
          disabled={busy}
          onClick={() => {
            setBusy(true);
            void removeCalendar().then(onClose);
          }}
        >
          Remove calendar
        </Button>
      </div>
    </Dialog>
  );
}

/** "Nov 24, 11:15a, repeats" */
export function leftoverWhen(l: GcalLeftover): string {
  const parts: string[] = [];
  if (l.date) parts.push(fromKey(l.date).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" }));
  if (l.time) parts.push(shortTime(l.time));
  if (l.repeats) parts.push("repeats");
  return parts.join(", ");
}

const events = (n: number) => `${n} ${n === 1 ? "event" : "events"}`;

/**
 * Clean up (2026-11-30): run by hand, never on its own. Lists what Sanctum made on its calendar
 * that nothing here links to anymore, and removes it only on confirm.
 */
function CleanupDialog({ onClose }: { onClose: () => void }) {
  const showNotice = useStore((s) => s.showNotice);
  const syncNow = useCalendar((s) => s.syncNow);
  const [found, setFound] = useState<GcalLeftover[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    native.gcalLeftovers().then(
      (l) => live && setFound(l),
      (e) => live && setError(errorText(e)),
    );
    return () => {
      live = false;
    };
  }, []);
  const remove = async () => {
    if (!found) return;
    setBusy(true);
    try {
      const n = await native.gcalRemoveLeftovers(found.map((l) => l.id));
      showNotice({ lead: n ? `Removed ${events(n)} from the Sanctum calendar.` : "Nothing was left to remove." });
      syncNow();
      onClose();
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  };
  const headline = error ? "The Sanctum calendar couldn't be checked." : !found ? "Checking the Sanctum calendar." : found.length ? `${events(found.length)} on the Sanctum calendar belong to nothing in Sanctum.` : "Nothing on the Sanctum calendar needs cleaning up.";
  return (
    <Dialog label="Clean up the Sanctum calendar" alert onClose={onClose} width={460}>
      <div className="flex flex-col gap-2 px-[18px] pb-4 pt-[18px]">
        <h1 className="m-0 text-[16px] font-semibold tracking-[-0.01em]">{headline}</h1>
        <p className="m-0 text-body text-muted">
          {error ??
            (!found
              ? "Reading every event Sanctum made in Google."
              : found.length
                ? "They're left from Sanctum data that's gone, such as an earlier install or a reset. Removing them deletes them from Google. Your routines and items, and events you added yourself, stay."
                : "Every event Sanctum made belongs to a routine or item here.")}
        </p>
        {found?.length ? (
          <ul data-testid="leftovers" className="m-0 mt-1 max-h-[220px] list-none overflow-y-auto rounded-control border border-line p-0">
            {found.map((l) => (
              <li key={l.id} className="flex items-baseline gap-3 border-b border-line-soft px-3 py-2 last:border-b-0">
                <span className="min-w-0 grow truncate text-body text-text">{l.title || "Untitled"}</span>
                <span className="shrink-0 text-meta text-muted">{leftoverWhen(l)}</span>
              </li>
            ))}
          </ul>
        ) : null}
      </div>
      <div className="flex items-center justify-end gap-2 border-t border-line bg-panel-footer px-[18px] py-3">
        <Button variant="ghost" onClick={onClose}>
          {found?.length && !error ? "Cancel" : "Close"}
        </Button>
        {found?.length && !error ? (
          <Button variant="danger" disabled={busy} onClick={() => void remove()}>
            {`Remove ${events(found.length)}`}
          </Button>
        ) : null}
      </div>
    </Dialog>
  );
}

// --- The calendar lease (3.5d) ---

/** Why the account row reads as it does when your devices share the calendar. */
export function leaseHint(s: GcalStatus): string | undefined {
  if (s.otherAccount) return "Sign in with your synced Google account to write to it from here";
  if (s.syncedBy) return "One device writes to Google at a time. This one shows your calendars.";
  if (s.focusOff) return "Only this device’s tasks reach Google while Focus and planning doesn’t sync";
  return undefined;
}

/** Why Clean up can't run here, if it can't. */
export function cleanUpWaits(s: GcalStatus): string | null {
  if (s.otherAccount) return "Runs on a device with your synced Google account.";
  if (s.syncedBy) return `Runs on ${s.syncedBy}, which syncs your calendar.`;
  if (s.focusOff) return "Waits while Focus and planning doesn’t sync.";
  return null;
}

/** Why Remove can't run here: it deletes the calendar your other devices share (review F4). */
export function removeWaits(s: GcalStatus): string | null {
  if (s.otherAccount) return "Runs on a device with your synced Google account.";
  if (s.syncedBy) return `Runs on ${s.syncedBy}, which syncs your calendar.`;
  return null;
}

function cleanUpHint(s: GcalStatus): string {
  return cleanUpWaits(s) ?? "Events Sanctum made that nothing in Sanctum uses anymore.";
}

export function ConnectionsSection() {
  const status = useCalendar((s) => s.status);
  const { disconnect } = useCalendar();
  const now = useNow();
  const [removing, setRemoving] = useState(false);
  const [cleaning, setCleaning] = useState(false);
  const connected = !!status?.connected;
  const rows = useCascade<HTMLDivElement>(connected);
  return (
    <Section title="Google Calendar">
      {status ? <CalendarStatus status={status} /> : null}
      {status && !status.configured ? (
        <Row label="Add a Google OAuth client" hint="src-tauri/.env, see docs/self-hosting.md">
          <span />
        </Row>
      ) : null}
      {connected ? (
        <div ref={rows}>
          <Row label={status!.email ?? "Google account"} hint={leaseHint(status!)}>
            <span data-testid="calendar-synced" className="shrink-0 text-body text-text-2">
              {status!.syncedBy ? `Synced by ${status!.syncedBy}` : status!.syncing ? "Syncing" : syncedAgo(status!.lastSyncAt, now)}
            </span>
          </Row>
          <CalendarList />
          <Row label="Leftover events" hint={cleanUpHint(status!)}>
            <Button variant="ghost" size="sm" disabled={status!.syncing || !!cleanUpWaits(status!)} onClick={() => setCleaning(true)}>
              Clean up
            </Button>
          </Row>
          <div className="flex items-center gap-2 px-[14px] py-[10px]">
            <Button variant="ghost" size="sm" onClick={() => void disconnect()}>
              Disconnect
            </Button>
            <Button
              variant="danger-plain"
              size="sm"
              className="ml-auto"
              disabled={!!removeWaits(status!)}
              title={removeWaits(status!) ?? undefined}
              onClick={() => setRemoving(true)}
            >
              Remove Sanctum calendar
            </Button>
          </div>
        </div>
      ) : null}
      {removing ? <RemoveDialog onClose={() => setRemoving(false)} /> : null}
      {cleaning ? <CleanupDialog onClose={() => setCleaning(false)} /> : null}
    </Section>
  );
}
