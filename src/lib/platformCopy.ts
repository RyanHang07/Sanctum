// Copy that names the OS, in one place (Mac support, Slice 0). Screens read these instead of
// writing "Windows" themselves; platformCopy.test.ts scans the screens to keep it that way.
//
// Windows strings read as they did before 2026-12-06.

import { platform, type OS } from "./platform";

export interface PlatformCopy {
  /** Appearance and Onboarding: light and dark follow the OS. */
  followSystem: string;
  followSystemOn: string;
  followSystemOff: string;
  /** The command bar's entry for it. */
  followCommand: string;
  /** Setup's start-at-login switch. */
  startAtLogin: string;
  /** Onboarding's last line. */
  onboardingDoneSub: string;
  /** The journal's device lock. */
  helloName: string;
  helloBlurb: string;
  unlockWithHello: string;
  helloFailed: string;
  /** Do not disturb when the OS can't do it. */
  dndUnsupported: string;
  /** Protection's install, while the OS asks for approval. */
  protectionWaiting: string;
  protectionApproval: string;
  /** Activity's app lists, as examples. */
  passiveAppsExample: string;
  privateAppsExample: string;
  /** Browser Extension: choosing the extension's folder in Load unpacked's dialog. */
  extensionPickFolder: string;
  /** Browser Extension, with no browser found: the ones that work. */
  extensionBrowsers: string;
  /** The close button's choice that keeps Sanctum running, its line, and where it keeps running (Slice 7). */
  trayKeep: string;
  trayKeepDesc: string;
  trayWhere: string;
  /** The close dialog's button for that choice (2026-12-07: a Mac doesn't minimize to the menu bar). */
  trayKeepButton: string;
  /** Behavior's On login choice that opens no window. */
  trayStart: string;
  /** Under start at login, while the OS waits for approval (a Mac's Login Item; Windows never asks). */
  loginApproval: string;
}

const WINDOWS: PlatformCopy = {
  followSystem: "Follow Windows",
  followSystemOn: "Light or dark as Windows is set, with a theme for each.",
  followSystemOff: "One theme, whatever Windows is set to.",
  followCommand: "Follow Windows' light and dark",
  startAtLogin: "Start with Windows",
  onboardingDoneSub: "Sanctum starts with Windows and opens Today. Change anything in Setup.",
  helloName: "Windows Hello",
  helloBlurb: "Face, fingerprint, or your Windows PIN.",
  unlockWithHello: "Unlock with Windows Hello",
  helloFailed: "Windows Hello didn't confirm it was you.",
  dndUnsupported: "This Windows doesn't allow it",
  protectionWaiting: "Waiting for Windows…",
  protectionApproval: "Asks Windows for approval once.",
  passiveAppsExample: "zoom.exe, teams.exe",
  privateAppsExample: "1password.exe",
  extensionPickFolder: "Choose Load unpacked, then this folder.",
  extensionBrowsers: "Comet, Chrome, Edge, and Brave work",
  trayKeep: "Minimize to tray",
  trayKeepDesc: "Keeps blocking, check-ins, and calendar sync running. Click the tray icon to reopen.",
  trayWhere: "in the tray",
  trayKeepButton: "Minimize",
  trayStart: "Start in tray",
  loginApproval: "Waiting for approval in Settings › Apps › Startup.",
};

const MAC: PlatformCopy = {
  followSystem: "Follow macOS",
  followSystemOn: "Light or dark as macOS is set, with a theme for each.",
  followSystemOff: "One theme, whatever macOS is set to.",
  followCommand: "Follow macOS light and dark",
  startAtLogin: "Open at login",
  onboardingDoneSub: "Sanctum opens at login and starts on Today. Change anything in Setup.",
  helloName: "Touch ID",
  helloBlurb: "Touch ID or your Mac's password.",
  unlockWithHello: "Unlock with Touch ID",
  helloFailed: "Touch ID didn't confirm it was you.",
  dndUnsupported: "Not on a Mac yet",
  protectionWaiting: "Waiting for macOS…",
  protectionApproval: "Asks macOS for approval once.",
  passiveAppsExample: "us.zoom.xos, com.microsoft.teams2",
  privateAppsExample: "com.1password.1password",
  // Application Support is under the hidden Library folder, so the path is pasted in.
  extensionPickFolder: "Choose Load unpacked, press ⇧⌘G, and paste this folder's path.",
  extensionBrowsers: "Comet, Chrome, Edge, Brave, and Arc work",
  trayKeep: "Keep in the menu bar",
  trayKeepDesc: "Keeps blocking, check-ins, and calendar sync running. Click the menu bar icon to reopen.",
  trayWhere: "in the menu bar",
  trayKeepButton: "Keep in menu bar",
  trayStart: "Start in the menu bar",
  loginApproval: "Waiting for approval in System Settings › Login Items.",
};

export function copyFor(os: OS): PlatformCopy {
  return os === "mac" ? MAC : WINDOWS;
}

/** This window's copy. */
export function osCopy(): PlatformCopy {
  return copyFor(platform());
}
