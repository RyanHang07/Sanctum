import { act, fireEvent, render, screen } from "@testing-library/react";
import { MyAccountTab } from "./MyAccount";
import { native } from "../../lib/native";
import { resetMockBackend } from "../../lib/mockBackend";
import { useStore } from "../../state/store";

const initial = useStore.getState();
beforeEach(() => {
  resetMockBackend();
  useStore.setState(initial, true);
});

describe("My Account: leaving sync (reviews E1, E2, E5)", () => {
  it("signing out turns sync off on this device", async () => {
    await native.cloudSignInGoogle();
    await native.devicesStartSync();
    await native.cloudSignOut();
    await native.cloudSignInGoogle();
    const s = await native.devicesStatus();
    expect(s.syncing).toBe(false);
    expect(s.accountSyncs).toBe(true);
  });

  it("deleting the account leaves nothing to resume", async () => {
    await native.cloudSignInGoogle();
    await native.devicesStartSync();
    await native.cloudDeleteAccount();
    await native.cloudSignInGoogle();
    const s = await native.devicesStatus();
    expect([s.syncing, s.accountSyncs, (await native.syncStatus()).needsYou]).toEqual([false, false, null]);
  });

  it("says why signing out waits during a seal", async () => {
    await native.cloudSignInGoogle();
    const profile = await native.createProfile({ name: "Deep Work" });
    await native.startSession(profile.id, 30);
    render(<MyAccountTab />);
    expect(await screen.findByTestId("account-status", {}, { timeout: 5000 })).toHaveTextContent("Signed in");
    await act(async () => fireEvent.click(await screen.findByRole("button", { name: "Sign out" })));
    expect(await screen.findByText("Signing out waits until the seal ends.")).toBeInTheDocument();
    expect((await native.cloudStatus()).signedIn).toBe(true);
  });
});
