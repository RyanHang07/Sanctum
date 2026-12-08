import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { AboutSection, StartOverSection } from "./About";
import { native } from "../../lib/native";
import { Toast } from "../../components/Toast";
import { useStore } from "../../state/store";
import { mockControls, resetMockBackend } from "../../lib/mockBackend";
import pkg from "../../../package.json";

const initial = useStore.getState();

beforeEach(() => {
  resetMockBackend();
  useStore.setState(initial, true);
});

describe("About", () => {
  it("shows the version, checks for updates, and copies diagnostics", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    render(
      <>
        <AboutSection />
        <Toast />
      </>,
    );
    const about = within(screen.getByRole("region", { name: "About" }));
    // The version is package.json's, the one the sidebar shows.
    expect(await about.findByText(`Sanctum ${pkg.version}`)).toBeInTheDocument();
    await act(async () => fireEvent.click(about.getByRole("button", { name: "Check for updates" })));
    expect(about.getByText("You have the latest version.")).toBeInTheDocument();
    await act(async () => fireEvent.click(about.getByRole("button", { name: "Copy diagnostics" })));
    expect(writeText).toHaveBeenCalledWith(`Sanctum ${pkg.version} (mock)`);
    expect(screen.getByRole("status")).toHaveTextContent("Diagnostics copied.");
  });
});

describe("Start over", () => {
  it("stops before erasing if Google can't be reached, and can erase anyway", async () => {
    await native.saveNote({ title: "Keep?", body: "no" });
    mockControls.gcalAccount("you@example.com", true);
    const reload = vi.fn();
    render(<StartOverSection reload={reload} />);
    fireEvent.click(screen.getByRole("button", { name: "Start over" }));
    fireEvent.change(screen.getByLabelText("Type start over to confirm"), { target: { value: "start over" } });
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Erase and start over" })));
    expect(reload).not.toHaveBeenCalled();
    expect(screen.getByText(/Nothing is erased yet/)).toBeInTheDocument();
    expect(await native.listNotes()).toHaveLength(1);
    // Still out of reach: Try again comes back to the same place.
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Try again" })));
    expect(reload).not.toHaveBeenCalled();
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Erase anyway" })));
    expect(reload).toHaveBeenCalledOnce();
    expect(await native.listNotes()).toHaveLength(0);
  });

  it("erases everything after a typed confirmation, then reloads into setup", async () => {
    await native.createProfile({ name: "Deep Work" });
    await native.saveNote({ title: "Keep?", body: "no" });
    const reload = vi.fn();
    render(
      <>
        <StartOverSection reload={reload} />
        <Toast />
      </>,
    );
    const section = within(screen.getByRole("region", { name: "Start over" }));
    // The confirmation folds open: shut at rest, open on Start over.
    const folds = () => section.getAllByTestId("fold");
    expect(folds().every((f) => !f.hasAttribute("data-open"))).toBe(true);
    fireEvent.click(section.getByRole("button", { name: "Start over" }));
    expect(folds().some((f) => f.hasAttribute("data-open"))).toBe(true);
    // Short and scannable: what it erases, what it keeps.
    expect(section.getByText("Erases")).toBeInTheDocument();
    expect(section.getByText("Your account, partner, Protection")).toBeInTheDocument();
    expect(section.getByLabelText("Type start over to confirm")).toHaveFocus();
    const erase = section.getByRole("button", { name: "Erase and start over" });
    expect(erase).toBeDisabled();
    fireEvent.change(section.getByLabelText("Type start over to confirm"), { target: { value: "Start Over" } });
    await act(async () => fireEvent.click(erase));
    expect(reload).toHaveBeenCalledOnce();
    // Only None, which every database has.
    expect((await native.listProfiles()).map((p) => p.name)).toEqual(["None"]);
    expect(await native.listNotes()).toEqual([]);
    // First-run setup shows: nothing marks it done, and dev builds won't reseed.
    expect(await native.getSetting("onboarded")).toBeNull();
    expect(await native.getSetting("dev_seeded")).toBe("1");
  });

  it("waits while sealed", async () => {
    act(() => useStore.getState().setAppState("sealed"));
    render(<StartOverSection reload={vi.fn()} />);
    expect(screen.getByRole("button", { name: "Waits until the seal ends" })).toBeDisabled();
  });
});
