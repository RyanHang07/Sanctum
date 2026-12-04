import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { vi } from "vitest";
import { WeekPage } from "./week/WeekPage";
import { Home } from "./Home";
import { homeLine } from "./headlines";
import { ConnectionsSection } from "./setup/Connections";
import { Toast } from "../components/Toast";
import { useStore } from "../state/store";
import { usePlanner } from "../state/planner";
import { useCalendar } from "../state/calendar";
import { connectNativeEvents } from "../state/events";
import { checkSchedule, resetPrompted } from "../state/schedule";
import { mockControls, resetMockBackend } from "../lib/mockBackend";
import { native } from "../lib/native";
import { sampleProfiles } from "../lib/catalog";
import type { CalEvent } from "../lib/types";

// Google Calendar in the UI (SPEC 4.3), against the mock backend's fake account.

const initialStore = useStore.getState();
const initialPlanner = usePlanner.getState();
const initialCalendar = useCalendar.getState();
let disconnect = () => {};

// Tuesday, Sep 29 2026, 9:40 AM: the mock's 9:30 standup is running.
const TUESDAY = new Date(2026, 8, 29, 9, 40);

async function setup({ connect = true } = {}) {
  for (const d of sampleProfiles()) await native.createProfile(d);
  await act(() => useStore.getState().loadProfiles());
  await act(() => usePlanner.getState().ensure("2026-09-28", "2026-10-04"));
  if (connect) await act(() => useCalendar.getState().connect().then(() => undefined));
  await act(() => useCalendar.getState().ensure("2026-09-28", "2026-10-04"));
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(TUESDAY);
  resetMockBackend();
  resetPrompted();
  useStore.setState(initialStore, true);
  usePlanner.setState(initialPlanner, true);
  useCalendar.setState(initialCalendar, true);
  disconnect = connectNativeEvents();
});
afterEach(() => {
  disconnect();
  vi.useRealTimers();
});

describe("Setup: Connections", () => {
  it("connects, picks calendars, and disconnects", async () => {
    await setup({ connect: false });
    render(<ConnectionsSection />);
    expect(await screen.findByTestId("calendar-status")).toHaveTextContent("Not connected to Google Calendar.");
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Connect" })));
    expect(await screen.findByText("Connected to Google Calendar.")).toBeInTheDocument();
    expect(screen.getByTestId("calendar-status")).toHaveAttribute("data-tone", "ok");
    expect(screen.getByText("you@example.com")).toBeInTheDocument();
    expect(screen.getByText("Synced just now")).toBeInTheDocument();

    // Main and Sanctum's calendar are shown by default; others are off.
    expect(screen.getByRole("switch", { name: "Show Personal" })).toHaveAttribute("aria-checked", "true");
    expect(screen.getByRole("switch", { name: "Show Sanctum" })).toHaveAttribute("aria-checked", "true");
    const team = screen.getByRole("switch", { name: "Show Team" });
    expect(team).toHaveAttribute("aria-checked", "false");
    await act(async () => fireEvent.click(team));
    expect(team).toHaveAttribute("aria-checked", "true");
    expect(useCalendar.getState().events.some((e) => e.title === "Sprint retro")).toBe(true);

    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Disconnect" })));
    expect(screen.getByRole("button", { name: "Connect" })).toBeEnabled();
    expect(screen.queryByRole("switch", { name: "Show Personal" })).toBeNull();
  });

  it("removes the Sanctum calendar only after confirming", async () => {
    await setup();
    render(
      <>
        <ConnectionsSection />
        <Toast />
      </>,
    );
    await act(async () => fireEvent.click(await screen.findByRole("button", { name: "Remove Sanctum calendar" })));
    const dialog = screen.getByRole("alertdialog", { name: "Remove the Sanctum calendar" });
    expect(within(dialog).getByRole("heading", { level: 1 })).toHaveTextContent("This removes the Sanctum calendar.");
    expect(dialog).toHaveTextContent("Your routines and items stay in Sanctum.");
    await act(async () => fireEvent.click(within(dialog).getByRole("button", { name: "Remove calendar" })));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(useCalendar.getState().status?.connected).toBe(false);
    expect(screen.getByText("Sanctum calendar removed.")).toBeInTheDocument();
  });

  describe("the calendar lease (3.5d)", () => {
    const clean = () => screen.getByRole("button", { name: "Clean up" });

    it("names the device that syncs the calendar and sends Clean up there", async () => {
      await setup();
      render(<ConnectionsSection />);
      await screen.findByRole("button", { name: "Clean up" });
      expect(clean()).toBeEnabled();
      expect(screen.getByText("Events Sanctum made that nothing in Sanctum uses anymore.")).toBeInTheDocument();

      act(() => mockControls.gcalLease({ syncedBy: "Desktop" }));
      expect(await screen.findByTestId("calendar-synced")).toHaveTextContent("Synced by Desktop");
      expect(screen.getByText("One device writes to Google at a time. This one shows your calendars.")).toBeInTheDocument();
      expect(screen.getByText("Runs on Desktop, which syncs your calendar.")).toBeInTheDocument();
      expect(clean()).toBeDisabled();
      // Removing it would delete the calendar every device shares (review F4).
      expect(screen.getByRole("button", { name: "Remove Sanctum calendar" })).toBeDisabled();
      expect(screen.getByTestId("calendar-status")).toHaveAttribute("data-tone", "ok");

      // The lease comes back here: Clean up runs again.
      act(() => mockControls.gcalLease({ syncedBy: null }));
      await waitFor(() => expect(clean()).toBeEnabled());
      expect(screen.getByTestId("calendar-synced")).toHaveTextContent("Synced just now");
    });

    it("flags a different Google account", async () => {
      await setup();
      render(<ConnectionsSection />);
      await screen.findByRole("button", { name: "Clean up" });
      act(() => mockControls.gcalLease({ otherAccount: true }));
      expect(await screen.findByText("Your other devices sync with a different Google account.")).toBeInTheDocument();
      expect(screen.getByTestId("calendar-status")).toHaveAttribute("data-tone", "attention");
      expect(screen.getByText("Sign in with your synced Google account to write to it from here")).toBeInTheDocument();
      expect(screen.getByText("Runs on a device with your synced Google account.")).toBeInTheDocument();
      expect(clean()).toBeDisabled();
    });

    it("says when it couldn't check which device writes to Google (F9)", async () => {
      await setup();
      render(<ConnectionsSection />);
      await screen.findByRole("button", { name: "Clean up" });
      act(() => mockControls.gcalLease({ unchecked: true }));
      expect(await screen.findByText("Connected. Can't check which device writes to Google, so this one only reads for now.")).toBeInTheDocument();
    });

    it("waits while Focus and planning doesn't sync", async () => {
      await setup();
      render(<ConnectionsSection />);
      await screen.findByRole("button", { name: "Clean up" });
      act(() => mockControls.gcalLease({ focusOff: true }));
      expect(await screen.findByText("Waits while Focus and planning doesn’t sync.")).toBeInTheDocument();
      expect(screen.getByText("Only this device’s tasks reach Google while Focus and planning doesn’t sync")).toBeInTheDocument();
      expect(clean()).toBeDisabled();
    });
  });

  describe("cleaning up leftover events (2026-11-30)", () => {
    const LEFTOVERS = [
      { id: "ev-meeting", title: "Morning meeting, 9am", date: "2026-11-24", time: null, repeats: false },
      { id: "ev-sql", title: "Work session: SQL + DSA", date: "2026-11-24", time: "10:00", repeats: true },
      { id: "ev-weigh", title: "Weigh-in", date: "2026-11-24", time: "11:15", repeats: false },
    ];
    const open = async () => {
      render(
        <>
          <ConnectionsSection />
          <Toast />
        </>,
      );
      await act(async () => fireEvent.click(await screen.findByRole("button", { name: "Clean up" })));
      return screen.getByRole("alertdialog", { name: "Clean up the Sanctum calendar" });
    };

    it("runs only by hand: nothing is read or removed until you ask", async () => {
      await setup();
      mockControls.gcalLeftovers(LEFTOVERS);
      const read = vi.spyOn(native, "gcalLeftovers");
      const remove = vi.spyOn(native, "gcalRemoveLeftovers");
      render(<ConnectionsSection />);
      await screen.findByRole("button", { name: "Clean up" });
      await act(async () => fireEvent.click(screen.getByRole("button", { name: "Sync now" })));
      expect(read).not.toHaveBeenCalled();
      expect(remove).not.toHaveBeenCalled();
      read.mockRestore();
      remove.mockRestore();
    });

    it("lists what it found and removes it only after confirming", async () => {
      await setup();
      mockControls.gcalLeftovers(LEFTOVERS);
      const dialog = await open();
      const list = await within(dialog).findByTestId("leftovers");
      expect(within(dialog).getByRole("heading", { level: 1 })).toHaveTextContent("3 events on the Sanctum calendar belong to nothing in Sanctum.");
      expect(dialog).toHaveTextContent("events you added yourself, stay.");
      const rows = within(list).getAllByRole("listitem");
      expect(rows.map((r) => r.textContent)).toEqual([
        "Morning meeting, 9amNov 24, 2026",
        "Work session: SQL + DSANov 24, 2026, 10:00a, repeats",
        "Weigh-inNov 24, 2026, 11:15a",
      ]);
      const remove = vi.spyOn(native, "gcalRemoveLeftovers");
      await act(async () => fireEvent.click(within(dialog).getByRole("button", { name: "Remove 3 events" })));
      expect(remove).toHaveBeenCalledWith(["ev-meeting", "ev-sql", "ev-weigh"]);
      await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
      expect(screen.getByText("Removed 3 events from the Sanctum calendar.")).toBeInTheDocument();
      expect(await native.gcalLeftovers()).toEqual([]);
      remove.mockRestore();
    });

    it("cancel removes nothing", async () => {
      await setup();
      mockControls.gcalLeftovers(LEFTOVERS);
      const dialog = await open();
      await within(dialog).findByTestId("leftovers");
      await act(async () => fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" })));
      expect(screen.queryByRole("alertdialog")).toBeNull();
      expect(await native.gcalLeftovers()).toHaveLength(3);
    });

    it("says so when there's nothing to clean up, with no remove button", async () => {
      await setup();
      const dialog = await open();
      expect(await within(dialog).findByText("Nothing on the Sanctum calendar needs cleaning up.")).toBeInTheDocument();
      expect(within(dialog).queryByRole("button", { name: /^Remove/ })).toBeNull();
      expect(within(dialog).getByRole("button", { name: "Close" })).toBeInTheDocument();
    });

    it("shows why when Google can't be read, and removes nothing", async () => {
      await setup();
      mockControls.gcalLeftovers(LEFTOVERS);
      const read = vi.spyOn(native, "gcalLeftovers").mockRejectedValueOnce("Sanctum is syncing. Try again in a moment.");
      const dialog = await open();
      expect(await within(dialog).findByText("Sanctum is syncing. Try again in a moment.")).toBeInTheDocument();
      expect(within(dialog).getByRole("heading", { level: 1 })).toHaveTextContent("The Sanctum calendar couldn't be checked.");
      expect(within(dialog).queryByRole("button", { name: /^Remove/ })).toBeNull();
      read.mockRestore();
      expect(await native.gcalLeftovers()).toHaveLength(3);
    });

    it("says one event, not one events", async () => {
      await setup();
      mockControls.gcalLeftovers([LEFTOVERS[2]!]);
      const dialog = await open();
      expect(await within(dialog).findByRole("button", { name: "Remove 1 event" })).toBeInTheDocument();
    });
  });
});

describe("Week: calendar events", () => {
  it("shows events in their day columns and the list, with the sync status", async () => {
    await setup();
    await act(async () => void render(<WeekPage />));
    const tuesday = screen.getByRole("region", { name: "Tuesday, September 29" });
    const standup = within(tuesday).getByRole("button", { name: /Team standup/ });
    expect(standup.closest("[data-kind]")).toHaveAttribute("data-kind", "event");
    expect(standup).toHaveTextContent("9:30a");
    // An event has no box to tick: a calendar mark stands in its place, and it names its calendar.
    const card = within(standup.closest("[data-kind]") as HTMLElement);
    expect(card.queryByRole("checkbox")).toBeNull();
    expect(card.getByRole("img", { name: "Calendar event" })).toBeInTheDocument();
    expect(standup.textContent).toMatch(/9:30a · \S/);
    // A bare #focus tag reads as a focus block, shown without the tag (and without a left-edge accent).
    const wednesday = screen.getByRole("region", { name: "Wednesday, September 30" });
    const deep = within(wednesday).getByRole("button", { name: /^Deep work/ });
    expect(deep).not.toHaveTextContent("#focus");
    expect(deep.closest("[data-kind]")).toHaveAttribute("data-focus", "true");
    // All-day, two days.
    for (const day of ["Friday, October 2", "Saturday, October 3"]) {
      expect(within(screen.getByRole("region", { name: day })).getByRole("button", { name: /Offsite/ })).toHaveTextContent("all day");
    }
    expect(screen.getByText("Synced with Google Calendar")).toBeInTheDocument();

    fireEvent.click(within(screen.getByRole("group", { name: "View" })).getByRole("button", { name: "List" }));
    const list = screen.getByRole("region", { name: "Tuesday list" });
    expect(within(list).getByText("Team standup").closest("[data-kind]")).toHaveAttribute("data-kind", "event");
  });

  it("edits an event, tags it with a profile, and deletes it after confirming", async () => {
    await setup();
    await act(async () => void render(<WeekPage />));
    const wednesday = screen.getByRole("region", { name: "Wednesday, September 30" });
    fireEvent.click(within(wednesday).getByRole("button", { name: /^Deep work/ }));
    let dialog = screen.getByRole("dialog", { name: "Edit event" });
    expect(within(dialog).getByLabelText("Title")).toHaveValue("Deep work");
    // A bare #focus uses the profile picked on Home.
    expect(within(dialog).getByLabelText("Focus profile")).toHaveDisplayValue("Interview Prep");
    fireEvent.change(within(dialog).getByLabelText("Focus profile"), { target: { value: String(useStore.getState().profiles.find((p) => p.name === "Deep Work")!.id) } });
    fireEvent.change(within(dialog).getByLabelText("Time"), { target: { value: "15:00" } });
    await act(async () => fireEvent.click(within(dialog).getByRole("button", { name: /Save/ })));
    const saved = useCalendar.getState().events.find((e) => e.eventId === "deep")!;
    expect(saved).toMatchObject({ title: "Deep work #focus:deep-work", time: "15:00" });
    expect(within(wednesday).getByRole("button", { name: /^Deep work/ })).toHaveTextContent("3:00p");

    fireEvent.click(within(wednesday).getByRole("button", { name: /^Deep work/ }));
    dialog = screen.getByRole("dialog", { name: "Edit event" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Delete" }));
    expect(useCalendar.getState().events.some((e) => e.eventId === "deep")).toBe(true);
    await act(async () => fireEvent.click(within(dialog).getByRole("button", { name: "Delete from Google" })));
    expect(useCalendar.getState().events.some((e) => e.eventId === "deep")).toBe(false);
    expect(within(wednesday).queryByRole("button", { name: /^Deep work/ })).toBeNull();
  });

  it("adds a new item straight onto one of your calendars", async () => {
    await setup();
    await act(async () => void render(<WeekPage />));
    fireEvent.click(screen.getByRole("button", { name: "New item" }));
    const dialog = screen.getByRole("dialog", { name: "New item" });
    fireEvent.change(within(dialog).getByLabelText("Title"), { target: { value: "Coffee with Sam" } });
    // To-do or event is a visible choice; the calendar picker shows only for an event.
    expect(within(dialog).queryByLabelText("Save to")).toBeNull();
    fireEvent.click(within(within(dialog).getByRole("group", { name: "Kind" })).getByRole("button", { name: "Event" }));
    fireEvent.change(within(dialog).getByLabelText("Save to"), { target: { value: "primary@example.com" } });
    // On a calendar, no time means all day.
    expect(within(within(dialog).getByLabelText("Time")).getByRole("option", { name: "All day" })).toBeInTheDocument();
    fireEvent.change(within(dialog).getByLabelText("Time"), { target: { value: "16:00" } });
    await act(async () => fireEvent.click(within(dialog).getByRole("button", { name: /Add/ })));
    expect(useCalendar.getState().events.find((e) => e.title === "Coffee with Sam")).toMatchObject({ calendarId: "primary@example.com", date: "2026-09-29", time: "16:00" });
    expect(usePlanner.getState().todos).toHaveLength(0);
  });

  it("shows read-only calendars without edit controls", async () => {
    await setup();
    // Holidays is read-only in the mock; give it an event directly.
    const day = new Date(2026, 8, 29).getTime();
    const holiday: CalEvent = {
      calendarId: "holidays@group.calendar",
      calendarName: "Holidays",
      eventId: "h1",
      title: "Indigenous Peoples' Day",
      date: "2026-09-29",
      endDate: "2026-09-29",
      time: null,
      durationMin: null,
      startMs: day,
      endMs: day + 86_400_000,
      allDay: true,
      attendees: 0,
      recurring: false,
      htmlLink: "https://calendar.google.com/calendar/event?eid=h1",
      writable: false,
    };
    act(() => useCalendar.setState({ events: [...useCalendar.getState().events, holiday] }));
    await act(async () => void render(<WeekPage />));
    const tuesday = screen.getByRole("region", { name: "Tuesday, September 29" });
    fireEvent.click(within(tuesday).getByRole("button", { name: /Indigenous/ }));
    const dialog = screen.getByRole("dialog", { name: "Holidays" });
    expect(dialog).toHaveTextContent("This calendar is read-only.");
    expect(within(dialog).queryByLabelText("Title")).toBeNull();
    expect(within(dialog).queryByRole("button", { name: "Delete" })).toBeNull();
    expect(within(dialog).getByRole("button", { name: "Open in Google" })).toBeInTheDocument();
  });
});

describe("Home: In event", () => {
  it("holds focus during a meeting with others, then enters the queued focus when it ends", async () => {
    await setup();
    // The mock's 9:30 standup (4 people) is running at 9:40.
    act(() => void checkSchedule());
    expect(useStore.getState().appState).toBe("event");
    await act(async () => void render(<Home />));
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(homeLine("event", { title: "Team standup", until: "9:45 AM" }));
    const bar = screen.getByTestId("event-bar");
    // The time left is the cell's countdown, named for screen readers.
    // Whole minutes, the way the sealed timer counts (M6).
    expect(within(bar).getByRole("timer", { name: "5 min left" })).toBeInTheDocument();
    // The slot's chip is tinted with plain text and an event-colored dot, never white on the fill (H2).
    const chip = within(screen.getByTestId("event-slot")).getByText("In event");
    expect(chip).toHaveClass("bg-event-tint", "text-text");
    expect(chip).not.toHaveClass("bg-event");
    expect(chip.querySelector(".bg-event")).not.toBeNull();
    // Times read the way the Today list writes them.
    expect(screen.getByTestId("event-slot")).toHaveTextContent("9:30a to 9:45a");
    await act(async () => fireEvent.click(within(bar).getByRole("button", { name: "Queue focus at 9:45a" })));
    expect(bar).toHaveTextContent("Interview Prep starts when it ends");

    vi.setSystemTime(new Date(2026, 8, 29, 9, 46));
    await act(async () => void checkSchedule());
    await waitFor(() => expect(useStore.getState().appState).toBe("sealed"));
    expect(useStore.getState().session?.profileName).toBe("Interview Prep");
    await act(() => native.emergencyUnlock("test cleanup"));
  });

  it("goes back to open without focusing when nothing was queued; solo events don't count", async () => {
    await setup();
    act(() => void checkSchedule());
    expect(useStore.getState().appState).toBe("event");
    vi.setSystemTime(new Date(2026, 8, 29, 9, 50));
    act(() => void checkSchedule());
    expect(useStore.getState().appState).toBe("open");
    expect(useStore.getState().session).toBeNull();

    // A meeting added mid-day arrives through a sync and takes over.
    await act(async () => mockControls.meetingNow(20, "Mock interview"));
    await waitFor(() => expect(useCalendar.getState().events.some((e) => e.title === "Mock interview")).toBe(true));
    act(() => void checkSchedule());
    expect(useStore.getState().meeting?.title).toBe("Mock interview");
  });
});
