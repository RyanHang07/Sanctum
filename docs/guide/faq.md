# FAQ

## Can't I just close it?

While you're sealed, closing the window keeps Sanctum running, and Quit is off. Gone for more than a minute, and the seal breaks.

### On Windows

Closing the window sends Sanctum to the tray. With Protection on, a killed Sanctum is back within seconds and the seal carries on; the restart is logged.

### On a Mac

Closing the window keeps Sanctum in the menu bar. ⌘Q and the Dock's **Quit** don't quit it while you're sealed. Protection isn't on a Mac yet, so a force-quit Sanctum doesn't come back by itself.

## What if my device restarts mid-session?

The seal picks up where it left off, but being gone for more than a minute breaks it. Plan restarts between seals.

## Does it work offline?

Yes. Blocking, sessions, streaks, notes, the journal, and trackers all work offline. Calendar sync waits, and a partner request becomes a 5-minute wait.

## Is it really free?

Yes. MIT licensed, with no account required, no ads, and no tracking.

## What does Sanctum know about me?

Everything it records stays in a database on your device. The optional account holds only what the partner and note sharing need, and, if you turn on [sync](/docs/sync), your data end-to-end encrypted so only your devices can read it. See the [privacy policy](/privacy).

## Can I back up or export it?

Yes, in **Setup › My Account › Your Data**: **Export** as JSON or CSV, export the journal, and **Back up now**, with **Restore** for any backup (what's there now is backed up first). Sanctum also backs up before an update changes your data, and keeps the three newest of each kind of automatic backup. Blocked attempts, tamper events, and unlock attempts older than 90 days are cleared. **Start over**, in the Danger Zone, erases everything on this device.

## Mac or Linux?

Sanctum runs on Windows 10 and 11, and, from version 0.7.0, on Macs with Apple silicon running macOS 13.3 Ventura or later. The Mac build is early: it isn't signed by Apple yet, and Protection and Do Not Disturb aren't on a Mac yet. There's no Linux build. See [Install Sanctum](/docs/install).

## Why does my computer warn about Sanctum?

Sanctum isn't code-signed yet. On Windows, SmartScreen may stop the installer: choose **More info**, then **Run anyway**. On a Mac, the first open needs **System Settings › Privacy & Security › Open Anyway**. See [Install Sanctum](/docs/install).
