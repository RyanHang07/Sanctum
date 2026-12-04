import { test as base, expect, type Page } from "@playwright/test";

/**
 * Every test opens the window fresh on the mock backend (its data lives in memory, so a load is a
 * clean slate) and fails if the page throws or logs an error along the way.
 */
/** Every test starts at the same moment: Wednesday, Dec 2 2026, 10:20 AM local. */
export const NOW = new Date(2026, 11, 2, 10, 20, 0);

export const test = base.extend<{ app: Page; startAt: Date }>({
  startAt: [NOW, { option: true }],
  app: async ({ page, startAt }, use) => {
    // Time runs on, but from a known moment; tests move it with page.clock.
    await page.clock.install({ time: startAt });
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(`console: ${m.text()}`);
    });
    await page.goto("/");
    await expect(page.getByRole("navigation", { name: "Sanctum" })).toBeVisible();
    await use(page);
    expect(errors, "no errors in the page").toEqual([]);
  },
});

export { expect };

/** The sidebar's page buttons, by name ("Today", "Week", ...); a narrow window hides the shortcut hint. */
/** Locked items (sealed) are aria-disabled but still clickable: they explain themselves. */
export const go = (page: Page, name: string) =>
  page.getByRole("navigation", { name: "Sanctum" }).getByRole("button", { name: new RegExp(`^${name}( Ctrl|$)`) }).click({ force: true });

/** The app's own modules and the mock's controls, as the page has them (dev server, no HMR reload). */
export async function mock<T>(page: Page, fn: string): Promise<T> {
  return page.evaluate(async (body) => {
    const m = {
      store: (await import("/src/state/store.ts")).useStore,
      native: (await import("/src/lib/native.ts")).native,
      mock: (window as unknown as { __sanctumMock: unknown }).__sanctumMock,
    };
    return new Function("m", `return (async () => { ${body} })()`)(m);
  }, fn);
}
