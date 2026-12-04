import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { resetCodeWait } from "./AddDeviceDialog";
import { DevicesSection } from "./Devices";
import { copiedLine, countsLine, JoinDialog } from "./JoinDialog";
import { native } from "../../lib/native";
import { mockControls, resetMockBackend } from "../../lib/mockBackend";
import { useStore } from "../../state/store";
import { useSyncStatus } from "../../state/syncStatus";
import { ACCOUNT, DEVICES } from "../headlines";
import { finish, moment, setReducedMotion } from "../../test/motion";

const initial = useStore.getState();

beforeEach(() => {
  resetMockBackend();
  resetCodeWait();
  useStore.setState(initial, true);
});

afterEach(() => vi.useRealTimers());

/** Lets the dialogs' 1.5 s polls run. */
async function tick(times = 1) {
  for (let i = 0; i < times; i++) await act(async () => void vi.advanceTimersByTime(1600));
}

describe("Devices", () => {
  it("stays out of the way while signed out", async () => {
    render(<DevicesSection />);
    // Sign-in is in Account, above on the same tab: nothing here repeats it.
    await act(async () => {});
    expect(screen.queryByRole("region", { name: "This device" })).toBeNull();
    expect(screen.queryByText("Sign in first")).toBeNull();
    expect(screen.queryByRole("button", { name: "Turn on sync" })).toBeNull();
  });

  it("says sync is paused when the sign-in was lost", async () => {
    mockControls.syncStatus({ needsYou: "Sync is paused. Sign in again to pick up where you left off." });
    await act(async () => useSyncStatus.getState().load());
    render(<DevicesSection />);
    expect(await screen.findByRole("region", { name: "This device" })).toBeInTheDocument();
    expect(screen.getByTestId("sync-needs-you")).toHaveTextContent("Sync is paused.");
  });

  it("turns sync on and shows the recovery key once, until it's saved", async () => {
    await native.cloudSignInGoogle();
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    render(<DevicesSection />);
    const target = await screen.findByRole("button", { name: "Turn on sync" });
    await act(async () => fireEvent.click(target));
    const dialog = within(screen.getByRole("dialog", { name: "Recovery key" }));
    expect(dialog.getByRole("heading", { name: DEVICES.recoveryKey })).toBeInTheDocument();
    // Hidden until revealed, as stars that don't give away its length or shape.
    expect(dialog.getByTestId("recovery-key").textContent).toBe("*".repeat(16));
    fireEvent.click(dialog.getByRole("button", { name: "Reveal" }));
    expect(dialog.getByTestId("recovery-key").textContent).toMatch(/^([0-9A-Z]{4}-){12}[0-9A-Z]{4}$/);
    fireEvent.click(dialog.getByRole("button", { name: "Hide" }));
    expect(dialog.getByTestId("recovery-key").textContent).toBe("*".repeat(16));
    // Escape never closes it.
    fireEvent.keyDown(window, { key: "Escape" });
    const go = dialog.getByRole("button", { name: /^Continue/ });
    expect(go).toBeDisabled();
    await act(async () => fireEvent.click(dialog.getByRole("button", { name: "Download as JSON" })));
    expect(dialog.getByText(/Saved to .*Sanctum recovery key\.json/)).toBeInTheDocument();
    await act(async () => fireEvent.click(dialog.getByRole("button", { name: "Copy" })));
    expect(writeText).toHaveBeenCalled();
    fireEvent.click(dialog.getByRole("checkbox", { name: "I saved my recovery key" }));
    await act(async () => fireEvent.click(go));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(await screen.findByRole("region", { name: "Devices" })).toBeInTheDocument();
    expect(screen.getByText("DESKTOP-MOCK (this device)")).toBeInTheDocument();
  });

  it("adds a device with a code, and says who it went to", async () => {
    await native.cloudSignInGoogle();
    await native.devicesStartSync();
    render(<DevicesSection />);
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const target = await screen.findByRole("button", { name: "Add a device" });
    await act(async () => fireEvent.click(target));
    const dialog = within(screen.getByRole("dialog", { name: "Add a device" }));
    expect(dialog.getByRole("heading", { name: DEVICES.offer })).toBeInTheDocument();
    expect(dialog.getByTestId("pair-code").textContent).toBe("482 913");
    expect(dialog.getByText(/^Works once, for [45]:\d\d$/)).toBeInTheDocument();
    await tick(3);
    expect(await dialog.findByText("Sent to LAPTOP. Finish joining on that device.")).toBeInTheDocument();
    expect(dialog.getByRole("heading", { name: DEVICES.sent })).toBeInTheDocument();
    await act(async () => fireEvent.click(dialog.getByRole("button", { name: "Done" })));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("says when the other device typed the code wrong, and offers a new one", async () => {
    await native.cloudSignInGoogle();
    await native.devicesStartSync();
    vi.spyOn(native, "devicesOfferPoll").mockResolvedValue({ state: "wrong", name: "LAPTOP" });
    render(<DevicesSection />);
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const target = await screen.findByRole("button", { name: "Add a device" });
    await act(async () => fireEvent.click(target));
    const dialog = within(screen.getByRole("dialog", { name: "Add a device" }));
    await tick(1);
    expect(await dialog.findByText("The code was typed wrong on LAPTOP. Nothing was sent.")).toBeInTheDocument();
    expect(dialog.queryByText(/^Sent to/)).toBeNull();
    // The code was made a moment ago: New code waits out the 30 seconds, counting down.
    const again = dialog.getByRole("button", { name: /^New code in \d+s$/ });
    expect(again).toBeDisabled();
    await act(async () => void vi.advanceTimersByTime(30_000));
    expect(dialog.getByRole("button", { name: "New code" })).toBeEnabled();
  });

  it("waits 30 seconds after a code before Add a device makes another", async () => {
    await native.cloudSignInGoogle();
    await native.devicesStartSync();
    const offer = vi.spyOn(native, "devicesOffer");
    vi.useFakeTimers({ now: new Date(2026, 11, 3, 9, 0), toFake: ["Date", "setInterval", "clearInterval", "setTimeout", "clearTimeout"] });
    render(<DevicesSection />);
    await act(async () => void vi.advanceTimersByTimeAsync(0));
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Add a device" })));
    const dialog = within(screen.getByRole("dialog", { name: "Add a device" }));
    expect(dialog.getByTestId("pair-code").textContent).toBe("482 913");
    expect(offer).toHaveBeenCalledTimes(1);
    await act(async () => fireEvent.click(dialog.getByRole("button", { name: "Cancel" })));
    // Back in the list, the button counts down the wait, and can't open another code meanwhile.
    const add = screen.getByRole("button", { name: "Add a device in 30s" });
    expect(add).toBeDisabled();
    await act(async () => void vi.advanceTimersByTime(6_000));
    expect(screen.getByRole("button", { name: "Add a device in 24s" })).toBeDisabled();
    await act(async () => void vi.advanceTimersByTime(24_000));
    const ready = screen.getByRole("button", { name: "Add a device" });
    expect(ready).toBeEnabled();
    await act(async () => fireEvent.click(ready));
    expect(offer).toHaveBeenCalledTimes(2);
  });

  it("shows the server's refusal in the dialog as it was said", async () => {
    await native.cloudSignInGoogle();
    await native.devicesStartSync();
    vi.spyOn(native, "devicesOffer").mockRejectedValue("Wait a moment before making another code.");
    render(<DevicesSection />);
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const target = await screen.findByRole("button", { name: "Add a device" });
    await act(async () => fireEvent.click(target));
    const dialog = within(screen.getByRole("dialog", { name: "Add a device" }));
    expect(dialog.getByRole("alert")).toHaveTextContent(/^Wait a moment before making another code\.$/);
    // No code was made, so nothing waits.
    await act(async () => fireEvent.click(dialog.getByRole("button", { name: "Cancel" })));
    expect(screen.getByRole("button", { name: "Add a device" })).toBeEnabled();
  });

  it("opens Add a device as the card first, then what's in it", async () => {
    await native.cloudSignInGoogle();
    await native.devicesStartSync();
    setReducedMotion(false);
    render(<DevicesSection />);
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const target = await screen.findByRole("button", { name: "Add a device" });
    await act(async () => fireEvent.click(target));
    const heading = screen.getByRole("heading", { name: DEVICES.offer });
    const tl = moment("devices-offer-in")!;
    expect(tl).toBeDefined();
    // The content starts hidden and waits for the card's own rise-in before it follows.
    expect(heading.style.opacity).toBe("0");
    expect(tl.getChildren()[0].startTime()).toBeGreaterThan(0);
    finish("devices-offer-in");
    expect(heading.style.opacity).toBe("");
  });

  it("lands Add a device all at once under reduced motion", async () => {
    await native.cloudSignInGoogle();
    await native.devicesStartSync();
    render(<DevicesSection />);
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const target = await screen.findByRole("button", { name: "Add a device" });
    await act(async () => fireEvent.click(target));
    expect(moment("devices-offer-in")!.progress()).toBe(1);
    expect(screen.getByRole("heading", { name: DEVICES.offer }).style.opacity).toBe("");
  });

  it("joins: the code, then the replace screen with this device's counts", async () => {
    await native.cloudSignInGoogle();
    const reload = vi.fn();
    const onClose = vi.fn();
    vi.useFakeTimers({ shouldAdvanceTime: true });
    render(<JoinDialog onClose={onClose} reload={reload} />);
    const field = await screen.findByRole("textbox", { name: "Code" });
    expect(screen.getByRole("heading", { name: DEVICES.code })).toBeInTheDocument();
    // A wrong code says so and stays on the step.
    fireEvent.change(field, { target: { value: "000 000" } });
    await act(async () => fireEvent.keyDown(field, { key: "Enter" }));
    expect(screen.getByRole("alert")).toHaveTextContent("That code didn't work.");
    fireEvent.change(field, { target: { value: "482 913" } });
    await act(async () => fireEvent.click(screen.getByRole("button", { name: /^Continue/ })));
    expect(screen.getByText("Waiting for your other device")).toBeInTheDocument();
    await tick(3);
    const replace = await screen.findByRole("alertdialog", { name: "Replace this device's data" });
    const box = within(replace);
    expect(box.getByRole("heading", { name: DEVICES.join })).toBeInTheDocument();
    expect(box.getByText(/replaced with your synced data from DESK\./)).toBeInTheDocument();
    expect(box.getByTestId("join-counts")).toHaveTextContent(/^Copied today at .+\. This device has no data of its own yet\.$/);
    await act(async () => fireEvent.click(box.getByRole("button", { name: "Replace this device's data" })));
    expect(reload).toHaveBeenCalled();
  });

  it("cancels a join without changing anything", async () => {
    await native.cloudSignInGoogle();
    const onClose = vi.fn();
    render(<JoinDialog recovery onClose={onClose} />);
    const field = await screen.findByRole("textbox", { name: "Recovery key" });
    expect(screen.getByRole("heading", { name: DEVICES.recovery })).toBeInTheDocument();
    fireEvent.change(field, { target: { value: "short" } });
    await act(async () => fireEvent.click(screen.getByRole("button", { name: /^Continue/ })));
    expect(screen.getByRole("alert")).toHaveTextContent("That isn't a recovery key.");
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Cancel" })));
    expect(onClose).toHaveBeenCalled();
  });

  // Fixed 2026-12-03 (was: a wrong key's error sat in the footer beside Cancel and Continue, and
  // was cut off mid-sentence).
  it("shows a wrong key's whole error under the field, not in the footer", async () => {
    await native.cloudSignInGoogle();
    render(<JoinDialog recovery onClose={() => undefined} />);
    const field = await screen.findByRole("textbox", { name: "Recovery key" });
    fireEvent.change(field, { target: { value: "short" } });
    await act(async () => fireEvent.keyDown(field, { key: "Enter" }));
    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent(/^That isn't a recovery key\. It has 52 letters and numbers\.$/);
    expect(alert).toHaveClass("break-words");
    expect(alert).not.toHaveClass("truncate");
    // In the body with the field, so it never shares a row with the buttons.
    expect(alert.parentElement).toBe(field.parentElement);
    expect(alert.closest(".bg-panel-footer")).toBeNull();
    // Typing again clears it.
    fireEvent.change(field, { target: { value: "shorter" } });
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("asks a signed-out device to sign in before the code", async () => {
    render(<JoinDialog onClose={() => undefined} />);
    expect(await screen.findByText("Sign in first, with the account your other device uses.")).toBeInTheDocument();
    // The sign-in step says sign in; the code headline waits for the code step.
    expect(screen.getByRole("heading", { name: ACCOUNT.signIn })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: DEVICES.code })).not.toBeInTheDocument();
    // The same email and password as My Account, or Google.
    expect(screen.getByRole("form", { name: "Email sign-in" })).toBeInTheDocument();
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Sign in with Google" })));
    expect(await screen.findByRole("textbox", { name: "Code" })).toBeInTheDocument();
  });

  it("dates the copy, so an old one shows its age", () => {
    const now = new Date(2026, 11, 1, 18, 0).getTime();
    expect(copiedLine(new Date(2026, 11, 1, 15, 4).getTime(), now)).toBe("Copied today at 3:04 PM");
    expect(copiedLine(new Date(2026, 10, 28, 9, 30).getTime(), now)).toBe("Copied Nov 28 at 9:30 AM");
    expect(copiedLine(new Date(2025, 10, 28, 9, 30).getTime(), now)).toBe("Copied Nov 28, 2025 at 9:30 AM");
  });

  it("words the counts line", () => {
    const none = { routines: 0, todos: 0, trackers: 0, notes: 0, journalDays: 0, sessions: 0 };
    expect(countsLine(none, true)).toBe("This device has no data of its own yet.");
    expect(countsLine({ ...none, routines: 12, todos: 1, journalDays: 64 }, false)).toBe("On this device now: 12 routines, 1 todo, 64 journal days.");
  });
});
