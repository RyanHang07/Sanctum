import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { MyAccountTab } from "./MyAccount";
import { mockControls, resetMockBackend } from "../../lib/mockBackend";
import { native } from "../../lib/native";

// Email and password in My Account's sign-in dialog (phase 2.5; a dialog since 2026-12-03): a 6-digit code confirms a new account and sets
// a new password, and nothing on screen says whether an address has an account.

beforeEach(() => resetMockBackend());

const settle = () => act(async () => void (await new Promise((r) => setTimeout(r, 0))));

async function renderPage() {
  render(<MyAccountTab />);
  await settle();
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Sign in with email" })));
  // The dialog, not the form: its submit is the footer's primary button.
  return screen.getByRole("dialog", { name: "Sign in" });
}

const type = (form: HTMLElement, label: string, value: string) => fireEvent.change(within(form).getByLabelText(label), { target: { value } });
const press = async (form: HTMLElement, name: string) => {
  await act(async () => fireEvent.click(within(form).getByRole("button", { name })));
  await settle();
};
const status = () => screen.getByTestId("account-status").textContent;

async function signUp(form: HTMLElement, email: string, password: string) {
  await press(form, "Create an account");
  type(form, "Email", email);
  type(form, "Password", password);
  await press(form, "Create account");
}

describe("Email sign-in", () => {
  it("confirms a new account with the emailed code, and a wrong guess burns it", async () => {
    const form = await renderPage();
    await signUp(form, "New@Example.com", "correct horse");
    expect(within(form).getByText("Enter the code sent to New@Example.com")).toBeInTheDocument();
    // The password isn't kept once it's sent.
    expect(within(form).queryByLabelText("Password")).toBeNull();

    const code = mockControls.emailedCode("new@example.com")!;
    type(form, "6-digit code", code === "000000" ? "111111" : "000000");
    await press(form, "Confirm");
    expect(within(form).getByRole("alert")).toHaveTextContent("That code is wrong or expired. Send a new one.");
    expect(mockControls.emailedCode("new@example.com")).toBeNull();

    await press(form, "Send a new code");
    const fresh = mockControls.emailedCode("new@example.com")!;
    type(form, "6-digit code", `${fresh.slice(0, 3)} ${fresh.slice(3)}`);
    await press(form, "Confirm");
    expect(status()).toBe("Signed in as new@example.com.");
  });

  it("says what's wrong with an address in its own words, not the browser's", async () => {
    const form = await renderPage();
    expect(within(form).getByRole("form", { name: "Email sign-in" })).toHaveAttribute("novalidate");
    type(form, "Email", "me");
    type(form, "Password", "a long password");
    await press(form, "Sign in");
    expect(within(form).getByRole("alert")).toHaveTextContent("That doesn't look like an email address.");
  });

  it("won't sign in until the address is confirmed", async () => {
    const form = await renderPage();
    await signUp(form, "wait@example.com", "a long password");
    await press(form, "Back");
    type(form, "Email", "wait@example.com");
    type(form, "Password", "a long password");
    await press(form, "Sign in");
    expect(status()).toMatch(/^Not signed in\./);
    expect(within(form).getByText("Enter the code sent to wait@example.com")).toBeInTheDocument();
  });

  it("never says whether an address has an account", async () => {
    await native.cloudSignUp("taken@example.com", "first password");
    await native.cloudConfirm("taken@example.com", mockControls.emailedCode("taken@example.com")!);
    await native.cloudSignOut();
    const form = await renderPage();

    // Signing up on a taken address reads like a new one, and emails nothing.
    await signUp(form, "taken@example.com", "second password");
    expect(within(form).getByText("Enter the code sent to taken@example.com")).toBeInTheDocument();
    expect(mockControls.emailedCode("taken@example.com")).toBeNull();
    expect(mockControls.account("taken@example.com")!.password).toBe("first password");

    // A wrong password and an unknown address get the same words.
    await press(form, "Back");
    type(form, "Email", "taken@example.com");
    type(form, "Password", "wrong password");
    await press(form, "Sign in");
    const wrong = within(form).getByRole("alert").textContent;
    type(form, "Email", "nobody@example.com");
    await press(form, "Sign in");
    expect(within(form).getByRole("alert").textContent).toBe(wrong);

    // Asking for a reset reads the same for both too.
    await press(form, "Forgot password");
    type(form, "Email", "nobody@example.com");
    await press(form, "Send code");
    expect(within(form).getByRole("status")).toHaveTextContent("If nobody@example.com can use it, a 6-digit code is on its way.");
  });

  it("sets a new password with a reset code", async () => {
    await native.cloudSignUp("me@example.com", "old password");
    await native.cloudConfirm("me@example.com", mockControls.emailedCode("me@example.com")!);
    await native.cloudSignOut();
    const form = await renderPage();

    await press(form, "Forgot password");
    expect(within(form).queryByLabelText("Password")).toBeNull();
    type(form, "Email", "me@example.com");
    await press(form, "Send code");
    type(form, "6-digit code", mockControls.emailedCode("me@example.com")!);
    type(form, "New password", "short");
    await press(form, "Set password");
    expect(within(form).getByRole("alert")).toHaveTextContent("Use at least 8 characters.");
    type(form, "New password", "new password");
    await press(form, "Set password");
    expect(status()).toBe("Signed in as me@example.com.");

    await native.cloudSignOut();
    await expect(native.cloudSignInPassword("me@example.com", "old password")).rejects.toBe("That email and password don't match.");
    expect(await native.cloudSignInPassword("me@example.com", "new password")).toEqual({ step: "signedIn" });
  });

  it("lands Google and a password on one address in one account", async () => {
    // Google first, then a password set through Forgot password.
    await native.cloudSignInGoogle();
    const id = mockControls.account("you@gmail.com")!.id;
    await native.cloudSignOut();
    await native.cloudSendCode("you@gmail.com", "reset");
    await native.cloudResetPassword("you@gmail.com", mockControls.emailedCode("you@gmail.com")!, "a password");
    await native.cloudSignOut();
    expect(await native.cloudSignInPassword("you@gmail.com", "a password")).toEqual({ step: "signedIn" });
    expect(mockControls.account("you@gmail.com")!.id).toBe(id);
    expect(mockControls.accountCount()).toBe(1);
  });

  it("lands a password account and Google on one address in one account", async () => {
    await native.cloudSignUp("you@gmail.com", "a password");
    await native.cloudConfirm("you@gmail.com", mockControls.emailedCode("you@gmail.com")!);
    const id = mockControls.account("you@gmail.com")!.id;
    await native.cloudSignOut();
    await native.cloudSignInGoogle();
    expect(mockControls.account("you@gmail.com")).toMatchObject({ id, google: true, password: "a password" });
    expect(mockControls.accountCount()).toBe(1);
  });
});
