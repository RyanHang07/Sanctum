import { useState } from "react";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/controls";
import { errorText, native } from "../../lib/native";
import type { SyncDevice } from "../../lib/types";
import { useSingleFlight } from "../../lib/useSingleFlight";
import { useStore } from "../../state/store";
import { DEVICES } from "../headlines";
import { Body, Footer } from "./dialogParts";

// --- Remove a device (decided 2026-12-02) ---

/** "Laptop", "Laptop and Tablet", "Laptop, Tablet and Desk". */
export function namesLine(names: string[]): string {
  if (names.length <= 1) return names[0] ?? "";
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

export function RemoveDialog({
  device,
  others,
  onClose,
  onRemoved,
}: {
  device: SyncDevice;
  others: SyncDevice[];
  onClose: () => void;
  onRemoved: (recoveryKey: string | null) => void;
}) {
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Cut off: devices that haven't published a key yet get no new key and join again with a code.
  const cutOff = others.filter((o) => o.id !== device.id && o.needsCode).map((o) => o.name);
  const remove = useSingleFlight(async () => {
    setBusy(true);
    setError(null);
    try {
      const r = await native.devicesRemove(device.id);
      const rest = r.cutOff.length ? `${namesLine(r.cutOff)} will need to join again with a code.` : "Your other devices moved to a new sync key.";
      useStore.getState().showNotice({ lead: `${device.name} was removed.`, rest });
      onRemoved(r.recoveryKey);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  });
  return (
    <Dialog label={`Remove ${device.name}`} onClose={onClose} width={440}>
      <Body title={DEVICES.remove}>
        <p className="m-0 text-body leading-normal text-text-2">
          {device.name} stops syncing and is signed out of your account. Its data stays on it. Your other devices move to a new sync key that {device.name} can't open.
        </p>
        {cutOff.length ? (
          <p data-testid="cut-off" className="m-0 text-body leading-normal text-text-2">
            {namesLine(cutOff)} {cutOff.length === 1 ? "hasn't" : "haven't"} synced since this version, so {cutOff.length === 1 ? "it" : "they"} will need to join again
            with a code.
          </p>
        ) : null}
      </Body>
      <Footer error={error}>
        <Button variant="ghost" className="ml-auto" onClick={onClose}>
          Cancel
        </Button>
        {/* A long device name truncates, with the whole name on hover, instead of running past the footer. */}
        <Button variant="danger" className="min-w-0 max-w-[280px]" title={`Remove ${device.name}`} disabled={busy} onClick={() => void remove()}>
          <span className="truncate">Remove {device.name}</span>
        </Button>
      </Footer>
    </Dialog>
  );
}
