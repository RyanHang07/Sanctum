import { useEffect, useState, type FormEvent } from "react";
import { Button } from "../../components/Button";
import { errorText, native } from "../../lib/native";

// Email and password, inside the sign-in dialog (SignIn.tsx; phase 2.5, decided 2026-12-01).
// Its submit is the dialog's primary button in the footer, tied to this form by `formId`. A new account and a new
// password are both confirmed with the 6-digit code from the email, typed here. Replies never
// say whether an address has an account: the code step reads the same either way.

type Mode = "signIn" | "signUp" | "forgot" | "confirm" | "reset";

const field =
  "h-control-sm min-w-0 grow rounded-control border border-line-input bg-transparent px-2 text-meta text-text transition-colors duration-ui ease-ui placeholder:text-muted hover:border-check-line focus:border-sealed";

function Field(props: { label: string; type?: string; value: string; onChange: (v: string) => void; autoComplete?: string; placeholder?: string; autoFocus?: boolean; inputMode?: "numeric" }) {
  return (
    <input
      aria-label={props.label}
      type={props.type ?? "text"}
      value={props.value}
      autoComplete={props.autoComplete}
      placeholder={props.placeholder}
      autoFocus={props.autoFocus}
      inputMode={props.inputMode}
      spellCheck={false}
      onChange={(e) => props.onChange(e.target.value)}
      className={field}
    />
  );
}

/** What the footer's submit button says, and whether it can be pressed. */
export type SubmitState = { label: string; disabled: boolean };

export function EmailSignIn({ formId, onSignedIn, onSubmitState }: { formId: string; onSignedIn: () => void; onSubmitState: (s: SubmitState) => void }) {
  const [mode, setMode] = useState<Mode>("signIn");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  const go = (next: Mode) => {
    setMode(next);
    setError(null);
    setNote(null);
    setCode("");
    // A password typed for one step never carries into a new one.
    if (next === "reset" || next === "forgot") setPassword("");
  };

  const run = async (f: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await f();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const toCode = (purpose: "confirm" | "reset") => {
    go(purpose);
    setNote(`If ${email.trim()} can use it, a 6-digit code is on its way.`);
  };

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    void run(async () => {
      if (mode === "signIn" || mode === "signUp") {
        const step = mode === "signIn" ? await native.cloudSignInPassword(email, password) : await native.cloudSignUp(email, password);
        setPassword("");
        if (step.step === "signedIn") onSignedIn();
        else toCode("confirm");
      } else if (mode === "forgot") {
        await native.cloudSendCode(email, "reset");
        toCode("reset");
      } else if (mode === "confirm") {
        await native.cloudConfirm(email, code);
        onSignedIn();
      } else {
        await native.cloudResetPassword(email, code, password);
        setPassword("");
        onSignedIn();
      }
    });
  };

  const resend = () =>
    void run(async () => {
      await native.cloudSendCode(email, mode === "reset" ? "reset" : "confirm");
      setCode("");
      setNote("A new code is on its way. The last one no longer works.");
    });

  const action = { signIn: "Sign in", signUp: "Create account", forgot: "Send code", confirm: "Confirm", reset: "Set password" }[mode];
  const ready =
    (mode === "signIn" || mode === "signUp") ? !!email.trim() && !!password : mode === "forgot" ? !!email.trim() : mode === "confirm" ? !!code.trim() : !!code.trim() && !!password;
  const coding = mode === "confirm" || mode === "reset";
  const disabled = !ready || busy;
  useEffect(() => onSubmitState({ label: action, disabled }), [action, disabled, onSubmitState]);

  return (
    <form id={formId} aria-label="Email sign-in" noValidate onSubmit={submit} className="flex flex-col gap-2">
      {mode === "signIn" ? null : (
        <span className="text-body">{mode === "signUp" ? "Create an account" : mode === "forgot" ? "Reset your password" : `Enter the code sent to ${email.trim()}`}</span>
      )}
      {coding ? null : (
        <div className="flex items-center gap-2">
          <Field label="Email" type="email" autoComplete="email" placeholder="you@example.com" value={email} onChange={setEmail} />
          {mode === "forgot" ? null : (
            <Field label="Password" type="password" autoComplete={mode === "signUp" ? "new-password" : "current-password"} placeholder="Password" value={password} onChange={setPassword} />
          )}
        </div>
      )}
      {coding ? (
        <div className="flex items-center gap-2">
          <Field label="6-digit code" inputMode="numeric" autoComplete="one-time-code" placeholder="123456" value={code} onChange={setCode} autoFocus />
          {mode === "reset" ? <Field label="New password" type="password" autoComplete="new-password" placeholder="New password" value={password} onChange={setPassword} /> : null}
        </div>
      ) : null}
      <div className="flex flex-wrap items-center gap-2">
        {mode === "signIn" ? (
          <>
            <Button variant="quiet" size="sm" onClick={() => go("signUp")}>
              Create an account
            </Button>
            <Button variant="quiet" size="sm" onClick={() => go("forgot")}>
              Forgot password
            </Button>
          </>
        ) : coding ? (
          <>
            <Button variant="quiet" size="sm" disabled={busy} onClick={resend}>
              Send a new code
            </Button>
            <Button variant="quiet" size="sm" onClick={() => go("signIn")}>
              Back
            </Button>
          </>
        ) : (
          <Button variant="quiet" size="sm" onClick={() => go("signIn")}>
            Back to sign in
          </Button>
        )}
      </div>
      {mode === "signUp" ? <span className="text-meta text-muted">At least 8 characters. Sanctum emails you a code to confirm the address.</span> : null}
      {note ? (
        <span role="status" className="text-meta text-muted">
          {note}
        </span>
      ) : null}
      {error ? (
        <span role="alert" className="text-meta text-broken-text">
          {error}
        </span>
      ) : null}
    </form>
  );
}
