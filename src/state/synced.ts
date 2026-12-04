import { useJournal } from "./journal";
import { useNotes } from "./notes";
import { useStore } from "./store";
import { useTheme } from "./theme";
import { useTrackers } from "./trackers";

/**
 * Changes from another PC landed here (phase 3 sync): reload what shows those tables. The
 * planner reloads on its own event, which Rust sends too. Stats, activity and weekly reviews
 * read fresh each time their page opens.
 */
export function reloadSynced(tables: string[]): void {
  const has = (...names: string[]) => names.some((n) => tables.includes(n));
  const store = useStore.getState();
  if (has("settings")) {
    void store.loadSettings();
    void store.loadQuiet();
    void useTheme.getState().load();
    void useJournal.getState().load();
  }
  if (has("profiles", "profile_rules")) void store.loadProfiles();
  if (has("distractions", "distraction_allows")) void store.loadDistractions();
  if (has("sessions")) void store.refreshFocusToday();
  if (has("trackers", "tracker_entries", "checkins", "checkin_log") && useTrackers.getState().loaded) void useTrackers.getState().load();
  // sync, not load: typing here that isn't saved yet wins over the read (review H2).
  if (has("notes", "note_images") && useNotes.getState().loaded) void useNotes.getState().sync();
}
