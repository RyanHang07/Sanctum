<div align="center">

<img src="design/logo/sanctum-app-icon.svg" width="88" alt="Sanctum" />

# Sanctum

**Seal yourself in, and finish what you started.**

A focus app for Windows that actually holds. Pick what you're working on, enter focus, and Sanctum opens what the work needs, closes what distracts you, and keeps the door shut until the time is up. Getting out early takes real effort, or a friend's approval.

[![Download for Windows](https://img.shields.io/github/v/release/ryanhang07/sanctum?label=Download%20for%20Windows&style=for-the-badge&color=2F5BFF)](https://github.com/ryanhang07/sanctum/releases/latest)

[![CI](https://img.shields.io/github/actions/workflow/status/ryanhang07/sanctum/ci.yml?branch=main&label=CI)](https://github.com/ryanhang07/sanctum/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0B0D12)
![Built with Tauri](https://img.shields.io/badge/built%20with-Tauri%202-24C8DB)

<img src="docs/screenshots/sanctum.webp" width="880" alt="Entering focus: the seal line draws along the card, Discord is caught and sent back, and the session ends with Sanctum held." />

</div>

---

## Why Sanctum

Most blockers are easy to talk your way out of. Sanctum is built around three ideas:

- **A seal that holds.** Flagged apps close the moment they open, sites and keyword tabs are blocked in every browser, and the seal survives restarts. If Sanctum is killed mid-session, a Windows service brings it back.
- **Someone else holds the key.** Leaving early means a written reason, a wait, and retyping a paragraph, and with a partner, their approval from their phone with a PIN only they know.
- **Your day in one place.** Today's tasks, routines, and Google Calendar sit next to the focus button, so the next block starts the right profile with one keystroke.

It's free, open source, and local first: your activity, history, trackers, and notes stay on your devices, and reach your other devices only if you turn on sync, end-to-end encrypted.

---

## A tour

### Focus: Open, Sealed, and In event

Pick a profile and a length and press **Enter focus**. Sanctum closes the apps you flagged, opens the ones the profile needs, and draws a thin seal line across the Today card while the controls settle into place. Your focused minutes run along a ruler under the headline, with your daily goal as one tall tick. A meeting on your calendar puts it In event, and can queue focus for when the meeting ends.

| Open | Sealed |
|---|---|
| <img src="docs/screenshots/home-open.png" alt="Today, Open: the day ruler under the headline, the next block in the top slot, the Profile and Length pickers, Enter focus, and today's list with Next up" /> | <img src="docs/screenshots/home-sealed.jpg" alt="Today, Sealed: the Sealed chip and the session's facts in the top slot, time left in whole minutes, End early and Compact" /> |

| In event | Sanctum held |
|---|---|
| <img src="docs/screenshots/home-event.jpg" alt="Today, In event: a calendar meeting in the tinted chip with its time range, the minutes left, and Queue focus at its end" /> | <img src="docs/screenshots/held.jpg" alt="Sanctum held: the torii keyhole gate, one line of what was kept, and Add a note, Done, and Enter again" /> |

When a session ends, the **Sanctum held** page shows what you kept in one line: minutes in focus and attempts blocked. Add a note on how it went if you like, then Done or Enter again. Link a session to a task first, and it offers to check it off.

### Caught, and sent back

Open something you flagged and it closes, with a note that sends you back to what you were doing. The browser extension does the same for sites, links, and title keywords like "shorts", in Chrome, Edge, Brave, and Comet.

| The app overlay | The browser extension |
|---|---|
| <img src="docs/screenshots/blocked-overlay.png" alt="Discord stays sealed: the overlay a blocked app gets, with the seal ruler, Break the seal, and Back to Figma" /> | <img src="docs/screenshots/extension-blocked.png" alt="youtube.com stays sealed: the extension's blocked page, with the time left, your own if-tempted plan, and a field to park a thought" /> |

### Out of the way while you work

A compact timer floats over your work (Ctrl M), and the tray panel starts a session or checks off a task without opening the window.

<p align="center">
  <img src="docs/screenshots/compact.png" width="420" alt="The compact timer, mid-session: the profile, minutes left, and the countdown" />
  &nbsp;&nbsp;
  <img src="docs/screenshots/tray.png" width="300" alt="The tray panel: the profile and length pickers, Enter focus, and up next today" />
</p>

### Plan the week

Routines and one-time tasks, synced two ways with Google Calendar. Tag a block with a profile and Home suggests it when it starts. Drag items between days, or edit a whole recurring series.

<img src="docs/screenshots/week.png" alt="Week: seven days with each day's kept or missed mark, focused minutes, routines, and tasks" />

### See where the time went

Streaks, focus against your daily goal, what tempted you most, and how your time split between productive, neutral, and distracting. Tabs go deeper: **Sessions** keeps every session for good, with what was blocked and how it ended (export it as CSV); **Activity** shows time by app and by site, and one click calls any of them productive or distracting, everywhere or in one profile; **Day** lays out a day as a timeline under its focus sessions. Turn on the weekly recap (Setup › Goals; off by default) and each Monday a short dialog shows last week as a strip of bars, one per day.

<img src="docs/screenshots/stats.png" alt="Stats: streaks, the week on a ruler against the goal, daily focus against the target line, what tempted you, and where time went" />

### Make it yours

75 themes, from Sanctum Dark and Light to Dracula, Nord, Tokyonight, and Catppuccin, each in dark and light. Every theme has a second color for marks like kept days and the goal tick. Every window follows, along with the title bar, the browser extension's pages, and the tray icon, and **Follow Windows** switches between a dark and a light pick with the system. [Try them on the site](https://sanctum-desktop.vercel.app/#themes).

### Track anything, keep notes, and journal

Custom trackers (numbers, yes/no, 1 to 10, or text) with charts and scheduled check-ins. Notes are block documents: type `/` for headings, checklists, tables, callouts, toggles, and images, and `@` to link a task or a day. Share one as a live, end-to-end encrypted, read-only link that expires when you choose. The journal gives each day a page, with starter prompts you can change and an optional lock (Windows Hello or a PIN). Look back from a calendar, search old pages, and export it as Markdown or JSON.

| Trackers | Notes |
|---|---|
| <img src="docs/screenshots/trackers.png" alt="Trackers: weight, sleep, and mood charts on rulers, with the entries below" /> | <img src="docs/screenshots/notes.png" alt="Notes: a block note with bullets and a checklist, and the toolbar" /> |

<img src="docs/screenshots/journal.png" alt="Journal: the strip of days, today's focus and mood card, and a page written under the evening prompts" />

### An accountability partner, on their phone

Invite a friend. When you ask to leave early, they get an email and answer from a phone-first page with their PIN. They also hear when a seal breaks. The partner is optional, and everything else works without an account.

<p align="center">
  <img src="docs/screenshots/partner-approve.png" width="300" alt="The partner's approve page on a phone: the reason, time left in whole minutes, a PIN, then Deny or Approve" />
</p>

### Set it up once

Setup is grouped into Focus, Protection, Tracking, and App. One Distractions list for apps, sites, links, and keywords; **quiet hours** that block it on a schedule; **App Guard**, a Windows service that blocks sites in every browser and reopens Sanctum if it's closed; and the details: Do Not Disturb while sealed, sounds, export, and backups.

| Distractions | App Guard |
|---|---|
| <img src="docs/screenshots/setup-distractions.png" alt="Setup, Focus, Distractions: one list of apps, sites, and keywords, with suggestions and when it blocks" /> | <img src="docs/screenshots/setup-protection.png" alt="Setup, Protection, App Guard: Sanctum reopens if closed while sealed, and sites are blocked in every browser" /> |

---

## Everything it does

**Focus**
- Profiles for each kind of work: the apps and links it opens, and a default length (15 minutes to 2 hours, in 15-minute steps).
- One Distractions list of apps (including Microsoft Store apps), sites, links with allowed pages, and title keywords. Every seal blocks them.
- Flagged apps close within a fraction of a second of starting. Keyword windows are minimized.
- Idle pauses the countdown and pushes the end back, so the time you get is the time you focused.
- Link a session to a task, and check it off when the seal holds.
- Say what the seal is for and what you'll do when tempted ("stand up and stretch"); every catch reminds you.
- Park a stray thought from any app with Ctrl Alt P while sealed: it's a task for later, out of your head.
- At the end, if you want: did it get done, focus from 1 to 5, and where you left off (shown next time).
- Windows Do Not Disturb while sealed; your setting comes back after.

**Holding the seal**
- Leaving early: a reason and a 5-minute wait, then retyping a paragraph, then (with a partner) their approval. One emergency unlock a day.
- App Guard (optional, one admin prompt): blocks flagged sites in the hosts file for every browser, reopens Sanctum within seconds if it's closed, and can close flagged apps run as administrator. It leaves the rest of your hosts file exactly as it was.
- Tamper detection: changing the clock, stopping the guard, or turning off the extension mid-seal breaks the seal, and your partner hears about it. Setting the clock forward, before or after closing Sanctum, can't end a seal early or skip End early's waits.
- Offline or signed out, a linked partner still means a wait at the last step; signing out waits until the seal ends.
- Quiet hours: your Distractions list blocked on a schedule outside sessions, with a 15-minute pause that asks why.
- Pause mode (optional): outside seals, flagged apps and sites ask "Still want it?" for five seconds before they open.
- A missed day resets the streak; a rest day holds it without adding to it.

**Your day**
- Today and Week: routines, one-time tasks, and Google Calendar events, synced two ways.
- Focus blocks on your calendar suggest the right profile when they start.
- In event: a meeting holds focus, and you can queue a session for when it ends.
- Counters: routines with a daily goal ("Protein, 150 g"), logged from Home.
- Ctrl K to jump anywhere, add a task, flag a distraction, start focus with any profile, or change the theme.

**Review**
- Stats: streaks, rest days, kept and broken days, what tempted you, and where the time went.
- Every session kept, filtered and exported as CSV; time by app and site, grouped into productive, neutral, and distracting; a timeline of each day; a weekly focus target; and an optional Monday recap of last week.
- Suggestions from your own history: the length you finish, the hours you keep, and when temptation comes.
- Trackers with charts and check-ins, block notes with encrypted sharing, and a journal.
- Export everything as JSON or CSV, back up, and restore. Sanctum also backs up its data before every update that changes it, and keeps the three newest safety copies.

**Make it yours**
- 75 themes, colors only, held to the same contrast standard; Follow Windows picks dark or light with the system and lists only the themes for the mode you're in.
- The theme reaches every window, the title bar, the extension's pages, and the tray icon (dark ink on a light taskbar).
- Start with Windows, and updates in one click: Sanctum downloads them in the background and installs on **Restart to update**, never mid-seal.

---

## How it compares

| | Sanctum | Cold Turkey | Freedom | Windows Focus |
|---|:-:|:-:|:-:|:-:|
| Price | Free | Free, paid Pro | Subscription | Built in |
| Open source | ✓ | | | |
| Blocks apps and sites | ✓ | ✓ | ✓ | |
| A friend approves early exits | ✓ | | | |
| Planner with two-way Google Calendar | ✓ | | | |
| Your activity stays on your PC | ✓ | ✓ | | ✓ |

<sub>From each product's public feature descriptions as of October 2026. Something out of date? Open an issue.</sub>

---

## Install

1. Download `Sanctum_x.y.z_x64-setup.exe` (currently 0.5.5) from the [latest release](https://github.com/ryanhang07/sanctum/releases/latest) and run it. It installs for your user, with no admin prompt.
2. Sanctum isn't code-signed yet, so Windows SmartScreen may show "Windows protected your PC". Click **More info**, then **Run anyway**.
   On a Mac (early: Apple silicon, macOS 13.3 or later), download the `.dmg` from the same release, open it and drag Sanctum to Applications. It isn't signed by Apple yet, so the first open needs System Settings › Privacy & Security › **Open Anyway**, and macOS asks for its permissions again after each update.
3. First-run setup walks you through profiles, your Distractions list, and a theme. After that Sanctum keeps itself up to date: it downloads new versions in the background, and **Restart to update** installs them.

Then, in the app (the [docs](https://sanctum-desktop.vercel.app/docs) walk through each step):

- **Browser extension** (Setup › Browser Extension). Open `chrome://extensions` (or `edge://extensions`, `brave://extensions`), turn on **Developer mode**, click **Load unpacked**, and pick the folder Setup shows. Then open **Details** and turn on **Allow in Incognito**. It updates along with Sanctum.
- **App Guard** (Setup › App Guard). Turn it on with one admin approval. It installs the Sanctum Guard service. After an update, Setup says if the guard is from an older version; turning it on again updates it.
- **Google Calendar and a partner** (Setup › Calendar, Setup › Partner) are optional.

## Keyboard

| Keys | Does |
|---|---|
| Ctrl Enter | Enter focus |
| Ctrl K | Search or command |
| Ctrl 1 to 6 | Today, Week, Stats, Trackers, Notes, Journal |
| Ctrl , | Setup |
| Ctrl M | Compact timer (while sealed) |
| Ctrl Alt P | Park a thought for later, from any app (while sealed) |
| Ctrl B | Collapse the sidebar |

## Privacy

Sanctum is local first. Sessions, activity (which app and window is in front), tasks, trackers, notes, the journal, and stats are stored in a database on your PC. They're uploaded only if you turn on sync between your devices, and then end-to-end encrypted with a key only your devices hold; the server keeps just the ciphertext, your devices' names, and when each last synced. A note you choose to share is encrypted on your PC first, with a key only the link carries. Google Calendar data travels only between your PC and Google. The optional account stores just what the partner, sharing, and sync features need: your email, partner links, a hashed PIN, unlock requests, the ciphertext of notes you share until their links end, and, with sync on, your encrypted data. Read the full [privacy policy](https://sanctum-desktop.vercel.app/privacy) and [terms](https://sanctum-desktop.vercel.app/terms).

## FAQ

**Can't I just close it?**
While you're sealed, closing the window sends Sanctum to the tray, and Quit is disabled. With App Guard on, a Windows service reopens it within seconds if it's killed, the seal carries on, and the restart is logged.

**What if my PC restarts mid-session?**
The seal resumes where it left off, but being gone for more than a minute breaks it and is logged, so plan restarts between seals.

**Does it work offline?**
Yes. Everything but Calendar sync and the partner works without a connection.

**Mac or Linux?**
Windows only for now. macOS is under way: a Mac build already compiles and passes its tests, and its own blocking comes next.

**Is it really free?**
Yes, MIT licensed, no account required, no ads, no tracking.

---

## Build from source

Requirements: Windows 10 or 11, [Node.js 22](https://nodejs.org), [Rust](https://rustup.rs) (stable, MSVC), and the [WebView2 runtime](https://developer.microsoft.com/microsoft-edge/webview2/) (preinstalled on Windows 11).

```powershell
git clone https://github.com/ryanhang07/sanctum.git
cd sanctum
npm install
npm run tauri dev
```

Dev builds keep their own database (`sanctum-dev.db`) and seed sample profiles. `npm run dev` runs the UI alone in a browser against an in-memory mock of the Rust side.

```powershell
npm test               # frontend tests (Vitest)
npm run test:rust      # Rust tests
npm run typecheck
npm run tauri build    # the NSIS installer, in src-tauri/target/release/bundle/nsis
npm run screenshots    # this README's screenshots and GIF (needs Edge and Python with Pillow)
```

### Optional services

Google Calendar sync and the account and partner features need your own keys. Without them those features say they aren't set up, and everything else works. Copy `src-tauri/.env.example` to `src-tauri/.env` and follow [docs/self-hosting.md](docs/self-hosting.md).

### Built with

[Tauri 2](https://tauri.app) and Rust for the app, the blocker, and the guard service; React 19, TypeScript, Tailwind 4, Zustand, GSAP for motion, and Tiptap for notes in the UI; Geist, Geist Mono, and Schibsted Grotesk, bundled for offline use; SQLite on your PC; a Chromium MV3 extension with native messaging; and Supabase and Vercel for the optional partner features.

| Path | What |
|---|---|
| `src/` | The React UI: pages, components, state (Zustand), and a mock backend for browser dev and tests |
| `src-tauri/` | The Rust app: session engine, blocker, activity tracking, calendar sync, guard service, SQLite |
| `extension/` | The Chromium MV3 extension, talking to the app through native messaging |
| `partner/` | The site (Vite, on Vercel): home, docs, changelog, legal, and the partner's pages |
| `supabase/` | Database migrations and Edge Functions for the account and partner |
| `design/` | The design tokens and the logo |

## Roadmap

- The extension in the Chrome Web Store and Edge Add-ons, and Firefox, Opera, Vivaldi, and Arc support
- A code-signed installer
- Closing private windows while sealed until the extension is allowed there
- macOS (the groundwork is in, and a Mac build runs in CI)

Ideas and votes welcome in [Issues](https://github.com/ryanhang07/sanctum/issues).

## Contributing

Issues and pull requests are welcome. For a bug, include what Setup › Behavior › About › **Copy diagnostics** gives you. Keep changes in the voice and design of the app (plain, declarative copy in sentence case, colors only from the design tokens), with tests. See the [CHANGELOG](CHANGELOG.md) for what's shipped.

## License

[MIT](LICENSE) © Ryan Hang
