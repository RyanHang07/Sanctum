import { hasDay, WEEKDAYS } from "../../lib/planner";

/** The rest-day picker, one toggle per weekday (Setup › Goals and onboarding). */
export function RestDays({ mask, onChange }: { mask: number; onChange: (mask: number) => void }) {
  return (
    <div role="group" aria-label="Rest days" className="flex shrink-0 gap-[3px]">
      {WEEKDAYS.map((d) => {
        const on = hasDay(mask, d.bit);
        return (
          <button
            key={d.name}
            type="button"
            aria-label={d.name}
            aria-pressed={on}
            onClick={() => onChange(mask ^ (1 << d.bit))}
            className={`h-control-sm w-control-sm rounded-control border text-meta transition-colors duration-ui ease-ui ${
              on ? "border-sealed bg-sealed-tint text-text" : "border-line-input text-muted hover:border-check-line hover:text-text-2"
            }`}
          >
            {d.short}
          </button>
        );
      })}
    </div>
  );
}
