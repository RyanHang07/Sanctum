import { expect, go, mock, NOW, test, type Page } from "./fixtures";

/** Signed in, syncing, with the account's other devices; then Setup › My Account. */
async function syncing(app: Page, others: [string, boolean][] = [], legacyRecovery = false) {
  await mock(
    app,
    `await m.native.cloudSignInGoogle();
     m.mock.syncing(${legacyRecovery});
     for (const [name, needsCode] of ${JSON.stringify(others)}) m.mock.otherPc(name, needsCode);`,
  );
  await go(app, "Setup");
  await app.getByRole("tab", { name: "My Account" }).click();
  await expect(app.getByRole("region", { name: "Devices" })).toBeVisible();
}

const status = (app: Page, patch: object) => mock(app, `m.mock.syncStatus(${JSON.stringify(patch)});`);

test.describe("removing a device", () => {
  test("the dialog names a device that will need a code, and Escape keeps everything", async ({ app }) => {
    await syncing(app, [["Laptop", false], ["Old PC", true]]);
    await app.getByRole("button", { name: "Remove Laptop" }).click();
    const dialog = app.getByRole("dialog", { name: "Remove Laptop" });
    await expect(dialog.getByTestId("cut-off")).toContainText("Old PC hasn't synced since this version");
    await app.keyboard.press("Escape");
    await expect(dialog).toBeHidden();
    await expect(app.getByRole("button", { name: "Remove Laptop" })).toBeVisible();
  });

  test("removing one leaves the rest, says who needs a code, and a double click removes once", async ({ app }) => {
    await syncing(app, [["Laptop", false], ["Old PC", true]]);
    await app.getByRole("button", { name: "Remove Laptop" }).click();
    await app.getByRole("dialog", { name: "Remove Laptop" }).getByRole("button", { name: "Remove Laptop" }).dblclick();
    await expect(app.getByRole("status").filter({ hasText: "Laptop was removed." })).toContainText("Old PC will need to join again with a code.");
    const list = app.getByRole("region", { name: "Devices" });
    await expect(list.getByRole("button", { name: "Remove Laptop" })).toHaveCount(0);
    await expect(list).toContainText("Old PC");
    // This device is listed first and can't remove itself.
    await expect(list.getByText(/\(this device\)/)).toBeVisible();
    await expect(list.getByRole("button", { name: /^Remove DESKTOP/ })).toHaveCount(0);
  });

  test("a vault without a recovery public key shows a new recovery key that Escape can't close", async ({ app }) => {
    await syncing(app, [["Laptop", false]], true);
    await app.getByRole("button", { name: "Remove Laptop" }).click();
    await app.getByRole("dialog", { name: "Remove Laptop" }).getByRole("button", { name: "Remove Laptop" }).click();
    const key = app.getByRole("dialog", { name: "Recovery key" });
    await expect(key.getByRole("heading", { name: "Save your new recovery key." })).toBeVisible();
    await app.keyboard.press("Escape");
    await expect(key).toBeVisible();
    await expect(key.getByRole("button", { name: "Continue" })).toBeDisabled();
  });
});

test.describe("sync status", () => {
  test("This device says when it last synced and what waits for the seal", async ({ app }) => {
    await syncing(app);
    await expect(app.getByTestId("last-synced")).toHaveText("Not yet");
    await status(app, { lastSyncedAt: NOW.getTime(), held: 2 });
    await expect(app.getByTestId("last-synced")).toHaveText("Today at 10:20 AM");
    await expect(app.getByRole("region", { name: "This device" })).toContainText("2 changes from your other devices land when it ends");
  });

  test("the sidebar shows a dot on Setup only while sync needs you", async ({ app }) => {
    const setup = app.getByRole("navigation", { name: "Sanctum" }).locator('[data-nav-item="setup"]');
    await expect(setup.locator("[data-sync-dot]")).toHaveCount(0);
    await status(app, { needsYou: "Sync is paused. Sign in again to pick up where you left off.", error: null });
    await expect(setup.locator("[data-sync-dot]")).toBeVisible();
    await expect(setup).toHaveAttribute("aria-description", "Sync needs you");
    // An offline pass isn't something you can fix: no dot.
    await status(app, { needsYou: null, error: "Can't reach Sanctum's server." });
    await expect(setup.locator("[data-sync-dot]")).toHaveCount(0);
  });

  test("catching up asks first, and Not now changes nothing", async ({ app }) => {
    await syncing(app);
    await status(app, { catchUp: true, needsYou: "away" });
    await expect(app.getByTestId("last-synced")).toHaveCount(0);
    await app.getByRole("button", { name: "Catch up", exact: true }).click();
    const dialog = app.getByRole("dialog", { name: "Catch up" });
    await expect(dialog).toContainText("What changed here while it was away stays in that backup");
    await dialog.getByRole("button", { name: "Not now" }).click();
    await expect(dialog).toBeHidden();
    await app.getByRole("button", { name: "Catch up", exact: true }).click();
    await dialog.getByRole("button", { name: "Back up and catch up" }).click();
    // The window reloads with the copy in place, as joining does.
    await expect(app.getByRole("navigation", { name: "Sanctum" })).toBeVisible();
  });

  test("sealing closes Setup and the catch-up dialog with it", async ({ app }) => {
    await syncing(app);
    await status(app, { catchUp: true, needsYou: "away" });
    await app.getByRole("button", { name: "Catch up", exact: true }).click();
    await mock(app, "await m.store.getState().enterFocus();");
    await expect(app.getByRole("dialog", { name: "Catch up" })).toBeHidden();
    await expect(app.getByRole("region", { name: "Sealed session" })).toBeVisible();
    // The backend refuses a catch-up during a seal too.
    const err = await mock<string>(app, "try { await m.native.syncCatchUp(); return 'ran'; } catch (e) { return String(e); }");
    expect(err).toContain("sealed");
  });
});

test.describe("what syncs", () => {
  test("Focus and planning carries History with it, and a fast double click lands as one change", async ({ app }) => {
    await syncing(app);
    const section = app.getByRole("region", { name: "What syncs" });
    const focus = section.getByRole("switch", { name: "Focus and planning" });
    const history = section.getByRole("switch", { name: "History and stats" });
    await expect(history).toHaveAttribute("aria-checked", "true");
    await focus.click();
    await expect(focus).toHaveAttribute("aria-checked", "false");
    await expect(history).toBeDisabled();
    await expect(history).toHaveAttribute("aria-checked", "false");
    await focus.dblclick();
    await expect(focus).toHaveAttribute("aria-checked", "false");
    await focus.click();
    await expect(history).toBeEnabled();
    await expect(history).toHaveAttribute("aria-checked", "true");
  });

  test("switches keep across a reload of the section", async ({ app }) => {
    await syncing(app);
    await app.getByRole("region", { name: "What syncs" }).getByRole("switch", { name: "Journal" }).click();
    await app.getByRole("tab", { name: "Profiles" }).click();
    await app.getByRole("tab", { name: "My Account" }).click();
    await expect(app.getByRole("region", { name: "What syncs" }).getByRole("switch", { name: "Journal" })).toHaveAttribute("aria-checked", "false");
  });
});
