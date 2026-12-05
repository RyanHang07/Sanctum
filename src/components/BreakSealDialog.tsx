import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { Button, Kbd } from "./Button";
import { Dialog } from "./controls";
import { CheckIcon, XIcon } from "./icons";
import { errorText, native } from "../lib/native";
import { countdown } from "../lib/time";
import type { LadderView } from "../lib/types";
import { HEADLINE } from "../pages/headlines";
import { useStore } from "../state/store";

// Break the seal (design/screens/Unlock.dc.html): the ladder, one level at a time.
// Rust holds the state; this dialog shows it and polls while something is running.

export const MIN_REASON = 50;
const POLL_MS = 1000;

type StepState = "todo" | "now" | "done" | "ok" | "no";

function Badge({ n, state }: { n: number; state: StepState }) {
  const cls = {
    todo: "border border-line-input text-muted",
    now: "border border-sealed-line bg-sealed-tint text-text",
    done: "bg-line text-text-2",
    ok: "border border-event-line bg-event-tint text-event",
    no: "border border-broken-line bg-broken-tint text-broken-text",
  }[state];
  return (
    <span className={`flex h-[22px] w-[22px] shrink-0 items-center justify-center rounded-full font-mono text-micro ${cls}`}>
      {state === "done" || state === "ok" ? <CheckIcon size={9} /> : state === "no" ? <XIcon size={9} /> : n}
    </span>
  );
}

function Steps({ v }: { v: LadderView }) {
  const third: StepState = v.outcome === "denied" || v.outcome === "expired" ? "no" : v.level === 3 ? "now" : "todo";
  const rows: [string, StepState, string][] = [
    [v.level > 1 ? "Reason given, waited 5 minutes" : "Give a reason, then wait 5 minutes", v.level > 1 ? "done" : "now", v.level > 1 ? "Done" : ""],
    ["Retype a paragraph", v.level > 2 ? "done" : v.level === 2 ? "now" : "todo", v.level > 2 ? "Done" : ""],
    [
      v.partner ? `${v.partner} approves` : "End the session",
      third,
      v.stage === "partner" ? "Pending" : v.stage === "solo" ? "Running" : v.outcome === "denied" ? "Denied" : v.outcome === "expired" ? "Expired" : "",
    ],
  ];
  return (
    <ol className="m-0 flex list-none flex-col gap-[10px] px-[18px] py-[14px]">
      {rows.map(([label, state, meta], i) => (
        <li key={label} className="flex items-center gap-[10px]">
          <Badge n={i + 1} state={state} />
          <span className={`grow text-body ${state === "done" ? "text-muted" : state === "todo" ? "text-muted" : "text-text"}`}>{label}</span>
          <span className="text-meta text-muted">{meta}</span>
        </li>
      ))}
    </ol>
  );
}

function Quote({ children }: { children: ReactNode }) {
  return <div className="rounded-panel border border-line bg-panel-footer px-3 py-[10px] text-body leading-normal text-text-2">“{children}”</div>;
}

function Spinner() {
  return (
    <svg className="shrink-0 animate-spin" width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <circle cx="12" cy="12" r="9" className="stroke-line-input" strokeWidth="2.5" />
      <path d="M21 12a9 9 0 0 0-9-9" className="stroke-sealed" strokeWidth="2.5" strokeLinecap="round" />
    </svg>
  );
}

const minutesAgo = (t: number) => {
  const m = Math.max(0, Math.floor((Date.now() - t) / 60_000));
  return m === 0 ? "just now" : `${m} min ago`;
};
const minutesLeft = (t: number) => Math.max(0, Math.ceil((t - Date.now()) / 60_000));

/** The session is over: how it ended. */
function Result() {
  const result = useStore((s) => s.unlockResult);
  const clear = useStore((s) => s.setUnlockResult);
  if (!result) return null;
  const done = () => clear(null);
  const lead = result.kind === "approved" ? `${result.partner ?? "Your partner"} approved.` : result.kind === "solo" ? "Session ended." : "Emergency unlock used.";
  return (
    <Dialog label="Seal lifted" onClose={done} width={460} top={150}>
      <div className="flex flex-col gap-3 px-[18px] pb-4 pt-[18px]">
        <div className="flex items-center gap-3">
          <span className="flex h-7 w-7 items-center justify-center rounded-panel border border-event-line bg-event-tint text-event">
            <CheckIcon size={12} />
          </span>
          <span className="text-[15px] font-semibold">{lead} Seal lifted.</span>
        </div>
        <p className="m-0 text-meta text-muted">
          {result.kind === "emergency"
            ? `Today's emergency unlock is used; it's back at midnight.${result.partner ? ` ${result.partner} was told.` : ""} It isn't a broken seal; the day still needs your goal.`
            : "This counts as an approved exit, not a broken seal. Your streak is safe; the day still needs your goal."}
        </p>
      </div>
      <div className="flex items-center border-t border-line bg-panel-footer px-[18px] py-3">
        <Button variant="primary" className="ml-auto gap-[10px]" onClick={done}>
          Back to work <Kbd onFill>↵</Kbd>
        </Button>
      </div>
    </Dialog>
  );
}

/** The footer's quiet way out: the link that opens the emergency form, or when it's back. */
function EmergencyLink({ v, onOpen }: { v: LadderView; onOpen: () => void }) {
  if (v.emergencyNextAt) {
    // Once a day: it comes back at midnight. It may wrap inside its own box; the buttons never do.
    return <span className="min-w-0 text-meta leading-snug text-muted">Emergency unlock back at midnight</span>;
  }
  return (
    <Button variant="quiet" size="sm" className="whitespace-nowrap" onClick={onOpen}>
      Emergency unlock
    </Button>
  );
}

function EmergencyForm({ v, onError }: { v: LadderView; onError: (e: string) => void }) {
  const [why, setWhy] = useState("");
  const setResult = useStore((s) => s.setUnlockResult);
  const close = useStore((s) => s.closeEndEarly);
  // Enter and the button can both fire: one unlock at a time.
  const busy = useRef(false);
  const go = async () => {
    if (busy.current || !why.trim()) return;
    busy.current = true;
    try {
      await native.emergencyUnlock(why);
      close();
      setResult({ kind: "emergency", partner: v.partner });
    } catch (e) {
      onError(errorText(e));
    } finally {
      busy.current = false;
    }
  };
  // Its own line above the footer's buttons, so the reason box keeps a usable width beside
  // "Use it" instead of being crushed by the ladder's buttons.
  return (
    <span className="flex min-w-0 items-center gap-2">
      <input
        autoFocus
        aria-label="What's the emergency"
        placeholder="What's the emergency"
        value={why}
        onChange={(e) => setWhy(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && void go()}
        className="h-control-sm min-w-0 grow rounded-control border border-line-input bg-raised px-2 text-meta text-text placeholder:text-muted focus:border-broken"
      />
      <Button variant="ghost" size="sm" className="whitespace-nowrap" disabled={!why.trim()} onClick={() => void go()}>
        Use it
      </Button>
    </span>
  );
}

export function BreakSealDialog() {
  const open = useStore((s) => s.endEarlyOpen);
  const session = useStore((s) => s.session);
  const close = useStore((s) => s.closeEndEarly);
  const setResult = useStore((s) => s.setUnlockResult);
  const [v, setV] = useState<LadderView | null>(null);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<string | null>(null);
  /** The 1-second poll failing (the backend or the partner call); cleared by the next good read. */
  const [pollError, setPollError] = useState<string | null>(null);
  /** Bumped by "Try again" after the ladder failed to open. */
  const [attempt, setAttempt] = useState(0);
  /** The emergency reason box is open (its own row above the footer's buttons). */
  const [sos, setSos] = useState(false);
  const [, tick] = useState(0);

  const apply = useCallback(
    (next: LadderView) => {
      if (next.outcome === "approved") {
        close();
        setResult({ kind: next.stage === "solo" ? "solo" : "approved", partner: next.partner });
        return;
      }
      setV(next);
    },
    [close, setResult],
  );
  // Whether the dialog is still up: an answer landing after it closed says nothing.
  const showing = useRef(false);
  showing.current = open && !!session;
  /** The error shown is the ladder failing to open: the next good poll clears it. A step's error stays. */
  const openFailed = useRef(false);
  const say = useCallback((e: string) => {
    if (!showing.current) return;
    openFailed.current = false;
    setError(e);
  }, []);
  // One step at a time: a double click can't send it twice.
  const running = useRef(false);
  const run = (f: () => Promise<LadderView>) => {
    if (running.current) return;
    running.current = true;
    void f()
      .then((next) => {
        setError(null);
        setDraft("");
        apply(next);
      })
      .catch((e) => say(errorText(e)))
      .finally(() => {
        running.current = false;
      });
  };

  useEffect(() => {
    if (!open || !session) return;
    let live = true;
    // A new session (or a retry) starts from its own ladder, never the last one's: no old
    // error, and no old reason typed in.
    setV(null);
    setPollError(null);
    setError(null);
    setDraft("");
    setSos(false);
    openFailed.current = false;
    void native.ladderOpen().then(
      (x) => {
        if (!live) return;
        openFailed.current = false;
        setError(null);
        apply(x);
      },
      (e) => {
        if (!live) return;
        openFailed.current = true;
        setError(errorText(e));
      },
    );
    // A partner call can take up to 20 seconds: one poll at a time.
    let polling = false;
    const t = setInterval(() => {
      tick((n) => n + 1);
      if (polling) return;
      polling = true;
      // An approval ends the session, which tears this effect down; show it anyway.
      void native
        .ladderView()
        .then(
          (x) => {
            if (live) {
              setPollError(null);
              // The ladder is there after all: the failed open no longer applies.
              if (openFailed.current) {
                openFailed.current = false;
                setError(null);
              }
            }
            if (live || x.outcome === "approved") apply(x);
          },
          (e) => live && setPollError(errorText(e)),
        )
        .finally(() => {
          polling = false;
        });
    }, POLL_MS);
    return () => {
      live = false;
      clearInterval(t);
    };
  }, [open, session?.id, apply, attempt]); // eslint-disable-line react-hooks/exhaustive-deps

  const dismiss = () => {
    setDraft("");
    setError(null);
    setPollError(null);
    setSos(false);
    close();
  };

  // The ladder didn't open: say why, and offer a retry or a way out (never an invisible dialog).
  if (open && session && !v && error) {
    return (
      <Dialog label="Break the seal" onClose={dismiss} width={460} top={110}>
        <div className="flex flex-col gap-3 px-[18px] pb-4 pt-[18px]">
          <span className="text-body font-semibold">Break the seal</span>
          <p className="m-0 text-meta text-broken-text">{error}</p>
        </div>
        <div className="flex items-center gap-2 border-t border-line bg-panel-footer px-[18px] py-3">
          <Button
            variant="ghost"
            onClick={() => {
              setError(null);
              setAttempt((n) => n + 1);
            }}
          >
            Try again
          </Button>
          <Button variant="primary" className="ml-auto shrink-0" onClick={dismiss}>
            Close
          </Button>
        </div>
      </Dialog>
    );
  }

  if (!open || !session || !v) return <Result />;

  const stay = () => {
    if (v.stage !== "none") native.ladderCancel().catch((e: unknown) => console.error("ladderCancel", e));
    dismiss();
  };

  let body: ReactNode;
  let action: ReactNode = null;
  if (v.level === 1 && v.waitLeftMs === null) {
    const n = draft.trim().length;
    body = (
      <>
        <p className="m-0 text-body text-text-2">Write down why you're stopping. Then a 5-minute wait; it pauses while you're away from this window.</p>
        <textarea
          autoFocus
          aria-label="Reason"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          rows={4}
          placeholder="What changed, and why it can't wait."
          className="resize-none rounded-control border border-line-input bg-raised p-3 text-body text-text transition-colors duration-ui ease-ui placeholder:text-muted hover:border-check-line"
        />
        <span className={`self-end font-mono text-micro ${n >= MIN_REASON ? "text-sealed-text" : "text-muted"}`}>
          {Math.min(n, MIN_REASON)} / {MIN_REASON}
        </span>
      </>
    );
    action = (
      <Button variant="ghost" size="sm" className="whitespace-nowrap" disabled={n < MIN_REASON} onClick={() => run(() => native.ladderReason(draft))}>
        Start the wait
      </Button>
    );
  } else if (v.level === 1) {
    const left = v.waitLeftMs ?? 0;
    body = (
      <>
        <div className="flex items-baseline gap-3">
          <span data-testid="ladder-wait" className="font-mono text-[28px] font-medium tracking-[-0.02em]">
            {countdown(left)}
          </span>
          <span className="text-meta text-muted">It pauses while you're away from this window.</span>
        </div>
        {v.reason ? <Quote>{v.reason}</Quote> : null}
      </>
    );
    action = (
      <Button variant="ghost" size="sm" className="whitespace-nowrap" disabled={left > 0} onClick={() => run(native.ladderContinue)}>
        Continue
      </Button>
    );
  } else if (v.level === 2) {
    const exact = draft.trim() === v.paragraph;
    body = (
      <>
        {v.outcome ? (
          <p className="m-0 text-meta text-muted">
            {v.outcome === "denied" ? `${v.partner ?? "Your partner"} said no.` : "The request expired."} Asking again starts here.
          </p>
        ) : null}
        <p className="m-0 text-body text-text-2">Type this exactly. No pasting.</p>
        <p
          data-testid="ladder-paragraph"
          onCopy={(e) => e.preventDefault()}
          className="m-0 select-none rounded-panel border border-line bg-panel-footer px-3 py-[10px] text-body leading-normal text-text"
        >
          {v.paragraph}
        </p>
        <textarea
          autoFocus
          aria-label="Retype the paragraph"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onPaste={(e) => e.preventDefault()}
          onDrop={(e) => e.preventDefault()}
          rows={5}
          spellCheck={false}
          className="resize-none rounded-control border border-line-input bg-raised p-3 text-body text-text transition-colors duration-ui ease-ui hover:border-check-line"
        />
      </>
    );
    action = (
      <Button variant="ghost" size="sm" className="whitespace-nowrap" disabled={!exact} onClick={() => run(() => native.ladderRetype(draft))}>
        Done
      </Button>
    );
  } else if (v.stage === "partner") {
    body = (
      <>
        <div className="flex items-center gap-3">
          <Spinner />
          <span className="flex flex-col gap-[2px]">
            <span className="text-[15px] font-semibold">Waiting on {v.partner}</span>
            <span className="text-meta text-muted">
              Approval email sent {v.requestedAt ? minutesAgo(v.requestedAt) : ""} · expires in {v.expiresAt ? minutesLeft(v.expiresAt) : 30} min
            </span>
          </span>
        </div>
        {v.reason ? <Quote>{v.reason}</Quote> : null}
        <span className="text-meta text-muted">You stay sealed until {v.partner} approves. If they deny it or it expires, the seal stands.</span>
      </>
    );
  } else if (v.stage === "solo") {
    const left = v.soloLeftMs ?? 0;
    body = (
      <>
        {v.notice ? <p className="m-0 text-meta text-muted">{v.notice}</p> : null}
        <div className="flex items-baseline gap-3">
          <span data-testid="ladder-cooldown" className="font-mono text-[28px] font-medium tracking-[-0.02em]">
            {countdown(left)}
          </span>
          <span className="text-meta text-muted">It pauses while you're away from this window.</span>
        </div>
      </>
    );
    action = (
      <Button variant="ghost" size="sm" className="whitespace-nowrap" disabled={left > 0} onClick={() => run(native.ladderFinishSolo)}>
        End the session
      </Button>
    );
  } else {
    const refused = v.outcome === "denied" || v.outcome === "expired";
    body = (
      <>
        {refused ? (
          <>
            <h2 className="headline m-0 text-moment-dialog">{v.outcome === "denied" ? HEADLINE.partnerDenied(v.partner ?? "Your partner") : HEADLINE.partnerExpired}</h2>
            {v.note ? <Quote>{v.note}</Quote> : null}
          </>
        ) : (
          <p className="m-0 text-body text-text-2">
            {v.partner
              ? `${v.partner} gets an email with your reason and approves or denies it with their PIN. The request expires in 30 minutes.`
              : "No partner is linked, so this ends the session. It counts as unlocked early, not a broken seal."}
          </p>
        )}
        {v.retryAt ? <span className="text-meta text-muted">Next request unlocks in {minutesLeft(v.retryAt)} min.</span> : null}
      </>
    );
    action = (
      // A long partner name truncates (the full name is in the step above) so the row holds.
      <Button variant="ghost" size="sm" className="max-w-[150px] whitespace-nowrap" disabled={!!v.retryAt} onClick={() => run(native.ladderRequest)}>
        <span className="min-w-0 truncate">{v.partner ? `Ask ${v.partner}` : "End the session"}</span>
      </Button>
    );
  }

  return (
    <Dialog label="Break the seal" onClose={stay} width={460} top={110}>
      <div className="flex items-center justify-between border-b border-line px-[18px] py-[14px]">
        <span className="text-body font-semibold">Break the seal</span>
        <span className="font-mono text-meta text-muted">
          {session.profileName} · {countdown(session.remainingMs)} left
        </span>
      </div>
      <Steps v={v} />
      <div className="flex flex-col gap-3 border-t border-line px-[18px] pb-[18px] pt-4">
        {body}
        {error || pollError ? <p className="m-0 text-meta text-broken-text">{error ?? pollError}</p> : null}
      </div>
      <div className="flex flex-col gap-2 border-t border-line bg-panel-footer px-[18px] py-3">
        {sos && !v.emergencyNextAt ? <EmergencyForm v={v} onError={say} /> : null}
        {/* One row in every step: Emergency unlock left, the step's action, the primary right. Never wraps. */}
        <div data-testid="break-seal-actions" className="flex flex-nowrap items-center gap-2">
          {sos && !v.emergencyNextAt ? null : <EmergencyLink v={v} onOpen={() => setSos(true)} />}
          {action}
          <Button variant="primary" className="ml-auto shrink-0 whitespace-nowrap" onClick={stay}>
            Never mind, stay sealed
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
