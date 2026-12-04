import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { NotesPage, NOTES_ONE_PANE } from "./NotesPage";
import { useNotes } from "../../state/notes";
import { useStore } from "../../state/store";
import { resetMockBackend } from "../../lib/mockBackend";
import { native } from "../../lib/native";

// A thin window (2026-12-03): the list and the note take turns instead of sharing the width.
// jsdom has no container queries, so these test the state; the CSS is checked by class.

const initial = useStore.getState();
const initialNotes = useNotes.getState();
const real = window.matchMedia;

/** A matchMedia whose one-pane query can be flipped, firing "change" like a resize would. */
function fakeMedia(thin: boolean) {
  let matches = thin;
  const listeners = new Set<() => void>();
  window.matchMedia = ((q: string) => ({
    get matches() {
      return q === NOTES_ONE_PANE ? matches : q.includes("prefers-reduced-motion");
    },
    media: q,
    addEventListener: (_: string, f: () => void) => listeners.add(f),
    removeEventListener: (_: string, f: () => void) => listeners.delete(f),
  })) as unknown as typeof window.matchMedia;
  return (next: boolean) => {
    matches = next;
    listeners.forEach((f) => f());
  };
}

beforeEach(() => {
  resetMockBackend();
  useStore.setState(initial, true);
  useNotes.setState(initialNotes, true);
});
afterEach(() => {
  window.matchMedia = real;
});

const section = () => document.querySelector("section")!;
const list = () => document.getElementById("notes-list")!;
const aside = () => screen.getByRole("complementary", { name: "All notes" });

async function twoNotes() {
  await native.saveNote({ title: "Groceries", body: "eggs" });
  await native.saveNote({ title: "Books", body: "Piranesi" });
}

describe("Notes on a thin window", () => {
  it("shows the open note at full width, with the fold button as the way to the list", async () => {
    fakeMedia(true);
    await twoNotes();
    render(<NotesPage />);
    expect(await screen.findByLabelText("Title")).toBeInTheDocument();
    expect(section()).not.toHaveAttribute("hidden");
    expect(list()).toHaveAttribute("inert");
    const show = screen.getByRole("button", { name: "Show all notes" });
    expect(show).toHaveAttribute("aria-expanded", "false");

    fireEvent.click(show);
    expect(section()).toHaveAttribute("hidden");
    expect(list()).not.toHaveAttribute("inert");
    expect(aside()).toHaveClass("grow");
    expect(list()).toHaveClass("w-full");
    expect(screen.getByRole("button", { name: "Back to the note" })).toHaveAttribute("aria-expanded", "true");
    // The fold choice for wide windows isn't touched.
    expect(await native.getSetting("notes_list_hidden")).not.toBe("1");
  });

  it("opens a picked note in place of the list and puts focus on it", async () => {
    fakeMedia(true);
    await twoNotes();
    render(<NotesPage />);
    fireEvent.click(await screen.findByRole("button", { name: "Show all notes" }));
    fireEvent.click(within(list()).getByText("Groceries"));
    expect(section()).not.toHaveAttribute("hidden");
    expect(list()).toHaveAttribute("inert");
    expect(screen.getByLabelText("Title")).toHaveValue("Groceries");
    await waitFor(() => expect(document.activeElement).toBe(screen.getByLabelText("Title")));
  });

  it("goes back to the note with Escape from the list, focus on the fold button", async () => {
    fakeMedia(true);
    await twoNotes();
    render(<NotesPage />);
    fireEvent.click(await screen.findByRole("button", { name: "Show all notes" }));
    fireEvent.keyDown(screen.getByLabelText("Search notes"), { key: "Escape" });
    expect(section()).not.toHaveAttribute("hidden");
    const show = screen.getByRole("button", { name: "Show all notes" });
    expect(document.activeElement).toBe(show);
  });

  it("shows a new note straight away", async () => {
    fakeMedia(true);
    await twoNotes();
    render(<NotesPage />);
    fireEvent.click(await screen.findByRole("button", { name: "Show all notes" }));
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "New note" })));
    expect(section()).not.toHaveAttribute("hidden");
    expect(screen.getByLabelText("Title")).toHaveValue("");
  });

  it("keeps the list open while no note is open, with nothing to go back to", async () => {
    fakeMedia(true);
    await twoNotes();
    render(<NotesPage />);
    await screen.findByLabelText("Title");
    act(() => useNotes.getState().open(null));
    expect(section()).toHaveAttribute("hidden");
    expect(list()).not.toHaveAttribute("inert");
    expect(screen.getByRole("button", { name: "Back to the note" })).toBeDisabled();
  });

  it("goes back to the side-by-side layout, list and all, when the window widens", async () => {
    const resize = fakeMedia(true);
    await twoNotes();
    render(<NotesPage />);
    fireEvent.click(await screen.findByRole("button", { name: "Show all notes" }));
    act(() => resize(false));
    expect(section()).not.toHaveAttribute("hidden");
    expect(list()).not.toHaveAttribute("inert");
    expect(aside()).toHaveClass("w-[266px]", "mr-[13px]");
    expect(list()).toHaveClass("w-[260px]");
    expect(screen.getByRole("button", { name: "Collapse notes sidebar" })).toBeInTheDocument();
  });
});

describe("the note's header on a thin pane", () => {
  it("drops Edited first and Share's word next; the buttons stay", async () => {
    await native.saveNote({ title: "Groceries", body: "eggs" });
    render(<NotesPage />);
    const note = await screen.findByRole("article", { name: "Groceries" });
    expect(note).toHaveClass("@container");
    expect(note.querySelector("[data-note-edited]")).toHaveClass("hidden", "@[400px]:inline");
    const share = within(note).getByRole("button", { name: "Share" });
    expect(within(share).getByText("Share")).toHaveClass("hidden", "@[340px]:inline");
    for (const name of ["Open in new window", "Pin to top", "Delete note"]) expect(within(note).getByRole("button", { name })).toHaveClass("shrink-0");
  });

  it("keeps the toolbar one row that scrolls on a thin pane", async () => {
    await native.saveNote({ title: "Groceries", body: "eggs" });
    render(<NotesPage />);
    const tools = await screen.findByRole("toolbar", { name: "Note tools" });
    expect(tools.parentElement).toHaveClass("@container");
    expect(tools).toHaveClass("flex-wrap", "@max-[480px]:flex-nowrap", "@max-[480px]:overflow-x-auto");
  });
});
