# Sync between your devices

Sync keeps Sanctum the same on every device you use: profiles, distractions, tasks, routines, trackers, notes, the journal, your history and stats, and your settings. It's optional and needs a Sanctum account.

## Turn it on

1. On your first device, open **Setup › My Account**, sign in, and choose **Turn on sync** under **This device**.
2. Download the **recovery key** it shows. Sanctum shows it once, and nobody can recover it for you. With it and your account, a new device gets your data back when no other device is left.
3. On another device, sign in to the same account and choose **Join your synced data**. On a device that already syncs, choose **Add a device** and type the 6-digit code into the new one.

Joining replaces the new device's data with your synced data. Sanctum backs it up first.

## What syncs

**Setup › My Account › What syncs** has a switch for each part, for every device on the account:

- **Focus and planning**: profiles, distractions, quiet hours, tasks, routines, and trackers.
- **History and stats**, under it: focus sessions, activity, and how it's labeled. It's off whenever Focus and planning is.
- **Notes**, **Journal**, **Goals**, **Appearance**, and **Behavior**.

Your emergency unlock (one a day across all your devices), your partner's weekly email, your name, and the switches themselves always sync. Turn a switch back on and each device's changes from while it was off merge, the newest edit winning.

## Private by design

Everything is encrypted on your device before it's sent, with a key only your devices hold. Sanctum's server stores only encrypted data, plus what it needs to deliver it: your devices' names, when each last synced, and the size and time of each encrypted change, and when a seal starts and ends on each device. Your partner never sees what syncs.

## Seals

Sync never loosens a seal. A change from another device that would let you out (a distraction removed, quiet hours moved) waits until the seal ends.

A seal on one device shows on your others within a minute: on Home ("Sealed on Laptop · Deep Work · 24 min left"), in the sidebar, the tray (the menu bar on a Mac) and Devices. Its focus counts toward today's total as it runs, once even when two devices are sealed at the same time. It's shown only: your other devices stay open, and nothing there ends or resumes it. With History and stats off, seals aren't shared.

## Google Calendar

Connect Google Calendar on each device. One device writes to Google at a time, and Setup › My Account › Google Calendar says which ("Synced by Desktop"); the others show your calendars. Use the same Google account on every device. **Clean up** runs on the device that's writing.

## Removing a device

In **Devices**, choose **Remove** beside it. That device is signed out and can't read anything synced after, and it keeps its own data. It can join again with a code.

## Away a long time

A device that's been offline for a long time catches up from your latest synced data. Sanctum backs it up first, and edits it made while offline stay only in that backup.
