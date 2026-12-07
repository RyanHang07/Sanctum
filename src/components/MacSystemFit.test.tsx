import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { AppShell } from "./AppShell";
import { CloseDialog, quitOpens } from "./CloseDialog";
import { Setup } from "../pages/Setup";
import { ActivityRulesSection, KindIcon } from "../pages/setup/ActivityRules";
import { brokeFix, brokeLine } from "../pages/headlines";
import { useStore } from "../state/store";
import { mockControls, resetMockBackend } from "../lib/mockBackend";
import { native } from "../lib/native";
import { sampleProfiles } from "../lib/catalog";
import { moveBlockLabel } from "../lib/shortcuts";
import { setPlatform } from "../lib/platform";

// Mac support, Slice 7 (2026-12-07): the window side of system fit. Protection and Do not
// disturb stay hidden on a Mac, a copy running from Downloads says so, the Login Item's approval
// shows under its switch, and the tray reads as the menu bar.

const initial = useStore.getState();

beforeEach(() => {
  resetMockBackend();
  useStore.setState(initial, true);
});
afterEach(() => setPlatform("windows"));

const settle = () => act(async () => void (await new Promise((r) => setTimeout(r, 0))));

async function renderSetup(tab: "protection" | "behaviour") {
  for (const d of sampleProfiles()) await native.createProfile(d);
  await act(() => useStore.getState().loadProfiles());
  useStore.setState({ setupTab: tab });
  render(<Setup />);
  await settle();
}

async function shell() {
  for (const d of sampleProfiles()) await native.createProfile(d);
  await native.setSetting("onboarded", "1");
  render(<AppShell />);
  await act(async () => await useStore.getState().loadProfiles());
  await settle();
}

describe("on a Mac", () => {
  beforeEach(() => setPlatform("mac"));

  it("Blocking holds the extension without App Guard", async () => {
    await renderSetup("protection");
    expect(screen.queryByRole("region", { name: "App Guard" })).toBeNull();
    expect(screen.queryByTestId("protection-status")).toBeNull();
    expect(screen.getByText("The browser extension.")).toBeInTheDocument();
  });

  it("a broken seal offers no Protection fix", () => {
    expect(brokeFix("killed")).toBeNull();
    expect(brokeFix("guard")).toBeNull();
    expect(brokeLine({ kind: "killed", afterMin: 5 })).toEqual({ line: "Sanctum was closed 5 minutes in.", fix: null });
  });

  it("Behavior has no Do not disturb", async () => {
    await renderSetup("behaviour");
    expect(screen.queryByRole("switch", { name: "Do not disturb while sealed" })).toBeNull();
    expect(screen.queryByRole("region", { name: "Do not disturb" })).toBeNull();
  });

  it("the start-at-login row says when it waits for approval", async () => {
    mockControls.loginApproval(true);
    await renderSetup("behaviour");
    expect(await screen.findByText("Waiting for approval in System Settings › Login Items.")).toBeInTheDocument();
  });

  it("no approval hint while the Login Item is approved", async () => {
    await renderSetup("behaviour");
    await screen.findByRole("switch", { name: "Open at login" });
    expect(screen.queryByText(/Waiting for approval/)).toBeNull();
  });

  it("the tray reads as the menu bar", async () => {
    await renderSetup("behaviour");
    expect(screen.getByRole("option", { name: "Start in the menu bar" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "Keep in the menu bar" })).toBeInTheDocument();
    expect(quitOpens(null).subtitle).toBe("You’re sealed. Sanctum will keep running in the menu bar.");
  });

  it("the close dialog keeps Sanctum in the menu bar", async () => {
    useStore.setState({ closeDialogOpen: true });
    render(<CloseDialog />);
    const keep = screen.getByRole("radio", { name: /Keep in the menu bar/ });
    expect(keep).toHaveTextContent("Click the menu bar icon to reopen.");
    expect(screen.queryByText(/tray/)).toBeNull();
  });

  it("the close dialog's button keeps Sanctum in the menu bar, not minimized", () => {
    useStore.setState({ closeDialogOpen: true });
    render(<CloseDialog />);
    expect(screen.getByRole("button", { name: /^Keep in menu bar/ })).toBeInTheDocument();
    expect(screen.queryByText(/Minimize|tray/)).toBeNull();
    fireEvent.click(screen.getByRole("radio", { name: /Quit Sanctum/ }));
    expect(screen.getByRole("button", { name: /^Quit/ })).toBeInTheDocument();
  });

  it("the sealed close dialog keeps Sanctum in the menu bar", () => {
    useStore.setState({ closeDialogOpen: true, appState: "sealed" });
    render(<CloseDialog />);
    expect(screen.getByTestId("close-subtitle")).toHaveTextContent("in the menu bar");
    expect(screen.getByRole("button", { name: /^Keep in menu bar/ })).toBeInTheDocument();
    expect(screen.queryByText(/Minimize|tray/)).toBeNull();
  });

  it("moving a block reads ⌥", () => {
    expect(moveBlockLabel("mac")).toBe("⌥↑ / ⌥↓");
  });

  it("an app rule's badge reads APP", () => {
    render(<KindIcon kind="exe" />);
    expect(screen.getByText("APP")).toBeInTheDocument();
  });

  it("picking an app adds an app rule with its bundle id", async () => {
    render(<ActivityRulesSection />);
    const productive = await screen.findByRole("region", { name: "Productive" });
    await act(async () => fireEvent.click(within(productive).getByRole("button", { name: "Pick an app" })));
    const picker = await screen.findByRole("dialog", { name: "Add a productive app" });
    await act(async () => fireEvent.click(await within(picker).findByRole("option", { name: /Obsidian/ })));
    await waitFor(async () =>
      expect(await native.listClassRules()).toContainEqual(expect.objectContaining({ matchKind: "exe", pattern: "md.obsidian", category: "productive", source: "user" })),
    );
    expect(await within(productive).findByText("md.obsidian")).toBeInTheDocument();
  });

  it("says when Sanctum runs from Downloads", async () => {
    mockControls.translocated(true);
    await shell();
    const notice = await screen.findByRole("region", { name: "Sanctum is running from Downloads" });
    expect(notice).toHaveTextContent("Sanctum is running from Downloads.");
    expect(notice).toHaveTextContent("Move it to Applications, then open it again.");
  });

  it("says nothing when it runs from Applications", async () => {
    await shell();
    expect(screen.queryByRole("region", { name: "Sanctum is running from Downloads" })).toBeNull();
  });
});

describe("on Windows", () => {
  it("Blocking keeps App Guard", async () => {
    await renderSetup("protection");
    expect(screen.getByRole("region", { name: "App Guard" })).toBeInTheDocument();
    expect(screen.getByText("App Guard and the browser extension.")).toBeInTheDocument();
    expect(brokeFix("killed")).toEqual({ label: "Turn on Protection", tab: "protection" });
  });

  it("Behavior keeps Do not disturb and the tray", async () => {
    await renderSetup("behaviour");
    expect(await screen.findByRole("switch", { name: "Do not disturb while sealed" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "Start in tray" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "Minimize to tray" })).toBeInTheDocument();
    expect(screen.queryByText(/Waiting for approval/)).toBeNull();
  });

  it("the close dialog still says tray", () => {
    useStore.setState({ closeDialogOpen: true });
    render(<CloseDialog />);
    expect(screen.getByRole("radio", { name: /Minimize to tray/ })).toHaveTextContent("Click the tray icon to reopen.");
    expect(quitOpens(null).subtitle).toBe("You’re sealed. Sanctum will keep running in the tray.");
  });

  it("the close dialog's button still reads Minimize", () => {
    useStore.setState({ closeDialogOpen: true });
    render(<CloseDialog />);
    expect(screen.getByRole("button", { name: /^Minimize/ })).toBeInTheDocument();
    expect(screen.queryByText(/menu bar/)).toBeNull();
  });

  it("Activity rules keep the typed field alone", async () => {
    render(<ActivityRulesSection />);
    await screen.findByRole("region", { name: "Productive" });
    expect(screen.queryByRole("button", { name: "Pick an app" })).toBeNull();
  });

  it("moving a block reads Alt, and an app rule reads EXE", () => {
    expect(moveBlockLabel("windows")).toBe("Alt ↑ / Alt ↓");
    render(<KindIcon kind="exe" />);
    expect(screen.getByText("EXE")).toBeInTheDocument();
  });

  it("shows no Downloads notice, even if asked", async () => {
    mockControls.translocated(true);
    await shell();
    expect(screen.queryByRole("region", { name: "Sanctum is running from Downloads" })).toBeNull();
  });
});
