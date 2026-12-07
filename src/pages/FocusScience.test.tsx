import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { Home } from "./Home";
import { HeldPage } from "./HeldPage";
import { brokeLine, planLine } from "./headlines";
import { InterceptWindow, ParkCard, PauseCard } from "../windows/Intercept";
import { bus } from "../lib/bus";
import { EVENTS } from "../lib/native";
import type { Intercept } from "../lib/types";
import { PauseModeSection } from "./setup/PauseMode";
import { ProfileDetail } from "./setup/ProfileDetail";
import { WeekTargetRow } from "./setup/WeekTarget";
import { DndQuietRow } from "./setup/Dnd";
import { Suggestions } from "./stats/Suggestions";
import { StatsPage } from "./stats/StatsPage";
import { RecapNotice } from "../components/RecapNotice";
import { useRecap } from "../state/recap";
import { useStore } from "../state/store";
import { usePlanner } from "../state/planner";
import { connectNativeEvents } from "../state/events";
import { mockControls, resetMockBackend } from "../lib/mockBackend";
import { native } from "../lib/native";
import { sampleProfiles } from "../lib/catalog";
import { addDays, todayKey } from "../lib/planner";

// The seal's science: a goal and an if-then plan at the start, thoughts parked during,
// and how it went (with where you left off) at the end.

const initial = { store: useStore.getState(), planner: usePlanner.getState() };
let disconnect = () => {};
beforeEach(async () => {
  resetMockBackend();
  useStore.setState(initial.store, true);
  usePlanner.setState(initial.planner, true);
  disconnect = connectNativeEvents();
  await native.createProfile(sampleProfiles()[0]!);
  await act(() => useStore.getState().loadProfiles());
});
afterEach(() => disconnect());

const todayItems = () => native.listTodos(addDays(todayKey(), -1), addDays(todayKey(), 1));

describe("the seal's intent", () => {
  it("takes its plan from the profile, set in Setup; Today has no fields for it", async () => {
    const [p] = await native.listProfiles();
    render(<ProfileDetail profile={p!} />);
    const field = await screen.findByLabelText("If I'm tempted, I'll");
    fireEvent.change(field, { target: { value: "  stand up and stretch  " } });
    await act(async () => fireEvent.blur(field));
    expect((await native.focusPrepare(p!.id, null)).plan).toBe("stand up and stretch");
    cleanup();
    render(<Home />);
    expect(screen.queryByLabelText("If I'm tempted, I'll")).toBeNull();
    expect(screen.queryByLabelText("Will be done")).toBeNull();
    useStore.setState({ selectedProfileId: p!.id });
    await act(() => useStore.getState().enterFocus());
    expect(useStore.getState().session!.plan).toBe("stand up and stretch");
  });

  it("phrases the plan the same way whether or not you typed \"I'll\"", () => {
    expect(planLine("stand up and stretch")).toBe("If you're tempted, you said you'd stand up and stretch.");
    expect(planLine("I'll drink some water.")).toBe("If you're tempted, you said you'd drink some water.");
  });
});

describe("routines on Google Calendar", () => {
  it("start off, and keep their choice when an edit leaves it out", async () => {
    const r = await native.saveRoutine({ title: "Gym", daysMask: 127, time: "07:00", durationMin: 60, profileId: null, active: true });
    expect(r.onCalendar).toBe(false);
    const on = await native.saveRoutine({ ...r, onCalendar: true });
    expect(on.onCalendar).toBe(true);
    const { onCalendar: _left, ...edit } = on;
    expect((await native.saveRoutine({ ...edit, title: "Gym at six" })).onCalendar).toBe(true);
  });
});

describe("parking a thought", () => {
  it("isn't a field on Today's sealed card: that's for notes after the seal (2026-11-17)", async () => {
    render(<Home />);
    await act(() => useStore.getState().enterFocus());
    expect(screen.queryByTestId("park")).toBeNull();
    expect(screen.queryByLabelText("Park a thought for later")).toBeNull();
  });

  it("parked while sealed: a task for today, then kept, moved, or dropped on the held page", async () => {
    await act(() => useStore.getState().enterFocus());
    for (const t of ["Email Alex", "Look up the lab hours"]) await act(async () => void (await native.focusPark(t)));
    const sessionId = useStore.getState().session!.id;
    const items = await todayItems();
    expect(items.filter((t) => t.parkedFrom === sessionId).map((t) => t.title)).toEqual(["Email Alex", "Look up the lab hours"]);

    await act(async () => mockControls.fastForward(60 * 60_000));
    await act(() => usePlanner.getState().reload());
    render(<HeldPage held={useStore.getState().held!} />);
    fireEvent.click(screen.getByRole("button", { name: "Add a note" }));
    const parked = within(screen.getByTestId("held-parked"));
    await act(async () => fireEvent.click(parked.getAllByRole("button", { name: "Tomorrow" })[0]!));
    await act(async () => fireEvent.click(parked.getByRole("button", { name: "Delete Look up the lab hours" })));
    const after = await todayItems();
    expect(after.find((t) => t.title === "Email Alex")?.dueDate).toBe(addDays(todayKey(), 1));
    expect(after.some((t) => t.title === "Look up the lab hours")).toBe(false);
  });

  it("from the Ctrl Alt P card", async () => {
    await act(() => useStore.getState().enterFocus());
    const done = vi.fn();
    render(<ParkCard onDone={done} />);
    fireEvent.change(screen.getByLabelText("The thought"), { target: { value: "Buy printer ink" } });
    await act(async () => fireEvent.submit(screen.getByRole("dialog", { name: "Park a thought" })));
    expect(screen.getByRole("status")).toHaveTextContent("Parked.");
    expect((await todayItems()).find((t) => t.title === "Buy printer ink")?.parkedFrom).toBe(useStore.getState().session!.id);
  });

  it("a new intercept isn't hidden by the last card's Parked beat (M13)", async () => {
    await act(() => useStore.getState().enterFocus());
    const hide = vi.spyOn(native, "interceptHide");
    render(<InterceptWindow />);
    const park = { kind: "park", label: "" } as unknown as Intercept;
    await act(async () => bus.emit(EVENTS.intercept, park));
    fireEvent.change(screen.getByLabelText("The thought"), { target: { value: "Buy printer ink" } });
    await act(async () => fireEvent.submit(screen.getByRole("dialog", { name: "Park a thought" })));
    expect(screen.getByRole("status")).toHaveTextContent("Parked.");
    // Another Ctrl Alt P before the beat ends: a fresh card, and it stays.
    await act(async () => bus.emit(EVENTS.intercept, park));
    expect(screen.getByLabelText("The thought")).toHaveValue("");
    await act(async () => void (await new Promise((r) => setTimeout(r, 1100))));
    expect(hide).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog", { name: "Park a thought" })).toBeInTheDocument();
    hide.mockRestore();
  });

  it("keeps a thought parked after the seal ends, as a plain task", async () => {
    const t = await native.focusPark("Later");
    expect(t.title).toBe("Later");
    expect(t.parkedFrom).toBeNull();
  });
});

describe("how it went", () => {
  it("saves Done / Partly / No, the rating, and where you left off, which the next seal shows", async () => {
    await act(() => useStore.getState().enterFocus());
    await act(async () => mockControls.fastForward(60 * 60_000));
    const held = useStore.getState().held!;
    render(<HeldPage held={held} />);
    fireEvent.click(screen.getByRole("button", { name: "Add a note" }));
    const wrap = within(screen.getByTestId("held-wrap"));
    fireEvent.click(wrap.getByRole("radio", { name: "Partly" }));
    fireEvent.click(wrap.getByRole("radio", { name: "4" }));
    fireEvent.change(wrap.getByLabelText("Where I left off"), { target: { value: "Halfway through question 3" } });
    expect(wrap.getByRole("radio", { name: "Partly" })).toBeChecked();
    // Leaving the page saves it.
    await act(async () => fireEvent.click(screen.getByRole("button", { name: /^Done/ })));
    render(<Home />);
    await act(() => useStore.getState().prepareFocus());
    expect(screen.getByTestId("left-off")).toHaveTextContent("Last time: Halfway through question 3");
  });

  it("asks about the goal by name", async () => {
    await act(() => useStore.getState().enterFocus());
    await act(async () => mockControls.fastForward(60 * 60_000));
    render(<HeldPage held={{ ...useStore.getState().held!, goal: "Chapter 7" }} />);
    fireEvent.click(screen.getByRole("button", { name: "Add a note" }));
    expect(screen.getByTestId("held-wrap")).toHaveTextContent("Did Chapter 7 get done?");
  });
});

describe("after a break", () => {
  it("says what broke it plainly, with the fix", () => {
    expect(brokeLine({ kind: "extension", afterMin: 34 })).toEqual({ line: "A browser ran without the extension 34 minutes in.", fix: { label: "Check the extension", tab: "browser" } });
    expect(brokeLine({ kind: "shutdown", afterMin: 1 }).line).toBe("This device went off 1 minute in. Restarts fit best between seals.");
    expect(brokeLine({ kind: "shutdown", afterMin: 0 }).line).toBe("This device went off in its first minute. Restarts fit best between seals.");
    expect(brokeLine({ kind: "clock", afterMin: 5 }).fix).toBeNull();
    render(<HeldPage held={{ sessionId: 9, profileId: 1, profileName: "Study", plannedMinutes: 60, focusMinutes: 30, attempts: 0, broken: true, broke: { kind: "killed", afterMin: 12 } }} />);
    expect(screen.getByTestId("held-page")).toHaveTextContent("Sanctum was closed 12 minutes in.");
    fireEvent.click(screen.getByRole("button", { name: "Turn on Protection" }));
    expect(useStore.getState().activeTab).toBe("setup");
  });
});

describe("pause mode", () => {
  it("is off until you pick a mode, and validates the hours", async () => {
    render(<PauseModeSection />);
    const toggle = await screen.findByRole("switch", { name: "Pause before opening" });
    expect(screen.getByTestId("pause-status")).toHaveTextContent("Off");
    await act(async () => fireEvent.click(toggle));
    expect(await native.pauseStatus()).toMatchObject({ config: { mode: "all" }, on: true });
    expect(screen.getByTestId("pause-status")).toHaveTextContent("Asking first right now");
    await act(async () => fireEvent.click(within(screen.getByRole("group", { name: "Pause mode" })).getByRole("button", { name: "These hours" })));
    expect(screen.getByTestId("pause-hours")).toBeInTheDocument();
    await act(async () => fireEvent.change(screen.getByRole("combobox", { name: "Until" }), { target: { value: "09:00" } }));
    expect(useStore.getState().notice?.lead).toBe("Pause hours need a start and an end that differ.");
  });

  it("the card waits five seconds before Go on works; Back to work is the default", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setInterval"] });
    const answer = vi.fn();
    render(<PauseCard p={{ kind: "pause", label: "Discord", attempts: 0, profileName: "", elapsedMs: 0, remainingMs: 5000, backTo: null, keyword: null, endsAt: Date.now() + 5000 }} onAnswer={answer} />);
    // A statement, never "Still want Discord?" (headlines.ts PAUSE).
    expect(screen.getByRole("alertdialog", { name: /Discord/ })).toHaveTextContent("Discord waits five seconds.Go on in 5s gives you 15 minutes.");
    expect(screen.getByRole("heading")).not.toHaveTextContent("?");
    expect(screen.getByRole("button", { name: "Go on" })).toBeDisabled();
    // The way out reads like the other cards' (2026-11-20).
    expect(screen.getByRole("button", { name: /Back to work/ })).toBeInTheDocument();
    fireEvent.keyDown(window, { key: "Enter" });
    expect(answer).toHaveBeenLastCalledWith(false);
    await act(async () => vi.advanceTimersByTime(5_500));
    expect(screen.getByRole("button", { name: "Go on" })).toBeEnabled();
    fireEvent.click(screen.getByRole("button", { name: "Go on" }));
    expect(answer).toHaveBeenLastCalledWith(true);
    vi.useRealTimers();
  });
});

describe("a break after a seal", () => {
  // The held page no longer offers a break (2026-11-16); one already running still shows.
  it("a running break shows on Home and offers the next block when it ends", async () => {
    await act(() => useStore.getState().enterFocus());
    const profileId = useStore.getState().session!.profileId;
    await act(async () => mockControls.fastForward(60 * 60_000));
    const held = useStore.getState().held!;
    act(() => useStore.getState().dismissHeld());
    await act(async () => useStore.getState().applyBreak(await native.breakStart(10, profileId, held.plannedMinutes)));
    render(<Home />);
    expect(screen.getByTestId("break-bar")).toHaveTextContent("Break");
    expect(screen.queryByTestId("focus-row")).toBeNull();
    // Seals don't start inside a break by accident: the break card replaces the focus row.
    await act(async () => mockControls.breakOver());
    expect(screen.queryByTestId("break-bar")).toBeNull();
    expect(useStore.getState().notice?.lead).toBe("Break's over.");
    await act(async () => useStore.getState().notice!.action!.run());
    expect(useStore.getState().session?.profileId).toBe(profileId);
    expect(useStore.getState().session?.plannedMinutes).toBe(held.plannedMinutes);
  });

  it("ends early for free", async () => {
    await act(async () => void (await native.breakStart(5, null, 60)));
    render(<Home />);
    await act(() => useStore.getState().loadBreak());
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "End break" })));
    expect(useStore.getState().brk).toBeNull();
    expect(screen.getByTestId("focus-row")).toBeInTheDocument();
  });
});

describe("the week, reviewed", () => {
  const recap = { week: "2026-10-19", focusMin: 680, previousFocusMin: 560, kept: 5, broken: 1, days: 6, bestDay: "2026-10-20", bestDayMin: 240, mostTempting: "discord.exe", sessions: 12 };

  it("the recap dialog keeps one thing to change, and leaves the target to Setup", async () => {
    useRecap.setState({ recap });
    render(<RecapNotice />);
    const dialog = within(screen.getByRole("dialog", { name: "Last week" }));
    expect(dialog.queryByLabelText(/target/i)).toBeNull();
    fireEvent.change(dialog.getByLabelText("One thing to change this week"), { target: { value: "Start before 9" } });
    await act(async () => fireEvent.click(dialog.getByRole("button", { name: "Save" })));
    expect(Object.values(mockControls.reviewState().saved)).toEqual([{ worked: null, change: "Start before 9" }]);
    expect(useStore.getState().notice?.rest).toBe("It's on today's journal page too.");
    expect(useRecap.getState().recap).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("Stats shows the week against its target, Home doesn't; Setup changes it or goes back to the average", async () => {
    render(<Home />);
    expect(screen.getByTestId("next-strip")).not.toHaveTextContent("week");
    render(<StatsPage />);
    expect(await within(await screen.findByTestId("stats-summary")).findByText(/^focused of 10h\. /)).toBeInTheDocument();
    render(<WeekTargetRow />);
    const input = await screen.findByLabelText("Week's focus target, in hours");
    fireEvent.change(input, { target: { value: "8" } });
    await act(async () => fireEvent.blur(input));
    expect((await native.reviewWeekTarget()).targetMin).toBe(480);
    await act(async () => fireEvent.click(await screen.findByRole("button", { name: "Use my average" })));
    expect((await native.reviewWeekTarget()).isDefault).toBe(true);
  });

  it("suggestions from your history do what they say", async () => {
    const [p] = await native.listProfiles();
    mockControls.suggestions([
      { kind: "length", line: "Your 45-minute seals finish 90% of the time; 90-minute ones 55%.", profileId: p!.id, minutes: 45 },
      { kind: "hours", line: "Your kept seals cluster 9 AM to 11 AM.", start: "09:00", end: "11:00", profileId: p!.id },
      { kind: "tempted", line: "Discord gets in most after 40 minutes.", what: "discord.exe", afterMin: 40 },
    ]);
    render(<Suggestions />);
    const card = within(await screen.findByRole("region", { name: "From your own history" }));
    await act(async () => fireEvent.click(card.getByRole("button", { name: "Use 45 min" })));
    expect((await native.listProfiles()).find((x) => x.id === p!.id)?.defaultMinutes).toBe(45);
    expect(useStore.getState().durationMin).toBe(45);
    await act(async () => fireEvent.click(card.getByRole("button", { name: "Add a focus block" })));
    expect((await native.listRoutines()).find((r) => r.title === "Focus block")).toMatchObject({ time: "09:00", durationMin: 120, profileId: p!.id });
    await act(async () => fireEvent.click(card.getByRole("button", { name: "Write an if-then" })));
    expect(useStore.getState().activeTab).toBe("setup");
  });

  it("Do not disturb can follow quiet hours too", async () => {
    render(<DndQuietRow />);
    const sw = await screen.findByRole("switch", { name: "Do not disturb in quiet hours" });
    expect(sw).not.toBeChecked();
    await act(async () => fireEvent.click(sw));
    expect((await native.dndStatus()).quiet).toBe(true);
  });
});
