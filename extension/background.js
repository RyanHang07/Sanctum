// Sanctum extension service worker (SPEC 4.4, BACKLOG 4b). Talks to Sanctum through its
// native messaging host, seals sites with declarativeNetRequest, blocks tabs matching the
// profile's keywords, and reports the active tab's domain (never the full URL) for Activity.

import { allowedPage, blockedSite, hostOf, keywordHit, netRules } from "./rules.js";

const HOST = "app.sanctum.bridge";
const RETRY_MS = 5_000;
const BLOCKED_PAGE = chrome.runtime.getURL("blocked.html");
const ICON_SIZES = [16, 32, 48, 128];

let port = null;
/**
 * The latest rules from Sanctum. Kept in local storage, across worker AND browser restarts: the
 * browser keeps declarativeNetRequest's dynamic rules across a restart too, so this copy has to
 * survive with them or the two disagree (a site "open" here but still redirected; v0.1.3 fix).
 */
const OPEN = { sealed: false, sites: [], keywords: [] };
let rules = OPEN;
/** How long past the session's planned end a seal is held while Sanctum can't be reached. */
const STALE_MS = 2 * 60_000;
let lastDomain = undefined;
/** Heard from Sanctum since the port opened (the bridge alone doesn't count). */
let connected = false;
/** Tab id -> the last page in it that wasn't sealed, for the blocked page's "Back to …". */
let back = {};
/** Pause mode (v0.3.1): site -> until (ms), the sites you said Go on to. Session storage. */
let allowed = {};
const ALLOW_MS = 15 * 60_000;
const allowedNow = () => Object.keys(allowed).filter((s) => allowed[s] > Date.now());

/** Go on, after the pause: the site opens for 15 minutes. */
async function pauseGo(site) {
  // Only a site on the list: blocked.html is web-accessible, so any page could open it.
  if (!rules.pause || rules.sealed || !rules.sites?.some((s) => s.domain === site)) return false;
  allowed[site] = Date.now() + ALLOW_MS;
  await chrome.storage.session.set({ allowed });
  await applyRules();
  send({ type: "paused", site, outcome: "went_on" });
  return true;
}

/** A thought the sealed page parked, waiting for Sanctum's answer (v0.3.1). */
let parking = null;
const PARK_WAIT_MS = 5_000;

/** Sends a parked thought to Sanctum; resolves with whether it became a task. */
function park(text) {
  const t = String(text ?? "").trim().slice(0, 200);
  if (!connected || !rules.session || !t) return Promise.resolve(false);
  parking?.(false);
  return new Promise((resolve) => {
    parking = resolve;
    send({ type: "park", text: t });
    setTimeout(() => {
      if (parking === resolve) {
        parking = null;
        resolve(false);
      }
    }, PARK_WAIT_MS);
  });
}

async function rememberBack(tab) {
  if (!tab.id || !tab.url || tab.url.startsWith(BLOCKED_PAGE) || !allowedPage(tab.url, rules)) return;
  if (back[tab.id] === tab.url) return;
  back[tab.id] = tab.url;
  await chrome.storage.session.set({ back });
}

const send = (msg) => {
  try {
    port?.postMessage(msg);
  } catch {
    // Disconnected; the retry loop reconnects.
  }
};

async function hello() {
  const incognito = await chrome.extension.isAllowedIncognitoAccess();
  send({ type: "hello", version: chrome.runtime.getManifest().version, incognito });
  lastDomain = undefined;
  await reportActive();
}

function connect() {
  try {
    port = chrome.runtime.connectNative(HOST);
  } catch {
    port = null;
    setTimeout(connect, RETRY_MS);
    return;
  }
  port.onMessage.addListener((msg) => void onMessage(msg));
  port.onDisconnect.addListener(() => {
    port = null;
    connected = false;
    setTimeout(connect, RETRY_MS);
  });
  void hello();
}

async function onMessage(msg) {
  // The bridge says "offline" when Sanctum isn't reachable. That's the one message that must
  // NOT count as hearing from Sanctum, or a seal outlives a closed Sanctum forever (v0.1.4 fix).
  if (msg.type === "offline") {
    connected = false;
    await heal();
    return;
  }
  connected = true;
  if (msg.type === "rules") {
    rules = msg;
    await chrome.storage.local.set({ rules });
    await applyRules();
  } else if (msg.type === "reload") {
    // Sanctum updated and put a newer copy of this extension in its folder (v0.3): load it.
    // The seal's rules and the theme are in storage, so nothing is lost across the reload.
    chrome.runtime.reload();
  } else if (msg.type === "parked") {
    parking?.(msg.ok === true);
    parking = null;
  } else if (msg.type === "theme") {
    // The app's theme (v0.3): theme.js paints pages/popup; the toolbar icon follows too.
    await chrome.storage.local.set({ theme: msg });
    await applyActionIcon(msg);
  } else if (msg.type === "online") {
    // The bridge reconnected to Sanctum.
    await hello();
  }
}

/** A seal Sanctum never lifted (it was closed, or the PC went off) and whose time is up. */
const expired = (r) => r.sealed && r.endsAt && Date.now() > r.endsAt + STALE_MS;

/** Lifts a seal that has run out while Sanctum is away, here, rather than hold it forever. */
async function liftIfExpired() {
  if (connected || !expired(rules)) return false;
  rules = OPEN;
  await chrome.storage.local.set({ rules });
  await applyRules();
  return true;
}

/** Updates the site rules and moves open tabs that are now sealed to the blocked page. */
async function applyRules() {
  const existing = await chrome.declarativeNetRequest.getDynamicRules();
  await chrome.declarativeNetRequest.updateDynamicRules({ removeRuleIds: existing.map((r) => r.id), addRules: netRules(rules, allowedNow()) });
  if (!rules.sealed) return;
  for (const tab of await chrome.tabs.query({})) await checkTab(tab);
}

function blockedUrl(site, keyword) {
  const q = new URLSearchParams({ site });
  if (keyword) q.set("keyword", keyword);
  return `${BLOCKED_PAGE}?${q}`;
}

async function checkTab(tab) {
  if (!tab.id || !tab.url || tab.url.startsWith(BLOCKED_PAGE)) return;
  const site = blockedSite(tab.url, rules);
  const keyword = site ? null : keywordHit(tab.url, tab.title, rules);
  if (site || keyword) await chrome.tabs.update(tab.id, { url: blockedUrl(site ?? hostOf(tab.url) ?? "", keyword) });
}

/** The active tab's domain in the focused window, or null when the browser isn't in front. */
async function reportActive() {
  const win = await chrome.windows.getLastFocused().catch(() => null);
  let domain = null;
  if (win?.focused) {
    const [tab] = await chrome.tabs.query({ active: true, windowId: win.id });
    domain = tab?.url && !tab.url.startsWith(BLOCKED_PAGE) ? hostOf(tab.url) : null;
  }
  // Incognito says so, so Sanctum keeps the visit private even where the window title doesn't
  // mark it (a Mac).
  const incognito = Boolean(domain && win?.incognito);
  const key = domain && `${domain}${incognito ? " incognito" : ""}`;
  if (key !== lastDomain) {
    lastDomain = key;
    send({ type: "active", domain, incognito });
  }
}

chrome.tabs.onUpdated.addListener((_id, change, tab) => {
  if (change.url || change.title) void checkTab(tab);
  if (change.url || change.status === "complete") void rememberBack(tab);
  if (tab.active && (change.url || change.status === "complete")) void reportActive();
});
chrome.tabs.onActivated.addListener(() => void reportActive());
chrome.tabs.onRemoved.addListener((id) => {
  delete back[id];
  void chrome.storage.session.set({ back });
});
chrome.windows.onFocusChanged.addListener(() => void reportActive());

// The blocked page reports each block, so Sanctum can count it as an attempt.
chrome.runtime.onMessage.addListener((msg, sender) => {
  // Only what's really sealed counts: any page can open blocked.html with a made-up site.
  if (msg?.type === "blocked" && rules.sealed && (msg.keyword ? rules.keywords?.includes(msg.keyword) : rules.sites?.some((s) => s.domain === msg.site))) {
    send({ type: "blocked", site: msg.site, keyword: msg.keyword ?? null });
  }
  if (msg?.type === "open-sanctum") send({ type: "open-sanctum" });
  if (msg?.type === "park") return park(msg.text);
  if (msg?.type === "pause-go") return pauseGo(String(msg.site ?? ""));
  if (msg?.type === "pause-back" && rules.pause && !rules.sealed && msg.site) send({ type: "paused", site: String(msg.site), outcome: "turned_back" });
  if (msg?.type === "rules?") return Promise.resolve(rules);
  // The blocked page's "Open youtube.com": make sure no stale rule redirects it straight back.
  if (msg?.type === "resync") return applyRules().then(() => rules);
  // The blocked page and the popup: the seal, whether Sanctum is there, and where to go back to.
  if (msg?.type === "state?") return Promise.resolve({ rules, connected, back: sender?.tab?.id ? back[sender.tab.id] ?? null : null });
  return undefined;
});

// A heartbeat keeps Sanctum sure the extension is alive (and the worker awake).
chrome.alarms.create("heartbeat", { periodInMinutes: 0.5 });
chrome.alarms.onAlarm.addListener((a) => {
  if (a.name !== "heartbeat") return;
  send({ type: "ping" });
  void heal();
  lastDomain = undefined;
  void reportActive();
});

/**
 * Keeps the browser's blocking rules matching `rules`: lifts an expired seal, and clears any
 * rule left behind with nothing sealed (e.g. after the PC went off mid-seal).
 */
async function heal() {
  if (await liftIfExpired()) return;
  if (rules.sealed) return;
  // Pause mode is Sanctum's: without it, sites open as usual.
  if (rules.pause && !connected) {
    rules = OPEN;
    await chrome.storage.local.set({ rules });
    await applyRules();
    return;
  }
  // A Go on ran out: the site asks again.
  if (rules.pause && Object.keys(allowed).some((s) => allowed[s] <= Date.now())) {
    allowed = Object.fromEntries(Object.entries(allowed).filter(([, until]) => until > Date.now()));
    await chrome.storage.session.set({ allowed });
    await applyRules();
    return;
  }
  const left = await chrome.declarativeNetRequest.getDynamicRules();
  if (left.length) await applyRules();
}

const HEX = /^#[0-9A-Fa-f]{6}$/;
function iconColor(theme) {
  const p = theme?.palette || {};
  return [p.sealed, p.accent, "#2F5BFF"].find((c) => typeof c === "string" && HEX.test(c)) || "#2F5BFF";
}
/** The packaged icons' tile colour (design/logo cobalt). */
const TILE = [0x2f, 0x5b, 0xff];
function hexRgb(hex) {
  return [parseInt(hex.slice(1, 3), 16), parseInt(hex.slice(3, 5), 16), parseInt(hex.slice(5, 7), 16)];
}
/**
 * The tile takes the accent and the torii the text on it. Painting every pixel one colour left a
 * blank square (v0.3.3), so each pixel is placed between the tile's cobalt and white.
 */
export function tintIcon(d, [r, g, b], [fr, fg, fb]) {
  for (let i = 0; i < d.length; i += 4) {
    if (d[i + 3] === 0) continue;
    const t = Math.min(1, Math.max(0, (d[i] - TILE[0]) / (255 - TILE[0])));
    d[i] = Math.round(r + (fr - r) * t);
    d[i + 1] = Math.round(g + (fg - g) * t);
    d[i + 2] = Math.round(b + (fb - b) * t);
  }
}

/**
 * The torii's ink on the accent tile (2026-11-20): white in a dark theme, as the app's own mark
 * and tray icon draw it; in a light theme, the text that sits on the accent (sealed-on), which is
 * the theme's dark ink. Using sealed-on everywhere drew a black arch on dark themes whose accent
 * is light.
 */
export function toriiInk(theme) {
  if (theme?.scheme !== "light") return "#FFFFFF";
  const on = theme?.palette?.["sealed-on"];
  return typeof on === "string" && HEX.test(on) ? on : "#FFFFFF";
}

async function applyActionIcon(theme) {
  if (typeof OffscreenCanvas === "undefined" || !chrome.action?.setIcon) return;
  try {
    const [r, g, b] = hexRgb(iconColor(theme));
    const [fr, fg, fb] = hexRgb(toriiInk(theme));
    const imageData = {};
    for (const size of ICON_SIZES) {
      const res = await fetch(chrome.runtime.getURL(`icons/${size}.png`));
      const bmp = await createImageBitmap(await res.blob());
      const canvas = new OffscreenCanvas(size, size);
      const ctx = canvas.getContext("2d");
      if (!ctx) continue;
      ctx.drawImage(bmp, 0, 0, size, size);
      const img = ctx.getImageData(0, 0, size, size);
      const d = img.data;
      tintIcon(d, [r, g, b], [fr, fg, fb]);
      ctx.putImageData(img, 0, 0);
      imageData[size] = ctx.getImageData(0, 0, size, size);
    }
    if (Object.keys(imageData).length) await chrome.action.setIcon({ imageData });
  } catch {
    // best effort: keep default icons
  }
}

// Start-up: restore the last rules and make the browser's blocking match them before anything
// else, so a restart never leaves a site blocked that this worker thinks is open.
Promise.all([chrome.storage.local.get(["rules", "theme"]), chrome.storage.session.get(["back", "allowed"])]).then(async ([local, session]) => {
  if (local.rules) rules = local.rules;
  if (session.back) back = session.back;
  if (session.allowed) allowed = session.allowed;
  if (local.theme) await applyActionIcon(local.theme);
  await liftIfExpired();
  await applyRules();
  connect();
});
