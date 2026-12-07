# The browser extension

The extension blocks flagged sites, links, and title keywords while you're sealed, and shows a **sealed** page in their place. It works in Chrome, Edge, Brave, Comet, and other Chromium browsers.

## Load it

It ships with Sanctum and loads unpacked, so there's no store listing to trust. Open **Setup › Browser Extension** in Sanctum: the steps and the extension's folder show until a browser connects, and **Show steps** brings them back for another browser.

### On Windows

1. Choose **Copy path** (or **Open folder**).
2. In your browser, open `chrome://extensions` (or `edge://extensions`, `brave://extensions`).
3. Turn on **Developer mode**, choose **Load unpacked**, and pick that folder.
4. Open the extension's **Details** and turn on **Allow in Incognito**.

### On a Mac

It works in Chrome, Edge, Brave, Arc, Comet, and Chromium. Safari can't run it yet.

1. Choose **Copy path**. Sanctum keeps the extension in `~/Library/Application Support/app.sanctum.desktop/extension`, outside the app, so the browser can open it.
2. In your browser, open `chrome://extensions` (or `edge://extensions`, `brave://extensions`).
3. Turn on **Developer mode** and choose **Load unpacked**. The Library folder is hidden, so press **⇧⌘G**, paste the path, and choose the folder.
4. Open the extension's **Details** and turn on **Allow in Incognito**.

During a seal that blocks sites or keywords, Safari's windows stay hidden, because the extension can't reach it. For focus, use one of the browsers above.

## In Setup

Setup shows each browser connect live once it's loaded, with its extension version. A browser where **Allow in Incognito** is off says **Off in private windows**.

## What it sees

Only what blocking needs. It gets the rules from Sanctum and reports the active tab's domain (never the full address or the title) so Stats can sort time by site. It never reports history, and nothing from it reaches your partner.

## Updates

When Sanctum updates, it puts the new copy of the extension in its folder and asks the browser to reload it (after a seal, never during one). Extension 0.2.2 and earlier don't know how: reload those once on your browser's extensions page.

## While sealed

A browser that has had the extension and runs without it for 90 seconds during a seal breaks the seal. Closing the browser doesn't. Private windows are covered only when **Allow in Incognito** is on.
