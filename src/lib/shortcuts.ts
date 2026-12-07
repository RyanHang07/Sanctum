// The app's keyboard shortcuts on each OS, in one table (Mac support, Slice 0, 2026-12-06):
// which key does what, and how its label reads. A Mac uses Cmd where Windows uses Ctrl, and
// leaves alone the keys macOS already owns: Ctrl+1–6 (Mission Control's desktops), Ctrl+K
// (delete to the end of a line in any text field), Cmd+M (Minimize) and F11 (Show Desktop).
// So on a Mac the compact timer is Shift+Cmd+M and full screen is Ctrl+Cmd+F.

import { platform, type OS } from "./platform";
import { TABS, type TabId } from "../state/appState";

export type Action = "command" | "compact" | "sidebar" | "enterFocus" | "fullscreen" | `tab:${TabId}`;

/** The parts of a KeyboardEvent a shortcut reads. */
export interface KeyLike {
  key: string;
  ctrlKey?: boolean;
  metaKey?: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
}

/** The plain keys both OSes share, under their modifier (Ctrl or Cmd). */
function plain(key: string): Action | null {
  const tab = TABS.find((t) => t.hotkey === key);
  if (tab) return `tab:${tab.id}`;
  if (key === "k") return "command";
  if (key === "b") return "sidebar";
  if (key === "Enter") return "enterFocus";
  return null;
}

/** The action a key press asks for on this OS, or null. */
export function actionFor(e: KeyLike, os: OS = platform()): Action | null {
  // With Shift held a Mac reports the capital letter.
  const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
  if (os === "windows") {
    // As AppShell has done since 2026-11-24: plain F11, and Ctrl without Alt or the Windows key.
    if (key === "F11") return !e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey ? "fullscreen" : null;
    if (!e.ctrlKey || e.altKey || e.metaKey) return null;
    return key === "m" ? "compact" : plain(key);
  }
  if (!e.metaKey || e.altKey) return null;
  if (e.ctrlKey) return !e.shiftKey && key === "f" ? "fullscreen" : null;
  if (e.shiftKey) return key === "m" ? "compact" : null;
  return plain(key);
}

const WINDOWS: Record<Exclude<Action, `tab:${string}`>, string> = {
  command: "Ctrl K",
  compact: "Ctrl M",
  sidebar: "Ctrl B",
  enterFocus: "Ctrl ↵",
  fullscreen: "F11",
};
const MAC: typeof WINDOWS = {
  command: "⌘K",
  compact: "⇧⌘M",
  sidebar: "⌘B",
  enterFocus: "⌘↵",
  fullscreen: "⌃⌘F",
};

/** A note block's move keys (Alt, which a Mac calls Option): "Alt ↑ / Alt ↓", or "⌥↑ / ⌥↓". */
export function moveBlockLabel(os: OS = platform()): string {
  return os === "mac" ? "⌥↑ / ⌥↓" : "Alt ↑ / Alt ↓";
}

/** How a shortcut's label reads on this OS: "Ctrl 1" on Windows, "⌘1" on a Mac. */
export function shortcutLabel(action: Action, os: OS = platform()): string {
  if (action.startsWith("tab:")) {
    const t = TABS.find((x) => `tab:${x.id}` === action)!;
    return os === "mac" ? `⌘${t.hotkey}` : t.key;
  }
  return (os === "mac" ? MAC : WINDOWS)[action as keyof typeof WINDOWS];
}
