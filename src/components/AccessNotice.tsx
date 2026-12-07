import { Button } from "./Button";
import { useAccess, useAccessibility } from "../state/accessibility";
import { ExitFade } from "../lib/exitFade";

// The lost-permission notice (Mac support, Slice 3): an unsigned update gets a new identity, so
// macOS forgets the Accessibility switch. Said once, bottom right beside the update notice, with
// the button to turn it on again. Turning it back on or dismissing hides it; a later loss shows it
// again. While it shows, the status is re-read so it goes once the switch is on.

export function AccessNotice() {
  const lost = useAccess((s) => !!s.status?.lost);
  useAccessibility(lost);
  const opening = useAccess((s) => s.opening);
  const { open, dismissLost } = useAccess.getState();
  if (!lost) return null;
  return (
    <ExitFade>
      <div
        role="region"
        aria-label="Window titles are off"
        className="flex w-[300px] animate-rise-in flex-col gap-3 rounded-panel border border-line-input bg-toast p-[14px] shadow-toast"
      >
        <div className="flex flex-col gap-[2px]">
          <span className="text-body font-medium text-text">Window titles are off.</span>
          <span className="text-meta text-muted">Turn Sanctum on again in Accessibility.</span>
        </div>
        <div className="flex items-center justify-end gap-2">
          <Button variant="ghost" size="sm" onClick={() => void dismissLost()}>
            Dismiss
          </Button>
          <Button variant="primary" size="sm" disabled={opening} onClick={() => void open()}>
            Open Accessibility
          </Button>
        </div>
      </div>
    </ExitFade>
  );
}
