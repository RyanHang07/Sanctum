import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { AppShell } from "./AppShell";
import { useStore } from "../state/store";
import { resetMockBackend } from "../lib/mockBackend";
import { native } from "../lib/native";
import { sampleProfiles } from "../lib/catalog";
import { setPlatform } from "../lib/platform";

// Mac support, Slice 0 (2026-12-06): the app's shortcuts and their labels on a Mac, through the
// real shell. shortcuts.test.ts covers each key; this checks the shell uses that table.

const initial = useStore.getState();

beforeEach(async () => {
  resetMockBackend();
  useStore.setState(initial, true);
  for (const d of sampleProfiles()) await native.createProfile(d);
  await native.setSetting("onboarded", "1");
});

afterEach(() => setPlatform("windows"));

async function shell() {
  render(<AppShell />);
  await act(async () => await useStore.getState().loadProfiles());
}
const press = (init: KeyboardEventInit) => act(async () => void fireEvent.keyDown(window, init));
const bar = () => screen.queryByRole("dialog", { name: "Command bar" });

describe("on a Mac", () => {
  beforeEach(() => setPlatform("mac"));

  it("Cmd K opens the command bar; Ctrl K doesn't", async () => {
    await shell();
    await press({ key: "k", ctrlKey: true });
    expect(bar()).toBeNull();
    await press({ key: "k", metaKey: true });
    expect(bar()).not.toBeNull();
  });

  it("Cmd 2 goes to Week; Ctrl 2, Mission Control's second desktop, doesn't", async () => {
    await shell();
    await press({ key: "2", ctrlKey: true });
    expect(useStore.getState().activeTab).toBe("today");
    await press({ key: "2", metaKey: true });
    expect(useStore.getState().activeTab).toBe("week");
  });

  it("Ctrl Cmd F fills the screen; F11 is left to the Mac", async () => {
    const spy = vi.spyOn(native, "toggleFullscreen");
    await shell();
    await press({ key: "F11" });
    expect(spy).not.toHaveBeenCalled();
    await press({ key: "f", ctrlKey: true, metaKey: true });
    expect(spy).toHaveBeenCalledTimes(1);
    spy.mockRestore();
  });

  it("while sealed, Shift Cmd M shows the compact timer and Cmd M is left to the Mac", async () => {
    const spy = vi.spyOn(native, "showCompact");
    await shell();
    act(() => useStore.setState({ appState: "sealed" }));
    await press({ key: "m", metaKey: true });
    expect(spy).not.toHaveBeenCalled();
    await press({ key: "M", metaKey: true, shiftKey: true });
    expect(spy).toHaveBeenCalledTimes(1);
    spy.mockRestore();
  });

  it("no label on screen says Ctrl, and the sidebar shows ⌘", async () => {
    await shell();
    expect(document.body.textContent).not.toMatch(/Ctrl/);
    expect(screen.getAllByText("⌘1").length).toBeGreaterThan(0);
    await press({ key: "k", metaKey: true });
    const b = within(bar()!);
    expect(bar()!.textContent).not.toMatch(/Ctrl/);
    expect(b.getAllByText("⌘2").length).toBeGreaterThan(0);
  });
});

describe("on Windows, unchanged", () => {
  it("the Windows key does nothing and Ctrl K still opens the bar", async () => {
    await shell();
    await press({ key: "k", metaKey: true });
    expect(bar()).toBeNull();
    await press({ key: "k", ctrlKey: true });
    expect(bar()).not.toBeNull();
    expect(document.body.textContent).not.toMatch(/⌘/);
  });
});
