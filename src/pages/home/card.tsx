/** Home's shared card pieces: the state card's top slot, its boxes, labeled fields and progress track, and the one time format Today writes. */
import { type ReactNode } from "react";
import { shortTime } from "../../lib/planner";

/** A moment as the Today list writes its times: "2:30p" (one format across Today). */
export function at(t: number | Date): string {
  const d = new Date(t);
  return shortTime(`${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`);
}

/** The card's top slot (2026-11-17): one 44px strip in every state, so the row below never moves
 *  as the card changes state. Open shows what's next, Sealed and In event what the cells don't. */
export const SLOT = "flex h-11 shrink-0 items-center gap-3 rounded-control border pl-3 pr-1";
export const CHIP = "shrink-0 rounded-[4px] px-[6px] py-[2px] text-micro font-medium";

// --- The state card: Open, Sealed, and In event share one shape (ProtoToday) ---
// Labeled 52px boxes in a row: Open has the Profile and Length pickers and Enter focus; Sealed
// fills the same slots with the profile, the time left and End early, so entering crossfades in place.

const BOX = "flex h-cta items-center justify-center rounded-control border border-line-input bg-raised px-3";
export const ROW = "grid grid-cols-[repeat(auto-fit,minmax(180px,1fr))] items-end gap-[14px]";

/** A labeled box the size of a picker, holding a value instead. */
export function Field({ label, children, className = "", cell }: { label: ReactNode; children: ReactNode; className?: string; cell?: "sealed" | "open" }) {
  return (
    <div data-sealed-cell={cell === "sealed" || undefined} className={`flex min-w-0 flex-col gap-[7px] ${className}`}>
      <span className="label truncate">{label}</span>
      <div className={BOX}>{children}</div>
    </div>
  );
}

/** A thin track along a card's bottom edge, filled to `progress` (a transform, never a width). */
export function Track({ progress, tone }: { progress: number; tone: "sealed" | "event" | "open" }) {
  const bar = tone === "sealed" ? "bg-sealed" : tone === "event" ? "bg-event" : "bg-open";
  return (
    <span aria-hidden="true" className="absolute inset-x-0 bottom-0 h-[2px] bg-line">
      <span
        data-track
        className={`absolute inset-0 origin-left transition-transform duration-glide ease-glide ${bar}`}
        style={{ transform: `scaleX(${Math.min(1, Math.max(0, progress))})` }}
      />
    </span>
  );
}
