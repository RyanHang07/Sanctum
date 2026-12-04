import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { DevicesSection } from "./Devices";
import { native } from "../../lib/native";
import { mockControls, resetMockBackend } from "../../lib/mockBackend";
import { useStore } from "../../state/store";
import { useSyncStatus } from "../../state/syncStatus";

const initial = useStore.getState();

beforeEach(() => {
  resetMockBackend();
  useStore.setState(initial, true);
  useSyncStatus.setState({ status: null });
});

async function open() {
  await native.cloudSignInGoogle();
  mockControls.syncing();
  render(<DevicesSection />);
  return within(await screen.findByRole("region", { name: "What syncs" }));
}

describe("what syncs (decided 2026-12-02)", () => {
  it("lists every category on, with History nested under Focus and planning", async () => {
    const section = await open();
    const switches = section.getAllByRole("switch");
    expect(switches.map((s) => s.getAttribute("aria-label"))).toEqual([
      "Focus and planning",
      "History and stats",
      "Notes",
      "Journal",
      "Goals",
      "Appearance",
      "Behavior",
    ]);
    expect(switches.every((s) => s.getAttribute("aria-checked") === "true")).toBe(true);
    expect(section.getByTestId("nested-history")).toContainElement(section.getByRole("switch", { name: "History and stats" }));
    expect(section.getByText(/emergency unlock, partner email and name always sync/)).toBeInTheDocument();
  });

  it("turns History off with Focus and planning, and brings its own setting back", async () => {
    const section = await open();
    await act(async () => fireEvent.click(section.getByRole("switch", { name: "Focus and planning" })));
    const history = section.getByRole("switch", { name: "History and stats" });
    expect(history).toHaveAttribute("aria-checked", "false");
    expect(history).toBeDisabled();
    expect(section.getByText("Off while Focus and planning is off")).toBeInTheDocument();
    expect((await native.devicesStatus()).off).toEqual(["focus"]);
    await act(async () => fireEvent.click(section.getByRole("switch", { name: "Focus and planning" })));
    expect(section.getByRole("switch", { name: "History and stats" })).toHaveAttribute("aria-checked", "true");
    expect((await native.devicesStatus()).off).toEqual([]);
  });

  it("stores each switch for the account, in order", async () => {
    const section = await open();
    await act(async () => fireEvent.click(section.getByRole("switch", { name: "Journal" })));
    await act(async () => fireEvent.click(section.getByRole("switch", { name: "Notes" })));
    expect(section.getByRole("switch", { name: "Journal" })).toHaveAttribute("aria-checked", "false");
    expect((await native.devicesStatus()).off).toEqual(["notes", "journal"]);
  });

  it("a failed switch puts back only itself, and a second click waits for the first (G2)", async () => {
    const section = await open();
    const real = native.devicesSetCategory;
    let fail: (e: unknown) => void = () => {};
    const spy = vi.spyOn(native, "devicesSetCategory").mockImplementation((id: string, on: boolean) =>
      id === "notes" ? new Promise((_, reject) => (fail = reject)) : real(id, on),
    );
    await act(async () => fireEvent.click(section.getByRole("switch", { name: "Notes" })));
    await act(async () => fireEvent.click(section.getByRole("switch", { name: "Notes" })));
    expect(spy.mock.calls.filter(([id]) => id === "notes")).toHaveLength(1);
    await act(async () => fireEvent.click(section.getByRole("switch", { name: "Journal" })));
    await act(async () => fail("Can't reach Sanctum's server."));
    expect(section.getByRole("switch", { name: "Notes" })).toHaveAttribute("aria-checked", "true");
    expect(section.getByRole("switch", { name: "Journal" })).toHaveAttribute("aria-checked", "false");
    spy.mockRestore();
  });

  it("isn't shown before this device syncs", async () => {
    await native.cloudSignInGoogle();
    render(<DevicesSection />);
    await screen.findByRole("region", { name: "This device" });
    expect(screen.queryByRole("region", { name: "What syncs" })).toBeNull();
  });
});
