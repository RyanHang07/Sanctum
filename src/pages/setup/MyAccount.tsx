import { useEffect, useState } from "react";
import { Button } from "../../components/Button";
import { errorText, native } from "../../lib/native";
import { DeleteAccount, useCloud } from "./Account";
import { ConnectionsSection } from "./Connections";
import { DangerZone, DataSection } from "./Data";
import { DevicesSection } from "./Devices";
import { Cascade, Row, Section } from "./parts";
import { SignInDialog } from "./SignIn";
import { StatusLine } from "./status";

// Setup › My Account (phase 2.5, decided 2026-12-01): everything tied to who you are and where
// your data lives, as parts of one page. Each part keeps the id of the tab it came from, so a
// link to "calendar" or "data" opens this page at that part. The account is its email address:
// no picture and no profile fields.

/** Signed in or not, and the way in. Sanctum works fully without an account. */
function SignInSection() {
  const { status, error, setError, load } = useCloud();
  const [dialog, setDialog] = useState(false);
  const signedIn = !!status?.signedIn && !status.connecting;
  // Signed in either way, by email here or Google in the browser: the dialog has done its job.
  useEffect(() => {
    if (signedIn) setDialog(false);
  }, [signedIn]);
  if (!status) return null;
  if (!status.configured) {
    return (
      <Section title="Account">
        <StatusLine tone="off" testId="account-status">
          Accounts aren’t set up in this build.
        </StatusLine>
      </Section>
    );
  }
  return (
    <Section title="Account">
      {signedIn ? (
        <StatusLine tone="ok" testId="account-status">
          Signed in as {status.email ?? "your account"}.
        </StatusLine>
      ) : (
        <StatusLine tone="off" testId="account-status">
          Not signed in. Partner and sync need an account; everything else works without one.
        </StatusLine>
      )}
      {signedIn ? (
        <Row label="Sign out" hint="This device’s data stays">
          <Button variant="quiet" size="sm" onClick={() =>
              void native
                .cloudSignOut()
                .then(() => load())
                .catch((e) => setError(errorText(e)))
            }
          >
            Sign out
          </Button>
        </Row>
      ) : status.connecting && !dialog ? (
        <Row label="Finish signing in in your browser">
          <Button variant="quiet" size="sm" onClick={() => void native.cloudCancelSignIn()}>
            Cancel
          </Button>
        </Row>
      ) : (
        <Row label="Sign in">
          <span className="flex gap-2">
            <Button variant="primary" size="sm" onClick={() => setDialog(true)}>
              Sign in with email
            </Button>
            <Button variant="primary" size="sm" onClick={() => void native.cloudSignInGoogle().catch((e) => setError(errorText(e)))}>
              Sign in with Google
            </Button>
          </span>
        </Row>
      )}
      {dialog ? <SignInDialog connecting={status.connecting} onClose={() => setDialog(false)} onSignedIn={() => void load()} /> : null}
      {error ? <p className="m-0 border-t border-line-soft px-[14px] py-2 text-body text-broken-text">{error}</p> : null}
    </Section>
  );
}

/** Deleting the account ends the page, apart from Your Data's Start over. Signed in only. */
function DeleteAccountSection() {
  const { status, load } = useCloud();
  if (!status?.configured || !status.signedIn || status.connecting) return null;
  return (
    <Section title="Delete account" className="border-danger-line">
      <DeleteAccount onDone={load} />
    </Section>
  );
}

export function MyAccountTab() {
  return (
    <Cascade>
      <div data-setup-section="account" className="flex scroll-mt-2 flex-col gap-4">
        <SignInSection />
      </div>
      <div data-setup-section="devices" className="flex scroll-mt-2 flex-col gap-4">
        <DevicesSection />
      </div>
      <div data-setup-section="calendar" className="flex scroll-mt-2 flex-col gap-4">
        <ConnectionsSection />
      </div>
      <div data-setup-section="data" className="flex scroll-mt-2 flex-col gap-4">
        <DataSection titled />
        <DangerZone withAccount={false} />
        <DeleteAccountSection />
      </div>
    </Cascade>
  );
}
