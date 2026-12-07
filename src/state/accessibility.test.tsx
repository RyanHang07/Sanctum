import { act, fireEvent, render, screen } from "@testing-library/react";
import { Onboarding } from "../pages/onboarding/Onboarding";
import { ActivitySection } from "../pages/setup/Activity";
import { DistractionsTab } from "../pages/setup/Distractions";
import { AccessNotice } from "../components/AccessNotice";
import { ACCESS_POLL_MS, useAccess } from "./accessibility";
import { useStore } from "./store";
import { mockAccess, resetMockBackend } from "../lib/mockBackend";
import { native } from "../lib/native";
import { setPlatform } from "../lib/platform";
import { ONBOARDING } from "../pages/headlines";

// Mac support, Slice 3 (2026-12-07): the optional onboarding step, "Needs Accessibility" in Setup,
// and the lost-permission notice. Windows has none of it and never polls.

const initial = useStore.getState();

beforeEach(async () => {
  resetMockBackend();
  useStore.setState(initial, true);
  await act(() => useStore.getState().loadSettings());
});

afterEach(() => {
  setPlatform("windows");
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const next = () => act(async () => fireEvent.click(screen.getByRole("button", { name: /Continue|Start using Sanctum/ })));
/** Lets the first status read land. */
const settle = () => act(async () => {});
/** Runs the 2-second re-read. */
const tick = (ms = ACCESS_POLL_MS) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));

async function toAccessStep() {
  useStore.setState({ onboarding: true });
  render(<Onboarding />);
  await next(); // Profiles
  await next(); // Distractions
  await next(); // Accessibility
  await settle();
}

describe("Accessibility on a Mac", () => {
  beforeEach(() => setPlatform("mac"));

  it("adds an optional step right after distractions, which can be skipped", async () => {
    await toAccessStep();
    expect(screen.getByText("Step 4 of 9 · Accessibility")).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe(ONBOARDING.access);
    expect(screen.getByText(/blocking by app still works/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Open Accessibility" })).toBeInTheDocument();
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Skip" })));
    expect(screen.getByText("Step 5 of 9 · Goals")).toBeInTheDocument();
    expect(mockAccess.trusted).toBe(false);
  });

  it("opens the pane once, even on a double click", async () => {
    await toAccessStep();
    let finish = () => {};
    const open = vi.spyOn(native, "accessibilityOpen").mockImplementation(() => new Promise<void>((r) => (finish = r)));
    const button = screen.getByRole("button", { name: "Open Accessibility" });
    fireEvent.click(button);
    fireEvent.click(button);
    expect(open).toHaveBeenCalledTimes(1);
    await act(async () => finish());
  });

  it("shows it on once the switch is turned on, and lets you continue", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    await toAccessStep();
    expect(screen.queryByTestId("access-on")).toBeNull();
    // Turned on in System Settings, not through Sanctum: the re-read picks it up.
    mockAccess.trusted = true;
    await tick();
    expect(screen.getByTestId("access-on")).toHaveTextContent("Accessibility is on");
    expect(screen.queryByRole("button", { name: "Open Accessibility" })).toBeNull();
    await next();
    expect(screen.getByText("Step 5 of 9 · Goals")).toBeInTheDocument();
  });

  it("stops re-reading once the step is gone", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { unmount } = render(<ActivitySection />);
    await settle();
    const status = vi.spyOn(native, "accessibilityStatus");
    await tick();
    expect(status).toHaveBeenCalledTimes(1);
    unmount();
    await tick(ACCESS_POLL_MS * 3);
    expect(status).toHaveBeenCalledTimes(1);
  });

  it("Setup says Needs Accessibility on private titles and title keywords until it's on", async () => {
    await native.addDistraction({ kind: "keyword", value: "shorts" });
    await act(() => useStore.getState().loadDistractions());
    const { unmount } = render(
      <>
        <ActivitySection />
        <DistractionsTab />
      </>,
    );
    await settle();
    expect(screen.getAllByText("Needs Accessibility")).toHaveLength(2);
    expect(screen.getAllByRole("button", { name: "Open Accessibility" })).toHaveLength(2);
    unmount();

    mockAccess.trusted = true;
    await act(() => useAccess.getState().refresh());
    render(
      <>
        <ActivitySection />
        <DistractionsTab />
      </>,
    );
    await settle();
    expect(screen.queryByText("Needs Accessibility")).toBeNull();
  });

  it("says once when it was lost, and dismissing hides it", async () => {
    mockAccess.lost = true;
    const dismiss = vi.spyOn(native, "accessibilityDismissLost");
    render(<AccessNotice />);
    await settle();
    const notice = screen.getByRole("region", { name: "Window titles are off" });
    expect(notice).toHaveTextContent("Window titles are off.");
    expect(notice).toHaveTextContent("Turn Sanctum on again in Accessibility.");
    expect(screen.getByRole("button", { name: "Open Accessibility" })).toBeInTheDocument();
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Dismiss" })));
    expect(dismiss).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("region", { name: "Window titles are off" })).toBeNull();
    // The next read agrees: dismissed stays dismissed.
    await act(() => useAccess.getState().refresh());
    expect(screen.queryByRole("region", { name: "Window titles are off" })).toBeNull();
  });

  it("the notice goes once the switch is back on", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    mockAccess.lost = true;
    render(<AccessNotice />);
    await settle();
    expect(screen.getByRole("region", { name: "Window titles are off" })).toBeInTheDocument();
    mockAccess.trusted = true;
    await tick();
    expect(screen.queryByRole("region", { name: "Window titles are off" })).toBeNull();
  });
});

describe("Accessibility on Windows", () => {
  it("has no step, no Needs Accessibility, no notice, and no polling", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const status = vi.spyOn(native, "accessibilityStatus");
    await native.addDistraction({ kind: "keyword", value: "shorts" });
    await act(() => useStore.getState().loadDistractions());
    render(
      <>
        <ActivitySection />
        <DistractionsTab />
        <AccessNotice />
      </>,
    );
    await settle();
    expect(screen.queryByText("Needs Accessibility")).toBeNull();
    expect(screen.queryByRole("region", { name: "Window titles are off" })).toBeNull();
    const reads = status.mock.calls.length;
    expect(reads).toBeGreaterThan(0);
    await tick(ACCESS_POLL_MS * 5);
    expect(status).toHaveBeenCalledTimes(reads);
  });

  it("onboarding keeps its eight steps", async () => {
    useStore.setState({ onboarding: true });
    render(<Onboarding />);
    expect(screen.getByText("Step 1 of 8 · Welcome")).toBeInTheDocument();
    await next();
    await next();
    await next();
    expect(screen.getByText("Step 4 of 8 · Goals")).toBeInTheDocument();
    expect(screen.queryByText(ONBOARDING.access)).toBeNull();
  });
});
