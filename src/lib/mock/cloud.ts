/** The account on the mock server: sign-up, sign-in, codes by email, deleting the account, and the accountability partner. */
import type { CloudStatus, PartnerStatus } from "../types";
import { bus } from "../bus";
import { EV, type MockAccount, state, clone } from "./state";
import { leftSync } from "./devices";

function emailCode(a: MockAccount, purpose: "confirm" | "reset") {
  a.code = { digits: String(100000 + ((state.nextId++ * 7919) % 900000)), purpose };
}

function signInAs(email: string) {
  state.cloud.email = email;
  bus.emit(EV.cloud, null);
}

const checkEmail = (email: string) => {
  const e = email.trim().toLowerCase();
  if (!/^[^\s@]+@[^\s@.][^\s@]*\.[^\s@]+$/.test(e) || /\.$/.test(e)) throw "That doesn't look like an email address.";
  return e;
};
const checkPassword = (p: string) => {
  if ([...p].length < 8) throw "Use at least 8 characters.";
  if (new TextEncoder().encode(p).length > 72) throw "Use at most 72 characters. Accented letters and emoji count as two or more.";
};
const checkCode = (c: string) => {
  const d = c.replace(/[\s-]/g, "");
  if (!/^[0-9]{6}$/.test(d)) throw "Enter the 6-digit code from the email.";
  return d;
};
const WRONG_CODE = "That code is wrong or expired. Send a new one.";

export const cloudHandlers: Record<string, (a: any) => unknown> = {
  cloud_status: (): CloudStatus => ({ configured: true, signedIn: !!state.cloud.email, email: state.cloud.email, connecting: false, error: null }),
  cloud_sign_in_google: () => {
    // Google proves the address, so an account on it (with a password or not) is the same one.
    const email = "you@gmail.com";
    const a = state.accounts.get(email) ?? { id: `user-${state.nextId++}`, password: null, google: false, confirmed: false, code: null };
    a.google = true;
    a.confirmed = true;
    state.accounts.set(email, a);
    signInAs(email);
    return cloudHandlers.cloud_status!({});
  },
  cloud_sign_up: ({ email, password }: { email: string; password: string }) => {
    const e = checkEmail(email);
    checkPassword(password);
    const a = state.accounts.get(e);
    // An address that has an account reads the same as a new one, and gets no email.
    if (a?.confirmed) return { step: "code" };
    const next = a ?? { id: `user-${state.nextId++}`, password: null, google: false, confirmed: false, code: null };
    next.password = password;
    emailCode(next, "confirm");
    state.accounts.set(e, next);
    return { step: "code" };
  },
  cloud_sign_in_password: ({ email, password }: { email: string; password: string }) => {
    const e = checkEmail(email);
    if (!password) throw "Enter your password.";
    const a = state.accounts.get(e);
    if (!a || a.password === null || a.password !== password) throw "That email and password don't match.";
    if (!a.confirmed) {
      emailCode(a, "confirm");
      return { step: "code" };
    }
    signInAs(e);
    return { step: "signedIn" };
  },
  cloud_send_code: ({ email, purpose }: { email: string; purpose: "confirm" | "reset" }) => {
    const a = state.accounts.get(checkEmail(email));
    // Sent or not, the reply is the same.
    if (a && (purpose === "reset" || !a.confirmed)) emailCode(a, purpose);
  },
  cloud_confirm: ({ email, code }: { email: string; code: string }) => {
    const e = checkEmail(email);
    const d = checkCode(code);
    const a = state.accounts.get(e);
    const ok = a?.code?.purpose === "confirm" && a.code.digits === d;
    if (a) a.code = null; // a wrong guess burns it
    if (!ok) throw WRONG_CODE;
    a!.confirmed = true;
    signInAs(e);
    return cloudHandlers.cloud_status!({});
  },
  cloud_reset_password: ({ email, code, password }: { email: string; code: string; password: string }) => {
    const e = checkEmail(email);
    const d = checkCode(code);
    checkPassword(password);
    const a = state.accounts.get(e);
    const ok = a?.code?.purpose === "reset" && a.code.digits === d;
    if (a) a.code = null;
    if (!ok) throw WRONG_CODE;
    a!.password = password;
    a!.confirmed = true;
    signInAs(e);
    return cloudHandlers.cloud_status!({});
  },
  cloud_cancel_sign_in: () => undefined,
  cloud_delete_account: () => {
    if (state.session) throw "Deleting the account waits until the seal ends.";
    if (!state.cloud.email) throw "Sign in first.";
    state.cloud = { email: null, partner: null, invite: null, partnerOf: [] };
    // The synced data went with the account: sync is off here, not paused.
    leftSync();
    state.devices.accountSyncs = false;
    state.devices.others = [];
    return cloudHandlers.cloud_status!({});
  },
  cloud_sign_out: () => {
    // As the app: never while sealed.
    if (state.session) throw "Signing out waits until the seal ends.";
    state.cloud = { email: null, partner: null, invite: null, partnerOf: [] };
    // Signing out turns sync off here; joining again takes a code.
    leftSync();
    return cloudHandlers.cloud_status!({});
  },
  cloud_partner: (): PartnerStatus => {
    if (!state.cloud.email) throw "Sign in first.";
    const c = state.cloud;
    return clone({ email: c.email, partner: c.partner, invite: c.partner ? null : c.invite, partnerOf: c.partnerOf });
  },
  cloud_create_invite: () => {
    state.cloud.invite = { link: `http://localhost:5174/invite/mock${state.nextId++}`, expiresAt: new Date(Date.now() + 48 * 3_600_000).toISOString() };
    return cloudHandlers.cloud_partner!({});
  },
  cloud_email_invite: ({ email }: { email: string }) => {
    if (!state.cloud.invite) throw "Make an invite link first.";
    if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email.trim())) throw "That doesn't look like an email address.";
    state.cloud.invitesEmailed = [...(state.cloud.invitesEmailed ?? []), email.trim()];
    return cloudHandlers.cloud_partner!({});
  },
  cloud_cancel_invite: () => {
    state.cloud.invite = null;
    return cloudHandlers.cloud_partner!({});
  },
  cloud_request_removal: ({ cancel }: { cancel: boolean }) => {
    if (!cancel && state.session) throw "Partner changes wait until the seal ends.";
    if (state.cloud.partner) state.cloud.partner.status = cancel ? "active" : "removal_requested";
    return cloudHandlers.cloud_partner!({});
  },
};

export const cloudControls = {
  /** The account on an address, as the mock server holds it. */
  account(email: string): MockAccount | undefined {
    return state.accounts.get(email.trim().toLowerCase());
  },
  /** The last code emailed to an address, as if read from the inbox. */
  emailedCode(email: string): string | null {
    return state.accounts.get(email.trim().toLowerCase())?.code?.digits ?? null;
  },
  accountCount(): number {
    return state.accounts.size;
  },
  /** Someone accepted the invite. */
  partnerJoins(email = "friend@example.com", name: string | null = "Alex") {
    state.cloud.partner = { email, name, status: "active", since: new Date().toISOString() };
    state.cloud.invite = null;
    bus.emit(EV.cloud, null);
  },
};
