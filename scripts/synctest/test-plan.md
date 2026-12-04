# Two-device sync test plan

Run against the local stack with device A (`host.ps1`, this computer) and device B (Windows Sandbox), as `README.md` sets up. Each check says what to do and what should happen. The source for each expected result is `docs/decisions/2026-12-01-cross-device-sync.md`. A result goes in the last column: pass, fail (with what happened), or skipped (with why).

Before a run, rebuild both devices so they carry the current code (`host.ps1` restarts A; `build-sandbox.ps1`, then a new Sandbox, for B). Start from `start.ps1 -Reset` when a run needs an empty server.

## Phase 2: pairing and the first copy

| # | Do | Expect | Result |
|---|----|--------|--------|
| 2.1 | On A, sign up and turn on sync | The recovery key shows once, with Save and Copy. Continue waits for "I saved my recovery key". | Pass (2026-12-03) |
| 2.2 | On A, Add a device. On B in first-run onboarding, Join from another device, sign in, type the code | The join screen says what B holds now and when A's copy was made, with a real date. | Pass (2026-12-03, retest): "Copied today at 12:09 PM". |
| 2.3 | On B, Replace this device's data | B restarts holding A's data. A backup of B's own data is in Backups. | Pass (2026-12-03) |
| 2.4 | Type a wrong code on B, then the right one | The wrong guess burns the code. A new code is needed. | Fail (2026-12-03): B said the code didn't work, but A said "on its way" and sent the copy (B couldn't open it). Fixed with key confirmation in `pairing.rs`: B adds a proof, A checks it before uploading. Retest pass: A says "The code was typed wrong on …. Nothing was sent.", B says the code didn't work, and a new code joins. |
| 2.5 | Let a code sit for 5 minutes | It expires; A's dialog says so. | Pass (2026-12-03): after 5 minutes A said "This code expired." and offered New code. |
| 2.6 | Seal A, then join from B | B joins. The emergency unlock is shared as decided. A's seal isn't loosened by the join. | Not as written (2026-12-03): Setup is locked during a seal, so a sealed A can't make a code. The decision refuses joining on the sealed joining device ("Joining waits until the seal ends."); covered by `devices.rs` and the mock, not run live. |
| 2.7 | Cancel on the join screen | B is untouched and only the code is used up. | Pass (2026-12-03): B stayed in onboarding; A listed no new device. |

## Phase 2.5: account

| # | Do | Expect | Result |
|---|----|--------|--------|
| 2.5.1 | On B, sign in with email inside the join dialog | The email form's primary button signs in. Google sits beneath. | Pass (2026-12-03) |
| 2.5.2 | Sign up a second address, confirm with the Mailpit code | Signed in after the code. A wrong code burns it. | Pass for the code (2026-12-03), with `enable_confirmations` turned on for the run (the local stack has it off, so sign-up otherwise signs in at once). A wrong code says "That code is wrong or expired. Send a new one."; the real code still worked after it. Burning on a wrong guess is decided for the pairing code (2.4), not the email code, which Supabase lets you retry within its rate limit. |
| 2.5.3 | Forgot password on A, code from Mailpit | New password works and the old one doesn't. B pauses until it signs in again (lost sign-in). | Pass after a fix (2026-12-03), roles swapped (reset on B, A lost its sign-in). Found: A showed the server's raw refusal ("new row violates row-level security policy…") under Last synced instead of pausing, because its access token still verified for up to an hour. Fixed: a refused write asks again whether the sign-in stands (`cloud::recheck_session`) and pauses if it's gone; database errors never reach the screen (`cloud::REFUSED`). Retest: A showed "Sync is paused. Sign in again…", the old password was refused, the new one signed in and sync resumed with no code. |
| 2.5.4 | My account signed out | Two buttons: Sign in with email (opens the dialog) and Sign in with Google. | Pass (2026-12-03). Both now wear the primary style, the row has no hint, and This device is hidden until signed in (shown only to say a lost sign-in paused sync). |

## Phase 3: live sync

| # | Do | Expect | Result |
|---|----|--------|--------|
| 3.1 | Add a task on each device | Each shows on the other within about a minute, no clicks. | Pass (2026-12-03) |
| 3.2 | Same list on both devices | Same order on both. | Fixed (2026-12-03): ties in `sort` fell back to each device's local row id. Lists now break ties by when made, then sync id. Retest pass: "Tie from A" and "Tie from B", added on each at once, list in the same order on both. |
| 3.3 | Edit a note, a tracker, a routine, a setting on each | Each converges. | Mostly pass (2026-12-03): note lines from each show on the other within a minute, including into an open editor; routine check-offs from each (2/6 on both); A's Tomorrow on Today setting shows on B. Tracker pass (2026-12-03, after the rejoin): a 171.5 lb Weight entry logged on A showed on B's Trackers within a minute. |
| 3.4 | Edit one task's title on A and mark it done on B | Both changes survive (field by field). | Pass (2026-12-03): A renamed it, B ticked it; both show the new title, done. |
| 3.5 | Take B offline, edit the same field on both, bring B back | The newer edit wins on both. | Pass (2026-12-03): B offline renamed it first, A later; after B reconnected both show A's title. |
| 3.6 | Take B offline, edit one note on both, bring B back | One note wins; the other version comes back as "(from …)". | Found (2026-12-03): a note opened on B stayed empty while synced text arrived, though B's database had it. The open editor never reloaded. Fixed in `NoteEditorPane.tsx`. Conflict pass: A's newer edit won on both; B's offline version came back on both as "Shared note (from E61CC256-A4CB-4)", holding B's line. |
| 3.7 | Journal entry on A | Shows on B. If A locks the journal with Hello and B has no Hello, B asks for a journal PIN. | Pass for a PIN (2026-12-03): A set a journal PIN; B's journal locked, opened with A's PIN, and showed A's line. Hello not run (needs a person at A). |
| 3.8 | Seal A, loosen a blocking rule on B (remove a distraction, shorten a profile) | The loosening waits on A until A's seal ends, then lands. Tightening lands at once. | Partly run (2026-12-03), roles swapped (B sealed, A edited): reddit.com landed on B at once; TikTok's removal is held on B. Found: the held change was stored again each time its batch was re-read before settling. Fixed in `sync.rs` `gate` (one entry per change). Release pass (2026-12-03, as written: A sealed, B edited): during A's 15-minute seal, B added tighten.example and removed YouTube. On A the new site landed at once and the removal waited as one held entry ("until blocking"); a minute after A's seal ended, YouTube was gone on A and nothing was held. |
| 3.9 | Seal on A and B for overlapping times | Stats count the overlap once. A broken seal on either breaks the day. | Overlap pass (2026-12-03): A sealed 5:05:42 to 5:20:42 and B 5:06:15 to 5:29:11 (ended early). Once B's session synced, A's Today went from 42m to 1h 6m: the 23-minute union, not the 38 minutes the two add up to. Broken day pass (2026-12-03, rebuilt B): B sealed Sync test for 15 minutes; Sanctum was killed in the Sandbox at 6:46 PM and opened again a minute later, which broke the seal ("Sanctum was closed mid-seal.") without a partner. After it ended, A's Week marked Thursday "Broken 6:47p" and A's streak chip turned red, and both devices showed 1h 34m. Later, A showed 1h 21m and B 1h 29m for the same day. Both databases hold the same sessions and idle stretches, and the current `stats.rs` gives 1h 21m on either one. B's build (12:06) predates the idle-aware overlap fix (14:51). Without that fix, B credits A's 2:04 PM session in full while A credits it 7 minutes, an 8-minute gap. Rebuilt B (6:06 PM, new Sandbox, joined with a code): B shows 1h 21m, the same as A. |
| 3.10 | Emergency unlock on A, then try on B the same day | B's is refused: one per day across devices. | Pass (2026-12-03): after A's emergency unlock, B's End early says "Emergency unlock back at midnight". |
| 3.11 | Turn Notes off on A | B follows. Notes edited on each stay put. Turning Notes back on merges by clock. | Pass (2026-12-03): with Notes off, each kept its own line for 2+ minutes; back on, A's newer version won on both and B's came back as a "(from …)" copy. |
| 3.12 | Rename B in Devices | A's list shows the new name. | Pass (2026-12-03): B renamed itself "Sandbox B" in My account; A's Devices list showed it within a minute. |
| 3.13 | Remove B from A | B is signed out of sync and can't upload. A's key rotates. Signing in again on B needs a code from A. | Pass (2026-12-03): B had rejoined with a fresh code first. After Remove, the vault went from epoch 2 to 3, B's row is marked removed and its sign-in session was deleted on the server, and B offers Join and Use a recovery key again. Minor: B's Account row still says "Signed in" until it next talks to the server. |
| 3.14 | Close the Sandbox, sign out on A, open a new Sandbox, recover with the recovery key | The new B gets A's data from the recovery snapshot. | Pass (2026-12-03), on a third account with the same Sandbox (the first account's saved key was incomplete). A turned on sync, the key was copied with Copy, A added a "Recovery marker" task and signed out. B signed in, Use a recovery key took the 52-character key, the join screen said "Copied today at 4:51 PM", and after Replace B held A's data including the marker. |
| 3.15 | Activity on each device | Closed activity rows show on the other; the open row never does. | Pass (2026-12-03): switching apps in the Sandbox closed three rows on B (8s, 10s, 8s); all three were in A's database within a minute, and B's still-open row wasn't. |
| 3.16 | Seal B; watch A (live seals, decision 3.5f) | A shows B's seal within a minute on Home, the ruler and total, and Devices, and drops it when B's seal ends. | Pass (2026-12-03, rebuilt B): a minute after B sealed, A's Home read "Sealed on E61CC256-A4CB-4 · Sync test · 14 min left" with its total climbing (1h 21m to 1h 22m), and Devices read "Sealed, 14 min left". Removing a stale device mid-seal rotated the key; B's row read "Seen Dec 3" briefly, then "Sealed, 13 min left" within a minute (the note rewritten under the new key). After B's seal ended, the line was gone and A's total matched B's. The sidebar and tray lines are covered by Vitest, not run live (A's window is too narrow to expand the sidebar, and the tray icon sits beside your own Sanctum's). |

## Notes from the run

- A seal pauses while the device is idle and extends by that long ("Idle, the seal extends until you're back"). Keep both devices active while waiting for a seal to end, or it keeps moving.
- Every seeded profile opens apps or pages on entry. To seal on this computer without opening or closing anything, use a profile that opens nothing (the run added "Sync test") and keep apps off the Distractions list.

## Not covered here

Known untested for v0.5.0 (decided 2026-12-03): the first three below, and the Hello half of 3.7. Their logic has unit tests; none was run across two devices.

- Windows Hello journal lock (3.7): needs a person at device A to answer Hello.
- Google sign-in to Sanctum: doesn't work on the local stack.
- Google Calendar lease (3.4): needs the real Google client in `src-tauri/.env`.
- Edge Functions (invites, partner email): need `npx --yes supabase@3.5.0 functions serve`; unchanged in v0.5.0. Account delete was checked with it served (2026-12-03): on a throwaway account with two sign-ins and three snapshot files in nested folders, a wrong confirm was refused, the delete returned `deleted: true`, the user was gone, both folders were empty, and the second sign-in's refresh failed.
