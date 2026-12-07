import { useState } from "react";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/controls";
import { DownloadIcon } from "../../components/icons";
import { errorText, native } from "../../lib/native";
import { DEVICES } from "../headlines";
import { Body, Footer } from "./dialogParts";

// --- Turn on sync: the recovery key, shown once ---

const HIDDEN_KEY = "*".repeat(16);

export function RecoveryKeyDialog({ recoveryKey, onDone, renewed = false }: { recoveryKey: string; onDone: () => void; renewed?: boolean }) {
  const [saved, setSaved] = useState<string | null>(null);
  const [revealed, setRevealed] = useState(false);
  const [copied, setCopied] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const save = async () => {
    try {
      setSaved(await native.devicesSaveRecoveryKey(recoveryKey));
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
  };
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(recoveryKey);
      setCopied(true);
    } catch {
      setError("Couldn't copy. Download it instead.");
    }
  };
  // Escape and the scrim don't close it: the key is never shown again.
  return (
    <Dialog label="Recovery key" onClose={() => undefined} width={480} top={110}>
      <Body title={renewed ? DEVICES.newRecoveryKey : DEVICES.recoveryKey}>
        {renewed ? (
          <p className="m-0 text-body leading-normal text-text-2">Removing a device changed your sync key, and your old recovery key no longer opens it.</p>
        ) : null}
        <p className="m-0 text-body leading-normal text-text-2">
          Download it now. Sanctum can't show it again, and nobody can recover it for you. With it and your account, a new device gets your synced data back when no other device is
          left. Without it, losing every device loses the data.
        </p>
        {/* Hidden until asked for, so it isn't on screen for anyone passing by. */}
        {/* One line. Hidden, it's a fixed row of stars that says nothing about the key's length or shape. */}
        <div className="flex items-center gap-2 rounded-control border border-line-input bg-raised px-3 py-2">
          <code
            data-testid="recovery-key"
            aria-label={revealed ? "Recovery key" : "Recovery key, hidden"}
            className={`min-w-0 grow overflow-x-auto whitespace-nowrap font-mono text-body leading-relaxed tracking-[0.04em] [scrollbar-width:none] [&::-webkit-scrollbar]:hidden ${revealed ? "select-all text-text" : "select-none text-muted"}`}
          >
            {revealed ? recoveryKey : HIDDEN_KEY}
          </code>
          <Button variant="raised" size="sm" onClick={() => setRevealed(!revealed)}>
            {revealed ? "Hide" : "Reveal"}
          </Button>
        </div>
        <div className="flex items-center gap-2">
          <Button variant="raised" size="sm" className="gap-[6px]" onClick={() => void save()}>
            <DownloadIcon />
            Download as JSON
          </Button>
          <Button variant="raised" size="sm" onClick={() => void copy()}>
            {copied ? "Copied" : "Copy"}
          </Button>
        </div>
        {saved ? <p className="m-0 break-all text-meta text-muted">Saved to {saved}</p> : null}
        <label className="flex items-center gap-2 text-body">
          <input type="checkbox" checked={confirmed} onChange={(e) => setConfirmed(e.target.checked)} />I saved my recovery key
        </label>
      </Body>
      <Footer error={error}>
        <Button variant="primary" className="ml-auto" disabled={!confirmed} onClick={onDone}>
          Continue
        </Button>
      </Footer>
    </Dialog>
  );
}
