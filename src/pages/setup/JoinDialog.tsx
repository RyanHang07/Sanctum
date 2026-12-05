import { useEffect, useState } from "react";
import { Button, Kbd } from "../../components/Button";
import { Dialog } from "../../components/controls";
import { EVENTS, errorText, native, onNative } from "../../lib/native";
import type { JoinCounts } from "../../lib/types";
import { useSingleFlight } from "../../lib/useSingleFlight";
import { useSwap } from "../../lib/useSwap";
import { useStore } from "../../state/store";
import { ACCOUNT, DEVICES } from "../headlines";
import { Body, Footer, usePoll } from "./dialogParts";
import { SignInBody, SignInSubmit, useSubmitState } from "./SignIn";

// --- Join: the code (or recovery key), then the replace screen ---

type JoinStep = { kind: "enter" } | { kind: "waiting" } | { kind: "ready"; from: string; madeAt: number; counts: JoinCounts; empty: boolean };

function plural(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** When the copy was made: "Copied today at 3:04 PM", or with its date. An old copy put back in
 *  place shows its age here (security review 2026-12-01). */
export function copiedLine(madeAt: number, now = Date.now()): string {
  const at = new Date(madeAt);
  const time = at.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });
  if (at.toDateString() === new Date(now).toDateString()) return `Copied today at ${time}`;
  const day = at.toLocaleDateString("en-US", { month: "short", day: "numeric", ...(at.getFullYear() === new Date(now).getFullYear() ? {} : { year: "numeric" }) });
  return `Copied ${day} at ${time}`;
}

/** "On this device now: 12 routines, 40 todos, …", or the fresh-install line. */
export function countsLine(c: JoinCounts, empty: boolean): string {
  if (empty) return "This device has no data of its own yet.";
  const parts = [
    c.routines && plural(c.routines, "routine"),
    c.todos && plural(c.todos, "todo"),
    c.trackers && plural(c.trackers, "tracker"),
    c.notes && plural(c.notes, "note"),
    c.journalDays && plural(c.journalDays, "journal day"),
    c.sessions && plural(c.sessions, "focus session"),
  ].filter(Boolean);
  return `On this device now: ${parts.join(", ")}.`;
}

export function JoinDialog({ recovery = false, onClose, reload = () => window.location.reload() }: { recovery?: boolean; onClose: () => void; reload?: () => void }) {
  const sealed = useStore((s) => s.appState === "sealed");
  const [step, setStep] = useState<JoinStep>({ kind: "enter" });
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // From first run nobody is signed in yet: sign in here, with the account the other device uses.
  const [signedIn, setSignedIn] = useState<boolean | null>(null);
  const [connecting, setConnecting] = useState(false);
  const [submitState, setSubmitState] = useSubmitState();
  useEffect(() => {
    const check = () =>
      void native.cloudStatus().then(
        (c) => {
          setSignedIn(c.signedIn && !c.connecting);
          setConnecting(c.connecting);
        },
        () => setSignedIn(false),
      );
    check();
    const off = onNative(EVENTS.cloud, check);
    return () => void off.then((f) => f());
  }, []);
  const view = signedIn === false ? "signin" : step.kind === "ready" ? "ready" : "enter";
  const { ref, shown } = useSwap(view, "devices-join-swap");

  const submit = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      if (recovery) {
        const s = await native.devicesRecover(typed);
        if (s.state === "ready") setStep({ kind: "ready", from: s.from, madeAt: s.madeAt, counts: s.counts, empty: s.empty });
      } else {
        await native.devicesJoinCode(typed);
        setStep({ kind: "waiting" });
      }
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  usePoll(step.kind === "waiting", async () => {
    try {
      const s = await native.devicesJoinPoll();
      if (s.state === "ready") setStep({ kind: "ready", from: s.from, madeAt: s.madeAt, counts: s.counts, empty: s.empty });
      else if (s.state === "none") setStep({ kind: "enter" });
    } catch (e) {
      setError(errorText(e));
      setStep({ kind: "enter" });
    }
  });
  const cancel = () => {
    void native.devicesJoinCancel();
    onClose();
  };
  const replace = useSingleFlight(async () => {
    setBusy(true);
    setError(null);
    try {
      await native.devicesJoinConfirm();
      reload();
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  });

  const ready = step.kind === "ready" ? step : null;
  return (
    <Dialog label={shown === "ready" ? "Replace this device's data" : recovery ? "Use a recovery key" : "Join"} onClose={cancel} width={480} top={110} alert={shown === "ready"}>
      <div ref={ref}>
        {shown === "signin" ? (
          <SignInBody
            title={ACCOUNT.signIn}
            lead="Sign in first, with the account your other device uses."
            connecting={connecting}
            onSignedIn={() => void native.cloudStatus().then((c) => setSignedIn(c.signedIn && !c.connecting))}
            onSubmitState={setSubmitState}
            onError={setError}
          />
        ) : shown === "ready" && ready ? (
          <Body title={DEVICES.join}>
            <p className="m-0 text-body leading-normal text-text-2">
              This device's routines, todos, trackers, notes, journal, focus history and activity are removed and replaced with your synced data from {ready.from}. A copy of this device's
              data is saved to Backups first. You can open it later from Setup › My Account › Your Data, but it won't sync.
            </p>
            <p data-testid="join-counts" className="m-0 text-meta text-muted">
              {copiedLine(ready.madeAt)}. {countsLine(ready.counts, ready.empty)}
            </p>
          </Body>
        ) : (
          <Body title={recovery ? DEVICES.recovery : DEVICES.code}>
            <p className="m-0 text-body leading-normal text-text-2">
              {recovery
                ? "The 52 letters and numbers you saved when sync was turned on."
                : "On a device that syncs, open Setup › My Account and choose Add a device. Sign in to the same account on both."}
            </p>
            <input
              aria-label={recovery ? "Recovery key" : "Code"}
              autoFocus
              value={typed}
              disabled={step.kind === "waiting"}
              inputMode={recovery ? "text" : "numeric"}
              placeholder={recovery ? "XXXX-XXXX-…" : "000 000"}
              onChange={(e) => {
                setTyped(e.target.value);
                setError(null);
              }}
              onKeyDown={(e) => e.key === "Enter" && void submit()}
              className={`h-control rounded-control border border-line-input bg-raised px-3 font-mono text-body text-text transition-colors duration-ui ease-ui placeholder:text-muted hover:border-check-line focus:border-sealed ${recovery ? "w-full" : "w-[160px] tracking-[0.18em]"}`}
            />
            {step.kind === "waiting" ? <span className="text-meta text-muted">Waiting for your other device</span> : null}
            {/* A wrong code or key reads in full under the field, as sign-in's errors do (2026-12-03):
                in the footer it shared a line with Cancel and Continue. */}
            {error ? (
              <span role="alert" className="break-words text-meta text-broken-text">
                {error}
              </span>
            ) : null}
          </Body>
        )}
      </div>
      <Footer error={shown === "enter" ? null : error}>
        <Button variant="ghost" className="ml-auto" disabled={busy} onClick={cancel}>
          Cancel
        </Button>
        {shown === "signin" ? (
          connecting ? null : <SignInSubmit state={submitState} />
        ) : shown === "ready" ? (
          <Button variant="danger" disabled={busy || sealed} onClick={() => void replace()}>
            {sealed ? "Waits until the seal ends" : busy ? "Replacing…" : "Replace this device's data"}
          </Button>
        ) : (
          <Button variant="primary" className="gap-[10px]" disabled={busy || step.kind === "waiting" || !typed.trim()} onClick={() => void submit()}>
            Continue
            <Kbd onFill>↵</Kbd>
          </Button>
        )}
      </Footer>
    </Dialog>
  );
}
