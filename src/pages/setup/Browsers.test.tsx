import { act, render, screen, within } from "@testing-library/react";
import { BrowsersSection } from "./Browsers";
import { mockControls, resetMockBackend } from "../../lib/mockBackend";
import { setPlatform } from "../../lib/platform";

// Mac support, Slice 5 (2026-12-07): the Mac's browsers by bundle id, and Safari, which can't
// run the extension and stays hidden during a seal.

async function renderSection() {
  render(<BrowsersSection titled />);
  return within(await screen.findByRole("region", { name: "Browser Extension" }));
}

const SAFARI_TEXT = "Safari can't run Sanctum's extension yet. During a seal it stays hidden.";

beforeEach(() => resetMockBackend());
afterEach(() => setPlatform("windows"));

describe("Browser Extension on a Mac", () => {
  beforeEach(() => setPlatform("mac"));

  it("lists the Mac's browsers by name, with Safari last", async () => {
    const section = await renderSection();
    expect(section.getByText("Chrome")).toBeInTheDocument();
    expect(section.getByText("Arc")).toBeInTheDocument();
    expect(section.getByText("Safari")).toBeInTheDocument();
    expect(section.queryByText("Edge")).toBeNull(); // not installed
    expect(section.getByText("For focus, use Chrome, Edge, Brave, Arc, or Comet.")).toBeInTheDocument();
  });

  it("Safari says it can't run the extension, with no restart or load step", async () => {
    const section = await renderSection();
    expect(section.getByText(SAFARI_TEXT)).toBeInTheDocument();
    // Arc is registered but not loaded; nothing is waiting on a restart.
    expect(section.queryByText("Restart Sanctum to finish setup.")).toBeNull();
    expect(section.getAllByText("Extension not loaded.")).toHaveLength(1);
    const safari = section.getByText(SAFARI_TEXT).closest("div")!;
    expect(safari).toHaveTextContent("Not supported");
    expect(safari.querySelector("[data-tone]")).toHaveAttribute("data-tone", "off");
  });

  it("the extension folder is picked by path in the Mac's file dialog", async () => {
    mockControls.extension("com.google.chrome", { connected: false });
    const section = await renderSection();
    expect(section.getByText("Choose Load unpacked, press ⇧⌘G, and paste this folder's path.")).toBeInTheDocument();
    expect(section.getByTestId("extension-dir")).toHaveTextContent("Application Support");
  });

  it("held Safari shows as held", async () => {
    const section = await renderSection();
    await act(async () => mockControls.extension("com.apple.safari", { missing: true }));
    const text = await section.findByText("Safari can't run Sanctum's extension yet. Its windows stay hidden.");
    const row = text.closest("div")!;
    expect(row.querySelector("[data-tone]")).toHaveAttribute("data-tone", "attention");
    expect(row).toHaveTextContent("Not connected");
  });
});

describe("Browser Extension on Windows", () => {
  it("has no Safari row and reads as before", async () => {
    const section = await renderSection();
    expect(section.queryByText("Safari")).toBeNull();
    expect(section.queryByText(/Safari/)).toBeNull();
    expect(section.queryByText(/For focus, use/)).toBeNull();
    expect(section.getByText("Comet")).toBeInTheDocument();
    expect(section.getAllByText("Extension not loaded.")).toHaveLength(2);
    expect(section.getByText("Choose Load unpacked, then this folder.")).toBeInTheDocument();
    expect(section.getByTestId("extension-dir")).toHaveTextContent("C:\\Mock\\Sanctum\\extension");
  });
});
