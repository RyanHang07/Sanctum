// Window-level key handlers (2026-12-02): a shortcut that listens on the window must not act on a
// key that belongs to what has focus. Typing keeps its keys, and a focused button keeps Enter.

/** True when the key goes to something you type in: a field, a select or the note editor. */
export function isEditableTarget(target: EventTarget | null): boolean {
  const el = target instanceof HTMLElement ? target : document.activeElement instanceof HTMLElement ? document.activeElement : null;
  if (!el) return false;
  if (el.isContentEditable) return true;
  const tag = el.tagName;
  if (tag === "TEXTAREA" || tag === "SELECT") return true;
  if (tag === "INPUT") {
    const type = (el as HTMLInputElement).type?.toLowerCase();
    return !["button", "submit", "reset", "checkbox", "radio", "range", "color", "file"].includes(type ?? "");
  }
  return Boolean(el.closest('[contenteditable="true"], [contenteditable="plaintext-only"], .ProseMirror, .note-doc'));
}

/** True when Enter or Space already presses what has focus (a button or a button-like control). */
export function isPressTarget(target: EventTarget | null): boolean {
  const el = target instanceof HTMLElement ? target : null;
  if (!el) return false;
  if (el instanceof HTMLButtonElement || el.tagName === "A" || el.tagName === "SUMMARY") return true;
  return el.matches('[role="button"], [role="checkbox"], [role="radio"], [role="switch"], [role="tab"], [role="option"], [role="menuitem"]');
}
