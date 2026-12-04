import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { native } from "../lib/native";
import { resetMockBackend } from "../lib/mockBackend";
import { useNotes } from "./notes";
import { reloadSynced } from "./synced";

// Review H2: a note change from another device landing within the save debounce threw away the
// typing here, and the debounced save then wrote the old text back.
describe("a note change from another device while typing", () => {
  beforeEach(() => {
    resetMockBackend();
    useNotes.setState({ notes: [], loaded: false, openId: null });
  });
  afterEach(() => vi.useRealTimers());

  it("keeps the typing and saves it", async () => {
    const note = await native.saveNote({ title: "Plan", body: "old", doc: null });
    await useNotes.getState().load();
    vi.useFakeTimers();
    useNotes.getState().edit(note.id, { body: "typed here" });
    // Another device's edit to a different note lands before the save fires.
    await native.saveNote({ title: "Elsewhere", body: "from the laptop", doc: null });
    reloadSynced(["notes"]);
    await vi.advanceTimersByTimeAsync(0);
    expect(useNotes.getState().notes.find((n) => n.id === note.id)?.body).toBe("typed here");
    await vi.advanceTimersByTimeAsync(500);
    vi.useRealTimers();
    const saved = (await native.listNotes()).find((n) => n.id === note.id);
    expect(saved?.body).toBe("typed here");
    expect(useNotes.getState().notes.map((n) => n.title).sort()).toEqual(["Elsewhere", "Plan"]);
  });
});
