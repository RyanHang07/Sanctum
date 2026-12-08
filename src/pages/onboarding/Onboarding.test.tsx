import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { Onboarding } from "./Onboarding";
import { useStore } from "../../state/store";
import { resetMockBackend } from "../../lib/mockBackend";
import { native } from "../../lib/native";
import { useTheme } from "../../state/theme";
import { ONBOARDING } from "../headlines";
import { AWAY_MINUTES, GOAL_MINUTES } from "../setup/options";
import { minutes } from "../../lib/time";
import { finish, moment, setReducedMotion } from "../../test/motion";

const initial = useStore.getState();

beforeEach(() => {
  resetMockBackend();
  useStore.setState(initial, true);
});

const next = () => act(async () => fireEvent.click(screen.getByRole("button", { name: /Continue|Start using Sanctum/ })));

describe("Onboarding", () => {
  it("opens on a first run only", async () => {
    await act(() => useStore.getState().checkOnboarding());
    expect(useStore.getState().onboarding).toBe(true);

    useStore.setState({ onboarding: false });
    await native.createProfile({ name: "Deep Work" });
    await native.setSetting("onboarded", "");
    await act(() => useStore.getState().checkOnboarding());
    expect(useStore.getState().onboarding).toBe(false);
    expect(await native.getSetting("onboarded")).toBe("1");
  });

  it("walks the eight steps, creates the picked profiles, and flags distractions", async () => {
    await act(() => useStore.getState().loadSettings());
    await act(() => useTheme.getState().load());
    useStore.setState({ onboarding: true });
    render(<Onboarding />);
    expect(screen.getByText("Step 1 of 8 · Welcome")).toBeInTheDocument();
    fireEvent.change(screen.getByPlaceholderText("Optional"), { target: { value: "Ryan" } });
    await next();

    // Profiles: Interview Prep starts with its sample work; clear Study entirely.
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Define Interview Prep.");
    expect(screen.getByRole("checkbox", { name: "DSA practice" })).toHaveAttribute("aria-checked", "true");
    expect(screen.getByText(/LeetCode/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("checkbox", { name: "Mock interviews" }));
    fireEvent.click(screen.getByRole("tab", { name: "Study" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Reading & courses" }));
    expect(screen.getByText("Nothing yet")).toBeInTheDocument();
    await next();

    // Distractions: the common four start picked; drop TikTok, add Reddit and a keyword.
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Name your distractions.");
    expect(screen.getByRole("checkbox", { name: "Discord" })).toHaveAttribute("aria-checked", "true");
    fireEvent.click(screen.getByRole("checkbox", { name: "TikTok" }));
    const field = screen.getByLabelText("Add a site, link, or keyword");
    fireEvent.change(field, { target: { value: "reddit.com" } });
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.change(field, { target: { value: "shorts" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(screen.getByText("Also: reddit.com, shorts")).toBeInTheDocument();
    await next();

    // Goals: the same lists Setup offers, and Activity's word for away.
    const goals = within(screen.getByRole("radiogroup", { name: "Daily focus goal" })).getAllByRole("radio");
    expect(goals.map((r) => r.textContent)).toEqual(GOAL_MINUTES.map(minutes));
    const away = within(screen.getByRole("radiogroup", { name: "Count you as away after" })).getAllByRole("radio");
    expect(away.map((r) => r.textContent)).toEqual(AWAY_MINUTES.map((m) => `${m} min`));
    expect(screen.queryByText(/idle/i)).toBeNull();
    fireEvent.click(within(screen.getByRole("radiogroup", { name: "Daily focus goal" })).getByRole("radio", { name: "1h 30m" }));
    // A picked chip shows it with the full accent border, not only a tint.
    const picked = within(screen.getByRole("radiogroup", { name: "Daily focus goal" })).getByRole("radio", { name: "1h 30m" });
    expect(picked.className).toMatch(/(^|\s)border-sealed(\s|$)/);
    expect(picked.className).not.toContain("border-sealed-line");
    fireEvent.click(screen.getByRole("button", { name: "Sun" }));
    await next();

    // Look: following Windows, pick the theme for the mode it's in.
    const look = screen.getByRole("radiogroup", { name: /^Theme in (dark|light) mode$/ });
    const first = within(look).getAllByRole("radio")[1]!;
    await act(async () => fireEvent.click(first));
    expect(first).toHaveAttribute("aria-checked", "true");
    expect(document.documentElement.dataset.theme).toBe(useTheme.getState().theme.id);
    await next();

    // Calendar: the sub line names the focus design, not the stored tag, and a sample Week card
    // shows a focus event sealing the first profile picked (Interview Prep, kept above).
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe(ONBOARDING.calendar);
    expect(screen.getByText(/focus profile in Week/)).not.toHaveTextContent("#focus");
    expect(screen.queryByText(/#focus/)).toBeNull();
    const sample = screen.getByTestId("sample-focus-event");
    expect(sample).toHaveAttribute("aria-hidden", "true");
    expect(sample.querySelector("[data-event-mark]")).not.toBeNull();
    expect(sample).toHaveTextContent("Deep work");
    expect(sample).toHaveTextContent("2:00p · Interview Prep");
    expect(sample.className).not.toMatch(/border-l-|hover:/);
    expect(within(sample).queryByRole("button")).toBeNull();
    // Calendar and Browser can be skipped.
    expect(screen.getByRole("button", { name: "Connect Google Calendar" })).toBeInTheDocument();
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Skip" })));
    expect(await screen.findByRole("region", { name: "Browser Extension" })).toBeInTheDocument();
    await next();

    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe(ONBOARDING.done);
    expect(screen.getByText(/Discord, YouTube, Instagram, reddit.com, shorts/)).toBeInTheDocument();
    await next();

    const profiles = await native.listProfiles();
    expect(profiles.map((p) => p.name)).toEqual(["Interview Prep", "Deep Work", "Light Work", "None"]);
    expect(profiles[0]!.workTypes).toContain("Mock interviews");
    const flags = (await native.listDistractions()).map((d) => `${d.kind}:${d.value}`);
    expect(flags).toEqual(expect.arrayContaining(["app:discord.exe", "site:reddit.com", "keyword:shorts"]));
    expect(flags.some((f) => f.includes("tiktok"))).toBe(false);
    expect(await native.getSetting("daily_goal_min")).toBe("90");
    expect(await native.getSetting("rest_days_mask")).toBe("1");
    expect(await native.getSetting("display_name")).toBe("Ryan");
    expect(await native.getSetting("onboarded")).toBe("1");
    expect(useStore.getState().onboarding).toBe(false);
    expect(useStore.getState().profiles).toHaveLength(4);
    expect(useStore.getState().distractions.length).toBe(flags.length);
  });

  it("titles every step with one sentence from ONBOARDING", async () => {
    await act(() => useStore.getState().loadSettings());
    render(<Onboarding />);
    const want = [
      ONBOARDING.welcome,
      ONBOARDING.profile("Interview Prep"),
      ONBOARDING.distractions,
      ONBOARDING.goal,
      ONBOARDING.look,
      ONBOARDING.calendar,
      ONBOARDING.browser,
      ONBOARDING.done,
    ];
    for (const [i, title] of want.entries()) {
      const h = screen.getByRole("heading", { level: 1 });
      expect(h.textContent).toBe(title);
      expect(h.querySelector("em")).toBeNull();
      if (i < want.length - 1) await next();
    }
  });

  it("shows the sample focus event with the first profile that has work picked", async () => {
    render(<Onboarding />);
    await next();
    // Clear Interview Prep, so Deep Work is the first profile Sanctum will make.
    for (const box of screen.getAllByRole("checkbox")) if (box.getAttribute("aria-checked") === "true") fireEvent.click(box);
    for (let i = 0; i < 4; i++) await next();
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe(ONBOARDING.calendar);
    expect(screen.getByTestId("sample-focus-event")).toHaveTextContent("2:00p · Deep Work");
  });

  it("switches profiles with the shared segmented tabs, each tied to the work panel", async () => {
    render(<Onboarding />);
    await next();
    const tabs = within(screen.getByRole("tablist", { name: "Profiles" })).getAllByRole("tab");
    expect(tabs[0]).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tabpanel")).toHaveAttribute("aria-labelledby", tabs[0]!.id);
    fireEvent.keyDown(tabs[0]!, { key: "ArrowRight" });
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe(ONBOARDING.profile(tabs[1]!.textContent!));
    expect(screen.getByRole("tab", { name: tabs[1]!.textContent! })).toHaveAttribute("aria-selected", "true");
  });

  it("settles each new step in, and shows it at once under reduced motion", async () => {
    render(<Onboarding />);
    const body = document.querySelector<HTMLElement>("[data-step-body]")!;
    await next();
    expect(body.style.opacity).toBe("1");

    setReducedMotion(false);
    await next();
    const tl = moment("onboarding-step")!;
    expect(tl).toBeDefined();
    tl.progress(0.01);
    expect(Number(body.style.opacity)).toBeLessThan(1);
    finish(tl);
    expect(body.style.opacity).toBe("1");
  });
});

describe("Onboarding's last step (H1)", () => {
  async function toLast() {
    useStore.setState({ onboarding: true });
    render(<Onboarding />);
    // Step through to the end (Skip-able steps are just continued).
    for (let i = 0; i < 7; i++) await next();
    expect(screen.getByRole("button", { name: /Start using Sanctum/ })).toBeInTheDocument();
  }

  it("finishes once when Enter and the button both fire", async () => {
    await toLast();
    const create = vi.spyOn(native, "createProfile");
    await act(async () => {
      fireEvent.keyDown(window, { key: "Enter" });
      fireEvent.click(screen.getByRole("button", { name: /Start using Sanctum/ }));
      fireEvent.keyDown(window, { key: "Enter" });
    });
    const names = create.mock.calls.map((c) => c[0].name);
    expect(names.length).toBeGreaterThan(0);
    expect(new Set(names).size).toBe(names.length);
    expect((await native.listProfiles()).filter((p) => !p.fixed).length).toBe(names.length);
    create.mockRestore();
  });

  it("says why when finishing fails, and stays to try again", async () => {
    await toLast();
    const list = vi.spyOn(native, "listProfiles").mockRejectedValueOnce("The database is busy.");
    await act(async () => fireEvent.click(screen.getByRole("button", { name: /Start using Sanctum/ })));
    expect(screen.getByRole("alert")).toHaveTextContent("The database is busy.");
    expect(useStore.getState().onboarding).toBe(true);
    expect(screen.getByRole("button", { name: /Start using Sanctum/ })).toBeEnabled();
    list.mockRestore();
  });
});
