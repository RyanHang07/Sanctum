import { lazy, Suspense, useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import type { Session } from "@supabase/supabase-js";
import { call, configured, supabase } from "./supabase";
import { Title, useTabTitle } from "./title";
import { Privacy, Terms } from "./Legal";
import { SharedNote } from "./SharedNote";
import { Shell } from "./site/Shell";
import { Home } from "./site/Home";
import { canonicalPath, go } from "./site/nav";
import { useCascade, useGrow } from "./site/motion";

// Sanctum's site: / the home page, /docs, /releases (/changelog before v0.7.0), /download, and the accountability partner's
// pages (design/screens/PartnerApprove.dc.html), all in one frame (site/Shell.tsx):
// /partner: who you hold the key for, and your PIN. /approve/<id>: one unlock request, decided
// with your PIN (the email links here). /invite/<token>: accept an invite and set a PIN.
// The partner pages are built for phones first: partners open them from an email.
// /n/<token>: a shared note, on its own (no site frame).

// Docs and the releases carry the Markdown renderer: loaded when opened.
const Docs = lazy(() => import("./site/Docs").then((m) => ({ default: m.Docs })));
const ReleasesPage = lazy(() => import("./site/ReleasesPage").then((m) => ({ default: m.ReleasesPage })));
// The legal page carries the notices list (scripts/licenses.mjs): loaded when opened.
const Downloads = lazy(() => import("./site/Downloads").then((m) => ({ default: m.Downloads })));
const LegalPage = lazy(() => import("./site/LegalPage").then((m) => ({ default: m.LegalPage })));

// Dev only: /emails renders every email; /demo/approve shows the approve screen with sample data.
const EmailPreview = import.meta.env.DEV ? lazy(() => import("./EmailPreview")) : () => null;

type Route =
  | { page: "home" }
  | { page: "partner" }
  | { page: "docs"; slug: string | null }
  | { page: "releases" }
  | { page: "download" }
  | { page: "legal" }
  | { page: "invite"; token: string }
  | { page: "approve"; id: string }
  | { page: "emails" }
  | { page: "demo" }
  | { page: "privacy" | "terms" }
  | { page: "note"; token: string };

function routeOf(path: string): Route {
  // A shared note: /n/<token>#<key>.
  const note = /^\/n\/([0-9a-f]{64})\/?$/.exec(path);
  if (note) return { page: "note", token: note[1]! };
  const invite = /^\/invite\/([a-f0-9]+)\/?$/i.exec(path);
  if (invite) return { page: "invite", token: invite[1]! };
  const approve = /^\/approve\/([0-9a-f-]{36})\/?$/i.exec(path);
  if (approve) return { page: "approve", id: approve[1]! };
  if (/^\/partner\/?$/.test(path)) return { page: "partner" };
  const docs = /^\/docs(?:\/([a-z0-9-]+))?\/?$/.exec(path);
  if (docs) return { page: "docs", slug: docs[1] ?? null };
  if (/^\/(releases|changelog)\/?$/.test(path)) return { page: "releases" };
  if (/^\/downloads?\/?$/.test(path)) return { page: "download" };
  if (/^\/legal\/?$/.test(path)) return { page: "legal" };
  // Public pages for Google's consent screen: the home page (/about is the old address), privacy, and terms.
  const legal = /^\/(privacy|terms)\/?$/.exec(path);
  if (legal) return { page: legal[1] as "privacy" | "terms" };
  if (import.meta.env.DEV && /^\/emails\/?$/.test(path)) return { page: "emails" };
  if (import.meta.env.DEV && /^\/demo\/approve\/?$/.test(path)) return { page: "demo" };
  return { page: "home" };
}

function useRoute(): Route {
  const [route, setRoute] = useState(() => routeOf(canonicalPath()));
  useEffect(() => {
    const on = () => setRoute(routeOf(canonicalPath()));
    addEventListener("popstate", on);
    return () => removeEventListener("popstate", on);
  }, []);
  return route;
}

/** A partner page: a phone-width column inside the site's frame (App puts it in the Shell). */
function Card({ context, children }: { context?: ReactNode; children: ReactNode }) {
  return (
    <main className="card">
      {context ? <div className="card-context">{context}</div> : null}
      {children}
    </main>
  );
}

/** One plain sentence (design/README.md headline rule): one weight, one color, no payoff. */
function Headline({ children }: { children: string }) {
  return <h1 className="headline">{children}</h1>;
}

function SignIn({ intro }: { intro: string }) {
  const [email, setEmail] = useState("");
  const [sent, setSent] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const redirectTo = location.href;
  const google = async () => {
    const { error } = await supabase.auth.signInWithOAuth({ provider: "google", options: { redirectTo } });
    if (error) setError(error.message);
  };
  const magic = async (e: FormEvent) => {
    e.preventDefault();
    const { error } = await supabase.auth.signInWithOtp({ email: email.trim(), options: { emailRedirectTo: redirectTo } });
    if (error) setError(error.message);
    else setSent(true);
  };
  return (
    <>
      <p className="muted">{intro}</p>
      {sent ? (
        <p className="panel">Check {email.trim()} for a sign-in link, and open it on this device.</p>
      ) : (
        <div className="stack">
          <button className="primary wide" onClick={() => void google()}>
            Continue with Google
          </button>
          <form className="row" onSubmit={(e) => void magic(e)}>
            <input type="email" required placeholder="you@example.com" value={email} onChange={(e) => setEmail(e.target.value)} aria-label="Email" />
            <button className="ghost" type="submit">
              Email me a link
            </button>
          </form>
        </div>
      )}
      {error ? <p className="error">{error}</p> : null}
    </>
  );
}

/** A PIN as boxes (6 shown, up to 12), typed into one real input so paste and autofill work. */
function PinBoxes({ value, onChange, label, autoFocus = false, id }: { value: string; onChange: (v: string) => void; label: string; autoFocus?: boolean; id: string }) {
  const input = useRef<HTMLInputElement>(null);
  const count = Math.max(6, Math.min(12, value.length + (value.length >= 6 && value.length < 12 ? 1 : 0)));
  return (
    <div className="pin" onClick={() => input.current?.focus()}>
      <label htmlFor={id} className="label">
        {label}
      </label>
      <div className="pin-boxes">
        {Array.from({ length: count }, (_, i) => (
          <span key={i} className={`pin-box ${i < value.length ? "filled" : ""} ${i === value.length ? "next" : ""}`} aria-hidden="true">
            {i < value.length ? "•" : ""}
          </span>
        ))}
        <input
          id={id}
          ref={input}
          className="pin-input"
          inputMode="numeric"
          type="password"
          autoComplete="off"
          autoFocus={autoFocus}
          value={value}
          onChange={(e) => onChange(e.target.value.replace(/\D/g, "").slice(0, 12))}
        />
      </div>
    </div>
  );
}

function pinProblem(pin: string, confirm: string): string | null {
  if (pin.length < 6) return "Use at least 6 digits.";
  if (pin !== confirm) return "The PINs don't match.";
  return null;
}

function Invite({ token }: { token: string }) {
  const [info, setInfo] = useState<{ from: string; needsPin: boolean } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pin, setPin] = useState("");
  const [confirm, setConfirm] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    call<{ from: string; needsPin: boolean }>("invite", { action: "peek", token }).then(setInfo, (e: Error) => setError(e.message));
  }, [token]);
  useTabTitle(error && !info ? "Invite not found" : "You're invited");

  const accept = async () => {
    const problem = info?.needsPin ? pinProblem(pin, confirm) : null;
    if (problem) return setError(problem);
    setBusy(true);
    try {
      await call("invite", { action: "accept", token, pin: info?.needsPin ? pin : undefined });
      go("/partner");
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  if (!info) return <p className={error ? "error" : "muted"}>{error ?? "Opening the invite…"}</p>;
  return (
    <>
      <Headline>{`${info.from} asked you to hold the key.`}</Headline>
      <p className="muted">
        When {info.from} asks to leave a focus session early, you decide here with a PIN only you know.
      </p>
      {info.needsPin ? (
        <div className="stack">
          <PinBoxes id="pin-new" label="Choose a PIN, 6 to 12 digits" value={pin} onChange={setPin} autoFocus />
          <PinBoxes id="pin-again" label="Same PIN again" value={confirm} onChange={setConfirm} />
        </div>
      ) : (
        <p className="muted">You'll use the PIN you already set.</p>
      )}
      <button className="primary wide" disabled={busy} onClick={() => void accept()}>
        Hold the key for {info.from}
      </button>
      {error ? <p className="error">{error}</p> : null}
    </>
  );
}

interface UnlockRequest {
  id: string;
  user_id: string;
  reason: string;
  created_at: string;
  status: "pending" | "approved" | "denied" | "expired";
  note: string | null;
  profile_name: string | null;
  ends_at: string | null;
}

const TTL_MS = 30 * 60_000;
/** Past requests shown on the partner page. */
const HISTORY = 20;

function useNow(ms = 1000) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(t);
  }, [ms]);
  return now;
}

/** Time left in whole minutes, as the app's sealed card counts it. */
const minutesLeft = (ms: number) => `${Math.max(0, Math.ceil(ms / 60_000))} min`;

async function nameOf(id: string): Promise<string> {
  const { data } = await supabase.from("profiles_user").select("email,display_name").eq("id", id).maybeSingle();
  return data?.display_name || data?.email || "Someone";
}

const DEMO: UnlockRequest = {
  id: "00000000-0000-0000-0000-000000000000",
  user_id: "demo",
  reason: "My manager moved the design review up and I need Slack to share the deck.",
  created_at: new Date(Date.now() - 2 * 60_000).toISOString(),
  status: "pending",
  note: null,
  profile_name: "Deep Work",
  ends_at: new Date(Date.now() + 52 * 60_000 + 14_000).toISOString(),
};

/** One unlock request, full screen (PartnerApprove.dc.html). `demo` uses sample data and sends nothing. */
function Approve({ id, demo = false }: { id: string; demo?: boolean }) {
  const [r, setR] = useState<UnlockRequest | null>(null);
  const [who, setWho] = useState("");
  const [asks, setAsks] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pin, setPin] = useState("");
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<"approved" | "denied" | null>(null);
  const now = useNow();

  useEffect(() => {
    if (demo) {
      setR(DEMO);
      setWho("Alex");
      setAsks(2);
      return;
    }
    void (async () => {
      const { data } = await supabase.from("unlock_requests").select("id,user_id,reason,created_at,status,note,profile_name,ends_at").eq("id", id).maybeSingle();
      if (!data) return setError("That request doesn't exist, or it isn't yours to answer.");
      setR(data as UnlockRequest);
      setWho(await nameOf(data.user_id));
      const week = new Date(Date.now() - 7 * 86_400_000).toISOString();
      const { count } = await supabase.from("unlock_requests").select("id", { count: "exact", head: true }).eq("user_id", data.user_id).gte("created_at", week);
      setAsks(count ?? null);
    })();
  }, [id, demo]);

  const expiresIn = r ? new Date(r.created_at).getTime() + TTL_MS - now : 0;
  const status = r ? (done ?? (r.status === "pending" && expiresIn <= 0 ? "expired" : r.status)) : null;
  useTabTitle(
    !r
      ? error
        ? "Request not found"
        : "Opening the request"
      : status === "pending"
        ? `Request from ${who || "your partner"}`
        : status === "approved"
          ? "Approved"
          : status === "denied"
            ? "Denied, seal holds"
            : "Request expired",
    status === "pending" ? 1 : 0,
  );
  if (!r) return <p className={error ? "error" : "muted"}>{error ?? "Opening the request…"}</p>;
  const left = r.ends_at ? new Date(r.ends_at).getTime() - now : null;

  const answer = async (approve: boolean) => {
    if (pin.length < 6) return setError("Enter your PIN.");
    setBusy(true);
    setError(null);
    try {
      if (!demo) await call("unlock-respond", { requestId: r.id, approve, pin, note });
      setDone(approve ? "approved" : "denied");
    } catch (e) {
      setError((e as Error).message);
      setPin("");
    } finally {
      setBusy(false);
    }
  };

  if (status !== "pending") {
    const [title, line] =
      status === "approved"
        ? [`You let ${who} out.`, `The session ended early. It doesn't count as a broken seal.`]
        : status === "denied"
          ? ["You kept the seal.", `${who} stays in. They can ask again in 15 minutes.`]
          : ["This request expired.", `Nobody answered in 30 minutes, so ${who} stays sealed.`];
    return (
      <>
        <Headline>{title}</Headline>
        <p className="muted">{line}</p>
        <button className="ghost" onClick={() => go("/partner")}>
          Back to your partners
        </button>
      </>
    );
  }

  return (
    <>
      <Headline>{`${who} wants out early.`}</Headline>
      <section className="panel flush" aria-label="Request">
        <p className="reason">“{r.reason}”</p>
        <dl className="facts">
          <div>
            <dt>Session</dt>
            <dd>{r.profile_name ?? "Focus"}</dd>
          </div>
          <div>
            <dt>Time left</dt>
            {/* The seal's time: accent text. */}
            <dd className="mono seal-time">{left !== null ? minutesLeft(left) : "—"}</dd>
          </div>
          <div>
            <dt>Asks this week</dt>
            <dd className="mono asks">
              <span>{asks ?? "—"}</span>
              {/* One neutral tally tick per ask (up to 7). */}
              {asks ? (
                <span className="tally" aria-hidden="true">
                  {Array.from({ length: Math.min(asks, 7) }, (_, i) => (
                    <span key={i} />
                  ))}
                </span>
              ) : null}
            </dd>
          </div>
        </dl>
      </section>
      <PinBoxes id="pin" label="Your PIN, to confirm it's you" value={pin} onChange={setPin} autoFocus />
      <label className="field">
        <span className="label">Note back (optional)</span>
        <input placeholder="Use your phone for the link. Finish the set." value={note} maxLength={280} onChange={(e) => setNote(e.target.value)} />
      </label>
      {/* Deny is the primary: a partner's job is to protect the seal. Visual order and tab order match. */}
      <div className="choices">
        <button className="primary" disabled={busy} onClick={() => void answer(false)}>
          Deny, keep the seal
        </button>
        <button className="ghost" disabled={busy} onClick={() => void answer(true)}>
          Approve, end it
        </button>
      </div>
      {error ? (
        <p className="error" role="alert">
          {error}
        </p>
      ) : null}
      <p className="small">Works once and expires in {Math.max(0, Math.ceil(expiresIn / 60_000))} minutes. 3 wrong PINs lock approvals for 30 minutes.</p>
    </>
  );
}

interface Link {
  id: string;
  user_id: string;
  status: "active" | "removal_requested";
  created_at: string;
}

function Dashboard({ session }: { session: Session }) {
  const [links, setLinks] = useState<Link[]>([]);
  const [requests, setRequests] = useState<Pick<UnlockRequest, "id" | "user_id" | "reason" | "created_at">[]>([]);
  const [past, setPast] = useState<UnlockRequest[]>([]);
  const [names, setNames] = useState<Record<string, string>>({});
  const [loaded, setLoaded] = useState(false);
  const [pin, setPin] = useState("");
  const [confirm, setConfirm] = useState("");
  const [resetting, setResetting] = useState(false);
  const [message, setMessage] = useState<{ text: string; bad?: boolean } | null>(null);
  const now = useNow(15_000);
  const resetForm = useRef<HTMLFormElement>(null);
  useGrow(resetForm, resetting);

  const load = useCallback(async () => {
    const { data } = await supabase.from("partnerships").select("id,user_id,status,created_at").eq("partner_id", session.user.id).neq("status", "ended");
    const rows = (data ?? []) as Link[];
    setLinks(rows);
    const since = new Date(Date.now() - TTL_MS).toISOString();
    const { data: pending } = await supabase
      .from("unlock_requests")
      .select("id,user_id,reason,created_at")
      .eq("status", "pending")
      .neq("user_id", session.user.id)
      .gte("created_at", since)
      .order("created_at");
    setRequests(pending ?? []);
    // What you decided before (and what expired), newest first.
    if (rows.length) {
      const { data: done } = await supabase
        .from("unlock_requests")
        .select("id,user_id,reason,created_at,status,note,profile_name,ends_at")
        .in("user_id", rows.map((r) => r.user_id))
        .order("created_at", { ascending: false })
        .limit(HISTORY + 5);
      // A request still "pending" past its 30 minutes expired unanswered.
      setPast(((done ?? []) as UnlockRequest[]).filter((r) => r.status !== "pending" || Date.parse(r.created_at) < Date.now() - TTL_MS).slice(0, HISTORY));
    }
    if (rows.length) {
      const { data: people } = await supabase.from("profiles_user").select("id,email,display_name").in("id", rows.map((r) => r.user_id));
      setNames(Object.fromEntries((people ?? []).map((p) => [p.id, p.display_name || p.email || "Someone"])));
    }
    setLoaded(true);
  }, [session.user.id]);
  const first = requests[0];
  // Requests, partners and past requests cascade in once they've loaded.
  const root = useRef<HTMLDivElement>(null);
  useCascade(root, "[data-rise]", [], loaded);
  useTabTitle(
    resetting
      ? "Reset your PIN"
      : !loaded
        ? "Your partners"
        : requests.length === 1 && first
          ? `Request from ${names[first.user_id] ?? "your partner"}`
          : requests.length > 1
            ? "Requests waiting"
            : links.length
              ? "Holding the key"
              : "Your partners",
    requests.length,
  );
  useEffect(() => {
    void load();
    // New requests show up without a reload.
    const t = setInterval(() => void load(), 10_000);
    return () => clearInterval(t);
  }, [load]);

  const end = async (id: string) => {
    const { error } = await supabase.rpc("end_partnership", { pid: id });
    setMessage(error ? { text: error.message, bad: true } : { text: "Released." });
    void load();
  };
  const resetPin = async (e: FormEvent) => {
    e.preventDefault();
    const problem = pinProblem(pin, confirm);
    if (problem) return setMessage({ text: problem, bad: true });
    try {
      await call("pin-set", { pin });
      setPin("");
      setConfirm("");
      setResetting(false);
      setMessage({ text: "PIN updated." });
    } catch (err) {
      setMessage({ text: (err as Error).message, bad: true });
    }
  };

  return (
    <div className="stack-page" ref={root}>
      <Headline>{links.length === 1 ? "You hold one key." : `You hold ${links.length || "no"} keys.`}</Headline>
      {!loaded ? <p className="muted">Loading…</p> : null}
      {requests.map((r) => {
        const who = names[r.user_id] ?? "Someone";
        const left = Math.max(0, Math.ceil((new Date(r.created_at).getTime() + TTL_MS - now) / 60_000));
        return (
          <section key={r.id} data-rise="" className="panel urgent" aria-label={`${who} wants out early`}>
            <div className="row between">
              <strong>{who} wants out early</strong>
              <span className="small">{left} min to answer</span>
            </div>
            <p className="reason clamp">“{r.reason}”</p>
            <button className="primary wide" onClick={() => go(`/approve/${r.id}`)}>
              Review request
            </button>
          </section>
        );
      })}
      {loaded && !links.length ? <p className="muted">Nobody has asked you to hold their key yet. Invites come from the Sanctum app.</p> : null}
      {links.map((l) => {
        const who = names[l.user_id] ?? "Someone";
        return (
          <section key={l.id} data-rise="" className="panel" aria-label={who}>
            <div className="row between">
              <strong>{who}</strong>
              <span className="small">since {new Date(l.created_at).toLocaleDateString()}</span>
            </div>
            {l.status === "removal_requested" ? (
              <>
                <p className="muted">{who} asked you to step down. Nothing changes until you release them.</p>
                <button className="primary" onClick={() => void end(l.id)}>
                  Release {who}
                </button>
              </>
            ) : (
              <>
                <p className="muted">Their requests come by email and show up here.</p>
                <button className="ghost" onClick={() => void end(l.id)}>
                  Step down
                </button>
              </>
            )}
          </section>
        );
      })}
      {past.length ? (
        <section className="history" aria-label="Past requests">
          <span className="label">Past requests</span>
          <ul>
            {past.map((r) => (
              <li key={r.id} data-rise="">
                <div className="row between">
                  <strong>{names[r.user_id] ?? "Someone"}</strong>
                  <span className={`outcome ${r.status}`}>{r.status === "approved" ? "Approved" : r.status === "denied" ? "Denied" : "Expired"}</span>
                </div>
                <p className="reason clamp">“{r.reason}”</p>
                <span className="small history-meta">
                  <span>{new Date(r.created_at).toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" })}</span>
                  {r.profile_name ? <span>{r.profile_name}</span> : null}
                </span>
                {r.note ? <span className="small">You said: {r.note}</span> : null}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {links.length ? (
        resetting ? (
          <form ref={resetForm} className="panel" onSubmit={(e) => void resetPin(e)}>
            <strong>Choose a new PIN</strong>
            <PinBoxes id="pin-reset" label="New PIN, 6 to 12 digits" value={pin} onChange={setPin} autoFocus />
            <PinBoxes id="pin-reset-again" label="Same PIN again" value={confirm} onChange={setConfirm} />
            <div className="row">
              <button className="primary" type="submit">
                Save PIN
              </button>
              <button className="ghost" type="button" onClick={() => setResetting(false)}>
                Cancel
              </button>
            </div>
          </form>
        ) : (
          <button className="link" onClick={() => setResetting(true)}>
            Reset your PIN
          </button>
        )
      ) : null}
      {message ? <p className={message.bad ? "error" : "muted"}>{message.text}</p> : null}
      <p className="small">
        Signed in as {session.user.email}.{" "}
        <button className="link" onClick={() => void supabase.auth.signOut()}>
          Sign out
        </button>
      </p>
      <DeleteAccount />
    </div>
  );
}

/**
 * Deletes the account for good (Google's OAuth policy): profile, partner links both ways,
 * PIN, requests, and notifications. Typed confirmation first.
 */
function DeleteAccount() {
  const [asking, setAsking] = useState(false);
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const panel = useRef<HTMLElement>(null);
  useGrow(panel, asking);
  if (!asking) {
    return (
      <button className="link small danger" onClick={() => setAsking(true)}>
        Delete account
      </button>
    );
  }
  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      await call("account-delete", { confirm: "delete" });
      await supabase.auth.signOut();
    } catch (e) {
      setError((e as Error).message);
      setBusy(false);
    }
  };
  return (
    <section ref={panel} className="panel danger-panel" aria-label="Delete account">
      <p className="muted">
        This deletes your account, partner links, PIN, and requests for good. Type <span className="mono">delete</span> to confirm.
      </p>
      <div className="row">
        <input aria-label="Type delete to confirm" value={typed} onChange={(e) => setTyped(e.target.value)} autoFocus />
        <button className="ghost" onClick={() => (setAsking(false), setTyped(""))}>
          Cancel
        </button>
        <button className="danger-button" disabled={typed.trim().toLowerCase() !== "delete" || busy} onClick={() => void run()}>
          {busy ? "Deleting…" : "Delete my account"}
        </button>
      </div>
      {error ? <p className="error">{error}</p> : null}
    </section>
  );
}

/** A route's swap key: a new key fades the old page out and the new one in (site/Shell.tsx). */
function pageKey(route: Route): string {
  if (route.page === "invite") return `invite/${route.token}`;
  if (route.page === "approve") return `approve/${route.id}`;
  // Docs pages swap their own article, inside the docs frame.
  return route.page;
}

export function App() {
  const route = useRoute();
  const [session, setSession] = useState<Session | null | undefined>(undefined);
  useEffect(() => {
    if (!configured) return;
    void supabase.auth.getSession().then(({ data }) => setSession(data.session));
    const { data } = supabase.auth.onAuthStateChange((_e, s) => setSession(s));
    return () => data.subscription.unsubscribe();
  }, []);

  if (route.page === "note") return <SharedNote token={route.token} />;
  if (route.page === "emails") {
    return (
      <Suspense fallback={null}>
        <Title status="Emails" />
        <EmailPreview />
      </Suspense>
    );
  }
  const site = route.page === "home" || route.page === "docs" || route.page === "releases" || route.page === "download" || route.page === "legal";
  return (
    <Shell page={pageKey(route)} wide={site}>
      {site ? <SitePage route={route} /> : <PartnerPage route={route} session={session} />}
    </Shell>
  );
}

function SitePage({ route }: { route: Route }) {
  if (route.page === "home") return <Home />;
  return (
    <Suspense fallback={null}>
      {route.page === "docs" ? <Docs slug={route.slug} /> : route.page === "releases" ? <ReleasesPage /> : route.page === "download" ? <Downloads /> : <LegalPage />}
    </Suspense>
  );
}

function PartnerPage({ route, session }: { route: Route; session: Session | null | undefined }) {
  if (route.page === "privacy" || route.page === "terms") {
    const [Page, title] = route.page === "privacy" ? [Privacy, "Privacy policy"] : [Terms, "Terms of service"];
    return (
      <Card>
        <Title status={title} />
        <Page />
      </Card>
    );
  }
  if (route.page === "demo") {
    return (
      <Card context={<span>You're Alex's accountability partner</span>}>
        <Approve id={DEMO.id} demo />
      </Card>
    );
  }
  if (!configured) {
    return (
      <Card>
        <Title status="Not set up" />
        <Headline>Not set up yet.</Headline>
        <p className="muted">Set VITE_SUPABASE_URL and VITE_SUPABASE_PUBLISHABLE_KEY for this page. See docs/self-hosting.md in the Sanctum repo.</p>
      </Card>
    );
  }
  if (session === undefined) return <Card>{<Title status={null} />}</Card>;
  if (!session) {
    const [title, intro] =
      route.page === "invite"
        ? ["Someone wants you in their corner.", "Sign in with Google or an email link to see the invite."]
        : route.page === "approve"
          ? ["A request is waiting.", "Sign in with Google or an email link to answer it."]
          : ["Hold the key and keep them honest.", "Sign in to see who you're a partner for."];
    return (
      <Card>
        <Title status={route.page === "invite" ? "You're invited" : route.page === "approve" ? "Request waiting" : "Sign in"} />
        <Headline>{title}</Headline>
        <SignIn intro={intro} />
      </Card>
    );
  }
  return (
    <Card
      context={
        route.page === "partner" ? undefined : (
          <button className="link small" onClick={() => go("/partner")}>
            Your partners
          </button>
        )
      }
    >
      {route.page === "invite" ? <Invite token={route.token} /> : route.page === "approve" ? <Approve key={route.id} id={route.id} /> : <Dashboard session={session} />}
    </Card>
  );
}
