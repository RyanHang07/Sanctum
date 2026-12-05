/** The journal: pages by date, the lock, search and export. */
import { journalJson, journalMarkdown, journalSearch } from "../mockJournal";
import { clone } from "./state";

/** The journal in the preview. */
export const mockJournal = { days: new Map<string, { date: string; doc: string | null; body: string; updatedAt: number }>(), lock: "none" as "none" | "hello" | "pin", pin: null as string | null, unlocked: false };
/** The last journal export the preview wrote (the app writes it to Documents\Sanctum\Exports). */
export const mockJournalExport: { name: string | null; text: string | null } = { name: null, text: null };

export const journalHandlers: Record<string, (a: any) => unknown> = {
  // The journal: pages by date, and the lock (the mock's PIN is kept plain; the app hashes it).
  journal_status: () => ({ lock: mockJournal.lock, unlocked: mockJournal.lock === "none" || mockJournal.unlocked, helloAvailable: true }),
  journal_get: ({ date }: { date: string }) => {
    if (mockJournal.lock !== "none" && !mockJournal.unlocked) throw "The journal is locked.";
    return clone(mockJournal.days.get(date) ?? null);
  },
  journal_save: ({ date, doc, body }: { date: string; doc: string | null; body: string }) => {
    if (mockJournal.lock !== "none" && !mockJournal.unlocked) throw "The journal is locked.";
    if (!body.trim()) {
      mockJournal.days.delete(date);
      return null;
    }
    const prev = mockJournal.days.get(date);
    const day = { date, doc: doc ?? prev?.doc ?? null, body, updatedAt: Date.now() };
    mockJournal.days.set(date, day);
    return clone(day);
  },
  journal_written: ({ from, to }: { from: string; to: string }) => [...mockJournal.days.keys()].filter((d) => d >= from && d <= to).sort(),
  journal_set_lock: ({ kind, pin }: { kind: "none" | "hello" | "pin"; pin: string | null }) => {
    if (mockJournal.lock !== "none" && !mockJournal.unlocked) throw "The journal is locked.";
    if (kind === "pin" && !/^\d{4,8}$/.test(pin ?? "")) throw "Use a PIN of 4 to 8 digits.";
    Object.assign(mockJournal, { lock: kind, pin: kind === "pin" ? pin : null, unlocked: true });
    return journalHandlers.journal_status!({});
  },
  journal_unlock_pin: ({ pin }: { pin: string }) => {
    if (pin !== mockJournal.pin) throw "That isn't the PIN.";
    mockJournal.unlocked = true;
    return journalHandlers.journal_status!({});
  },
  journal_unlock_hello: () => {
    mockJournal.unlocked = true;
    return journalHandlers.journal_status!({});
  },
  journal_lock: () => {
    mockJournal.unlocked = false;
  },
  journal_search: ({ query }: { query: string }) => {
    if (mockJournal.lock !== "none" && !mockJournal.unlocked) throw "The journal is locked.";
    return journalSearch(mockJournal.days.values(), query);
  },
  journal_export: ({ format }: { format: string }) => {
    if (format !== "md" && format !== "json") throw "Export the journal as Markdown or JSON.";
    if (mockJournal.lock !== "none" && !mockJournal.unlocked) throw "The journal is locked.";
    const text = format === "md" ? journalMarkdown(mockJournal.days.values()) : journalJson(mockJournal.days.values());
    const name = `Sanctum journal ${new Date().toISOString().slice(0, 10)}.${format}`;
    Object.assign(mockJournalExport, { name, text });
    return { name, path: `C:\\Mock\\Documents\\Sanctum\\Exports\\${name}`, bytes: new TextEncoder().encode(text).length, modifiedAt: Date.now() };
  },
};
