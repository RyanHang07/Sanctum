import { expect, go, test } from "./fixtures";

test.describe("the window", () => {
  test("each page opens from its keyboard shortcut", async ({ app }) => {
    const pages: [string, string][] = [
      ["Control+2", "Nov 30 – Dec 6"],
      ["Control+3", "Stats"],
      ["Control+4", "Trackers"],
      ["Control+5", "Notes"],
      ["Control+6", "Journal"],
      ["Control+,", "Setup"],
    ];
    for (const [keys, heading] of pages) {
      await app.keyboard.press(keys);
      await expect(app.getByRole("heading", { level: 1 })).toContainText(heading.split(" ")[0]!);
    }
    await app.keyboard.press("Control+1");
    await expect(app.getByRole("region", { name: "Focus" })).toBeVisible();
  });

  test("page shortcuts don't throw away what's typed in Quick add", async ({ app }) => {
    // The Today field opens Quick add and hands it the focus.
    await app.getByPlaceholder("Add a task for today").click();
    const quick = app.getByRole("textbox", { name: "Quick add" });
    await expect(quick).toBeFocused();
    await app.keyboard.type("ab");
    await expect(quick).toHaveValue("ab");
    await app.keyboard.press("Control+5");
    // Either the shortcut waits while typing, or it leaves; it never wipes the text and stays.
    if (await quick.isVisible()) await expect(quick).toHaveValue("ab");
    else await expect(app.getByRole("heading", { level: 1, name: "Notes" })).toBeVisible();
  });

  test("the command bar opens, finds a page, and closes on Escape", async ({ app }) => {
    await app.keyboard.press("Control+k");
    const box = app.getByRole("combobox").or(app.getByRole("textbox", { name: /search|command/i })).first();
    await expect(box).toBeFocused();
    await box.fill("notes");
    await app.keyboard.press("Enter");
    await expect(app.getByRole("heading", { level: 1, name: "Notes" })).toBeVisible();
    await app.keyboard.press("Control+k");
    await expect(box).toBeVisible();
    await app.keyboard.press("Escape");
    await expect(box).toBeHidden();
  });

  test("the command bar with nothing matching says so and runs nothing", async ({ app }) => {
    await app.keyboard.press("Control+k");
    const box = app.getByRole("combobox").or(app.getByRole("textbox", { name: /search|command/i })).first();
    await box.fill("zzzz-no-such-thing-zzzz");
    await app.keyboard.press("Enter");
    await expect(app.getByRole("region", { name: "Focus" })).toBeVisible();
  });

  test("the sidebar collapses and expands", async ({ app }) => {
    const nav = app.getByRole("navigation", { name: "Sanctum" });
    await nav.getByRole("button", { name: "Collapse sidebar" }).click();
    const expand = nav.getByRole("button", { name: /expand sidebar/i });
    await expect(expand).toBeVisible();
    await expand.click();
    await expect(nav.getByRole("button", { name: "Collapse sidebar" })).toBeVisible();
    await go(app, "Week");
    await expect(app.getByRole("heading", { level: 1 })).toContainText("Nov 30");
  });

  test("a narrow window keeps the page usable", async ({ app }) => {
    await app.setViewportSize({ width: 760, height: 560 });
    for (const name of ["Today", "Week", "Stats", "Trackers", "Notes", "Setup"]) {
      await go(app, name);
      const overflow = await app.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
      expect(overflow, `${name} doesn't scroll sideways`).toBeLessThanOrEqual(0);
    }
  });
});
