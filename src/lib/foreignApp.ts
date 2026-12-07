// A custom app from the other OS (Mac support, Slice 1, 2026-12-07). Distractions and launch
// rules sync, so a list can hold an app this device can't run: its row says where it lives.

import { appOnOs, osOfApp } from "./appId";
import { platform } from "./platform";

/** "On your Mac devices" or "On your Windows devices" for an app that only exists there, else null. */
export function foreignAppNote(id: string): string | null {
  if (appOnOs(id, platform()) !== null) return null;
  const os = osOfApp(id);
  if (os === "mac") return "On your Mac devices";
  if (os === "windows") return "On your Windows devices";
  return null;
}
