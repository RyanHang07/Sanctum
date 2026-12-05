import { expect, go, test, type Page } from "./fixtures";

async function quickAdd(app: Page) {
  await app.getByPlaceholder("Add a task for today").click();
  const field = app.getByRole("textbox", { name: "Quick add" });
  await expect(field).toBeFocused();
  return field;
}

const view = (app: Page, name: string) => app.locator('[aria-label="View"]').getByText(name, { exact: true }).click();

test.describe("Quick add", () => {
  test("Enter with nothing typed adds nothing and keeps the panel", async ({ app }) => {
    const field = await quickAdd(app);
    await field.press("Enter");
    await expect(app.getByRole("dialog", { name: "Quick add" })).toBeVisible();
    await field.fill("   ");
    await field.press("Enter");
    await expect(app.getByRole("dialog", { name: "Quick add" })).toBeVisible();
  });

  test("Escape closes it without adding", async ({ app }) => {
    const field = await quickAdd(app);
    await field.fill("Never added");
    await field.press("Escape");
    await expect(app.getByRole("dialog", { name: "Quick add" })).toBeHidden();
    await expect(app.getByRole("main")).not.toContainText("Never added");
  });

  test("a typed task lands on Today once", async ({ app }) => {
    const field = await quickAdd(app);
    await field.fill("Call the bank");
    await field.press("Enter");
    await expect(app.getByRole("dialog", { name: "Quick add" })).toBeHidden();
    await expect(app.getByRole("main").getByText("Call the bank", { exact: true })).toHaveCount(1);
  });

  test("Enter pressed twice fast adds the task once", async ({ app }) => {
    // Fixed 2026-12-02 (was: QuickAdd's add() has no in-flight guard, so a second Enter saves again).
    const field = await quickAdd(app);
    await field.fill("Pay rent");
    await field.evaluate((el) => {
      for (let i = 0; i < 2; i++) el.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    });
    await expect(app.getByRole("dialog", { name: "Quick add" })).toBeHidden();
    await expect(app.getByRole("main").getByText("Pay rent", { exact: true })).toHaveCount(1);
  });

  test("words in the text set the day, time and length", async ({ app }) => {
    const field = await quickAdd(app);
    await field.fill("Mock interview tomorrow 3pm 90m");
    const panel = app.getByRole("dialog", { name: "Quick add" });
    await expect(panel).toContainText("Tomorrow");
    await expect(panel).toContainText("3:00");
    await expect(panel).toContainText("90 min");
  });
});

test.describe("Week", () => {
  test.beforeEach(async ({ app }) => go(app, "Week"));

  test("stepping weeks crosses the month, and This week comes back", async ({ app }) => {
    const title = app.getByRole("heading", { level: 1 });
    await expect(title).toHaveText("Nov 30 – Dec 6");
    await app.getByRole("button", { name: "Next week" }).click();
    await expect(title).toHaveText("Dec 7 – 13");
    await expect(app.getByRole("main")).toContainText("Upcoming");
    await app.getByRole("button", { name: "Previous week" }).click();
    await app.getByRole("button", { name: "Previous week" }).click();
    await expect(title).toHaveText("Nov 23 – 29");
    await expect(app.getByRole("main")).toContainText("Past week");
    await app.getByRole("button", { name: "This week" }).click();
    await expect(title).toHaveText("Nov 30 – Dec 6");
  });

  test("Month view steps across the year", async ({ app }) => {
    await view(app, "Month");
    const title = app.getByRole("heading", { level: 1 });
    await expect(title).toContainText("December");
    await app.getByRole("button", { name: "Next month" }).click();
    await expect(title).toContainText("January");
    await expect(title).toContainText("2027");
    await app.getByRole("button", { name: "This month" }).click();
    await expect(title).toContainText("December");
  });

  test("every view opens without errors", async ({ app }) => {
    for (const name of ["List", "Month", "Routines", "Week"]) {
      await view(app, name);
      await expect(app.getByRole("heading", { level: 1 })).toBeVisible();
    }
  });
});

test.describe("Week at the turn of the year", () => {
  test.use({ startAt: new Date(2026, 11, 30, 9, 0, 0) });

  test("a week across New Year reads as one range", async ({ app }) => {
    await go(app, "Week");
    await expect(app.getByRole("heading", { level: 1 })).toHaveText("Dec 28 – Jan 3");
    await app.getByRole("button", { name: "Next week" }).click();
    await expect(app.getByRole("heading", { level: 1 })).toHaveText("Jan 4 – 10");
  });
});

test.describe("Setup", () => {
  test.beforeEach(async ({ app }) => {
    await go(app, "Setup");
    // Setup loads when it first opens; count its sections once they are there.
    await expect(app.getByRole("tablist", { name: "Setup" })).toBeVisible();
  });

  test("arrow keys, Home and End move through the sections", async ({ app }) => {
    const tabs = app.getByRole("tablist", { name: "Setup" }).getByRole("tab");
    const count = await tabs.count();
    expect(count).toBeGreaterThan(2);
    await tabs.first().click();
    await app.keyboard.press("ArrowUp");
    await expect(tabs.nth(count - 1)).toBeFocused();
    await expect(tabs.nth(count - 1)).toHaveAttribute("aria-selected", "true");
    await app.keyboard.press("ArrowDown");
    await expect(tabs.first()).toBeFocused();
    await app.keyboard.press("End");
    await expect(tabs.nth(count - 1)).toHaveAttribute("aria-selected", "true");
    await app.keyboard.press("Home");
    await expect(tabs.first()).toHaveAttribute("aria-selected", "true");
  });

  test("every section opens", async ({ app }) => {
    const tabs = app.getByRole("tablist", { name: "Setup" }).getByRole("tab");
    for (let i = 0; i < (await tabs.count()); i++) {
      await tabs.nth(i).click();
      await expect(app.getByRole("tabpanel")).toBeVisible();
    }
  });
});

test.describe("a 1000px window", () => {
  test.use({ viewport: { width: 1000, height: 640 } });

  test("no page scrolls sideways", async ({ app }) => {
    for (const name of ["Today", "Week", "Stats", "Trackers", "Notes", "Journal", "Setup"]) {
      await go(app, name);
      const overflow = await app.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
      expect(overflow, `${name} doesn't scroll sideways`).toBeLessThanOrEqual(0);
    }
  });
});
