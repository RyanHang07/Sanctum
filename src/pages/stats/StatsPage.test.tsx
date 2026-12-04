import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { StatsPage } from "./StatsPage";
import { useStore } from "../../state/store";
import { mockControls, resetMockBackend } from "../../lib/mockBackend";
import { native } from "../../lib/native";
import { addDays, todayKey, weekStart } from "../../lib/planner";

const initial = useStore.getState();

beforeEach(() => {
  resetMockBackend();
  useStore.setState(initial, true);
});

/** Kept, kept, missed, broken, then kept, relative to today. */
function seed() {
  const t = todayKey();
  mockControls.statsDays(
    {
      [addDays(t, -5)]: { focusMin: 130, attempts: 2, productiveMin: 150, distractingMin: 20 },
      [addDays(t, -4)]: { focusMin: 125 },
      [addDays(t, -3)]: { focusMin: 40 },
      [addDays(t, -2)]: { focusMin: 150, brokenAt: Date.now() - 2 * 86_400_000, attempts: 3 },
      [addDays(t, -1)]: { focusMin: 180, attempts: 1 },
    },
    [
      { what: "discord.exe", kind: "app", count: 4 },
      { what: "youtube.com", kind: "site", count: 2 },
    ],
  );
}

/** A summary tile's value, as screen readers hear it (the odometer's plain text). */
const tile = (summary: HTMLElement, label: string) => summary.querySelector(`[data-stat="${label}"] .sr-only`)?.textContent;

describe("Stats", () => {
  it("shows the streak, the week against the goal, and what tempted you", async () => {
    seed();
    render(<StatsPage />);
    const summary = await screen.findByTestId("stats-summary");
    // Broken two days ago; yesterday kept. Today is in progress.
    expect(tile(summary, "Current streak")).toBe("1");
    expect(tile(summary, "Longest streak")).toBe("2");
    expect(within(summary).getByText(/^Seals? broken$/)).toBeInTheDocument();
    expect(within(summary).getByRole("img", { name: /focused.*, on a \d+ hour scale$/ })).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Stats");
    expect(screen.getByRole("button", { name: "Next week" })).toBeDisabled();

    const tempted = within(screen.getByRole("region", { name: "What tempted you" }));
    expect(tempted.getByText("Discord")).toBeInTheDocument();
    expect(tempted.getByText("Site")).toBeInTheDocument();
  });

  it("keeps each figure inside its tile, however wide (2026-11-24: '5 of 30' ran into the next tile)", async () => {
    seed();
    mockControls.pauseLog(Array.from({ length: 30 }, (_, i) => ({ what: "discord.exe", kind: "app" as const, outcome: i < 5 ? ("turned_back" as const) : ("went_on" as const), ts: Date.now() - i * 3_600_000 })));
    render(<StatsPage />);
    const summary = await screen.findByTestId("stats-summary");
    expect(tile(summary, "Pauses turned back")).toBe("5 of 30");
    // Tiles size to at least their content, and a figure never wraps.
    expect(summary.style.gridTemplateColumns).toMatch(/^repeat\(5, minmax\(min-content, 1fr\)\) minmax\(min-content, 2fr\)$/);
    const values = summary.querySelectorAll('[data-testid="stat-value"]');
    expect(values).toHaveLength(5);
    for (const v of values) expect(v).toHaveClass("whitespace-nowrap");
    for (const c of summary.querySelectorAll("[data-stat]:not([data-stat=Focused])")) expect(c).toHaveClass("min-w-[96px]");
  });

  it("hangs every figure from the tile's top edge, so a wrapped label never shifts it (2026-12-01)", async () => {
    seed();
    mockControls.pauseLog([{ what: "discord.exe", kind: "app" as const, outcome: "turned_back" as const, ts: Date.now() }]);
    render(<StatsPage />);
    const summary = await screen.findByTestId("stats-summary");
    const tiles = summary.querySelectorAll("[data-stat]:not([data-stat=Focused])");
    expect(tiles).toHaveLength(5);
    for (const c of tiles) {
      expect(c).toHaveClass("justify-start");
      expect(c).not.toHaveClass("justify-center");
      // The figure comes first, so the label wraps below it.
      expect(c.firstElementChild).toHaveAttribute("data-testid", "stat-value");
    }
    // The note beside the focused figure sits on its baseline, lifted by the Odometer's clipped
    // digit boxes (4px), at every width (2026-12-03).
    expect(screen.getByTestId("focus-head")).toHaveClass("items-baseline");
    expect(screen.getByTestId("focus-head")).not.toHaveClass("items-center", "items-start");
    expect(screen.getByTestId("focus-note-box")).not.toHaveClass("-top-1");
    // The figure keeps the same box as the other tiles', so the row's figures still line up.
    expect(screen.getByTestId("focus-value")).toHaveClass("flex", "h-6", "items-center", "leading-none");
  });

  it("keeps only what's left of the target on a narrow focused tile, and the whole note for screen readers (2026-12-01)", async () => {
    seed();
    render(<StatsPage />);
    const summary = await screen.findByTestId("stats-summary");
    const focused = summary.querySelector('[data-stat="Focused"]')!;
    const full = within(focused as HTMLElement).getByTestId("focus-note");
    const short = within(focused as HTMLElement).getByTestId("focus-note-short");
    // The whole note shows once the note has room; below that it's read, not shown.
    expect(full).toHaveClass("sr-only", "@[160px]/note:not-sr-only");
    expect(short).toHaveClass("@[160px]/note:hidden");
    expect(short).toHaveAttribute("aria-hidden");
    expect(full.textContent).toMatch(/^focused/);
    expect(full.textContent!.endsWith(short.textContent!)).toBe(true);
  });

  it("keeps the focused figure and what's left on one line, the ruler on its own below (2026-12-03)", async () => {
    seed();
    render(<StatsPage />);
    const summary = await screen.findByTestId("stats-summary");
    const focused = summary.querySelector('[data-stat="Focused"]') as HTMLElement;
    // The tile isn't a container itself, so its figure sets how narrow it gets and the summary never clips it.
    expect(focused).not.toHaveClass("@container");
    expect(focused).toHaveClass("flex-col");
    const head = within(focused).getByTestId("focus-head");
    expect(head).toHaveClass("flex");
    expect(head).not.toHaveClass("flex-col", "flex-wrap");
    expect(head.firstElementChild).toHaveAttribute("data-testid", "focus-value");
    expect(within(focused).getByTestId("focus-value")).toHaveClass("shrink-0", "whitespace-nowrap");
    // The note sits beside the figure in a size-contained box and truncates, its whole text on hover.
    const box = within(focused).getByTestId("focus-note-box");
    expect(box).toHaveClass("@container/note", "min-w-0", "grow");
    const short = within(focused).getByTestId("focus-note-short");
    expect(short).toHaveClass("truncate");
    expect(short.title).toMatch(/ focused of .+ to go\.$|Target met\.$/);
    // The ruler is the tile's next row, spanning it, and labels only its ends when narrow.
    const rulerBox = within(focused).getByTestId("focus-ruler-box");
    expect(rulerBox.parentElement).toBe(focused);
    expect(head.nextElementSibling).toBe(rulerBox);
    expect(rulerBox).toHaveClass("@container/ruler");
    const labels = [...rulerBox.querySelectorAll("[data-label]")];
    expect(labels.length).toBeGreaterThan(2);
    expect(labels[0]).toHaveAttribute("data-label", "end");
    expect(labels.at(-1)).toHaveAttribute("data-label", "end");
    for (const l of labels.slice(1, -1)) expect(l).toHaveClass("@max-[160px]/ruler:hidden");
    for (const l of [labels[0]!, labels.at(-1)!]) expect(l).not.toHaveClass("@max-[160px]/ruler:hidden");
  });

  it("stacks the chart over the panels on a narrow page, side by side on a wide one (2026-12-01)", async () => {
    seed();
    render(<StatsPage />);
    await screen.findByTestId("stats-summary");
    const body = screen.getByTestId("stats-body");
    expect(body.closest(".\\@container")).not.toBeNull();
    expect(body).toHaveClass("flex-col", "overflow-y-auto", "@[720px]:grid", "@[720px]:grid-cols-[minmax(0,1fr)_280px]");
    // Stacked, the chart keeps a height of its own and the panels pair up when there's room.
    expect(screen.getByRole("region", { name: "Focus by day" })).toHaveClass("h-[420px]", "shrink-0", "@[720px]:h-auto");
    expect(screen.getByTestId("stats-side")).toHaveClass("@[520px]:grid-cols-2", "@[720px]:grid-cols-1");
  });

  it("draws the week as Focused bars on a ruler, with kept marks and the dashed target", async () => {
    seed();
    render(<StatsPage />);
    await screen.findByTestId("stats-summary");
    const region = screen.getByRole("region", { name: "Focus by day" });
    const chart = within(region);
    const days = region.querySelectorAll("[data-day]");
    expect(days).toHaveLength(7);
    // Kept days are solid accent bars, with no cap over them (2026-11-17).
    const kept = region.querySelectorAll('[data-bar][data-status="kept"]');
    expect(region.querySelectorAll("[data-kept-mark]")).toHaveLength(0);
    for (const b of kept) expect(b).toHaveClass("bg-sealed");
    // The target: a dashed second-color line named for the daily goal.
    expect(chart.getByTestId("stats-target")).toHaveClass("border-dashed", "border-second");
    expect(chart.getByText("2h a day")).toHaveClass("text-second-text");
    // The axis: hour ticks in the second color, quarter hours in the line color.
    const axis = chart.getByTestId("stats-axis");
    for (const t of axis.querySelectorAll('[data-tick="major"]')) expect(t).toHaveClass("bg-second");
    for (const t of axis.querySelectorAll('[data-tick="minor"]')) expect(t).toHaveClass("bg-line");
    // The legend says "Focused" and "Missed", never "Goal missed", and there is no best-day mark.
    expect(chart.getByText("Focused")).toBeInTheDocument();
    expect(chart.getByText("Missed", { selector: "span.flex" })).toBeInTheDocument();
    expect(chart.queryByText(/goal missed|best/i)).toBeNull();
  });

  it("shows a day's details in one fixed spot on hover and on keyboard focus", async () => {
    seed();
    render(<StatsPage />);
    await screen.findByTestId("stats-summary");
    const chart = within(screen.getByRole("region", { name: "Focus by day" }));
    const hover = screen.getByTestId("stats-hover");
    expect(hover).toHaveAttribute("aria-live", "polite");
    expect(hover).toHaveTextContent("Hover or focus a day for details");

    const todayBar = chart.getByRole("button", { name: /^Today:/ });
    fireEvent.focus(todayBar);
    expect(hover).toHaveTextContent(/^Today: .* so far$/);
    fireEvent.blur(todayBar);
    expect(hover).toHaveTextContent("Hover or focus a day for details");

    const today = todayKey();
    if (weekStart(today) <= addDays(today, -1)) {
      const yesterday = chart.getByRole("button", { name: /kept, 3h focused/ });
      fireEvent.mouseEnter(yesterday);
      expect(hover).toHaveTextContent("kept, 3h focused");
      // The bar under the pointer is outlined.
      expect(yesterday.querySelector("[data-bar]")).toHaveClass("outline-muted");
      fireEvent.mouseLeave(yesterday);
      expect(hover).toHaveTextContent("Hover or focus a day for details");
    }
  });

  it("opens a day in the Day tab", async () => {
    seed();
    render(<StatsPage />);
    await screen.findByTestId("stats-summary");
    await act(async () => fireEvent.click(screen.getByRole("button", { name: /^Today:/ })));
    expect(screen.getByRole("tab", { name: "Day" })).toHaveAttribute("aria-selected", "true");
  });

  it("switches tabs as a tablist with a panel, and the range as a pressed-button group", async () => {
    seed();
    render(<StatsPage />);
    await screen.findByTestId("stats-summary");
    const overview = screen.getByRole("tab", { name: "Overview" });
    expect(overview).toHaveAttribute("aria-selected", "true");
    const panel = screen.getByRole("tabpanel");
    expect(panel).toHaveAttribute("id", overview.getAttribute("aria-controls"));
    expect(panel).toHaveAccessibleName("Overview");
    expect(panel.className).not.toMatch(/page-in/);
    // Arrow keys move between tabs.
    await act(async () => fireEvent.keyDown(overview, { key: "ArrowRight" }));
    expect(screen.getByRole("tab", { name: "Sessions" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tabpanel")).toHaveAccessibleName("Sessions");
    // The Sessions range filter is a pressed-button group, not tabs.
    expect(screen.getByRole("group", { name: "Range" })).toBeInTheDocument();
    await act(async () => fireEvent.keyDown(screen.getByRole("tab", { name: "Sessions" }), { key: "Home" }));
    await screen.findByTestId("stats-summary");
    const range = within(screen.getByRole("group", { name: "Range" }));
    expect(range.getByRole("button", { name: "Week" })).toHaveAttribute("aria-pressed", "true");
  });

  it("switches to the month heatmap and back through the months", async () => {
    seed();
    render(<StatsPage />);
    await screen.findByTestId("stats-summary");
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Month" })));
    const region = await screen.findByRole("region", { name: "Focus heatmap" });
    const heat = within(region);
    expect(region.querySelectorAll("[data-day]").length % 7).toBe(0);
    // Early in a month, the broken day is in the previous one.
    if (addDays(todayKey(), -2).slice(0, 7) === todayKey().slice(0, 7)) expect(heat.getByLabelText(/seal broken/)).toBeInTheDocument();
    // Kept days get the second-color dot; the target line is the week's alone.
    for (const d of region.querySelectorAll('[data-testid="day-dot"]')) expect(d).toHaveAttribute("data-status", "kept");
    // The lightest heat level reads on the panel by its own fill (heat-1 is 2:1 in every theme), no edge.
    for (const c of region.querySelectorAll(".bg-heat-1")) expect(c).not.toHaveClass("border-line-input");
    // A kept day's number and time take their step's own text color (2026-11-24).
    const checkFilled = (r: HTMLElement) => {
      const filled = [1, 2, 3].flatMap((n) => [...r.querySelectorAll(`[data-day].bg-heat-${n}`)].map((c) => [n, c] as const));
      expect(filled.length).toBeGreaterThan(0);
      for (const [n, c] of filled) {
        expect(c.querySelector('[data-testid="day-number"]')).toHaveClass(`text-heat-on-${n}`);
        const time = c.querySelector('[data-testid="day-time"]');
        if (time) expect(time).toHaveClass(`text-heat-on-${n}`);
      }
    };
    // On the 1st, every seeded day is in last month (2026-12-01), so that check waits for it.
    const seededThisMonth = addDays(todayKey(), -1).slice(0, 7) === todayKey().slice(0, 7);
    if (seededThisMonth) checkFilled(region);
    expect(heat.queryByTestId("stats-target")).toBeNull();
    // Days in the month are buttons with their details, on focus as on hover.
    const todayCell = heat.getByRole("button", { name: /^Today:/ });
    fireEvent.focus(todayCell);
    expect(screen.getByTestId("stats-hover")).toHaveTextContent(/^Today:/);
    expect(screen.getByRole("button", { name: "Next month" })).toBeDisabled();
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Previous month" })));
    expect(screen.getByRole("button", { name: "Next month" })).toBeEnabled();
    if (!seededThisMonth) checkFilled(await screen.findByRole("region", { name: "Focus heatmap" }));
  });

  it("counts a running session toward today", async () => {
    await native.createProfile({ name: "Deep Work" });
    const p = (await native.listProfiles())[0]!;
    await native.startSession(p.id, 60);
    const o = await native.statsOverview(todayKey(), todayKey());
    expect(o.days[0]!.status).toBe("today");
    expect(o.days[0]!.sessions).toBe(1);
  });
});

describe("Stats paging (M3)", () => {
  it("shows the latest range when an older read lands after it", async () => {
    seed();
    const real = native.statsOverview;
    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    const spy = vi.spyOn(native, "statsOverview").mockImplementationOnce(async (from, to) => {
      await held;
      return real(from, to);
    });
    render(<StatsPage />);
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Previous week" })));
    await screen.findByTestId("stats-summary");
    await act(async () => release());
    const start = weekStart(todayKey());
    const days = [...screen.getByRole("region", { name: "Focus by day" }).querySelectorAll<HTMLElement>("[data-day]")].map((d) => d.dataset.day!);
    expect(days.length).toBe(7);
    for (const d of days) expect(d < start).toBe(true);
    spy.mockRestore();
  });
});
