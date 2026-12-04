import { useState } from "react";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/controls";
import { errorText, native } from "../../lib/native";
import { useSingleFlight } from "../../lib/useSingleFlight";
import { DEVICES } from "../headlines";
import { Body, Footer } from "./dialogParts";

// --- Catch up after a long time away (decided 2026-12-02) ---

export function CatchUpDialog({ onClose, reload = () => window.location.reload() }: { onClose: () => void; reload?: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const go = useSingleFlight(async () => {
    setBusy(true);
    setError(null);
    try {
      await native.syncCatchUp();
      reload();
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  });
  return (
    <Dialog label="Catch up" onClose={onClose} width={460}>
      <Body title={DEVICES.catchUp}>
        <p className="m-0 text-body leading-normal text-text-2">
          This device was away long enough that some changes from your other devices are no longer on the server. It takes your synced data from them instead, the way
          joining does.
        </p>
        <p className="m-0 text-body leading-normal text-text-2">This device is backed up first. What changed here while it was away stays in that backup and doesn't sync.</p>
      </Body>
      <Footer error={error}>
        <Button variant="ghost" className="ml-auto" onClick={onClose}>
          Not now
        </Button>
        <Button variant="primary" disabled={busy} onClick={() => void go()}>
          Back up and catch up
        </Button>
      </Footer>
    </Dialog>
  );
}
