import { expect, go, mock, test, type Page } from "./fixtures";

async function openAccount(app: Page) {
  await go(app, "Setup");
  await app.getByRole("tab", { name: "My Account" }).click();
  // Email sign-in opens in a dialog from the Sign in row (2026-12-03).
  // Its submit button sits in the dialog's footer, outside the form.
  await app.getByRole("button", { name: "Sign in with email" }).click();
  return app.getByRole("dialog", { name: "Sign in" });
}

const code = (app: Page, email: string) => mock<string | null>(app, `return m.mock.emailedCode(${JSON.stringify(email)});`);

test.describe("email sign-in", () => {
  test("sign in stays off until both fields have something", async ({ app }) => {
    const form = await openAccount(app);
    const submit = form.getByRole("button", { name: "Sign in", exact: true });
    await expect(submit).toBeDisabled();
    await form.getByRole("textbox", { name: "Email" }).fill("   ");
    await form.getByLabel("Password").fill("x");
    await expect(submit).toBeDisabled();
  });

  test("create an account, confirm with a pasted code, and land signed in", async ({ app }) => {
    const form = await openAccount(app);
    await form.getByRole("button", { name: "Create an account" }).click();
    // Mixed case and spaces around the address are the same address.
    await form.getByRole("textbox", { name: "Email" }).fill("  New.Person@Example.com ");
    await form.getByLabel("Password").fill("long enough");
    await form.getByLabel("Password").press("Enter");
    const field = form.getByRole("textbox", { name: "6-digit code" });
    await expect(field).toBeFocused();
    await expect(form).toContainText("Enter the code sent to New.Person@Example.com");
    const digits = (await code(app, "new.person@example.com"))!;
    expect(digits).toMatch(/^\d{6}$/);
    // Pasted from an email client, with a space in the middle.
    await field.fill(`${digits.slice(0, 3)} ${digits.slice(3)}`);
    await field.press("Enter");
    await expect(app.getByRole("region", { name: "Account", exact: true })).toContainText("new.person@example.com");
    await expect(app.getByRole("dialog", { name: "Sign in" })).toBeHidden();
  });

  test("a short password is refused before anything is sent", async ({ app }) => {
    const form = await openAccount(app);
    await form.getByRole("button", { name: "Create an account" }).click();
    await form.getByRole("textbox", { name: "Email" }).fill("short@example.com");
    await form.getByLabel("Password").fill("1234567");
    await form.getByRole("button", { name: "Create account" }).click();
    await expect(form.getByRole("alert")).toHaveText(/8 characters/);
    expect(await mock<number>(app, "return m.mock.accountCount();")).toBe(0);
  });

  test("a wrong code is burned: the right one no longer works after it", async ({ app }) => {
    const form = await openAccount(app);
    await form.getByRole("button", { name: "Create an account" }).click();
    await form.getByRole("textbox", { name: "Email" }).fill("burn@example.com");
    await form.getByLabel("Password").fill("long enough");
    await form.getByRole("button", { name: "Create account" }).click();
    const digits = (await code(app, "burn@example.com"))!;
    const field = form.getByRole("textbox", { name: "6-digit code" });
    await field.fill(digits === "000000" ? "111111" : "000000");
    await field.press("Enter");
    await expect(form.getByRole("alert")).toBeVisible();
    await field.fill(digits);
    await field.press("Enter");
    await expect(form.getByRole("alert")).toBeVisible();
    // A new code works.
    await form.getByRole("button", { name: "Send a new code" }).click();
    const fresh = (await code(app, "burn@example.com"))!;
    await field.fill(fresh);
    await field.press("Enter");
    await expect(app.getByRole("region", { name: "Account", exact: true })).toContainText("burn@example.com");
  });

  test("forgot password reads the same for an address with no account", async ({ app }) => {
    const form = await openAccount(app);
    await form.getByRole("button", { name: "Forgot password" }).click();
    await form.getByRole("textbox", { name: "Email" }).fill("nobody@example.com");
    await form.getByRole("button", { name: "Send code" }).click();
    await expect(form.getByRole("status")).toContainText("If nobody@example.com can use it");
    await expect(form.getByRole("textbox", { name: "6-digit code" })).toBeVisible();
    expect(await mock<number>(app, "return m.mock.accountCount();")).toBe(0);
  });

  test("double-clicking create account makes one account and one code", async ({ app }) => {
    const form = await openAccount(app);
    await form.getByRole("button", { name: "Create an account" }).click();
    await form.getByRole("textbox", { name: "Email" }).fill("twice@example.com");
    await form.getByLabel("Password").fill("long enough");
    await form.getByRole("button", { name: "Create account" }).dblclick();
    await expect(form.getByRole("textbox", { name: "6-digit code" })).toBeVisible();
    expect(await mock<number>(app, "return m.mock.accountCount();")).toBe(1);
  });

  test("signed out, This device stays out of the way", async ({ app }) => {
    // Was: This device showed signed out, without "Go to My Account" (2026-12-02). Since
    // 2026-12-03 it shows only once signed in, or to say a lost sign-in paused sync.
    await go(app, "Setup");
    await app.getByRole("tab", { name: "My Account" }).click();
    await expect(app.getByRole("button", { name: "Sign in with email" })).toBeVisible();
    await expect(app.getByRole("region", { name: "This device" })).toHaveCount(0);
  });
});
