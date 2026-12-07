# Troubleshooting

## A site isn't blocked

- Check that the extension is loaded and connected in **Setup › Browser Extension**.
- In a private window, turn on **Allow in Incognito** in the extension's Details.
- On Windows, turn on Protection in **Setup › App Guard** to block whole sites in every browser.
- On a Mac, use Chrome, Edge, Brave, Arc, Comet, or Chromium: Safari can't run the extension yet, so it stays hidden during a seal that blocks sites instead.

## An app isn't closed

### On Windows

Apps run as administrator need Protection on, with **Close apps run as administrator** in Setup › App Guard. Check the app is on your Distractions list by its program name; Setup › Distractions shows it.

### On a Mac

Check the app is on your Distractions list, added with **Pick an app**. An app added by hand on a Windows device shows "On your Windows devices" and isn't blocked on a Mac; pick the Mac app too.

## Window titles are off

On a Mac, an update can turn Accessibility off, because Sanctum isn't signed by Apple yet. Sanctum says so once: choose **Open Accessibility** and turn Sanctum on again. Until then, title keywords match browser tabs only, and Sanctum hides whole apps instead of minimizing one window.

## Sanctum is running from Downloads

On a Mac, Sanctum has to run from Applications for updates and the browser extension to work. Quit it, drag it to Applications, and open it from there.

## The extension says it can't reach Sanctum

Sanctum has to be running. Reload the extension on your browser's extensions page. Extension 0.2.2 and earlier need one reload by hand after Sanctum updates; from 0.3.0 it reloads itself.

## The seal broke on its own

The page at the end of the seal says why, and **Stats › Sessions** keeps it: open the session to see what happened and when. The reasons are the device going off, Sanctum being closed, the clock changing, or the guard or extension stopping.

## Setup › App Guard says "From an older Sanctum"

The guard is from a previous version. Choose **Update** and approve once. If the status line says **Installed, but not running**, or shows an error, choose **Repair**.

## "The seal ended, but it wasn't saved"

The disk was full or read-only when the seal ended. The seal is over, and Sanctum keeps trying to save it; free up space and it catches up.

## Reporting a bug

Open an [issue on GitHub](https://github.com/ryanhang07/sanctum/issues) and paste what **Setup › Behavior › About › Copy diagnostics** gives you. It holds versions and settings, never your activity or notes.
