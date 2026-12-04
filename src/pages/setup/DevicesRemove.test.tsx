import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { DevicesSection, syncedLine } from "./Devices";
import { namesLine } from "./RemoveDialog";
import { native } from "../../lib/native";
import { mockControls, resetMockBackend } from "../../lib/mockBackend";
import { useStore } from "../../state/store";
import { useSyncStatus } from "../../state/syncStatus";
import { DEVICES } from "../headlines";

const initial = useStore.getState();

beforeEach(() => {
  resetMockBackend();
  useStore.setState(initial, true);
  useSyncStatus.setState({ status: null });
});

describe("removing a device", () => {
  it("names the devices a removal cuts off, and removes one", async () => {
    await native.cloudSignInGoogle();
    mockControls.syncing();
    mockControls.otherPc("Laptop");
    mockControls.otherPc("Old PC", true);
    render(<DevicesSection />);
    const target = await screen.findByRole("button", { name: "Remove Laptop" });
    await act(async () => fireEvent.click(target));
    const dialog = within(screen.getByRole("dialog", { name: "Remove Laptop" }));
    expect(dialog.getByRole("heading", { name: DEVICES.remove })).toBeInTheDocument();
    expect(dialog.getByTestId("cut-off")).toHaveTextContent("Old PC hasn't synced since this version");
    await act(async () => fireEvent.click(dialog.getByRole("button", { name: "Remove Laptop" })));
    expect(screen.queryByRole("dialog", { name: "Remove Laptop" })).toBeNull();
    expect(await screen.findByText(/DESKTOP-MOCK \(this device\)/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Remove Laptop" })).toBeNull();
  });

  it("shows a new recovery key when the vault had none to wrap to", async () => {
    await native.cloudSignInGoogle();
    mockControls.syncing(true);
    mockControls.otherPc("Laptop");
    render(<DevicesSection />);
    const target = await screen.findByRole("button", { name: "Remove Laptop" });
    await act(async () => fireEvent.click(target));
    await act(async () => fireEvent.click(within(screen.getByRole("dialog", { name: "Remove Laptop" })).getByRole("button", { name: "Remove Laptop" })));
    expect(await screen.findByRole("heading", { name: DEVICES.newRecoveryKey })).toBeInTheDocument();
  });

  it("offers Catch up when the device was away too long", async () => {
    await native.cloudSignInGoogle();
    mockControls.syncing();
    mockControls.syncStatus({ catchUp: true, needsYou: "away" });
    await useSyncStatus.getState().load();
    render(<DevicesSection />);
    const target = await screen.findByRole("button", { name: "Catch up" });
    await act(async () => fireEvent.click(target));
    expect(screen.getByRole("heading", { name: DEVICES.catchUp })).toBeInTheDocument();
  });

  it("says how many batches couldn't be opened, and nothing when none", async () => {
    await native.cloudSignInGoogle();
    mockControls.syncing();
    await useSyncStatus.getState().load();
    const { unmount } = render(<DevicesSection />);
    await screen.findByTestId("last-synced");
    expect(screen.queryByTestId("sync-skipped")).toBeNull();
    unmount();
    mockControls.syncStatus({ skipped: 2 });
    await useSyncStatus.getState().load();
    render(<DevicesSection />);
    expect(await screen.findByText("2 batches from your other devices couldn't be opened")).toBeInTheDocument();
  });
});

describe("sync lines", () => {
  it("reads times and names plainly", () => {
    expect(syncedLine(null)).toBe("Not yet");
    expect(syncedLine(new Date(2026, 11, 2, 10, 20).getTime(), new Date(2026, 11, 2, 12).getTime())).toBe("Today at 10:20 AM");
    expect(namesLine(["A", "B", "C"])).toBe("A, B and C");
  });
});
