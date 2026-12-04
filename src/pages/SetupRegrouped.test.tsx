import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { Setup } from "./Setup";
import { commandsFor } from "../components/CommandBar";
import { buttonClass } from "../components/Button";
import { useStore } from "../state/store";
import { mockControls, resetMockBackend } from "../lib/mockBackend";
import { native } from "../lib/native";
import { JoinDialog } from "./setup/JoinDialog";
import { MOVED, SETUP_TABS } from "./setup/tabs";

// Setup's list as regrouped for sync (phase 2.5, decided 2026-12-01).

const initial = useStore.getState();

beforeEach(() => {
  resetMockBackend();
  useStore.setState(initial, true);
});

async function renderSetup() {
  const view = render(<Setup />);
  await act(async () => void (await new Promise((r) => setTimeout(r, 0))));
  return view;
}

const openTab = (name: string) => act(async () => fireEvent.click(screen.getByRole("tab", { name })));

describe("Setup, regrouped", () => {
  it("puts My Account on top with no header, then four groups of fewer tabs", async () => {
    await renderSetup();
    const nav = screen.getByRole("navigation", { name: "Setup sections" });
    expect(within(nav).getAllByRole("tab").map((t) => t.getAttribute("aria-label"))).toEqual([
      "My Account",
      "Profiles",
      "Distractions",
      "Goals",
      "Blocking",
      "Partner",
      "Trackers",
      "Activity",
      "Appearance",
      "Behavior",
    ]);
    expect(Array.from(nav.querySelectorAll(".label")).map((h) => h.textContent)).toEqual(["Focus", "Protection", "Tracking", "App"]);
  });

  it("holds each folded section in its new tab", async () => {
    await renderSetup();
    const holds: [string, string[]][] = [
      // This device shows once signed in (2026-12-03).
      ["My Account", ["Google Calendar", "Your Data", "Danger Zone"]],
      ["Goals", ["Goal and streak", "Today"]],
      ["Blocking", ["App Guard", "Browser Extension"]],
      ["Appearance", ["Theme", "Sounds"]],
      ["Behavior", ["Behavior", "Do not disturb", "About"]],
    ];
    for (const [tab, regions] of holds) {
      await openTab(tab);
      for (const r of regions) expect(await screen.findByRole("region", { name: r })).toBeInTheDocument();
    }
    // The Tomorrow rows moved to Goals, and left Behavior.
    await openTab("Goals");
    expect(screen.getByRole("switch", { name: "Tomorrow on Today" })).toBeInTheDocument();
    await openTab("Behavior");
    expect(screen.queryByRole("switch", { name: "Tomorrow on Today" })).toBeNull();
  });

  it("opens a link to a folded section on the tab that holds it", async () => {
    await renderSetup();
    await act(async () => useStore.getState().openSetup("calendar"));
    expect(screen.getByRole("tab", { name: "My Account" })).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByRole("region", { name: "Google Calendar" })).toBeInTheDocument();
    await act(async () => useStore.getState().openSetup("browser"));
    expect(screen.getByRole("tab", { name: "Blocking" })).toHaveAttribute("aria-selected", "true");
    await act(async () => useStore.getState().openSetup("sounds"));
    expect(screen.getByRole("tab", { name: "Appearance" })).toHaveAttribute("aria-selected", "true");
  });

  it("signs in and out on My Account, with Delete account at its end", async () => {
    await renderSetup();
    await openTab("My Account");
    expect(await screen.findByText(/^Not signed in\./)).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Delete account" })).toBeNull();
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Sign in with Google" })));
    expect(await screen.findByTestId("account-status")).toHaveTextContent(/^Signed in as .+\.$/);
    // Delete account has a section of its own; the Danger Zone keeps only Start over.
    const del = await screen.findByRole("region", { name: "Delete account" });
    expect(within(del).getByRole("button", { name: "Delete account" })).toBeInTheDocument();
    expect(within(screen.getByRole("region", { name: "Danger Zone" })).queryByRole("button", { name: "Delete account" })).toBeNull();
    // No picture anywhere on the page.
    expect(screen.getByRole("tabpanel").querySelector("img")).toBeNull();
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Sign out" })));
    expect(await screen.findByText(/^Not signed in\./)).toBeInTheDocument();
  });

  it("sends every signed-out sign-in link to My Account", async () => {
    await renderSetup();
    // Partner points there instead of signing in itself.
    await openTab("Partner");
    // Titled Partner, so it isn't confused with My Account's Account.
    expect(await screen.findByRole("region", { name: "Partner" })).toBeInTheDocument();
    expect(screen.queryByRole("form", { name: "Email sign-in" })).toBeNull();
    await act(async () => fireEvent.click(await screen.findByRole("button", { name: "Go to My Account" })));
    expect(screen.getByRole("tab", { name: "My Account" })).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByRole("button", { name: "Sign in with email" })).toBeInTheDocument();
    // This device waits for a sign-in: the sign-in is right here, with nothing repeating it (2026-12-03).
    expect(screen.queryByRole("region", { name: "This device" })).toBeNull();
    expect(screen.queryByText("Sign in first")).toBeNull();
    // Both ways in wear the primary style, as the dialog's Sign in does (2026-12-03).
    const primary = buttonClass("primary", "sm");
    expect(screen.getByRole("button", { name: "Sign in with email" })).toHaveClass(primary, { exact: true });
    expect(screen.getByRole("button", { name: "Sign in with Google" })).toHaveClass(primary, { exact: true });
  });

  it("signs in by email inside the join dialog", async () => {
    await native.cloudSignUp("me@example.com", "a long password");
    await native.cloudConfirm("me@example.com", mockControls.emailedCode("me@example.com")!);
    await native.cloudSignOut();
    render(<JoinDialog onClose={() => undefined} reload={() => undefined} />);
    const form = await screen.findByRole("form", { name: "Email sign-in" });
    fireEvent.change(within(form).getByLabelText("Email"), { target: { value: "me@example.com" } });
    fireEvent.change(within(form).getByLabelText("Password"), { target: { value: "a long password" } });
    // The dialog's primary button submits the form from the footer (2026-12-03).
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Sign in" })));
    // Signed in, the dialog moves on to the code.
    expect(await screen.findByLabelText("Code")).toBeInTheDocument();
  });

  it("names the command bar's Setup entries as the list does", () => {
    const setup = commandsFor("").filter((c) => c.group === "Setup").map((c) => c.label);
    expect(setup).toEqual(SETUP_TABS.map((t) => `Setup › ${t.label}`));
  });

  it("folds every moved section into a tab that exists", () => {
    const ids = new Set(SETUP_TABS.map((t) => t.id));
    for (const to of Object.values(MOVED)) expect(ids.has(to!)).toBe(true);
    for (const from of Object.keys(MOVED)) expect(ids.has(from as never)).toBe(false);
  });
});
