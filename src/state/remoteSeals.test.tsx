import { act, render, screen, waitFor, within } from "@testing-library/react";
import { Home } from "../pages/Home";
import { TrayPanel } from "../windows/TrayPanel";
import { DevicesSection } from "../pages/setup/Devices";
import { DataSection, SERVER_LINE } from "../pages/setup/Data";
import { AppShell } from "../components/AppShell";
import { mockControls, resetMockBackend } from "../lib/mockBackend";
import { native } from "../lib/native";
import { sampleProfiles } from "../lib/catalog";
import type { RemoteSeal } from "../lib/types";
import { useStore } from "./store";
import { useSyncStatus } from "./syncStatus";
import { STALE_MS, freshSeals, remoteLeftMin, remoteLeftMs, remoteSealLine, useRemoteSeals } from "./remoteSeals";

// Live seals on your other devices (plan 3.5f): show only, everywhere the seal shows on its own
// device, with its countdown, its focus counted once.

const MIN = 60_000;
const initial = useStore.getState();

beforeEach(() => {
  resetMockBackend();
  useStore.setState(initial, true);
  useSyncStatus.setState({ status: null });
  useRemoteSeals.setState({ seals: [], focusLiveMin: null });
});

function seal(patch: Partial<RemoteSeal> = {}): RemoteSeal {
  return {
    deviceId: "b".repeat(32),
    deviceName: "Laptop",
    syncId: "s1",
    profileName: "Deep work",
    startedAt: 0,
    remainingMs: 40 * MIN,
    focusMs: 20 * MIN,
    idle: false,
    readAt: 0,
    writtenAt: 0,
    ...patch,
  };
}

describe("the countdown and its copy", () => {
  it("counts down from when it was read, and holds while idle", () => {
    expect(remoteLeftMs(seal(), 5 * MIN)).toBe(35 * MIN);
    expect(remoteLeftMin(seal(), 5 * MIN + 1)).toBe(35);
    expect(remoteLeftMs(seal({ idle: true }), 5 * MIN)).toBe(40 * MIN);
  });

  it("drops a stale or ended seal, and lists the one ending last first", () => {
    expect(freshSeals([seal()], STALE_MS)).toHaveLength(1);
    expect(freshSeals([seal()], STALE_MS + 1)).toHaveLength(0);
    expect(freshSeals([seal({ remainingMs: MIN })], MIN)).toHaveLength(0);
    const list = freshSeals([seal(), seal({ deviceName: "Tablet", remainingMs: 90 * MIN })], 0);
    expect(list.map((s) => s.deviceName)).toEqual(["Tablet", "Laptop"]);
  });

  it("says where and how long, and +1 for another", () => {
    expect(remoteSealLine([seal()], 0, false)).toEqual({ text: "Sealed on Laptop · Deep work · 40 min left", more: 0 });
    expect(remoteSealLine([seal()], 0, true)).toEqual({ text: "Also sealed on Laptop · 40 min left", more: 0 });
    expect(remoteSealLine([seal(), seal({ deviceName: "Tablet" })], 0, false)?.more).toBe(1);
    expect(remoteSealLine([], 0, false)).toBeNull();
  });
});

async function withProfiles() {
  for (const d of sampleProfiles()) await native.createProfile(d);
  await act(() => useStore.getState().loadProfiles());
}

describe("Home", () => {
  it("shows another device's seal above the profile row, and Enter focus stays", async () => {
    await withProfiles();
    mockControls.remoteSeal("Laptop");
    await act(async () => void render(<Home />));
    const line = await screen.findByTestId("remote-seal");
    expect(line).toHaveTextContent("Sealed on Laptop · Deep work · 40 min left");
    expect(within(screen.getByTestId("focus-row")).getByRole("button", { name: /Enter focus/ })).toBeEnabled();
    expect(screen.queryByTestId("remote-seal-more")).toBeNull();
    // A second device sealed at once: the one ending last, and +1.
    await act(async () => void mockControls.remoteSeal("Tablet", { deviceId: "c".repeat(32), remainingMs: 70 * MIN }));
    expect(screen.getByTestId("remote-seal")).toHaveTextContent("Sealed on Tablet · Deep work · 70 min left");
    expect(screen.getByTestId("remote-seal-more")).toHaveTextContent("+1");
    // Both end: the line goes.
    await act(async () => void mockControls.remoteSealsClear());
    expect(screen.queryByTestId("remote-seal")).toBeNull();
  });

  it("says Also sealed under the time left when this device is sealed too", async () => {
    await withProfiles();
    mockControls.remoteSeal("Laptop", { remainingMs: 12 * MIN });
    await act(async () => void render(<Home />));
    await act(async () => void (await useStore.getState().enterFocus()));
    const bar = screen.getByTestId("session-bar");
    expect(await within(bar).findByTestId("remote-seal")).toHaveTextContent("Also sealed on Laptop · 12 min left");
  });

  it("counts the other device's focus on the ruler and total while it runs", async () => {
    await withProfiles();
    await act(async () => void render(<Home />));
    const ruler = document.querySelector("[data-ruler]")!;
    expect(ruler.getAttribute("aria-label")).toMatch(/^0 minutes focused/);
    await act(async () => void mockControls.remoteSeal("Laptop", { focusMs: 25 * MIN }));
    await waitFor(() => expect(ruler.getAttribute("aria-label")).toMatch(/^25 minutes focused/));
    // It ends and goes: back to this device's own count.
    await act(async () => void mockControls.remoteSealsClear());
    await waitFor(() => expect(ruler.getAttribute("aria-label")).toMatch(/^0 minutes focused/));
  });
});

describe("the sidebar, the tray, Devices and Your Data", () => {
  it("names the other device on the state line while this one is open", async () => {
    for (const d of sampleProfiles()) await native.createProfile(d);
    await native.setSetting("onboarded", "1");
    mockControls.remoteSeal("Laptop");
    render(<AppShell />);
    await act(async () => await useStore.getState().loadProfiles());
    expect(await screen.findByTestId("state-meta")).toHaveTextContent("Sealed on Laptop");
  });

  it("shows the same line as Home on the tray panel", async () => {
    mockControls.remoteSeal("Laptop");
    render(<TrayPanel />);
    expect(await screen.findByTestId("tray-remote-seal")).toHaveTextContent("Sealed on Laptop · Deep work · 40 min left");
  });

  it("says Sealed with the time left on the device's row in Devices", async () => {
    await native.cloudSignInGoogle();
    mockControls.syncing();
    const id = mockControls.otherPc("Laptop");
    mockControls.otherPc("Tablet");
    mockControls.remoteSeal("Laptop", { deviceId: id, remainingMs: 33 * MIN });
    render(<DevicesSection />);
    expect(await screen.findByText("Sealed, 33 min left")).toBeInTheDocument();
    expect(screen.getAllByText(/^Sealed,/)).toHaveLength(1);
  });

  it("Your Data says the server sees when seals start and end", () => {
    render(<DataSection reload={() => undefined} />);
    expect(screen.getByText(SERVER_LINE)).toBeInTheDocument();
    expect(SERVER_LINE).toMatch(/when seals start and end/);
  });
});
