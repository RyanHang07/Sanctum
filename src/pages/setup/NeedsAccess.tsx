import { Button } from "../../components/Button";
import { needsAccess, useAccess, useAccessibility } from "../../state/accessibility";
import { StatusDot } from "./status";

// "Needs Accessibility" (Mac support, Slice 3): on a Mac without the permission, beside the
// settings that read window titles (title keywords, private titles). Nothing on Windows or once
// it's on; the status is re-read while it shows, so it goes as soon as the switch is turned on.

/** The one button that asks macOS to list Sanctum and opens its Accessibility pane. */
export function OpenAccessButton({ variant = "ghost", size = "sm", className }: { variant?: "primary" | "ghost"; size?: "sm" | "md"; className?: string }) {
  const opening = useAccess((s) => s.opening);
  return (
    <Button variant={variant} size={size} className={className} disabled={opening} onClick={() => void useAccess.getState().open()}>
      Open Accessibility
    </Button>
  );
}

/** A compact line in a Setup section: what needs it, and the button. `top` rules it off from what's above (a section's field) instead of below (rows). */
export function NeedsAccess({ hint, top = false }: { hint: string; top?: boolean }) {
  const status = useAccessibility();
  if (!needsAccess(status)) return null;
  return (
    <div data-testid="needs-access" className={`flex min-h-12 items-center gap-[10px] px-[14px] py-[6px] ${top ? "border-t border-line" : "border-b border-line-soft last:border-b-0"}`}>
      <StatusDot tone="attention" />
      <span className="flex min-w-0 grow flex-col gap-[2px]">
        <span className="text-body">Needs Accessibility</span>
        <span className="text-meta text-muted">{hint}</span>
      </span>
      <OpenAccessButton />
    </div>
  );
}
