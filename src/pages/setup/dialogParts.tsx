import { useEffect, useRef } from "react";

// A dialog's headline body and its footer row, shared by the device dialogs and sign-in.

/** The headline (from headlines.ts) and what's under it. */
export function Body({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-col gap-3 px-[18px] pb-4 pt-[18px]">
      <h1 className="headline m-0 text-moment-dialog">{title}</h1>
      {children}
    </div>
  );
}

/** Buttons on the right; an error, if any, on the left. The error wraps to as many lines as it
 * needs (never an ellipsis); the buttons are shrink-0, so they keep their width. */
export function Footer({ error, children }: { error?: string | null; children: React.ReactNode }) {
  return (
    <div className="flex items-center gap-2 border-t border-line bg-panel-footer px-[18px] py-3">
      {error ? (
        <p role="alert" className="m-0 min-w-0 flex-1 break-words text-meta text-broken-text">
          {error}
        </p>
      ) : null}
      {children}
    </div>
  );
}

const POLL_MS = 1500;

/** Polls `tick` while mounted and `on`. */
export function usePoll(on: boolean, tick: () => Promise<void>) {
  const run = useRef(tick);
  run.current = tick;
  useEffect(() => {
    if (!on) return;
    const id = window.setInterval(() => void run.current(), POLL_MS);
    return () => window.clearInterval(id);
  }, [on]);
}
