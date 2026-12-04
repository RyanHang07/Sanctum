import { afterEach, describe, expect, it, vi } from "vitest";
import { useJournal } from "./journal";
import { useNotes } from "./notes";
import { useStore } from "./store";
import { reloadSynced } from "./synced";
import { useTheme } from "./theme";
import { useTrackers } from "./trackers";

const fn = () => vi.fn(async () => {});

function spies(loaded = true) {
  const s = {
    loadSettings: fn(),
    loadQuiet: fn(),
    loadProfiles: fn(),
    loadDistractions: fn(),
    refreshFocusToday: fn(),
    theme: fn(),
    journal: fn(),
    trackers: fn(),
    notes: fn(),
  };
  useStore.setState({
    loadSettings: s.loadSettings,
    loadQuiet: s.loadQuiet,
    loadProfiles: s.loadProfiles,
    loadDistractions: s.loadDistractions,
    refreshFocusToday: s.refreshFocusToday,
  });
  useTheme.setState({ load: s.theme });
  useJournal.setState({ load: s.journal });
  useTrackers.setState({ load: s.trackers, loaded });
  useNotes.setState({ sync: s.notes, loaded });
  return s;
}

describe("changes from another device", () => {
  afterEach(() => vi.restoreAllMocks());

  it("reload only what shows the tables that changed", () => {
    const s = spies();
    reloadSynced(["profile_rules", "notes"]);
    expect(s.loadProfiles).toHaveBeenCalledOnce();
    expect(s.notes).toHaveBeenCalledOnce();
    expect(s.loadSettings).not.toHaveBeenCalled();
    expect(s.loadDistractions).not.toHaveBeenCalled();
    expect(s.trackers).not.toHaveBeenCalled();
  });

  it("a synced setting reloads settings, quiet hours, the theme and the journal setup", () => {
    const s = spies();
    reloadSynced(["settings"]);
    for (const f of [s.loadSettings, s.loadQuiet, s.theme, s.journal]) expect(f).toHaveBeenCalledOnce();
  });

  it("stores no page has opened yet stay unloaded", () => {
    const s = spies(false);
    reloadSynced(["trackers", "notes", "distractions", "sessions"]);
    expect(s.trackers).not.toHaveBeenCalled();
    expect(s.notes).not.toHaveBeenCalled();
    expect(s.loadDistractions).toHaveBeenCalledOnce();
    expect(s.refreshFocusToday).toHaveBeenCalledOnce();
  });
});
