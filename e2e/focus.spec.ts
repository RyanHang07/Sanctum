import { expect, go, mock, test, type Page } from "./fixtures";

const MIN = 60_000;

async function pickLength(app: Page, label: string) {
  await app.getByRole("button", { name: /^Length / }).click();
  await app.getByRole("option", { name: label }).click();
  await expect(app.getByRole("button", { name: `Length ${label}` })).toBeVisible();
}

async function seal(app: Page) {
  await app.getByRole("button", { name: /^Enter focus/ }).click();
  await expect(app.getByRole("region", { name: "Sealed session" })).toBeVisible();
}

test.describe("a focus session", () => {
  test("sealing locks Week, Stats, Trackers and Setup, and leaves Notes and Journal open", async ({ app }) => {
    await seal(app);
    await expect(app.getByRole("navigation", { name: "Sanctum" })).toContainText("Sealed");
    for (const name of ["Week", "Stats", "Trackers", "Setup"]) {
      await go(app, name);
      await expect(app.getByRole("status").filter({ hasText: `${name} is locked while you're sealed` })).toBeVisible();
      await expect(app.getByRole("region", { name: "Sealed session" })).toBeVisible();
    }
    await go(app, "Notes");
    await expect(app.getByRole("heading", { level: 1, name: "Notes" })).toBeVisible();
    await go(app, "Journal");
    await expect(app.getByRole("heading", { level: 1, name: "Journal" })).toBeVisible();
  });

  test("a locked page's shortcut is refused the same way", async ({ app }) => {
    await seal(app);
    await app.keyboard.press("Control+2");
    await expect(app.getByRole("status").filter({ hasText: "Week is locked" })).toBeVisible();
    await expect(app.getByRole("region", { name: "Sealed session" })).toBeVisible();
  });

  test("a session that runs out lands on the held page, and Done goes back to an open Today", async ({ app }) => {
    await pickLength(app, "15 min");
    await seal(app);
    await expect(app.getByRole("timer", { name: /^15 min left/ })).toBeVisible();
    await app.clock.fastForward(15 * MIN + 2_000);
    const held = app.getByTestId("held-page");
    await expect(held).toBeVisible();
    await app.keyboard.press("Escape");
    await expect(held).toBeHidden();
    await expect(app.getByRole("region", { name: "Focus" })).toBeVisible();
    await expect(app.getByRole("navigation", { name: "Sanctum" })).toContainText("Open");
    await go(app, "Week");
    await expect(app.getByRole("heading", { level: 1 })).toContainText("Nov 30");
  });

  test("what you wrote at the held page shows as Last time on Today", async ({ app }) => {
    await pickLength(app, "15 min");
    await seal(app);
    await app.clock.fastForward(15 * MIN + 2_000);
    await app.getByRole("button", { name: "Add a note" }).click();
    await app.getByRole("textbox", { name: "Where I left off" }).fill("Halfway through graphs");
    await app.getByRole("button", { name: /^Done/ }).click();
    await expect(app.getByTestId("left-off")).toContainText("Halfway through graphs");
  });

  test("ending early: the reason, the 5-minute wait, an exact retype with no pasting", async ({ app }) => {
    await seal(app);
    await app.getByRole("button", { name: "End early" }).click();
    const dialog = app.getByRole("dialog", { name: "Break the seal" });
    const start = dialog.getByRole("button", { name: "Start the wait" });
    await dialog.getByRole("textbox", { name: "Reason" }).fill("x".repeat(49));
    await expect(start).toBeDisabled();
    // Spaces don't count toward the 50.
    await dialog.getByRole("textbox", { name: "Reason" }).fill(`  ${"x".repeat(49)}   `);
    await expect(start).toBeDisabled();
    await dialog.getByRole("textbox", { name: "Reason" }).fill("A family emergency came up and I need the browser now.");
    await start.click();
    await expect(dialog.getByTestId("ladder-wait")).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Continue" })).toBeDisabled();
    await app.clock.fastForward(5 * MIN + 2_000);
    await dialog.getByRole("button", { name: "Continue" }).click();

    const paragraph = (await dialog.getByTestId("ladder-paragraph").innerText()).trim();
    const retype = dialog.getByRole("textbox", { name: "Retype the paragraph" });
    // Pasting does nothing.
    await retype.focus();
    await app.evaluate((text) => {
      const el = document.activeElement as HTMLTextAreaElement;
      const data = new DataTransfer();
      data.setData("text/plain", text);
      el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
    }, paragraph);
    await expect(retype).toHaveValue("");
    const done = dialog.getByRole("button", { name: "Done" });
    await retype.fill(paragraph.slice(0, -1));
    await expect(done).toBeDisabled();
    await retype.fill(paragraph);
    await expect(done).toBeEnabled();
    await done.click();
    await app.getByRole("button", { name: "End the session" }).click();
    await expect(app.getByRole("dialog", { name: "Seal lifted" })).toBeVisible();
    await app.getByRole("button", { name: /Back to work/ }).click();
    await expect(app.getByRole("region", { name: "Focus" })).toBeVisible();
  });

  test("Escape on the ladder keeps the seal", async ({ app }) => {
    await seal(app);
    await app.getByRole("button", { name: "End early" }).click();
    await expect(app.getByRole("dialog", { name: "Break the seal" })).toBeVisible();
    await app.keyboard.press("Escape");
    await expect(app.getByRole("dialog", { name: "Break the seal" })).toBeHidden();
    await expect(app.getByRole("region", { name: "Sealed session" })).toBeVisible();
  });

  test("Ctrl+Enter while typing a note title doesn't seal", async ({ app }) => {
    // Fixed 2026-12-02 (was: AppShell's Ctrl+Enter has no editable-target check, so this seals).
    await go(app, "Notes");
    await app.getByRole("main").getByRole("button", { name: "New note" }).first().click();
    const title = app.getByRole("article").getByRole("textbox", { name: "Title" });
    await title.fill("Ideas");
    await title.press("Control+Enter");
    await expect(app.getByRole("navigation", { name: "Sanctum" })).toContainText("Open");
    await expect(title).toBeVisible();
  });

  test("an End early left over from a faked seal doesn't open the ladder on the next real one", async ({ app }) => {
    // Fixed 2026-12-02 (was: endEarlyOpen survives a state change (store.ts), so the ladder opens).
    await app.getByRole("button", { name: "sealed", exact: true }).click();
    await app.getByRole("button", { name: "End early" }).click();
    await app.getByRole("button", { name: "open", exact: true }).click();
    await seal(app);
    await app.waitForTimeout(500);
    await expect(app.getByRole("dialog", { name: "Break the seal" })).toBeHidden();
  });

  test("the session's countdown follows the clock", async ({ app }) => {
    await pickLength(app, "30 min");
    await seal(app);
    await app.clock.fastForward(10 * MIN);
    await expect(app.getByRole("timer", { name: /^20 min left/ })).toBeVisible();
    expect(await mock<boolean>(app, "return m.store.getState().appState === 'sealed';")).toBe(true);
  });
});
