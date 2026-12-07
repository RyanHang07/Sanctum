import { actionFor, shortcutLabel, type Action, type KeyLike } from "./shortcuts";
import { TABS } from "../state/appState";

// Mac support, Slice 0 (2026-12-06). A Mac uses Cmd where Windows uses Ctrl, and macOS already
// owns some keys: Ctrl+1–6 switch desktops, Ctrl+K deletes to the end of a line in any text
// field, Cmd+M minimizes, F11 shows the desktop. Sanctum leaves those alone.

const ctrl = (key: string, more: Partial<KeyLike> = {}): KeyLike => ({ key, ctrlKey: true, ...more });
const cmd = (key: string, more: Partial<KeyLike> = {}): KeyLike => ({ key, metaKey: true, ...more });

describe("Windows shortcuts stay as they are", () => {
  it("Ctrl with a tab's key goes to the tab", () => {
    for (const t of TABS) expect(actionFor(ctrl(t.hotkey), "windows"), t.id).toBe(`tab:${t.id}`);
  });

  it("Ctrl K, Ctrl M, Ctrl B, Ctrl Enter and F11", () => {
    expect(actionFor(ctrl("k"), "windows")).toBe("command");
    expect(actionFor(ctrl("m"), "windows")).toBe("compact");
    expect(actionFor(ctrl("b"), "windows")).toBe("sidebar");
    expect(actionFor(ctrl("Enter"), "windows")).toBe("enterFocus");
    expect(actionFor({ key: "F11" }, "windows")).toBe("fullscreen");
  });

  it("the Windows key, Alt, and modified F11 do nothing", () => {
    expect(actionFor(cmd("k"), "windows")).toBeNull();
    expect(actionFor(ctrl("k", { altKey: true }), "windows")).toBeNull();
    expect(actionFor(ctrl("k", { metaKey: true }), "windows")).toBeNull();
    expect(actionFor(ctrl("F11"), "windows")).toBeNull();
    expect(actionFor({ key: "k" }, "windows")).toBeNull();
  });

  it("labels read as they do today", () => {
    const labels: [Action, string][] = [
      ["tab:today", "Ctrl 1"],
      ["tab:journal", "Ctrl 6"],
      ["tab:setup", "Ctrl ,"],
      ["command", "Ctrl K"],
      ["compact", "Ctrl M"],
      ["sidebar", "Ctrl B"],
      ["enterFocus", "Ctrl ↵"],
      ["fullscreen", "F11"],
    ];
    for (const [a, label] of labels) expect(shortcutLabel(a, "windows"), a).toBe(label);
  });
});

describe("Mac shortcuts", () => {
  it("Cmd with a tab's key goes to the tab; Cmd , is Setup, the Mac's Settings key", () => {
    for (const t of TABS) expect(actionFor(cmd(t.hotkey), "mac"), t.id).toBe(`tab:${t.id}`);
    expect(actionFor(cmd(","), "mac")).toBe("tab:setup");
  });

  it("Cmd K, Cmd B and Cmd Enter", () => {
    expect(actionFor(cmd("k"), "mac")).toBe("command");
    expect(actionFor(cmd("b"), "mac")).toBe("sidebar");
    expect(actionFor(cmd("Enter"), "mac")).toBe("enterFocus");
  });

  it("Ctrl does nothing: Ctrl 1–6 are Mission Control's desktops, Ctrl K deletes to the line's end", () => {
    for (const t of TABS) expect(actionFor(ctrl(t.hotkey), "mac"), t.id).toBeNull();
    expect(actionFor(ctrl("k"), "mac")).toBeNull();
    expect(actionFor(ctrl("b"), "mac")).toBeNull();
    expect(actionFor(ctrl("Enter"), "mac")).toBeNull();
  });

  it("Cmd M stays the Mac's Minimize; the compact timer is Shift Cmd M", () => {
    expect(actionFor(cmd("m"), "mac")).toBeNull();
    // With Shift held, a Mac reports the capital letter.
    expect(actionFor(cmd("M", { shiftKey: true }), "mac")).toBe("compact");
    expect(actionFor(cmd("m", { shiftKey: true }), "mac")).toBe("compact");
  });

  it("full screen is Ctrl Cmd F; F11 is the Mac's Show Desktop and does nothing here", () => {
    expect(actionFor(cmd("f", { ctrlKey: true }), "mac")).toBe("fullscreen");
    expect(actionFor({ key: "F11" }, "mac")).toBeNull();
    expect(actionFor(cmd("f"), "mac")).toBeNull();
  });

  it("Cmd with Option, or Cmd with Shift on another key, does nothing", () => {
    expect(actionFor(cmd("k", { altKey: true }), "mac")).toBeNull();
    expect(actionFor(cmd("k", { shiftKey: true }), "mac")).toBeNull();
    expect(actionFor(cmd("1", { altKey: true }), "mac")).toBeNull();
  });

  it("labels use the Mac's symbols, with no spaces and no Ctrl", () => {
    const labels: [Action, string][] = [
      ["tab:today", "⌘1"],
      ["tab:journal", "⌘6"],
      ["tab:setup", "⌘,"],
      ["command", "⌘K"],
      ["compact", "⇧⌘M"],
      ["sidebar", "⌘B"],
      ["enterFocus", "⌘↵"],
      ["fullscreen", "⌃⌘F"],
    ];
    for (const [a, label] of labels) expect(shortcutLabel(a, "mac"), a).toBe(label);
  });

  it("every label a Mac shows does what it says", () => {
    const actions: Action[] = ["command", "compact", "sidebar", "enterFocus", "fullscreen", ...TABS.map((t) => `tab:${t.id}` as const)];
    for (const a of actions) {
      const label = shortcutLabel(a, "mac");
      expect(label, a).not.toMatch(/Ctrl|Cmd|Shift|Alt/);
      // Rebuild the key press from the label and check it lands on the same action.
      const key = label.replace(/[⌘⇧⌃⌥]/g, "").replace("↵", "Enter");
      const press: KeyLike = { key, metaKey: label.includes("⌘"), shiftKey: label.includes("⇧"), ctrlKey: label.includes("⌃"), altKey: label.includes("⌥") };
      expect(actionFor(press, "mac"), a).toBe(a);
    }
  });
});
