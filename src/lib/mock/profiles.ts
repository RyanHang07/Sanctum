/** Profiles and their rules, the Distractions list, installed apps and launching a profile. */
import type { InstalledApp, LaunchReport, NewRule, Profile, ProfileDraft, ProfilePatch, Rule } from "../types";
import { guessDistraction, normalizeAllow, normalizeDomain } from "../rules";
import { catalogDistractions } from "../catalog";
import type { Distraction, DistractionSuggestion, NewDistraction } from "../types";
import { state, clone } from "./state";
import { platform } from "../platform";

export const DURATIONS = [15, 30, 45, 60, 75, 90, 105, 120];

const SAMPLE_APPS: InstalledApp[] = [
  { name: "Discord", exe: "discord.exe", launch: "C:\\Mock\\Discord.lnk", running: true },
  { name: "League of Legends", exe: "leagueclient.exe", launch: "C:\\Riot Games\\LeagueClient.exe", running: true },
  { name: "Notion", exe: "notion.exe", launch: "C:\\Mock\\Notion.lnk", running: false },
  { name: "Spotify", exe: "spotify.exe", launch: "C:\\Mock\\Spotify.lnk", running: false },
  { name: "Steam", exe: "steam.exe", launch: "C:\\Mock\\Steam.lnk", running: false },
  { name: "Visual Studio Code", exe: "code.exe", launch: "C:\\Mock\\Visual Studio Code.lnk", running: true },
  { name: "Zoom", exe: "zoom.exe", launch: "C:\\Mock\\Zoom.lnk", running: false },
];
/** A Mac lists bundle ids (the app picker in Activity). */
const MAC_SAMPLE_APPS: InstalledApp[] = [
  { name: "Discord", exe: "com.hnc.discord", launch: "/Applications/Discord.app", running: true },
  { name: "Obsidian", exe: "md.obsidian", launch: "/Applications/Obsidian.app", running: false },
  { name: "Visual Studio Code", exe: "com.microsoft.vscode", launch: "/Applications/Visual Studio Code.app", running: true },
];

function notNone(p: Profile, what: string) {
  if (p.fixed) throw `None can't be ${what}.`;
}

export function find(id: number): Profile {
  const p = state.profiles.find((x) => x.id === id);
  if (!p) throw "That profile no longer exists.";
  return p;
}

function normalizeRule(r: NewRule): NewRule {
  const raw = r.value.trim();
  if (!raw) throw "A rule needs a value.";
  let value = raw;
  if ((r.kind as string) === "app" || (r.kind as string) === "domain" || (r.kind as string) === "title") {
    throw "Seals live in Distractions now, for every profile.";
  }
  if (r.kind === "launch_app") {
    value = raw.toLowerCase();
    if (!value.endsWith(".exe")) throw `${raw} is not an app name.`;
  } else if (r.kind === "launch_url" && !/^https?:\/\/.+\..+/i.test(raw)) {
    throw `${raw} is not a URL.`;
  }
  return { ...r, value };
}

function addRuleTo(p: Profile, rule: NewRule) {
  const r = normalizeRule(rule);
  if (p.rules.some((x) => x.kind === r.kind && x.value === r.value)) return;
  const full: Rule = { id: state.nextId++, profileId: p.id, kind: r.kind, value: r.value, label: r.label ?? null, path: r.path ?? null };
  p.rules.push(full);
}

function uniqueName(base: string): string {
  const b = base.trim() || "New profile";
  const taken = (n: string) => state.profiles.some((p) => p.name.toLowerCase() === n.toLowerCase());
  if (!taken(b)) return b;
  for (let i = 2; ; i++) if (!taken(`${b} ${i}`)) return `${b} ${i}`;
}

export const profileHandlers: Record<string, (a: any) => unknown> = {
  list_profiles: () => clone([...state.profiles.filter((p) => !p.fixed), ...state.profiles.filter((p) => p.fixed)]),
  create_profile: ({ draft }: { draft: ProfileDraft }) => {
    const minutes = draft.defaultMinutes ?? 60;
    if (!DURATIONS.includes(minutes)) throw "Focus length must be 15 minutes to 2 hours, in 15-minute steps.";
    const p: Profile = {
      id: state.nextId++,
      name: uniqueName(draft.name),
      defaultMinutes: minutes,
      workTypes: draft.workTypes ?? [],
      createdAt: Date.now(),
      rules: [],
    };
    (draft.rules ?? []).forEach((r) => addRuleTo(p, r));
    state.profiles.push(p);
    return clone(p);
  },
  update_profile: ({ id, patch }: { id: number; patch: ProfilePatch }) => {
    const p = find(id);
    if (patch.name !== undefined) {
      const name = patch.name.trim();
      if (name !== p.name) notNone(p, "renamed");
      if (!name) throw "A profile needs a name.";
      if (state.profiles.some((x) => x.id !== id && x.name.toLowerCase() === name.toLowerCase()))
        throw `Another profile is already named ${name}.`;
      p.name = name;
    }
    if (patch.defaultMinutes !== undefined) {
      if (!DURATIONS.includes(patch.defaultMinutes)) throw "Focus length must be 15 minutes to 2 hours, in 15-minute steps.";
      p.defaultMinutes = patch.defaultMinutes;
    }
    return clone(p);
  },
  delete_profile: ({ id }) => {
    notNone(find(id), "deleted");
    state.profiles = state.profiles.filter((p) => p.id !== id);
  },
  add_rule: ({ profileId, rule }: { profileId: number; rule: NewRule }) => {
    const p = find(profileId);
    notNone(p, "given apps or sites to open");
    addRuleTo(p, rule);
    return clone(p);
  },
  remove_rule: ({ ruleId }) => {
    const p = state.profiles.find((x) => x.rules.some((r) => r.id === ruleId));
    if (!p) throw "That profile no longer exists.";
    p.rules = p.rules.filter((r) => r.id !== ruleId);
    return clone(p);
  },
  list_distractions: () => clone(state.distractions),
  add_distraction: ({ item }: { item: NewDistraction }) => {
    const raw = item.value.trim();
    const kind = item.kind === "auto" ? guessDistraction(raw) : item.kind;
    if (!kind) throw "Type an app, a site or link, or a keyword.";
    let value = raw.toLowerCase();
    if (kind === "app" && !value.endsWith(".exe")) throw `${raw} is not an app name.`;
    if (kind === "site") {
      const d = normalizeDomain(raw);
      if (!d) throw `${raw} is not a site or link.`;
      value = d;
    }
    if (kind === "keyword" && value.length < 3) throw "A keyword needs at least 3 characters.";
    const hit = state.distractions.find((d) => d.kind === kind && d.value === value);
    if (hit) hit.label = item.label ?? hit.label;
    else state.distractions.push({ id: state.nextId++, kind, value, label: item.label ?? null, path: item.path ?? null, allow: [] });
    state.distractions.sort((a, b) => a.kind.localeCompare(b.kind) || (a.label ?? a.value).localeCompare(b.label ?? b.value));
    return clone(state.distractions);
  },
  remove_distraction: ({ id }: { id: number }) => {
    if (state.session) throw "Distractions can't be loosened while you're sealed.";
    state.distractions = state.distractions.filter((d) => d.id !== id);
    return clone(state.distractions);
  },
  add_distraction_allow: ({ id, prefix }: { id: number; prefix: string }) => {
    if (state.session) throw "Distractions can't be loosened while you're sealed.";
    const d = state.distractions.find((x) => x.id === id);
    if (!d) throw "That distraction is gone.";
    if (d.kind !== "site") throw "Only sites can keep pages open.";
    const s = normalizeAllow(d.value, prefix);
    if (!s) throw `${prefix.trim()} is not a page on ${d.value}.`;
    if (!d.allow.some((a) => a.prefix === s)) d.allow.push({ id: state.nextId++, prefix: s });
    return clone(state.distractions);
  },
  remove_distraction_allow: ({ id }: { id: number }) => {
    for (const d of state.distractions) d.allow = d.allow.filter((a) => a.id !== id);
    return clone(state.distractions);
  },
  distraction_suggestions: (): DistractionSuggestion[] => {
    const flagged = new Set(state.distractions.map((d) => `${d.kind}:${d.value}`));
    const used: DistractionSuggestion[] = [
      { kind: "app", value: "leagueclient.exe", label: "League of Legends", minutes: 184 },
      { kind: "site", value: "reddit.com", label: "reddit.com", minutes: 96 },
      { kind: "app", value: "spotify.exe", label: "Spotify", minutes: 41 },
    ];
    const common: DistractionSuggestion[] = catalogDistractions().flatMap((g) =>
      g.items.map((i) => ({ kind: i.kind as Distraction["kind"], value: i.value, label: g.label, minutes: null })),
    );
    return [...used, ...common].filter((s) => !flagged.has(`${s.kind}:${s.value}`));
  },
  list_installed_apps: () => clone(platform() === "mac" ? MAC_SAMPLE_APPS : SAMPLE_APPS),
  app_icon: () => null,
  launch_profile: ({ id }): LaunchReport => {
    const report: LaunchReport = { opened: [], focused: [], missing: [], failed: [] };
    for (const r of find(id).rules) {
      const label = r.label ?? r.value;
      if (r.kind === "launch_url") report.opened.push(label);
      else if (r.kind === "launch_app") {
        if (state.running.has(r.value)) report.focused.push(label);
        else if (r.path || SAMPLE_APPS.some((a) => a.exe === r.value)) report.opened.push(label);
        else report.missing.push(label);
      }
    }
    return report;
  },
};
