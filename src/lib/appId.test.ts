import { setPlatform } from "./platform";
import { appName, appOnOs, isCatalogMacId, normalizeApp, osOfApp, sameApp } from "./appId";
import { distractionLabel, exeList, guessDistraction, ruleLabel } from "./rules";
import { temptedLabel } from "./stats";
import { appLabel } from "../pages/stats/parts";
import { ruleKindOf } from "../pages/setup/ActivityRules";
import catalog from "../data/catalog.json";

// Mac support, Slice 1 (2026-12-07). The same cases as appid.rs, so the window and the app
// agree on what an app is.

describe("app ids", () => {
  it("exe names are Windows, bundle ids are a Mac, .exe wins", () => {
    expect(osOfApp("discord.exe")).toBe("windows");
    expect(osOfApp("com.hnc.discord")).toBe("mac");
    expect(osOfApp("notion.id")).toBe("mac");
    expect(osOfApp("io.gitlab.librewolf-community")).toBe("mac");
    expect(osOfApp("com.example.my_app")).toBe("mac");
    expect(osOfApp("com.example.exe")).toBe("windows");
  });

  it("anything else isn't an app", () => {
    for (const id of ["", ".exe", "discord", "com", ".com.x", "com.x.", "com..x", "com.hnc discord", "c:\\apps\\a.exe", "apps/a.exe", "com.hnc.Discord", "über.app.x", `com.${"a".repeat(260)}`]) {
      expect(osOfApp(id), id).toBeNull();
    }
  });

  it("normalizing trims and folds case", () => {
    expect(normalizeApp("  Discord.EXE ")).toBe("discord.exe");
    expect(normalizeApp("com.hnc.Discord")).toBe("com.hnc.discord");
    expect(normalizeApp("C:\\Apps\\a.exe")).toBeNull();
    expect(normalizeApp("not an app")).toBeNull();
  });

  it("the catalog links an app's names on both OSes", () => {
    expect(sameApp("discord.exe", "com.hnc.discord")).toBe(true);
    expect(sameApp("com.microsoft.vscode", "code.exe")).toBe(true);
    expect(sameApp("custom.exe", "custom.exe")).toBe(true);
    expect(sameApp("discord.exe", "com.valvesoftware.steam")).toBe(false);
    expect(appOnOs("discord.exe", "mac")).toBe("com.hnc.discord");
    expect(appOnOs("com.hnc.discord", "windows")).toBe("discord.exe");
    expect(appOnOs("custom.exe", "windows")).toBe("custom.exe");
    expect(appOnOs("custom.exe", "mac")).toBeNull();
    expect(appOnOs("com.example.custom", "windows")).toBeNull();
    expect(isCatalogMacId("us.zoom.xos")).toBe(true);
    expect(isCatalogMacId("com.example.custom")).toBe(false);
  });

  it("every catalog app has a valid name on both OSes", () => {
    for (const [key, it] of Object.entries(catalog.items) as [string, { app?: string; apps?: string[]; macApp?: string; macApps?: string[] }][]) {
      const exes = [it.app, ...(it.apps ?? [])].filter(Boolean) as string[];
      const macs = [it.macApp, ...(it.macApps ?? [])].filter(Boolean) as string[];
      expect(exes.length, key).toBe(macs.length);
      for (const e of exes) expect(osOfApp(e), `${key} ${e}`).toBe("windows");
      for (const m of macs) expect(osOfApp(m), `${key} ${m}`).toBe("mac");
    }
  });

  it("names read as names", () => {
    expect(appName("code.exe")).toBe("VS Code");
    expect(appName("com.microsoft.vscode")).toBe("VS Code");
    expect(appName("com.hnc.discord")).toBe("Discord");
    expect(appName("obsidian.exe")).toBe("Obsidian");
    expect(appName("com.example.focusapp")).toBe("Focusapp");
  });
});

describe("the window's app helpers take Mac ids", () => {
  it("typed bundle ids are apps only when the catalog knows them", () => {
    expect(guessDistraction("com.hnc.Discord")).toBe("app");
    expect(guessDistraction("notion.id")).toBe("app");
    expect(guessDistraction("com.example.focusapp")).toBe("site");
    expect(guessDistraction("Discord.exe")).toBe("app");
  });

  it("app lists keep this OS's names and catalog apps, so Windows reads them as before", () => {
    const text = "Zoom.exe, us.zoom.xos; com.1password.1password\nnotes.txt, C:\\x.exe, zoom.exe, custom.exe";
    expect(exeList(text)).toEqual(["zoom.exe", "us.zoom.xos", "custom.exe"]);
    setPlatform("mac");
    expect(exeList(text)).toEqual(["zoom.exe", "us.zoom.xos", "com.1password.1password", "notes.txt"]);
    setPlatform("windows");
  });

  it("labels for a Mac app", () => {
    expect(distractionLabel({ kind: "app", value: "com.hnc.discord", label: null })).toBe("Discord");
    expect(distractionLabel({ kind: "app", value: "discord.exe", label: null })).toBe("Discord");
    expect(ruleLabel({ id: 1, profileId: 1, kind: "launch_app", value: "com.microsoft.vscode", label: null, path: null })).toBe("VS Code");
    expect(temptedLabel("com.hnc.discord")).toBe("Discord");
    expect(temptedLabel("youtube.com")).toBe("youtube.com");
    expect(appLabel("com.hnc.discord")).toBe("Discord");
    expect(appLabel("discord.exe")).toBe("discord");
    // A site and a custom Mac app look alike: only a caller that knows it's an app names it.
    expect(appLabel("youtube.com")).toBe("youtube.com");
    expect(appLabel("com.example.focusapp")).toBe("com.example.focusapp");
    expect(appLabel("com.example.focusapp", true)).toBe("Focusapp");
  });

  it("an Activity rule can name a catalog Mac app; other reverse-DNS text stays a site", () => {
    expect(ruleKindOf("com.hnc.Discord")).toEqual({ matchKind: "exe", pattern: "com.hnc.discord" });
    expect(ruleKindOf("example.com")).toEqual({ matchKind: "domain", pattern: "example.com" });
  });
});
