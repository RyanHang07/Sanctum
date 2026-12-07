import { create } from "zustand";
import { useEffect } from "react";
import { native } from "../lib/native";
import { onMockReset } from "../lib/mockBackend";
import { ExitFade } from "../lib/exitFade";

// Running from Downloads (Mac support, Slice 7, 2026-12-07): macOS runs an app opened where it
// was downloaded from a temporary copy, so updates and the Login Item can't find it. Read once at
// launch (it can't change while Sanctum runs) and said bottom right beside the update notice.
// Windows always answers false. No dismiss: it goes once Sanctum is moved and opened again.

export const useTranslocated = create<{ on: boolean }>()(() => ({ on: false }));

let read = false;
/** Bumped on a mock reset, so an answer from before it can't land. */
let gen = 0;

/** Asks once per launch; later calls do nothing. */
export function readTranslocated(): void {
  if (read) return;
  read = true;
  const at = gen;
  native.appTranslocated().then(
    (on) => at === gen && useTranslocated.setState({ on: on === true }),
    () => undefined,
  );
}

onMockReset(() => {
  read = false;
  gen++;
  useTranslocated.setState({ on: false });
});

export function TranslocationNotice() {
  const on = useTranslocated((s) => s.on);
  useEffect(readTranslocated, []);
  if (!on) return null;
  return (
    <ExitFade>
      <div
        role="region"
        aria-label="Sanctum is running from Downloads"
        className="flex w-[300px] animate-rise-in flex-col gap-[2px] rounded-panel border border-line-input bg-toast p-[14px] shadow-toast"
      >
        <span className="text-body font-medium text-text">Sanctum is running from Downloads.</span>
        <span className="text-meta text-muted">Move it to Applications, then open it again.</span>
      </div>
    </ExitFade>
  );
}
