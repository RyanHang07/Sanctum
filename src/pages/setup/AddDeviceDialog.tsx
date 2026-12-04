import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import { Button } from "../../components/Button";
import { Dialog } from "../../components/controls";
import { errorText, native } from "../../lib/native";
import { useSwap } from "../../lib/useSwap";
import { useMotion } from "../../lib/useMotion";
import { DUR, gsap, RISE_FROM, RISE_STAGGER, RISE_TO, useGSAP } from "../../lib/gsap";
import { DEVICES } from "../headlines";
import { Body, Footer, usePoll } from "./dialogParts";

// --- Add a device: the code on screen ---

function mmss(ms: number): string {
  const s = Math.max(0, Math.ceil(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/**
 * Add a device and New code wait this long after a code is made (2026-12-03). The server holds
 * an account to the same 30 seconds, and to 10 codes an hour (sync_pairings_rate), and says so
 * in its own words if it's asked sooner.
 */
const CODE_WAIT_MS = 30_000;
let codeMadeAt: number | null = null;

/** Forgets when the last code was made (tests). */
export function resetCodeWait() {
  codeMadeAt = null;
}

/** Whole seconds until another code can be made, 0 when it can; counts down once a second. */
export function useCodeWait(): number {
  const [, tick] = useReducer((n: number) => n + 1, 0);
  const left = codeMadeAt === null ? 0 : Math.max(0, codeMadeAt + CODE_WAIT_MS - Date.now());
  const waiting = left > 0;
  useEffect(() => {
    if (!waiting) return;
    const id = window.setInterval(tick, 1000);
    return () => window.clearInterval(id);
  }, [waiting]);
  return Math.ceil(left / 1000);
}

export function AddDeviceDialog({ onClose }: { onClose: () => void }) {
  const [code, setCode] = useState<{ code: string; expiresAt: number } | null>(null);
  const [sentTo, setSentTo] = useState<string | null>(null);
  // Why the code is over: it ran out, or the other device typed it wrong (nothing was sent).
  const [expired, setExpired] = useState<string | false>(false);
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now());
  const make = useCallback(async () => {
    setExpired(false);
    setError(null);
    try {
      const made = await native.devicesOffer();
      codeMadeAt = Date.now();
      setCode(made);
    } catch (e) {
      setError(errorText(e));
    }
  }, []);
  // One code per opening: StrictMode's second run of this effect would ask the server for
  // another, and the rate limit would refuse it.
  const asked = useRef(false);
  useEffect(() => {
    if (asked.current) return;
    asked.current = true;
    void make();
  }, [make]);
  const wait = useCodeWait();
  usePoll(!!code && !sentTo && !expired, async () => {
    setNow(Date.now());
    try {
      const s = await native.devicesOfferPoll();
      if (s.state === "sent") setSentTo(s.name);
      else if (s.state === "wrong") setExpired(`The code was typed wrong on ${s.name}. Nothing was sent.`);
      else if (s.state === "expired") setExpired("This code expired.");
    } catch (e) {
      setError(errorText(e));
    }
  });
  const close = () => {
    if (!sentTo) void native.devicesOfferCancel();
    onClose();
  };
  const { ref, shown } = useSwap(sentTo ? "sent" : "code", "devices-offer-swap");
  // The card rises in first (Dialog's rise-in, over `enter`), then what's in it cascades in, as
  // Older pages and Add a note open (2026-12-03): before, the headline and code showed at full
  // strength inside a card that was still arriving. Hidden before the first paint; reduced
  // motion lands it all at once.
  const { run } = useMotion(ref);
  useGSAP(
    () => {
      const body = ref.current?.firstElementChild;
      if (!body) return;
      run(() => gsap.timeline({ id: "devices-offer-in" }).fromTo(Array.from(body.children), RISE_FROM, { ...RISE_TO, stagger: RISE_STAGGER }, DUR.enter - 0.06));
    },
    { scope: ref },
  );
  return (
    <Dialog label="Add a device" onClose={close} width={440} top={130}>
      <div ref={ref}>
        {shown === "sent" ? (
          <Body title={DEVICES.sent}>
            <p className="m-0 text-body leading-normal text-text-2">Sent to {sentTo}. Finish joining on that device.</p>
          </Body>
        ) : (
          <Body title={DEVICES.offer}>
            <p className="m-0 text-body leading-normal text-text-2">On your other device, sign in to the same account, open Setup › My Account, and choose Join.</p>
            <span data-testid="pair-code" className="font-mono text-[32px] font-semibold tracking-[0.18em] text-text">
              {code ? `${code.code.slice(0, 3)} ${code.code.slice(3)}` : "··· ···"}
            </span>
            <span className="text-meta text-muted">
              {expired ? expired : code ? `Works once, for ${mmss(code.expiresAt - now)}` : "Making a code"}
            </span>
          </Body>
        )}
      </div>
      <Footer error={error}>
        {expired ? (
          <Button variant="quiet" disabled={wait > 0} onClick={() => void make()}>
            {wait > 0 ? `New code in ${wait}s` : "New code"}
          </Button>
        ) : null}
        <Button variant={sentTo ? "primary" : "ghost"} className="ml-auto" onClick={close}>
          {sentTo ? "Done" : "Cancel"}
        </Button>
      </Footer>
    </Dialog>
  );
}
