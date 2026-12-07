# Install Sanctum

Sanctum runs on Windows 10 and 11. From version 0.7.0 it also runs on a Mac, as an early build: Macs with Apple silicon (M1 and later) on macOS 13.3 Ventura or later. It installs for your user only and updates itself.

## On Windows

### Download and run the installer

Get `Sanctum_x.y.z_x64-setup.exe` from the [downloads page](/download) or the [latest release](https://github.com/ryanhang07/sanctum/releases/latest) and run it. There's no admin prompt.

Sanctum starts with Windows. Turn that off with **Start with Windows** in **Setup › Behavior**.

### Windows protected your PC

Sanctum isn't code-signed yet, so SmartScreen may stop the installer the first time. Choose **More info**, then **Run anyway**. The installer is built from the public source by GitHub Actions on every release.

### Uninstall from Windows

Use Windows' **Settings › Apps**. Uninstalling during a seal counts as tampering, so end the seal first. If you turned on Protection, turn it off in **Setup › App Guard** first so the Sanctum Guard service is removed too.

## On a Mac

### Download and move to Applications

1. Get `Sanctum_x.y.z_aarch64.dmg` from the [downloads page](/download) or the [latest release](https://github.com/ryanhang07/sanctum/releases/latest).
2. Open it and drag Sanctum to **Applications**.
3. Open Sanctum from Applications.

A copy opened from Downloads says "Sanctum is running from Downloads." Updates and the browser extension need it in Applications: move it there, then open it again.

### The first open

Sanctum isn't signed by Apple yet, so macOS stops it the first time. Open **System Settings › Privacy & Security**, find the line about Sanctum, and choose **Open Anyway**. You only do this once.

### Permissions

- **Accessibility** is optional. Setup asks for it after your distractions: with it, Sanctum reads window titles (for title keywords and private titles) and minimizes a single window. Without it, blocking by app still works, and Sanctum hides a whole app where it would minimize one window. **Open Accessibility** takes you to the switch.
- **Open at login** is on to start. It's a Login Item, so the switch in **Setup › Behavior** and the one in **System Settings › General › Login Items** are the same switch. If Setup says "Waiting for approval in System Settings › Login Items.", turn Sanctum on there.
- **Keychain**: your sign-in, sync keys, and Google Calendar connection are kept in the Mac's Keychain.

Until Sanctum is signed by Apple, each update looks like a new app to macOS, so it asks for its permissions again. When the Keychain asks, choose **Always Allow**. If Accessibility was on, Sanctum says "Window titles are off." once: choose **Open Accessibility** and turn Sanctum on again.

### Uninstall from a Mac

End any seal first: Sanctum being gone for more than a minute breaks it. Choose **Quit** from the menu bar icon, then drag Sanctum from Applications to the Trash. Your data stays in `~/Library/Application Support/app.sanctum.desktop`; delete that folder too to remove it.

## Updates

Sanctum checks for a new version a little after it starts and every 6 hours, and downloads it in the background. When it's ready, a small note says so: **Restart to update** installs it in a few seconds. During a seal it waits until the seal ends. **Setup › Behavior › About** shows your version and has **Check for updates**. Updates are signed, and Sanctum refuses one that isn't. Before an update changes your data, Sanctum backs the database up to **Backups before updates** in its data folder, and keeps the three newest. What changed in each version is on the [releases page](/releases).

Next: [Set up Sanctum](/docs/first-setup).
