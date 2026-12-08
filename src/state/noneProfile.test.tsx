import { act } from "@testing-library/react";
import { useStore } from "./store";
import { resetMockBackend } from "../lib/mockBackend";
import { native } from "../lib/native";
import { ownProfiles } from "./store/profiles";

const initial = useStore.getState();
beforeEach(() => {
  resetMockBackend();
  useStore.setState(initial, true);
});

const none = async () => (await native.listProfiles()).find((p) => p.fixed)!;

describe("the None profile", () => {
  it("is always there, listed last", async () => {
    expect((await native.listProfiles()).map((p) => [p.name, !!p.fixed])).toEqual([["None", true]]);
    await native.createProfile({ name: "Deep Work" });
    expect((await native.listProfiles()).map((p) => p.name)).toEqual(["Deep Work", "None"]);
  });

  it("can't be deleted, renamed or given apps, but takes a length", async () => {
    const { id } = await none();
    await expect(native.deleteProfile(id)).rejects.toBeTruthy();
    await expect(native.updateProfile(id, { name: "Nothing" })).rejects.toBeTruthy();
    await expect(native.addRule(id, { kind: "launch_app", value: "code.exe" })).rejects.toBeTruthy();
    expect((await native.updateProfile(id, { defaultMinutes: 30 })).defaultMinutes).toBe(30);
    expect((await none()).name).toBe("None");
  });

  it("doesn't count as set up: a new install with only None still sees onboarding", async () => {
    await act(() => useStore.getState().checkOnboarding());
    expect(useStore.getState().onboarding).toBe(true);
    expect(await native.getSetting("onboarded")).not.toBe("1");
  });

  it("starts a seal like any profile", async () => {
    await act(() => useStore.getState().loadProfiles());
    expect(ownProfiles(useStore.getState().profiles)).toEqual([]);
    expect(useStore.getState().selectedProfileId).toBe((await none()).id);
    await act(async () => void (await useStore.getState().enterFocus()));
    expect(useStore.getState().session?.profileName).toBe("None");
  });
});
