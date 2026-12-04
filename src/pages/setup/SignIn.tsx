import { useState } from "react";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/controls";
import { errorText, native } from "../../lib/native";
import { ACCOUNT } from "../headlines";
import { Body, Footer } from "./dialogParts";
import { EmailSignIn, type SubmitState } from "./EmailSignIn";

// The way in, one body for every place that signs in: the join dialog (first run and This device)
// and My Account's sign-in dialog (2026-12-03). Email and password lead, with the dialog's primary
// button as their submit; Google sits beneath the body.

const FORM = "sanctum-email-sign-in";

/** The footer's submit, as the email form last reported it. */
export function useSubmitState() {
  return useState<SubmitState>({ label: "Sign in", disabled: true });
}

export function SignInBody({
  title,
  lead,
  connecting,
  onSignedIn,
  onSubmitState,
  onError,
}: {
  title: string;
  lead: string;
  /** Google is open in the browser: nothing to type here until it finishes or is cancelled. */
  connecting: boolean;
  onSignedIn: () => void;
  onSubmitState: (s: SubmitState) => void;
  onError: (e: string | null) => void;
}) {
  const google = () => {
    onError(null);
    void native.cloudSignInGoogle().catch((e) => onError(errorText(e)));
  };
  return (
    <Body title={title}>
      <p className="m-0 text-body leading-normal text-text-2">{lead}</p>
      {connecting ? (
        <span className="text-meta text-muted">Finish signing in in your browser</span>
      ) : (
        <>
          <EmailSignIn formId={FORM} onSignedIn={onSignedIn} onSubmitState={onSubmitState} />
          {/* Google and a password on one address are one account (Supabase identity linking). */}
          <div className="flex items-center gap-2 border-t border-line-soft pt-3">
            <span className="grow text-meta text-muted">Or use your Google account</span>
            <Button variant="raised" size="sm" onClick={google}>
              Sign in with Google
            </Button>
          </div>
        </>
      )}
    </Body>
  );
}

/** The dialog's primary button, submitting the email form from the footer. */
export function SignInSubmit({ state }: { state: SubmitState }) {
  return (
    <Button type="submit" form={FORM} variant="primary" disabled={state.disabled}>
      {state.label}
    </Button>
  );
}

/** My Account's sign-in: the same body as the join dialog, on its own. */
export function SignInDialog({ connecting, onClose, onSignedIn }: { connecting: boolean; onClose: () => void; onSignedIn: () => void }) {
  const [submit, setSubmit] = useSubmitState();
  const [error, setError] = useState<string | null>(null);
  const cancel = () => {
    if (connecting) void native.cloudCancelSignIn();
    onClose();
  };
  return (
    <Dialog label="Sign in" onClose={cancel} width={480} top={110}>
      <SignInBody
        title={ACCOUNT.signIn}
        lead="Sync and your partner use it. Everything else works without one."
        connecting={connecting}
        onSignedIn={onSignedIn}
        onSubmitState={setSubmit}
        onError={setError}
      />
      <Footer error={error}>
        <Button variant="ghost" className="ml-auto" onClick={cancel}>
          Cancel
        </Button>
        {connecting ? null : <SignInSubmit state={submit} />}
      </Footer>
    </Dialog>
  );
}
