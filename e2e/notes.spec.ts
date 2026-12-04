import { expect, go, test, type Page } from "./fixtures";

async function newNote(app: Page) {
  await app.getByRole("main").getByRole("button", { name: "New note" }).first().click();
  return app.getByRole("article");
}

const list = (app: Page) => app.getByRole("complementary", { name: "All notes" }).getByRole("navigation").getByRole("button");

test.describe("notes", () => {
  test.beforeEach(async ({ app }) => go(app, "Notes"));

  test("a note titled only by its text shows its first line in the list", async ({ app }) => {
    const note = await newNote(app);
    await note.getByRole("textbox", { name: "Note text" }).click();
    await app.keyboard.type("Groceries for Sunday\nEggs");
    await expect(list(app).first()).toContainText("Groceries for Sunday");
  });

  test("a very long title doesn't push the note's tools out of the window", async ({ app }) => {
    const note = await newNote(app);
    await note.getByRole("textbox", { name: "Title" }).fill("A".repeat(400));
    await expect(note.getByRole("button", { name: "Delete note" })).toBeInViewport();
    const overflow = await app.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
    expect(overflow).toBeLessThanOrEqual(0);
  });

  test("New note twice doesn't pile up empty notes", async ({ app }) => {
    // Fixed 2026-12-02 (was: each click makes another empty "Untitled" note).
    await newNote(app);
    await newNote(app);
    await expect(list(app)).toHaveCount(1);
  });

  test("search narrows the list, and no match says so", async ({ app }) => {
    const note = await newNote(app);
    await note.getByRole("textbox", { name: "Title" }).fill("Reading list");
    const second = await newNote(app);
    await second.getByRole("textbox", { name: "Title" }).fill("Trip plan");
    const search = app.getByRole("textbox", { name: "Search notes" });
    await search.fill("trip");
    await expect(list(app)).toHaveCount(1);
    await expect(list(app).first()).toContainText("Trip plan");
    await search.fill("nothing like this");
    await expect(list(app)).toHaveCount(0);
    await expect(app.getByRole("complementary", { name: "All notes" })).toContainText(/no notes|nothing/i);
  });

  test("a deleted note leaves the list and another note opens", async ({ app }) => {
    const note = await newNote(app);
    await note.getByRole("textbox", { name: "Title" }).fill("Keep");
    const other = await newNote(app);
    await other.getByRole("textbox", { name: "Title" }).fill("Throw away");
    await other.getByRole("button", { name: "Delete note" }).click();
    await app.getByRole("alertdialog", { name: "Delete this note" }).getByRole("button", { name: "Delete" }).click();
    await expect(list(app)).toHaveCount(1);
    await expect(app.getByRole("article").getByRole("textbox", { name: "Title" })).toHaveValue("Keep");
  });

  test("a pinned note goes to the top", async ({ app }) => {
    const first = await newNote(app);
    await first.getByRole("textbox", { name: "Title" }).fill("Older");
    const second = await newNote(app);
    await second.getByRole("textbox", { name: "Title" }).fill("Newer");
    await list(app).filter({ hasText: "Older" }).click();
    await app.getByRole("article").getByRole("button", { name: "Pin to top" }).click();
    await expect(list(app).first()).toContainText("Older");
  });

  test("text size stays within its limits", async ({ app }) => {
    const note = await newNote(app);
    const smaller = note.getByRole("button", { name: "Smaller text" });
    for (let i = 0; i < 30; i++) {
      if (await smaller.isDisabled()) break;
      await smaller.click();
    }
    const size = Number(await note.getByRole("group", { name: "Text size" }).innerText().then((t) => t.match(/\d+/)?.[0]));
    expect(size).toBeGreaterThanOrEqual(10);
  });
});

test.describe("journal", () => {
  test.beforeEach(async ({ app }) => go(app, "Journal"));

  test("a journal PIN must be 4 to 8 matching digits, and letters never get in", async ({ app }) => {
    const setup = app.getByRole("region", { name: "Journal setup" });
    await setup.getByRole("radio", { name: /A journal PIN/ }).check();
    const start = setup.getByRole("button", { name: "Start writing" });
    const pin = setup.getByLabel("New PIN");
    const again = setup.getByLabel("PIN again");
    await pin.fill("12");
    await again.fill("12");
    await expect(start).toBeDisabled();
    await pin.fill("1234");
    await again.fill("1235");
    await expect(start).toBeDisabled();
    await pin.pressSequentially("ab1234567890");
    await expect(pin).toHaveValue(/^\d{4,8}$/);
    await pin.fill("1234");
    await again.fill("1234");
    await expect(start).toBeEnabled();
  });

  test("with no lock, writing opens straight away and the day is kept", async ({ app }) => {
    await app.getByRole("region", { name: "Journal setup" }).getByRole("button", { name: "Start writing" }).click();
    const page = app.getByRole("textbox").last();
    await page.click();
    await app.keyboard.type("Quiet day. Kept the seal.");
    await go(app, "Today");
    await go(app, "Journal");
    await expect(app.getByRole("main")).toContainText("Quiet day. Kept the seal.");
  });
});
