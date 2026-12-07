# The seal

While you're sealed, Sanctum keeps what distracts you shut until the time is up.

## What gets blocked

- **Apps** close within a fraction of a second of starting, with an overlay: "Discord is sealed.", the time left, and a button back to what you were doing.
- **Sites and links** show the extension's sealed page. On Windows, with Protection on, whole sites are also blocked in every browser through the hosts file.
- **Keywords** minimize windows and block tabs whose title matches.

### On Windows

Apps are matched by program name, like `discord.exe`. Apps run as administrator close when Protection's **Close apps run as administrator** is on.

### On a Mac

Apps are matched by the app itself, helpers included, so Discord's helper processes close with Discord. Window titles and single windows need **Accessibility** (System Settings › Privacy & Security › Accessibility):

- With it, a keyword minimizes the matching window, and a full-screen window hides its app instead.
- Without it, keywords match browser tabs only, and where Sanctum would minimize a window it hides the whole app. Setup shows **Needs Accessibility** beside what's missing, with **Open Accessibility**.

Safari can't run the extension yet, so during a seal that blocks sites or keywords its windows stay hidden. See [The browser extension](/docs/extension).

## What stays open

Today, Notes, and the Journal stay usable. You can check off tasks and write. Settings that loosen blocking wait until the seal ends.

## Idle

After 3 minutes without input (change it in **Setup › Activity › Count you as away after**), the timer pauses and the end moves later. A 60-minute seal is 60 minutes of work.

## Restarts

Sanctum saves the seal every few seconds and picks it up where it left off. Being gone for more than a minute mid-seal, because the device went off or Sanctum was closed, breaks the seal and is logged. Setting the clock forward, before or after closing Sanctum, can't end a seal early. See [Protection and tamper](/docs/protection).

If the disk is full or read-only when a seal ends, the seal still ends: Sanctum says "The seal ended, but it wasn't saved." and keeps trying to save it.

## Your streak

A day is **kept** when focus reaches your daily goal and no seal broke. Rest days you choose never break the streak.

**Never miss twice:** one missed day holds the streak where it was, and the streak on Today says "keep it today". A second missed day in a row resets it. A broken seal always does. Missing once doesn't slow a habit down; giving up after a reset does.
