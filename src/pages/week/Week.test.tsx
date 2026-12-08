import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { vi } from "vitest";
import { WeekPage } from "./WeekPage";
import { ProfileField } from "./fields";
import { Home } from "../Home";
import { BlockPrompt } from "../../components/BlockPrompt";
import { Toast } from "../../components/Toast";
import { useStore } from "../../state/store";
import { usePlanner } from "../../state/planner";
import { connectNativeEvents } from "../../state/events";
import { saveEverything } from "../../state/quit";
import { checkSchedule, resetPrompted } from "../../state/schedule";
import { mockControls, resetMockBackend } from "../../lib/mockBackend";
import { native } from "../../lib/native";
import { sampleProfiles } from "../../lib/catalog";
import { WEEKDAYS_MASK } from "../../lib/planner";
import { PlusIcon } from "../../components/icons";
import { SEGMENT_TEXT, SEGMENTED_HEIGHT } from "../../components/controls";

const initialStore = useStore.getState();
const initialPlanner = usePlanner.getState();
let disconnect = () => {};

// Tuesday, Sep 29 2026, 9:30 AM.
const TUESDAY = new Date(2026, 8, 29, 9, 30);

async function setup() {
  for (const d of sampleProfiles()) await native.createProfile(d);
  await act(() => useStore.getState().loadProfiles());
  await act(() => usePlanner.getState().ensure("2026-09-28", "2026-10-04"));
}
/** One of the four views, from the View switch. */
const view = (name: string) => within(screen.getByRole("group", { name: "View" })).getByRole("button", { name });
const profileId = (name: string) => useStore.getState().profiles.find((p) => p.name === name)!.id;

/** Types into the open quick-add popover and presses Enter. */
async function quickAdd(text: string) {
  const input = within(screen.getByRole("dialog", { name: "Quick add" })).getByLabelText("Quick add");
  fireEvent.change(input, { target: { value: text } });
  await act(async () => fireEvent.keyDown(input, { key: "Enter" }));
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(TUESDAY);
  resetMockBackend();
  resetPrompted();
  useStore.setState(initialStore, true);
  usePlanner.setState(initialPlanner, true);
  disconnect = connectNativeEvents();
});
afterEach(() => {
  disconnect();
  vi.useRealTimers();
});

describe("Week: one-time items", () => {
  it("adds a one-time item inline on a day and checks it off", async () => {
    await setup();
    await act(async () => void render(<WeekPage />));
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Sep 28 – Oct 4");
    const thursday = screen.getByRole("region", { name: "Thursday, October 1" });
    fireEvent.click(within(thursday).getByRole("button", { name: "Add to Thursday" }));
    await quickAdd("Mock interview");
    const box = within(thursday).getByRole("checkbox", { name: "Mock interview" });
    expect(box.closest("[data-kind]")).toHaveAttribute("data-kind", "todo");
    await act(async () => fireEvent.click(box));
    expect(box).toHaveAttribute("aria-checked", "true");
  });

  it("edits and deletes a one-time item from its dialog", async () => {
    await setup();
    await act(async () => void (await usePlanner.getState().saveTodo({ title: "Pay rent", dueDate: "2026-09-30", dueTime: null, durationMin: null, profileId: null })));
    await act(async () => void render(<WeekPage />));
    fireEvent.click(screen.getByRole("button", { name: /Pay rent/ }));
    const dialog = screen.getByRole("dialog", { name: "Edit item" });
    fireEvent.change(within(dialog).getByLabelText("Time"), { target: { value: "13:00" } });
    await act(async () => fireEvent.click(within(dialog).getByRole("button", { name: /Save/ })));
    expect(usePlanner.getState().todos[0]!.dueTime).toBe("13:00");
    fireEvent.click(screen.getByRole("button", { name: /Pay rent/ }));
    await act(async () => fireEvent.click(within(screen.getByRole("dialog", { name: "Edit item" })).getByRole("button", { name: "Delete" })));
    expect(usePlanner.getState().todos).toHaveLength(0);
  });

  it("undoes a delete for 5 seconds, then deletes for real", async () => {
    await setup();
    vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
    vi.setSystemTime(TUESDAY);
    const save = (title: string) => usePlanner.getState().saveTodo({ title, dueDate: "2026-09-30", dueTime: null, durationMin: null, profileId: null });
    await act(async () => {
      await save("Pay rent");
      await save("Call mom");
    });
    render(
      <>
        <WeekPage />
        <Toast />
      </>,
    );
    const remove = async (title: string) => {
      fireEvent.click(screen.getByRole("button", { name: new RegExp(title) }));
      await act(async () => fireEvent.click(within(screen.getByRole("dialog", { name: "Edit item" })).getByRole("button", { name: "Delete" })));
    };
    await remove("Pay rent");
    expect(screen.getByRole("status")).toHaveTextContent("Deleted “Pay rent”.");
    fireEvent.click(within(screen.getByRole("status")).getByRole("button", { name: "Undo" }));
    expect(usePlanner.getState().todos.map((t) => t.title)).toContain("Pay rent");
    await act(async () => void vi.advanceTimersByTime(6000));
    expect((await native.listTodos("2026-09-30", "2026-09-30")).map((t) => t.title)).toContain("Pay rent");

    await remove("Call mom");
    expect((await native.listTodos("2026-09-30", "2026-09-30")).map((t) => t.title)).toContain("Call mom"); // not yet
    await act(async () => void vi.advanceTimersByTime(5000));
    expect((await native.listTodos("2026-09-30", "2026-09-30")).map((t) => t.title)).not.toContain("Call mom");

    // Quitting inside the undo window deletes for real.
    await remove("Pay rent");
    await act(() => saveEverything());
    expect((await native.listTodos("2026-09-30", "2026-09-30")).map((t) => t.title)).not.toContain("Pay rent");
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(TUESDAY);
  });

  it("steps between weeks", async () => {
    await setup();
    await act(async () => void render(<WeekPage />));
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Next week" })));
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Oct 5 – 11");
    expect(screen.getByText("Upcoming")).toBeInTheDocument();
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "This week" })));
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Sep 28 – Oct 4");
  });
});

describe("Week: routines are separate", () => {
  it("creates a routine with weekday chips in the Routines view and shows it on its days", async () => {
    await setup();
    await act(async () => void render(<WeekPage />));
    fireEvent.click(view("Routines"));
    expect(screen.getByText("No routines yet. Add the things you do every day or every week.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /New routine/ }));
    const dialog = screen.getByRole("dialog", { name: "New routine" });
    fireEvent.change(within(dialog).getByLabelText("Title"), { target: { value: "Gym" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Weekdays" }));
    // Weekdays preset, then drop Tuesday and Thursday.
    fireEvent.click(within(dialog).getByRole("button", { name: "Tue" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "Thu" }));
    fireEvent.change(within(dialog).getByLabelText("Time"), { target: { value: "07:00" } });
    await act(async () => fireEvent.click(within(dialog).getByRole("button", { name: /Add routine/ })));
    const row = screen.getByTestId("routine-row");
    expect(row).toHaveTextContent("Gym");
    expect(row).toHaveTextContent("Mon, Wed, Fri");
    expect(row).toHaveTextContent("7:00a");
    // The days column truncates on narrow layouts and keeps the full names in a tooltip.
    const days = within(row).getByTestId("routine-days");
    expect(days).toHaveClass("truncate", "w-[120px]");
    expect(days).toHaveAttribute("title", "Monday, Wednesday, Friday");

    fireEvent.click(view("Week"));
    // Folded to start: a count on the days it runs, and none of the routines themselves.
    expect(screen.queryByRole("checkbox", { name: "Gym" })).toBeNull();
    const fold = within(screen.getByRole("region", { name: "Monday, September 28" })).getByRole("button", { name: "Routines, 0 of 1 done" });
    expect(fold).toHaveAttribute("aria-expanded", "false");
    expect(within(screen.getByRole("region", { name: "Tuesday, September 29" })).queryByRole("button", { name: /^Routines/ })).toBeNull();
    // Each day opens on its own, and stays open across other tabs.
    fireEvent.click(fold);
    expect(within(screen.getByRole("region", { name: "Wednesday, September 30" })).queryByRole("checkbox", { name: "Gym" })).toBeNull();
    fireEvent.click(within(screen.getByRole("region", { name: "Wednesday, September 30" })).getByRole("button", { name: /^Routines/ }));
    fireEvent.click(view("List"));
    fireEvent.click(view("Week"));
    const onDays = ["Monday, September 28", "Tuesday, September 29", "Wednesday, September 30"].map(
      (d) => within(screen.getByRole("region", { name: d })).queryByRole("checkbox", { name: "Gym" }) !== null,
    );
    expect(onDays).toEqual([true, false, true]);
    // Checking a routine off only marks that day.
    const monday = within(screen.getByRole("region", { name: "Monday, September 28" })).getByRole("checkbox", { name: "Gym" });
    await act(async () => fireEvent.click(monday));
    expect(monday).toHaveAttribute("aria-checked", "true");
    expect(monday).toHaveClass("before:w-[max(100%,24px)]");
    expect(within(screen.getByRole("region", { name: "Wednesday, September 30" })).getByRole("checkbox", { name: "Gym" })).toHaveAttribute("aria-checked", "false");
    expect(monday.closest("[data-kind]")).toHaveAttribute("data-kind", "routine");
    // A different week starts folded, and coming back does too.
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Next week" })));
    expect(screen.queryByRole("checkbox", { name: "Gym" })).toBeNull();
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Previous week" })));
    expect(screen.queryByRole("checkbox", { name: "Gym" })).toBeNull();
  });

  it("pauses a routine from its row", async () => {
    await setup();
    await act(async () => void (await usePlanner.getState().saveRoutine({ title: "Weigh-in", daysMask: 127, time: "08:00", durationMin: null, profileId: null, active: true })));
    await act(async () => void render(<WeekPage />));
    fireEvent.click(view("Routines"));
    await act(async () => fireEvent.click(screen.getByRole("switch", { name: "Weigh-in active" })));
    expect(usePlanner.getState().routines[0]!.active).toBe(false);
  });

  it("drags routines into a new order and saves it", async () => {
    await setup();
    await act(async () => {
      for (const title of ["Run", "Read", "Stretch"]) await usePlanner.getState().saveRoutine({ title, daysMask: 127, time: null, durationMin: null, profileId: null, active: true });
    });
    await act(async () => void render(<WeekPage />));
    fireEvent.click(view("Routines"));
    const rows = () => screen.getAllByTestId("routine-row");
    const dataTransfer = { setData: () => undefined, effectAllowed: "", dropEffect: "" };
    await act(async () => {
      fireEvent.dragStart(rows()[2]!, { dataTransfer });
      fireEvent.dragOver(rows()[0]!, { dataTransfer, clientY: 0 });
      fireEvent.drop(rows()[0]!, { dataTransfer, clientY: 0 });
    });
    expect(rows().map((r) => r.textContent?.split("Every day")[0])).toEqual(["Stretch", "Run", "Read"]);
    expect((await native.listRoutines()).map((r) => r.title)).toEqual(["Stretch", "Run", "Read"]);
    await act(async () => fireEvent.keyDown(rows()[0]!.querySelector("button")!, { key: "ArrowDown", altKey: true }));
    expect(rows().map((r) => r.textContent?.split("Every day")[0])).toEqual(["Run", "Stretch", "Read"]);
  });
});

describe("Week: list view and header", () => {
  it("reads day by day, with one-time items first and repeats grouped under them", async () => {
    await setup();
    await act(async () => {
      await usePlanner.getState().saveRoutine({ title: "Weigh", daysMask: 0b0010010, time: "08:00", durationMin: null, profileId: null, active: true });
      await usePlanner.getState().saveTodo({ title: "Reply to emails", dueDate: "2026-10-01", dueTime: null, durationMin: null, profileId: null });
    });
    await act(async () => void render(<WeekPage />));
    fireEvent.click(view("List"));
    const thursday = screen.getByRole("region", { name: "Thursday list" });
    // Routines fold under one row with how many are done that day; it opens on a click.
    const fold = within(thursday).getByRole("button", { name: "Routines, 0 of 1 done" });
    expect(fold).toHaveAttribute("aria-expanded", "false");
    expect(fold).toHaveTextContent("0/1");
    fireEvent.click(fold);
    expect(fold).toHaveAttribute("aria-expanded", "true");
    const rows = within(thursday).getAllByRole("checkbox").map((c) => [c.getAttribute("aria-label"), c.closest("[data-kind]")!.getAttribute("data-kind")]);
    expect(rows).toEqual([
      ["Reply to emails", "todo"],
      ["Weigh", "routine"],
    ]);
    // Section headers at 13px, like Today and Stats; long titles keep their full text in a tooltip.
    expect(within(thursday).getByRole("heading", { level: 2 })).toHaveClass("text-body");
    expect(within(thursday).getByRole("button", { name: "Reply to emails" })).toHaveAttribute("title", "Reply to emails");
    expect(within(screen.getByRole("region", { name: "Tuesday list" })).getByText("Today")).toBeInTheDocument();
    // Quick add on a day, like the To-do row in the reference page.
    fireEvent.focus(within(screen.getByRole("region", { name: "Saturday list" })).getByLabelText("Add a to-do on Saturday"));
    await quickAdd("Sheets laundry");
    expect(within(screen.getByRole("region", { name: "Saturday list" })).getByRole("checkbox", { name: "Sheets laundry" })).toBeInTheDocument();
  });

  it("drags a one-time item to another day in the list; routines stay put", async () => {
    await setup();
    await act(async () => {
      await usePlanner.getState().saveRoutine({ title: "Weigh", daysMask: 0b0010010, time: "08:00", durationMin: null, profileId: null, active: true });
      await usePlanner.getState().saveTodo({ title: "Reply to emails", dueDate: "2026-10-01", dueTime: null, durationMin: null, profileId: null });
    });
    await act(async () => void render(<WeekPage />));
    fireEvent.click(view("List"));
    const thursday = screen.getByRole("region", { name: "Thursday list" });
    const friday = screen.getByRole("region", { name: "Friday list" });
    fireEvent.click(within(thursday).getByRole("button", { name: /^Routines/ }));
    expect(within(thursday).getByRole("checkbox", { name: "Weigh" }).closest("[data-kind]")).not.toHaveAttribute("draggable");
    const row = within(thursday).getByRole("checkbox", { name: "Reply to emails" }).closest("[data-kind]")!;
    expect(row).toHaveAttribute("draggable", "true");
    const dataTransfer = { setData: () => undefined, effectAllowed: "", dropEffect: "" };
    await act(async () => {
      fireEvent.dragStart(row, { dataTransfer });
      fireEvent.dragOver(friday, { dataTransfer });
    });
    expect(friday).toHaveAttribute("data-drop", "true");
    await act(async () => void fireEvent.drop(friday, { dataTransfer }));
    expect(within(screen.getByRole("region", { name: "Friday list" })).getByRole("checkbox", { name: "Reply to emails" })).toBeInTheDocument();
    expect(within(screen.getByRole("region", { name: "Thursday list" })).queryByRole("checkbox", { name: "Reply to emails" })).toBeNull();
  });

  it("collects unfinished one-time items from past days under Pending", async () => {
    await setup();
    await act(async () => {
      await native.saveTodo({ title: "Old errand", dueDate: "2026-09-20", dueTime: null, durationMin: null, profileId: null });
      const done = await native.saveTodo({ title: "Finished", dueDate: "2026-09-21", dueTime: null, durationMin: null, profileId: null });
      await native.setTodoDone(done.id, true);
    });
    await act(async () => void render(<WeekPage />));
    fireEvent.click(view("List"));
    const pending = await screen.findByRole("region", { name: "Pending" });
    expect(within(pending).getByRole("checkbox", { name: "Old errand" })).toBeInTheDocument();
    // A 14px box with a 24px hit area.
    expect(within(pending).getByRole("checkbox", { name: "Old errand" })).toHaveClass("h-4", "before:h-[max(100%,24px)]");
    expect(within(pending).queryByRole("checkbox", { name: "Finished" })).toBeNull();
    expect(pending).toHaveTextContent("Sep 20");
    await act(async () => fireEvent.click(within(pending).getByRole("checkbox", { name: "Old errand" })));
    expect(within(pending).queryByRole("checkbox", { name: "Old errand" })).toBeNull();
  });

  it("parks items on a week with no day, and drags them onto a day", async () => {
    await setup();
    await act(async () => {
      await native.saveTodo({ title: "Book flights", dueDate: "2026-09-28", dueTime: null, durationMin: null, profileId: null, undated: true });
      await native.saveTodo({ title: "Next week thing", dueDate: "2026-10-05", dueTime: null, durationMin: null, profileId: null, undated: true });
      await native.saveTodo({ title: "Groceries", dueDate: "2026-09-30", dueTime: null, durationMin: null, profileId: null });
      await usePlanner.getState().reload();
    });
    await act(async () => void render(<WeekPage />));
    const strip = await screen.findByRole("region", { name: "Pending" });
    // Light and folded until opened; shows this week's count.
    expect(within(strip).getByRole("button", { name: "Show pending" })).toHaveTextContent("1");
    fireEvent.click(within(strip).getByRole("button", { name: "Show pending" }));
    expect(within(strip).getByRole("checkbox", { name: "Book flights" })).toBeInTheDocument();
    expect(within(strip).queryByRole("checkbox", { name: "Next week thing" })).toBeNull();
    // Parked items aren't on their week's Monday.
    expect(within(screen.getByRole("region", { name: "Monday, September 28" })).queryByText("Book flights")).toBeNull();

    // Add one straight to Pending.
    const add = within(strip).getByRole("textbox", { name: "Add to pending" });
    fireEvent.change(add, { target: { value: "Call the bank" } });
    await act(async () => fireEvent.keyDown(add, { key: "Enter" }));
    expect(within(strip).getByRole("checkbox", { name: "Call the bank" })).toBeInTheDocument();

    const dataTransfer = { setData: () => undefined, effectAllowed: "", dropEffect: "" };
    // Pending -> a day: it gets that day.
    const wed = screen.getByRole("region", { name: "Wednesday, September 30" });
    await act(async () => {
      fireEvent.dragStart(within(strip).getByRole("checkbox", { name: "Book flights" }).closest("[data-testid=pending-row]")!, { dataTransfer });
      fireEvent.dragOver(wed, { dataTransfer });
      fireEvent.drop(wed, { dataTransfer });
    });
    expect(within(wed).getByText("Book flights")).toBeInTheDocument();
    expect(within(strip).queryByRole("checkbox", { name: "Book flights" })).toBeNull();
    // A day -> Pending: parked, no day.
    await act(async () => {
      fireEvent.dragStart(within(wed).getByText("Groceries").closest("[draggable]")!, { dataTransfer });
      fireEvent.dragOver(strip, { dataTransfer });
      fireEvent.drop(strip, { dataTransfer });
    });
    expect(within(strip).getByRole("checkbox", { name: "Groceries" })).toBeInTheDocument();
    expect(within(wed).queryByText("Groceries")).toBeNull();
    expect((await native.listTodos("2026-09-28", "2026-09-28")).find((t) => t.title === "Groceries")?.undated).toBe(true);
  });

  it("parks a new item with No day yet, and gives a pending one its day", async () => {
    await setup();
    await act(async () => void render(<WeekPage />));
    fireEvent.click(screen.getByRole("button", { name: "New item" }));
    let dialog = screen.getByRole("dialog", { name: "New item" });
    fireEvent.change(within(dialog).getByLabelText("Title"), { target: { value: "Renew passport" } });
    fireEvent.click(within(dialog).getByRole("checkbox", { name: "No day yet" }));
    expect(within(dialog).queryByLabelText("Time")).toBeNull();
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Week" }), { target: { value: "2026-10-05" } });
    await act(async () => fireEvent.click(within(dialog).getByRole("button", { name: /Add/ })));
    let saved = (await native.listTodos("2026-10-05", "2026-10-05")).find((t) => t.title === "Renew passport")!;
    expect([saved.undated, saved.dueDate]).toEqual([true, "2026-10-05"]);

    // Next week's Pending has it; open it there and give it a day.
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Next week" })));
    const strip = screen.getByRole("region", { name: "Pending" });
    fireEvent.click(within(strip).getByRole("button", { name: "Show pending" }));
    fireEvent.click(within(strip).getByRole("button", { name: "Renew passport" }));
    dialog = screen.getByRole("dialog", { name: "Edit item" });
    expect(within(dialog).getByRole("checkbox", { name: "No day yet" })).toBeChecked();
    fireEvent.click(within(dialog).getByRole("checkbox", { name: "No day yet" }));
    fireEvent.change(within(dialog).getByLabelText("Date"), { target: { value: "2026-10-07" } });
    await act(async () => fireEvent.click(within(dialog).getByRole("button", { name: /Save/ })));
    saved = (await native.listTodos("2026-10-07", "2026-10-07")).find((t) => t.title === "Renew passport")!;
    expect(saved.undated).toBe(false);
  });

  it("understands quick add words in Add to pending", async () => {
    await setup();
    await act(async () => void render(<WeekPage />));
    const strip = screen.getByRole("region", { name: "Pending" });
    fireEvent.click(within(strip).getByRole("button", { name: "Show pending" }));
    const add = within(strip).getByRole("textbox", { name: "Add to pending" });
    const type = async (text: string) => {
      fireEvent.change(add, { target: { value: text } });
      await act(async () => fireEvent.keyDown(add, { key: "Enter" }));
    };
    await type("System design reading @deep 90m");
    await type("Plan the trip next week");
    await type("Call the bank thu");
    const all = await native.listTodos("2026-09-28", "2026-10-11");
    const by = (t: string) => all.find((x) => x.title === t)!;
    expect(by("System design reading")).toMatchObject({ undated: true, dueDate: "2026-09-28", durationMin: 90, profileId: profileId("Deep Work") });
    expect(by("Plan the trip")).toMatchObject({ undated: true, dueDate: "2026-10-05" });
    expect(by("Call the bank")).toMatchObject({ undated: false, dueDate: "2026-10-01" });
  });

  it("goes to two rows with Pending as the eighth box when the window is narrow", async () => {
    await setup();
    const real = window.matchMedia;
    window.matchMedia = ((q: string) => ({ matches: q.includes("max-width"), media: q, addEventListener: () => undefined, removeEventListener: () => undefined })) as unknown as typeof window.matchMedia;
    try {
      render(<WeekPage />);
      const box = screen.getByRole("region", { name: "Pending" });
      expect(box.parentElement).toHaveClass("grid-cols-4", "grid-rows-2");
      expect(box.parentElement!.children).toHaveLength(8);
      expect(within(box).getByRole("textbox", { name: "Add to pending" })).toBeInTheDocument();
    } finally {
      window.matchMedia = real;
    }
  });

  it("keeps New and the view tabs in the same place across views", async () => {
    await setup();
    await act(async () => void render(<WeekPage />));
    const tabsBefore = screen.getByRole("group", { name: "View" });
    expect(screen.getByRole("button", { name: "New item" })).toBeInTheDocument();
    fireEvent.click(view("Routines"));
    expect(screen.getByRole("group", { name: "View" })).toBe(tabsBefore);
    expect(screen.getByRole("button", { name: "New routine" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "This week" })).toBeNull();
    // The Week tab reopens on the last view used.
    expect(await native.getSetting("week_view")).toBe("routines");
    expect(useStore.getState().settings.weekView).toBe("routines");
  });

  it("shows New with the plus in every view, sized like the view tabs beside it", async () => {
    await setup();
    await act(async () => void render(<WeekPage />));
    const plus = render(<PlusIcon size={11} />).container.innerHTML;
    const tab = view("Week");
    const box = screen.getByRole("group", { name: "View" });
    for (const name of ["Week", "List", "Month", "Routines"]) {
      fireEvent.click(view(name));
      const btn = document.querySelector<HTMLElement>("[data-new-button]")!;
      expect(btn).toHaveAccessibleName(name === "Routines" ? "New routine" : "New item");
      expect(btn.querySelector("svg")!.outerHTML).toBe(plus);
      // The tabs' box height, an option's padding and text; the fill keeps it primary.
      expect(btn).toHaveClass(SEGMENTED_HEIGHT, ...SEGMENT_TEXT.split(" "), "bg-sealed");
      expect(tab).toHaveClass(...SEGMENT_TEXT.split(" "));
      expect(btn).not.toHaveClass("h-control", "px-3", "text-body");
    }
    expect(box).toHaveClass("border", "p-[2px]"); // 24px options + 2px padding + 1px border = 30px
  });
});

describe("Home follows the schedule", () => {
  async function withBlock() {
    await setup();
    await act(
      async () =>
        void (await usePlanner
          .getState()
          .saveRoutine({ title: "Work session: SQL + DSA", daysMask: WEEKDAYS_MASK, time: "10:00", durationMin: 60, profileId: profileId("Deep Work"), active: true })),
    );
  }

  it("shows the next block before it starts", async () => {
    await withBlock();
    render(<Home />);
    act(() => void checkSchedule());
    const card = screen.getByTestId("suggestion");
    expect(card).toHaveTextContent("Next");
    expect(card).toHaveTextContent("Work session: SQL + DSA");
    // The list's time format, in the slot too.
    expect(card).toHaveTextContent("at 10:00a");
    expect(card).toHaveTextContent("Deep Work · 60 min");
    // Nothing is pre-filled yet; Use applies it.
    expect(useStore.getState().selectedProfileId).toBe(profileId("Interview Prep"));
    // A short word, a full name.
    const use = within(card).getByRole("button", { name: "Use Deep Work, 60 min" });
    expect(use).toHaveTextContent(/^Use$/);
    fireEvent.click(use);
    expect(useStore.getState().selectedProfileId).toBe(profileId("Deep Work"));
  });

  it("during a block, pre-fills the profile and time left, and offers to start", async () => {
    await withBlock();
    vi.setSystemTime(new Date(2026, 8, 29, 10, 1));
    render(
      <>
        <Home />
        <BlockPrompt />
      </>,
    );
    act(() => void checkSchedule());
    const s = useStore.getState();
    expect([s.selectedProfileId, s.durationMin]).toEqual([profileId("Deep Work"), 60]);
    expect(screen.getByTestId("suggestion")).toHaveTextContent("Now");
    // The current block's slot has a full cobalt edge, not the faint line.
    expect(screen.getByTestId("suggestion")).toHaveClass("border-sealed");
    expect(screen.getByTestId("suggestion")).not.toHaveClass("border-sealed-line");
    const prompt = screen.getByRole("alertdialog", { name: "Deep Work starts now" });
    // The same surface as the other notices.
    expect(prompt).toHaveClass("bg-toast", "shadow-toast");
    expect(prompt).toHaveTextContent("Work session: SQL + DSA · 60 min");
    await act(async () => fireEvent.click(within(prompt).getByRole("button", { name: /Enter focus/ })));
    expect(useStore.getState().session?.profileName).toBe("Deep Work");
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("keeps your manual pick for the rest of the block", async () => {
    await withBlock();
    vi.setSystemTime(new Date(2026, 8, 29, 10, 20));
    render(<Home />);
    act(() => void checkSchedule());
    expect(useStore.getState().durationMin).toBe(45); // 40 min left
    fireEvent.click(screen.getByRole("button", { name: /^Length / }));
    fireEvent.click(within(screen.getByRole("listbox", { name: "Length" })).getByRole("option", { name: "90 min" }));
    act(() => void checkSchedule());
    expect(useStore.getState().durationMin).toBe(90);
    // No second prompt for the same block.
    expect(useStore.getState().blockPrompt).toBeNull();
  });
});

describe("Home panels", () => {
  it("lists today's routines and items, and adds one-time items for today", async () => {
    await setup();
    await act(async () => void (await usePlanner.getState().saveRoutine({ title: "NeetCode daily", daysMask: 127, time: null, durationMin: null, profileId: profileId("Interview Prep"), active: true })));
    render(<Home />);
    const today = screen.getByRole("region", { name: "Today" });
    expect(within(today).getByText("NeetCode daily")).toBeInTheDocument();
    expect(within(today).getByText("Interview Prep")).toBeInTheDocument();
    fireEvent.focus(within(today).getByLabelText("Add a task for today"));
    await quickAdd("Call Mom");
    expect(within(today).getByText("Call Mom")).toBeInTheDocument();
    expect(usePlanner.getState().todos[0]!.dueDate).toBe("2026-09-29");
  });

  it("collapses panels and hides them via Customize, and remembers it", async () => {
    await setup();
    render(<Home />);
    // One list for the day: no separate Schedule panel.
    expect(screen.queryByRole("region", { name: "Schedule" })).toBeNull();
    expect(screen.getByTestId("next-strip")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Collapse Today" }));
    expect(screen.queryByLabelText("Add a task for today")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show Today" }));
    fireEvent.click(screen.getByRole("button", { name: "Customize" }));
    fireEvent.click(screen.getByRole("switch", { name: "Show Next up" }));
    expect(screen.queryByTestId("next-strip")).toBeNull();
    await waitFor(async () => expect(JSON.parse((await native.getSetting("home_layout"))!)).toEqual({ collapsed: [], hidden: ["progress"] }));
  });
});

describe("Quick add popover", () => {
  it("fills picks from what you type, lets a click override, and adds a timed focus item", async () => {
    await setup();
    await act(async () => void render(<WeekPage />));
    fireEvent.click(within(screen.getByRole("region", { name: "Wednesday, September 30" })).getByRole("button", { name: "Add to Wednesday" }));
    const panel = screen.getByRole("dialog", { name: "Quick add" });
    // The column's day is the default.
    expect(within(within(panel).getByRole("group", { name: "Day" })).getByRole("button", { name: "Tomorrow" })).toHaveAttribute("aria-pressed", "true");
    fireEvent.change(within(panel).getByLabelText("Quick add"), { target: { value: "Mock interview thu 3pm @interview" } });
    expect(within(within(panel).getByRole("group", { name: "Time" })).getByRole("button", { name: "3pm" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByTestId("quick-preview")).toHaveTextContent("Mock interview · Once · Thu, Oct 1 · 3:00 PM · Interview Prep");
    // Clicking a length chip adds to what was typed.
    fireEvent.click(within(within(panel).getByRole("group", { name: "Length" })).getByRole("button", { name: "1.5h" }));
    await act(async () => fireEvent.click(within(panel).getByRole("button", { name: /^Add/ })));
    expect(usePlanner.getState().todos.find((t) => t.title === "Mock interview")).toMatchObject({
      dueDate: "2026-10-01",
      dueTime: "15:00",
      durationMin: 90,
      profileId: profileId("Interview Prep"),
    });
    // Added: the panel closes, so the day shows the new item.
    expect(screen.queryByRole("dialog", { name: "Quick add" })).toBeNull();
    // Enter adds and closes too; Esc closes without adding.
    fireEvent.click(within(screen.getByRole("region", { name: "Wednesday, September 30" })).getByRole("button", { name: "Add to Wednesday" }));
    await quickAdd("Call the bank");
    expect(usePlanner.getState().todos.some((t) => t.title === "Call the bank")).toBe(true);
    expect(screen.queryByRole("dialog", { name: "Quick add" })).toBeNull();
    fireEvent.click(within(screen.getByRole("region", { name: "Wednesday, September 30" })).getByRole("button", { name: "Add to Wednesday" }));
    fireEvent.keyDown(within(screen.getByRole("dialog", { name: "Quick add" })).getByLabelText("Quick add"), { key: "Escape" });
    expect(screen.queryByRole("dialog", { name: "Quick add" })).toBeNull();
  });

  it("makes a routine when it repeats", async () => {
    await setup();
    await act(async () => void render(<WeekPage />));
    fireEvent.click(screen.getByRole("button", { name: "Add to Monday" }));
    const panel = screen.getByRole("dialog", { name: "Quick add" });
    fireEvent.change(within(panel).getByLabelText("Quick add"), { target: { value: "Gym 7am" } });
    fireEvent.click(within(within(panel).getByRole("group", { name: "Repeat" })).getByRole("button", { name: "Weekdays" }));
    // Weekday toggles replace the day picks; turning Friday off.
    fireEvent.click(within(within(panel).getByRole("group", { name: "On" })).getByRole("button", { name: "Fri" }));
    expect(screen.getByTestId("quick-preview")).toHaveTextContent("Gym · Routine · Mon–Thu · 7:00 AM");
    await act(async () => fireEvent.click(within(panel).getByRole("button", { name: /Add routine/ })));
    expect(usePlanner.getState().routines.find((r) => r.title === "Gym")).toMatchObject({ daysMask: 0b0011110, time: "07:00" });
  });

  it("offers one None, which is no profile, and reads @none the same way", async () => {
    await setup();
    await act(async () => void render(<WeekPage />));
    fireEvent.click(screen.getByRole("button", { name: "Add to Monday" }));
    const panel = screen.getByRole("dialog", { name: "Quick add" });
    const picks = within(within(panel).getByRole("group", { name: "Profile" }));
    expect(picks.getAllByRole("button", { name: "None" })).toHaveLength(1);
    expect(picks.getAllByRole("button").map((b) => b.textContent)).toEqual(["None", ...useStore.getState().profiles.filter((p) => !p.fixed).map((p) => p.name)]);
    await quickAdd("Read @none");
    expect(usePlanner.getState().todos.find((t) => t.title === "Read")).toMatchObject({ profileId: null });
  });
});

describe("Item profile field", () => {
  it("lists None once, as no profile", async () => {
    await setup();
    const none = useStore.getState().profiles.find((p) => p.fixed)!;
    const onChange = vi.fn();
    render(<ProfileField value={none.id} onChange={onChange} />);
    const field = screen.getByLabelText("Focus profile");
    expect(within(field).getAllByRole("option", { name: "None" })).toHaveLength(1);
    expect(within(field).queryByRole("option", { name: "None", selected: false })).toBeNull();
    // An item's profile is never the built-in None: it shows as no profile.
    expect(field).toHaveValue("");
    fireEvent.change(field, { target: { value: String(profileId("Deep Work")) } });
    expect(onChange).toHaveBeenCalledWith(profileId("Deep Work"));
  });
});

describe("Month view", () => {
  it("shows the month grid with routine progress and items, and opens a week from a day", async () => {
    await setup();
    await act(async () => void (await usePlanner.getState().saveRoutine({ title: "Stretch", daysMask: 127, time: null, durationMin: null, profileId: null, active: true })));
    await act(async () => void (await usePlanner.getState().saveTodo({ title: "Pay rent", dueDate: "2026-10-01", dueTime: null, durationMin: null, profileId: null })));
    await act(async () => void render(<WeekPage />));
    fireEvent.click(view("Month"));
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("September 2026");
    const today = screen.getByRole("button", { name: "Tuesday, September 29" });
    expect(within(today).getByTestId("month-routines")).toHaveTextContent("0/1");
    // Today has a full cobalt edge.
    expect(today).toHaveClass("border-sealed");
    // A day outside the month recedes by color, not opacity, and shows no counts.
    const outside = screen.getByRole("button", { name: "Thursday, October 1" });
    expect(outside).toHaveAttribute("data-outside");
    expect(outside).toHaveClass("border-line-soft");
    expect(outside.className).not.toMatch(/opacity-/);
    expect(within(outside).queryByTestId("month-routines")).toBeNull();
    expect(within(outside).getByText("Pay rent")).toHaveClass("text-muted");
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Next month" })));
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("October 2026");
    const oct1 = screen.getByRole("button", { name: "Thursday, October 1" });
    expect(oct1).toHaveTextContent("Pay rent");
    // Future days show how many routines, not progress.
    expect(within(oct1).getByTestId("month-routines")).toHaveTextContent(/^1$/);
    fireEvent.click(oct1);
    expect(view("Week")).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Sep 28 – Oct 4");
  });
});

describe("Streak marks", () => {
  it("marks each day in Week and dots each day in Month", async () => {
    await setup();
    mockControls.statsDays({
      "2026-09-26": { focusMin: 130 },
      "2026-09-27": { focusMin: 30 },
      "2026-09-28": { focusMin: 150, brokenAt: new Date(2026, 8, 28, 14, 14).getTime() },
    });
    await act(async () => render(<WeekPage />));
    const monday = screen.getByRole("region", { name: "Monday, September 28" });
    expect(await within(monday).findByTestId("day-mark")).toHaveTextContent("Broken 2:14p");
    const tuesday = screen.getByRole("region", { name: "Tuesday, September 29" });
    expect(within(tuesday).getByTestId("day-mark")).toHaveTextContent("In progress");
    expect(within(screen.getByRole("region", { name: "Wednesday, September 30" })).queryByTestId("day-mark")).toBeNull();

    await act(async () => fireEvent.click(view("Month")));
    const dots = await screen.findAllByTestId("day-dot");
    const status = (d: string) => dots.find((x) => x.closest("button")?.getAttribute("aria-label")?.includes(d))?.getAttribute("data-status");
    expect(status("September 26")).toBe("kept");
    expect(status("September 27")).toBe("missed");
  });
});
