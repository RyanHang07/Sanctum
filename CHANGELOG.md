# Changelog

## v0.5.5 (2026-12-08)

- **A missed day resets the streak.** One missed day no longer holds it, and the "keep it today" line is gone. Rest days keep the streak from breaking but no longer add to it.

## v0.5.4 (2026-12-07)

- **None, a profile for focus without one.** Every install has a None profile, listed last. It opens nothing and seals your Distractions like any profile. It can't be renamed or deleted, but its length can change. Focusing an item with no profile uses None.
- **Focusing an item uses its length.** The Focus button on an item sets Length to the item's own length, rounded to the nearest 15 minutes, instead of the profile's default.

## v0.5.3 (2026-12-07)

- **Sanctum for Mac, early.** Each release now builds for Apple silicon Macs on macOS 13.3 or later beside the Windows installer, and installed copies on both update from the same release, published only once both updates check out. The site's Changelog is now Releases, with Windows and Mac downloads under each release, and the guides say what differs on a Mac. On a Mac, sounds play even before a Sanctum window is clicked, and closing the window offers Keep in menu bar. Until Apple signs it, the first open needs Open Anyway and macOS asks for its permissions again after each update.
- **Routine days fit their column.** Six days read "Weekdays and Sat" or "Every day but Wed", runs of three or more read "Mon–Thu", and the full list shows on hover.
- **On a Mac: shortcuts, quitting and the Dock.** On a Mac, shortcuts use ⌘ (⌘K, ⌘1–6, ⇧⌘M for the compact timer, ⌃⌘F for full screen) and copy names macOS, Touch ID and "Open at login". Cmd+Q and Dock › Quit can't end a seal, while logging out and shutting down still go through; a Dock click brings the window back. Each Mac gets its own device name, and a failed start shows an alert. Windows is unchanged.
- **On a Mac: apps, the extension, the journal and the menu bar.** Catalog apps are linked by name across Windows and Mac, so sealing Discord on one seals it on the other; an app added on one kind of device shows "On your Mac devices" or "On your Windows devices" on the other. On a Mac, Sanctum names apps by their bundle id, sees the app in front and idle time without any permission, hides a blocked app, and keeps the clock check honest. With Accessibility it reads window titles and minimizes one window, and says so once if an update turned it off. The app picker lists Mac apps with their icons, and profiles open them. The journal lock opens with Touch ID or the Mac password, including a Windows Hello lock synced from Windows. The Browser Extension works with Chrome, Edge, Brave, Arc and Comet on a Mac; Safari stays hidden during seals until it can run the extension. The menu bar icon follows macOS, the Dock icon goes when only the menu bar icon is left, and start at login is the Mac's own Login Items switch. App Guard and Do not disturb are hidden on a Mac, copy says "menu bar", and Sanctum says so when it runs from Downloads. Windows is unchanged.
- **Tomorrow shows only its own items.** Routines stay on Today; the Tomorrow tab, its dot and its counts list only what is planned for that day.
- **Incognito stays private.** The browser extension says when the active tab is incognito, so its site is never recorded, whatever the window title says.
- The broken-seal line says "This device went off", not "The PC".

## v0.5.1 (2026-12-05)

- **The window no longer freezes.** Sanctum could stop responding for seconds while sync or a watcher held its data, and in a rare case for good. Everything the window asks for now runs off the window's own thread, and sync and the blockers hold your data only briefly.
- **Lighter in the background.** While a seal or quiet hours run, Sanctum scans running apps far less often. Pause mode stops reading its list every second. Sync waits instead of retrying every 5 seconds when it needs you, and syncs at most every 30 seconds when you switch back to the window.
- **Faster to open.** Each window loads less than half the code it did; pages and the theme list load when you open them.
- **Two blocking gaps closed.** A seal starting the same moment quiet hours begin or end keeps its blocking, and Pause mode catches apps opened since its last check.
- **Setup shows a focus event as Week does.** The calendar step shows an event with its focus profile instead of naming a tag.
- **Break the seal fits on one line.** Its buttons no longer wrap onto a second row.
- Behind the scenes: the code is split into smaller parts with tests that keep files from growing past 800 lines and keep every command off the window's thread.

## v0.5.0 (2026-12-03)

- **Sync between your devices.** Sanctum can keep your profiles, distractions, tasks, routines, trackers, notes, journal, history, stats and settings the same on every device you use. It's optional and needs a Sanctum account. Turn it on in Setup › My Account, save the recovery key it shows once, and join from another device with a 6-digit code. Joining backs up that device's data first, then replaces it with your synced data.
- **End-to-end encrypted.** Everything is encrypted on your device before it's sent, with a key only your devices hold. Sanctum's server stores only encrypted data, plus your devices' names, when each last synced, and the size and time of each encrypted change.
- **Edits merge.** Each field keeps its newest edit, a delete beats a later edit, and a note or journal page edited on two devices keeps both versions.
- **See a seal on your other devices.** A seal on one device shows on the others within a minute, on Home, in the sidebar, the tray and Devices, with its time left, and its focus counts toward today's total as it runs, once. It's shown only: nothing is blocked or ended on the other devices.
- **Sync never loosens a seal.** A change from another device that would let you out waits until the seal ends, and there's one emergency unlock a day across all your devices.
- **Choose what syncs.** Setup › My Account › What syncs has a switch for Focus and planning (with History and stats under it), Notes, Journal, Goals, Appearance and Behavior, for every device on the account. Turned back on, what each device changed meanwhile merges.
- **Devices.** See each device and when it last synced, rename this one, and remove one you no longer use: it's signed out and can't read what syncs after, and it keeps its own data. A device away for a long time catches up from your latest synced data, after a backup.
- **Google Calendar across devices.** One device writes to Google at a time, and Setup says which ("Synced by Desktop"); the others show your calendars. A slow sync stops writing if another device takes over. Clean up runs on the device that's writing.
- **My Account.** Setup opens with My Account: sign-in, This device, Devices, What syncs, Google Calendar, Your Data and Delete account. Sign in with Google, or with your email and a password; codes by email confirm a new account and reset a password. App Guard and Browser Extension are now Blocking, Sounds joins Appearance, Do not disturb joins Behavior, and the Tomorrow options join Goals.
- **This device doesn't link to the tab you're on.** Signed out on My Account, it says to sign in above instead of offering Go to My Account.
- **Sturdy under real use.** An edit keeps the time it was made, so one made offline doesn't beat a newer one from another device. Turning on sync, a lost reply, a network blip, a long time away, or a crash mid-join doesn't lose the sync key, a change, or your data. Only a device you added with a code can get the sync key, and a removed device can't add itself back, remove others, or change the account's files. Setup says when changes from another device couldn't be opened, and when this device couldn't check which one writes to Google. Google's rate limits make a calendar change wait instead of dropping it.
- **Found on two real devices.** A local two-device test (`scripts/synctest`) caught these before release:
  - A code typed wrong on the joining device now says so on both devices, and nothing is sent. The joining device proves it got the right code before your synced data leaves; before, the device that syncs said "on its way" to a device that couldn't open it.
  - The join screen shows when your synced data was made, not "Invalid Date", and Today's suggestions name the right profile.
  - Lists show in the same order on every device. Items with the same place broke the tie by each device's own row number.
  - A note open on one device shows an edit synced from another; the editor kept the text it opened with.
  - A change from another device that waits for your seal to end is kept once, not again each time sync reads it.
  - Focus on two devices at the same time counts once in Stats, including time after an idle stretch. Before, a device that went idle mid-session was still credited for the idle part, so the overlap counted twice.
  - A password reset on another device pauses sync here with "Sync is paused. Sign in again to pick up where you left off.", as decided. Before, this device showed the server's refusal until its old sign-in ran out, up to an hour.
  - A device removed from another one stops saying "Signed in" as soon as it notices, instead of up to an hour later.
  - The server's database errors never reach the screen. They read "Sanctum's server turned that down. Try again in a few minutes."
- **My Account, tidier.** Both sign-in buttons wear the primary style, and the Sign in row has no hint. This device shows only once you're signed in, or to say a lost sign-in paused sync. Last synced's time sits level with its label.
- **Stats on a narrow window.** The focus tile shrinks to its figure instead of being cut off. Its note sits on the figure's line and shortens, with the whole sentence on hover, and the ruler keeps its end labels. When the focused tile is too narrow for its whole note, it shows only what's left (7h 48m to go.), since the ruler under it already marks the target. On a narrow page the chart sits over What tempted you and Where time went, which pair up below it when there's room, and the page scrolls.
- **Email sign-in links are gone.** If you signed in with a link, you stay signed in. To sign in again later, choose Forgot password to set one.
- **Privacy wording.** Setup, the guides and the privacy policy now say your data stays on your devices, and how sync reaches them.
- **Add a device waits between codes.** After a code is made, Add a device and New code wait 30 seconds and count down ("New code in 24s"). Sanctum's server holds an account to one code every 30 seconds and 10 an hour, and says "Wait a moment before making another code." if it's asked sooner.
- **Add a device opens in order.** The card rises in first, then its headline and code follow, instead of showing at full strength inside a card still arriving. With animations off, it all appears at once.
- **A wrong recovery key reads in full.** The error shows under the field, where it wraps, instead of in the footer, where it was cut off beside Cancel and Continue.
- **Notices fade out where they are.** A centered notice ("Interview Prep starts now.", the toast) no longer jumps left by half its width as it fades.
- **My Account stands out.** It's title case, like the other named places, and bolder in Setup's list.
- **Units sit apart.** A tracker's unit has a little more room from its name in Setup and from its figure on the Trackers page.
- **Clean up leftover events.** A new connection reuses the Sanctum calendar in Google, so routines and items from data that's gone (an earlier install, Start over's "Erase anyway", a restored backup) could stay on it with nothing in Sanctum behind them. Setup › Google Calendar › Leftover events › Clean up lists the events Sanctum made that nothing here links to, and removes them only when you confirm. It never runs on its own, and events you added to the calendar yourself are never listed. Clean up and sync take turns at the calendar, so an event a sync is pushing is never caught before it is linked, and a development build, which keeps its own data, refuses to run it.
- **Stats figures share one line.** On a narrow or vertical window, a tile whose label stayed on one line (Days kept) centered its figure lower than tiles whose label wrapped. Every figure now hangs from the top of its tile, at the same height at any window size.
- **Ctrl+Enter stays with what you're typing.** In a note, a title or any other field it no longer starts a focus session; anywhere else it still does.
- **Break the seal opens only when you ask.** An End early left open when a seal ended another way no longer opens over the next session.
- **Quick add adds once.** A second Enter while the first is saving no longer adds the task twice.
- **New note doesn't pile up empty notes.** With an empty note open, New note stays on it, and a quick double click makes one note.
- **End-to-end tests.** Playwright drives the app on the mock backend in Edge (`npx playwright test`): shortcuts, the command bar, sign-in, notes, the journal PIN, a focus session from seal to held page, End early, Quick add, Week and Month, Setup's keyboard, and narrow windows.

## v0.4.4 (2026-11-24)

- **A counter's tracker shows its real numbers.** Trackers adds up a counter routine's day (it charted each day's last amount, so a counter looked like it had lost its entries), the card shows today's total and the routine's goal, and the table labels its entries Routine.
- **Trackers say what fills them.** Each tracker carries one plain word on a raised surface, edged like the tables' dividers: Routine when a counter routine counts into it, Tracked otherwise. It sits in the corner of each chart card's footer and at the end of each row in Setup, with the sources' names on hover, and reads in every theme.
- **A session for a routine counts one session.** Checking a routine off after a seal, from its row or from Done, used to fill it whole, so one session of a routine three times a day checked off all three. It now adds this one session, once. A counter routine's session takes an amount toward its total instead, and is never checked off whole.
- **Deleting a tracker asks first.** A confirm says what goes (the tracker and its entries) and that a counter routine counting into it becomes a plain routine, and a notice says so after. The routine's goal goes with the link, so nothing half-counter is left.
- **Kept days on the Stats calendar read in every theme.** A day's number and focus time were always the theme's text color, so on light fills (Aura's kept days, at 1.08:1) they all but vanished; 73 of 75 themes fell under 4.5:1. Each fill step now has its own text color: the theme's text where it reads, else its dark or light ink, else plain black or white. The fills don't change, and a theme test holds every step to 4.5:1.
- **A tracker card's header sits on one line.** The unit sat 4px below the figure; the name, goal, figure, and unit now share one baseline, and the name is a size larger.
- **Stats figures stay in their tiles.** A wide figure like "5 of 30" pauses turned back ran past its tile into the focused time; each tile is now at least as wide as its figure.
- **Sanctum can fill the screen.** The window's maximize button works, and F11 takes it full screen and back.
- **The counter's add field fits its unit.** It sizes to "+ grams" or whatever unit you set, up to a cap, and shortens with an ellipsis past it.

## v0.4.3 (2026-11-21)

A hotfix.

- **The streak chip's dot is evenly spaced.** "day streak · keep it today" has the same gap on each side of the dot.

## v0.4.2 (2026-11-21)

Stability fixes from an audit of v0.4.1.

- **A pause card never closes an app hours later.** A card still waiting when Pause mode's hours ended, or one left over while quiet hours held things, is now let go; only a card just past its minute closes its app.
- **An app that can't be closed no longer pops the card every 30 seconds.** It's still kept minimized through the seal, but it counts as an attempt (and shows the card) only when you bring it to the front.
- **Quitting keeps a note window's last typing.** Quit asks every note window to save and close first, waiting up to 3 seconds, then exits.
- **Closing a note window waits 3 seconds for its save,** like the main window, instead of 1.5.
- **Dragging a note window doesn't write to the database on every step.** Its place is kept in memory and saved once, when it closes.
- **The sidebar's state line fits.** "Quiet to 8:00 AM" and the like use the same text as the state, in a quieter color, and shorten to fit instead of running past the box.

## v0.4.1 (2026-11-20)

Fixes from using v0.4.0 every day, a look at tomorrow from Today, and notes in their own window.

**New**

- **Tomorrow on Today (optional).** Setup › Behavior › Tomorrow on Today turns Today's list into Today | Tomorrow tabs, off by default. Tomorrow's items check off there, drag between the tabs, and a dot on the Tomorrow tab says something is planned. Mark tomorrow can limit the dot to what starts before a time you pick. At the reset time both lists refresh with the screens' swap, and the dot bumps in when tomorrow gains something.
- **A note can open in its own window.** Open in new window, beside the pin, gives the note a window of its own that remembers its place and size. While it's open, Notes shows "Open in its own window." with Bring it forward in its place, and every window follows notes saved, pinned or deleted in another.
- **Today's items select, then drag; a double-click opens one.** A click on a one-time item or event (on Today or Tomorrow) marks it with a light left edge, so you can see what you're about to move. Only the selected item drags, so a stray press-and-move does nothing. A double-click, or Enter on the selected one, opens the same editor Week uses, where it can be changed or deleted. A click elsewhere or Escape clears it. Routines reorder as before.
- **Week's List view moves items too.** Drag a one-time item onto another day. Each day's routines fold under one Routines row with how many are done; a day opened here is open in the Week view too.

**Fixed**

- **Drag and drop works in the installed app.** Windows' native file-drop handler was taking every drag, so moving items between days, reordering Today and dropping on the Tomorrow tab did nothing outside the browser. It's off on every window now.
- **A focused item is marked done.** Ending a session linked to a task now offers to mark it done on the card, and Done checks it off.
- **A blocked app stays out of reach on a second monitor.** While its pause card waits, the app is minimized again whenever it comes forward, and the card takes focus back; a card left unanswered for a minute closes the app. Apps that can't be closed during a seal are minimized and get the card.
- **Toasts and chart tooltips match their theme.** The OpenCode themes (Aura among them) had these surfaces inverted, so they showed as white boxes with unreadable text. They now sit a step off the page in the theme's own scheme, and every theme is tested for readable text on them.
- **Open looks the same everywhere.** The Open dot in the sidebar, the tray and the extension is the same green on every theme; before, it was green in some themes, white in others, and hollow in the tray and extension.
- **An item dragged to Tomorrow and back shows again.** Its row left mid-drag, so it kept the dragging dim when it came back. Routines on the Tomorrow tab carry the repeat mark, since they stay on their days.
- **Week's add panel closes after adding,** with Add or Enter, so the day shows what you just put on it.
- **The extension's toolbar torii is white on dark themes,** not black.
- **Narrow Today rows keep the title.** As a row narrows, Focus goes first, then the profile tag, then the time. Compact hides its Ctrl M hint when the button is narrow.
- **Green means on, red means delete, on every theme.** Each theme has a green for what's connected or working (Setup's status dots, a browser's Connected, the extension's connected dot; something that needs doing is red) and a red for deleting and other destructive actions (Delete buttons, remove icons on hover, Start over, Delete account, restore and remove-calendar confirms). Both are tested for readable text on every theme, and Open uses the same green. Sanctum Dark and Light share one green (#6EEB80, and #27A53A in light); every other theme uses its own green and red, with Sanctum's green where a theme has none.
- **A profile's long link keeps its site name.** In a profile's sites, the name keeps its room and the link truncates first.
- **The notes sidebar button says what it does** on hover: Collapse notes sidebar, or Expand notes sidebar. Its icon is the same size as the app sidebar's.
- **Browser Extension reads at a glance.** Each browser has its own dot, green when connected and red when not, and the side list turns green once any browser is connected. The top row says what the extension does and links to the guide.
- **Journal prompts scan quickly.** Four short tabs (Plan, Reflect, Feelings, Focus) and the prompts, without the quick picks and descriptions; the count beside a tab no longer wraps under it.
- **Quiet hours' button fits.** It always says Back to work; a long app name pushed it out of the card. Pause mode's card now reads like the others ("Discord waits five seconds.", with Back to work as the way out), and the title nudge says "… waits, minimized."
- **Block starts looks like the other notices,** on the same surface as the toasts.
- **No partner reads red** in Setup › Partner.
- **Start over folds open,** and says in two lines what it erases and what it keeps.
- **Suggested distractions' X turns red on hover,** like other remove buttons.

## v0.4.0 (2026-11-18)

**The redesign.** Sanctum is flat and quieter: every screen sits on the theme's plain page color, headlines are one plain sentence, labels are sentence case, and motion is short and purposeful. Setup is reorganized, the seal is harder to slip, and a long list of stability fixes keeps the app from getting stuck.

**Highlights**

- **Today has a ruler of the day.** Your focused minutes run along a ruler under the headline, with your goal as one tall tick in the theme's second color. Reaching the goal keeps the day calmly: no sound, no glow, no confetti.
- **The Today card holds still.** Open, Sealed and In event share one top slot, so the row of controls never jumps. Entering focus draws a thin seal line across the card while the controls fade into place.
- **Setup is regrouped** into Focus, Protection, Tracking and App, in one column that is the same width on every screen. Connections open on a single status line and one next step.
- **The seal holds under pressure.** Moving the clock, closing the app, going offline or a full disk can no longer end a seal early or leave it stuck on.
- **Every theme has a second color,** used only for marks like kept days and the goal tick, and every theme was audited in light and dark for readable text and controls.

**Today and Week**

- A fixed top slot shows the next focus block, the task you linked, or the empty-schedule hint. With nothing scheduled, it says one short line for the day, and once your goal is kept it suggests a break or another block.
- Sealed and In event show only what the controls below don't: when the seal ends, apps sealed, attempts blocked, the event's time range.
- Next up, under Today's list, shows the next timed item with a live countdown.
- Profile and Length are keyboard pickers; End early is a small outlined button; time left counts down in whole minutes.
- The days strip, Week and the journal mark kept days with a second-color dot, missed days with a hollow ring and today in the accent.
- Week's view switch, Stats' tabs and Trackers' ranges slide a highlight quickly between options. Month view days outside the month stay readable.
- Pending opens by growing, then its rows cascade in. Park a thought is no longer a field on the sealed card; Ctrl Alt P still parks one for after the seal.

**Stats and Trackers**

- Stats draws the week on a ruler with your daily goal as a dashed second-color line. Bars glide when the figures change.
- Tracker charts sit on rulers, mark days at goal, and say how many days were at goal.
- The weekly recap is off by default (Setup › Goals). When on, it shows last week as a strip of bars, one per day, with the best day marked.
- The daily check-in and the weekly recap share one dialog size.

**Setup**

- Profiles open inside Setup with a back button and the same animation as the other sections.
- Distractions lists what's blocked and when; suggestions can be dismissed and come back after a few days or when your time on a site jumps.
- Activity groups apps and sites into Productive, Neutral and Distracting, with defaults folded away, a Block button on distracting rows and drag or keyboard moves between groups.
- The old General section is now Goals, Sound and Alerts, Behavior and Your Data. Start over and Delete account sit together in a Danger Zone at the end.
- App Guard (formerly "Sanctum stays open") flags a guard left over from an older version and shows its last error.
- Appearance lists only the themes for the mode Windows is in when you follow Windows; the command bar's theme search follows the same rule.

**Journal**

- First run is one screen: lock your journal (optional), then start writing. New journals offer a starter set of prompts, and "Change prompts" sits on the "Try" line.
- Look back at older pages from a calendar, search them, and see "on this day" from earlier years. Export the journal as Markdown or JSON.
- Journal settings is one dialog with prompts and the lock.

**Protection and the seal**

- The guard never rewrites your hosts file after a failed read, keeps every other line exactly as it was, and replaces the file in one step.
- A seal the app can no longer end is let go 15 minutes after its planned end, and the guard stops relaunching Sanctum after five failed tries.
- Setting the clock forward, before or after closing Sanctum, can't end a seal early or skip End early's waits; it's recorded as tampering.
- Offline or signed out, a linked partner still means the five-minute wait at level 3. Signing out is refused while sealed.
- A double click on Enter focus starts one session, and a crash in a background task no longer stops the seal.
- The guard's folder is locked down so other users can't plant files that would run as SYSTEM.

**Reliability**

- An error on one screen no longer blanks the window: the sidebar stays, with a way back and, while sealed, End early.
- Start over and Restore keep your data if anything goes wrong, and the database is backed up before every update.
- Settings that fail to save go back to what they were and say so. Journal pages that fail to load show an error instead of an empty page you could type over.
- The day rolls over at the right hour on daylight-saving days, and the tray follows your daily reset time.
- Blocked attempts, tamper events and unlock attempts older than 90 days are pruned; the three newest backups of each kind are kept.

**Look and accessibility**

- A flat look with no gradients, glows or blur; Schibsted Grotesk headlines bundled for offline use; one focus ring everywhere.
- Text that must be read is never in the faintest grey, selected chips have a clear border, checkboxes are one 16px design with a 24px click area, and nothing is smaller than 11px.
- Dialogs take focus, keep it inside and give it back; Setup's list works with the arrow keys; the sidebar and notes fold buttons show which way they'll go.
- Spelling is US English throughout.

## v0.3.3 (2026-11-13)

**Highlights**

- **Routines fit the day better.** Set when your day resets, see when routines reset as it gets close, and track routines that happen more than once a day.
- **Notes are safer and easier to shape.** Deleting a note now asks first, and tables can be edited, resized, and filled with richer checklist content.
- **Themes go further.** Pick from Sanctum and OpenCode themes with a live hover preview, and see your chosen theme carry through the app, tray, compact timer, held screen, and browser extension icon.
- **Small fixes that remove friction.** `Ctrl+B` now bolds text where you type, the compact timer stays readable, and the sidebar/time controls are cleaner and more aligned.

**Everything else**

- **Daily reset:** Setup › General › Goal and streak now includes **Day resets at** (default 04:00). Planner, routines, streak, and day boundaries follow the configured reset time, and the Home routines header shows a countdown when reset is close.
- **Multi-session routines:** Non-counter checkbox routines can repeat multiple times per day (`sessions per day`), with per-day progress (`1/2`), step/undo behavior, and completion only when the day's target is reached. Migration 0029.
- **Notes and editor:** Note deletion requires confirmation. Table editing adds row/column insert/remove and delete-table actions, improves column resizing, and supports notes/paragraphs and nested bulleted/numbered content under checklist items.
- **Themes:** Added OpenCode theme variants alongside Sanctum themes with a title-list picker and animated cursor-following preview (hover/focus, viewport-clamped, selection only on pick). Theme changes propagate to extension theming, tray icon accent, tray/compact/regular/held surfaces, and the sidebar mark now follows the active theme accent.
- **Routines done more than once a day, finished properly:** Google Calendar shows a routine's ✓ only once the day's full count is done, ticking ✓ in Google completes the day, and partial progress no longer gets wiped when Google echoes the event back. The held page also no longer treats a partly done routine as checked off.
- **Shortcuts and UI polish:** `Ctrl+B` toggles bold in editable contexts without collapsing the sidebar there. Sidebar controls were consolidated with a shortcut hint, cleaner bottom/version reveal, and aligned status pill contents; the Day resets-at control was restyled to match app controls.

## v0.3.2 (2026-11-04)

**Highlights**

- **Today says less.** The if-then plan moved to each profile, and the week's progress and your best length moved to Stats.
- **Routines stay off Google Calendar unless you choose,** and Start over now removes the Sanctum calendar.
- **The Week view folds routines away,** one day at a time.
- **The words fit the moment:** a streak at risk, a goal met, the last stretch, repeat tries.
- **Security:** the extension's blocked page can't be framed or fed made-up sites.

**Everything else**

- **Notes and Journal keep their margins.** Between about 1,040 and 1,120 pixels wide, the editor panel ran past the window's right edge (its toolbar and close button cut off). It now shrinks with the window, keeping the same 28-pixel margin as the left, and the toolbar wraps when it has to.
- **Ctrl Alt P says when it can't work.** The park hotkey is registered as a seal starts; if Windows refuses it (another app holds Ctrl Alt P), the sealed card on Today now says "Ctrl Alt P is taken by another app" in place of the key hint, instead of failing silently.
- **Today says less.** Less to read, more reason to start:
  - The if-then plan moved to each profile in Setup › Profiles: set it once, and blocked screens still say it back. "Will be done" is gone; a linked task still names the seal.
  - The week's progress moved to Stats › Overview ("Focused of 10h"), and your best length stays on Stats' suggestions card.
  - The bottom strip is just today's focus; the next check-in left it, and check-ins still arrive when they're due.
- **Routines stay off your calendar unless you choose.** A routine is routine, so it no longer goes to Google by default. In a routine with a time, **Show on Google Calendar** puts it there as a repeating event, and turning it off takes it down (the switch shows when Google is connected). On updating, every routine starts off and the events already in Google are removed on the next sync; the routines stay in Sanctum, and timed tasks sync as before (migration 0028).
- **Start over cleans up Google.** It now deletes the Sanctum calendar and everything on it, instead of leaving it behind in your account. Events you put on your own calendars stay. If Google can't be reached, nothing is erased: Sanctum offers **Try again** or **Erase anyway**, which leaves the calendar in Google for you to delete.
- **The Week view folds routines away.** Each day's routines sit under one **Routines** row at the top with a count ("2/5"), so the week shows what's different about each day. Each day opens on its own and stays open across tabs; going to a different week starts them all closed.
- **The words fit the moment.** Sanctum says what's true right now before a general line:
  - Today: "You missed yesterday. *Not twice.*" when the streak is at risk, "Goal met. *Go again, or go rest.*" when the day is kept, and "Last stretch. *Finish clean.*" in a seal's last five minutes.
  - The blocked screen: "That's 4 tries. It hasn't gotten more urgent." from the third attempt, and "Under ten minutes. Hold." near the end. The extension's sealed page has the same closing lines.
  - More variety where one line repeated: the pause card, the park card, break suggestions, quiet hours, and the held page's first seal of the day. Confirmations and errors stay plain on purpose.
  - A broken seal's page now says "Seal broken." instead of "Sanctum held."
- **Security and bug pass:**
  - The extension's blocked page does nothing inside a frame, and a made-up site never becomes a link. Any website can open that page, so it could have been used to trick a click or add false attempts.
  - Only sites and keywords that are really sealed count as attempts, and what's logged is capped in length.
  - A failed read in Setup › Profiles can't save a blank over a profile's plan.
- **Manual pass, step 1 (0.3.0 → 0.3.1 on real hardware):** the one-click update, the extension reloading itself to 0.3.1 in every browser, and the installed extension files all check out.

## v0.3.1 (2026-10-30)

**Highlights**

- **The seal's intent.** "Will be done" and "If I'm tempted, I'll ___" under the wheels; the plan comes back on every catch.
- **Park a thought** with Ctrl Alt P while sealed, from any app.
- **How it went**, a 1 to 5, and "where I left off", shown at the next seal. **Never miss twice** for streaks.
- **Pause mode**: "Still want it?" before flagged apps and sites, outside seals. **Breaks** after a seal, then "Next block?".
- **The week, reviewed** on Monday's card, with a weekly target, an opt-in summary for your partner, and suggestions from your own history.

**Everything else**


- **What the seal is for, and a plan for temptation.** Under the focus wheels, two optional lines: **Will be done** (what this seal is for) and **If I'm tempted, I'll ___** ("stand up and stretch"). Each profile remembers its plan. Whenever something is caught, the overlay, the keyword nudge, and the extension's sealed page say it back: "If you're tempted, you said you'd stand up and stretch." If-then plans make the plan run when the cue comes (Gollwitzer & Sheeran 2006, 94 studies). Migration 0026.
- **Park a thought.** While sealed, **Ctrl Alt P** in any app opens a small card: type the thought, press Enter, and it's a task for today, tagged with the seal it came from. The sealed card on Home, the tray panel, and the extension's sealed page park too. Writing a stray thought down as a plan stops it pulling at you (Masicampo & Baumeister 2011). The hotkey exists only while sealed, so it never takes the keys from other apps otherwise (and it isn't Ctrl Shift P, which editors use).
- **How it went.** The held page asks **Did it get done?** (Done, Partly, No, naming the goal or task when there is one), **Focus, 1 to 5**, and **Where I left off**. The next seal on the same task (or the same profile) shows "Last time: …" above Enter focus. What you parked is listed there too: keep it, move it to tomorrow, or delete it. Stats › Sessions adds **Got done** next to Kept, and each session's details and the CSV carry the goal, the answer, the rating, and where you left off.
- **Never miss twice.** One missed day no longer resets the streak; two in a row do. A broken seal still does, and the partner still hears. After one miss, the streak on Home says "keep it today". Missing once doesn't slow a habit (Lally 2010), and a reset tends to end the effort.
- **Pause mode.** Setup › Distractions › Pause mode: off (to start), all day, or set hours. Outside seals, an app from your Distractions list that comes to the front is minimized behind "Still want Discord? *Take a breath.*" for five seconds: **Not now** (Enter) closes it; **Go on** brings it back and leaves it alone for 15 minutes. Sites ask the same on the extension's page before they load. Seals and quiet hours still block outright; without Sanctum running, sites open as usual. Stats › Overview counts how often a pause turned you back. A one-second pause before opening an app cut how often it was opened by about 57% (Grüning et al. 2023).
- **A break after a seal.** The held page offers **5, 10, or 15 min** of break: your Distractions list stays closed (like quiet hours), Home shows a calm countdown ("stand up, look away from the screen"), and when it ends, "Break's over. Next block?" starts the same profile and length in one click. Ending a break early is free, and breaks never touch streaks. Scheduled breaks lift energy and beat breaks taken whenever (Albulescu et al. 2022; Biwer et al. 2023).
- **The week, reviewed.** The Monday card asks two optional questions, **What worked?** and **What will you change?**, and sets **this week's target** in hours. The answers are kept with the week and added to today's journal page when the journal is open (migration 0027). The target starts at your average over the last four weeks, rounded to the half hour (the daily goal × 5 on a new install); Setup › General › Goal and streak changes it or goes back to the average, and Home's focus strip shows "Week 6h 20m of 10h". Reflection improves what comes next (Di Stefano et al. 2014), and a Monday is a fresh start (Dai, Milkman & Riis 2014).
- **Your partner can hear about the good weeks too.** Setup › Account › "Send Alex my week each Monday" (off to start) emails last week's totals: hours in focus, days kept, broken seals, the streak. Never sites, apps, or titles. Sanctum sends it when the Monday card first shows, once a week (the `notify` function's new `weekly_summary` email). Progress shared with someone works better (Harkin et al. 2016).
- **From your own history.** Stats › Overview suggests, only when your sessions clearly say so: the length you finish ("Your 45-minute seals finish 85% of the time; 90-minute ones 60%." · Use 45 min), the hours you keep ("Your kept seals cluster 9 AM to 11 AM." · Add a focus block, a weekday routine), and when temptation comes ("Discord gets in most after 40 minutes." · Write an if-then). The length also shows by the focus wheels when you've picked another. Fixed rhythms like Pomodoro have little support; your own data does better.
- **Do not disturb in quiet hours.** Setup › General › App: Windows' Do not disturb can follow quiet hours as well as seals (off to start); your setting comes back when they end. Batching notifications helped well-being (Fitz et al. 2019).
- **After a break, plainly.** A broken seal's held page says what happened and when ("Sanctum was closed 12 minutes in. Protection reopens it within seconds.") with the fix one click away (Turn on Protection, Check the extension). The "seal is broken" notice says the fix is on the page after, since Setup is locked until the seal ends. The scolding line is gone. Self-compassion after a lapse raises the will to do better (Breines & Chen 2012).
- **Fixes from the manual and security pass:**
  - A thought parked just as the seal ends (the Ctrl Alt P card still open, or from the extension) is kept as a plain task for today instead of failing.
  - Home's "Week … of …" updates as soon as the target changes on Monday's card or in Setup.
  - Length suggestions only come from lengths a profile can take (15-minute steps), so "Use it" always works.
  - The weekly review is never written over a journal page that doesn't read as a document; it stays with the week.
  - The pause card and page say "Go on unlocks in 5s" (it never opens by itself), and the extension's page footer says it's Pause mode asking, not a blocked attempt.
  - The extension's Go on only lets through a site on your list, and Not now is logged only while Pause mode is on: its page can be opened by any site.

- **Try the themes on the site.** The home page and the docs' Themes page have a small Sanctum window: pick any of the thirteen themes and see it open or sealed. It draws with the app's own theme colours (src/theme/themes.ts), so it can't drift from the app; only the window repaints, and the site keeps its light or dark.
- **The README and docs, brought up to date** for v0.3: Stats' tabs and the Monday recap, themes (with a "Make it yours" section), one-click updates, the extension updating itself, counters and Start with Windows, the theme step in first-run setup, where macOS stands, and the site's place in the repo. "A light theme" is off the roadmap: it shipped.

## v0.3.0 (2026-10-29)

**Highlights**

- **Themes.** Thirteen of them, from Sanctum Dark and Light to Dracula, Nord, and Catppuccin, across every window, the title bar, the tray icon, and the browser extension. Follow Windows switches light and dark with it.
- **Stats, in depth.** Sessions (every one, with details and CSV export), Activity (time by app and site, reclassified in one click), Day (a timeline of the day), and a short recap of last week each Monday.
- **One-click updates.** Sanctum downloads new versions in the background; **Restart to update** installs them. Never during a seal.
- **The extension updates itself** from 0.3.0 on. Reload it once by hand after this update.
- **Legal.** Privacy and Terms refreshed, and a Legal page with the license and every open-source notice.

**Everything in detail**

- **One-click updates.** Sanctum checks GitHub Releases a little after it starts and every 6 hours, downloads a new version in the background, and says "Sanctum 0.3.0 is ready." with **Restart to update**: one click installs it and restarts. While sealed it waits for the seal to end; "Later" hides it until the next start. Setup › About's Check for updates downloads too, so its button is the same one click. Why 0.1.2 saw no update: the v0.2.0 release was still a draft, which the updater can't see. Releases now publish as soon as they build.
- **Stats, in depth.** Stats has tabs. **Overview** is the page as it was (plus a link to today's timeline). **Sessions**: every finished session, kept for good, grouped by day, with totals (sessions, focus, kept, broken); filter by 7 days, 30 days, or all time, by outcome, and by profile; open one for when it ran, focus against the plan, idle time, what was blocked, the linked task, and anything that happened (asking to leave, tamper); export the list as CSV (Documents\Sanctum\Exports). **Activity**: time by app and by site for today, 7 days, or 30 days; pick a category for any of them, everywhere or only in one profile ("YouTube is productive in Study"), and the days already kept are recounted. Migration 0025 adds per-profile exceptions, checked first while that profile is sealed. **Day**: one strip from the day's first activity to its last, productive / neutral / distracting, with each focus session as a band above it (broken ones outlined); hover a stretch to see what it was, and the day's biggest apps and sites are listed below. **The Monday recap**: the first time you open Sanctum each week, a card says last week in a few lines (focus and the change from the week before, days kept, the best day, what tempted you most), once, never as a system notification.
- **Themes, the rest.** On a light Windows taskbar the tray icon is the dark-ink mark (it follows Windows as it changes, keyhole pulse and all). Light themes get a little more veil over the sealed and event mesh, so pale pages stay calm.
- **Legal.** A new /legal page on the site: Sanctum's MIT license, every open-source package the app and site ship with its version and license (715, from the build's own dependencies: `npm run notices`), and a note that theme names (GitHub, Dracula, Catppuccin…) belong to their owners. Privacy and Terms are refreshed (dated October 29, 2026) for encrypted note sharing, the journal, themes, the extension, and automatic updates. The home page links all three. Setup › About links Privacy, Terms, and Legal, which open on the site in your theme's light or dark (`?theme=`; the app opens only the site's own pages).
- **Fixes from the pre-release pass.** **Restart to update** saves first, as quitting does: typing still waiting in a note or the journal, and deletes in their undo window, were lost to the restart. An extension loaded from some folder other than Sanctum's is asked to reload once per version, not forever (the update never reaches that folder, so it came back the same version and was asked again). Stats no longer reads a page title ending in "— v1.2" or "— notes.pdf" as a site: only a real domain or IP address counts. The weekly recap's "X of Y days" counts only days that counted, not the ones before your first session.
- **macOS, groundwork.** The Windows-only parts (protection service, hosts file, app blocking, Do Not Disturb, Windows Hello, the taskbar check) are fenced off with stubs that say they aren't on macOS yet, and a macOS CI job compiles Sanctum, runs the Rust and frontend tests, and builds an unsigned Sanctum.app. Its first run caught the Stats tests assuming they ran in the afternoon; they now pin their own clock, since before the 04:00 day start "today" is still yesterday.

- **Themes, groundwork.** Every colour is now a theme variable (`--s-<name>` on `<html>`, src/theme/palette.ts) and Tailwind's colours and shadows point at them, so a theme swaps the whole app with no component changes. Sanctum Dark is design/tokens.json value for value, set before the first paint in every window; nothing looks different yet.
- **Themes.** Thirteen: Sanctum Dark and Sanctum Light, GitHub Dark and Light, Dracula, One Dark, Monokai, Tokyo Night, Catppuccin Mocha and Latte, Nord, Gruvbox Dark, and Solarized Light. Each brings its own accent as the sealed colour and its own lights for the sealed and event meshes; tints, lines, and text on the accent are worked out so every theme passes the same contrast checks (a test holds them to WCAG ratios). Colours only: type, spacing, and the mark stay Sanctum's, with the mark's dark-ink version on light themes. **Setup › Appearance** shows each theme as a small window in its own colours; hover one to see it across the app, click to keep it. **Follow Windows** (on for new installs) picks a theme for Windows' dark mode and one for its light mode; off, one theme shows. An install from before themes stays on Sanctum Dark. The title bar follows the theme's light or dark, every window (tray panel, compact timer, overlay) changes together, and switching swaps every colour in one frame.
- **The extension updates itself.** It's loaded unpacked from Sanctum's folder, so an update puts the new copy on disk; when an older one connects, Sanctum asks it to reload from there (after the seal, never during one). Extension 0.2.2 doesn't know how, so reload it once by hand in your browser's extensions page; from 0.3.0 on it's automatic. Its theme is kept in the extension's storage, so its pages open in your last theme even before Sanctum answers, and Sanctum sends the current one whenever a browser connects.
- **The extension follows the theme** (extension 0.3.0; reload it once). Sanctum sends the kept theme over native messaging (only plain `#RRGGBB` colours pass, checked in Rust and again on the page); the sealed page and popup repaint live, with the dark-ink mark on light themes. Without Sanctum, they stay Sanctum Dark.
- **Pick a look** in first-run setup (step 5 of 8): Follow Windows, and the theme for the mode Windows is in. **Ctrl K:** "Switch to light" / "Switch to dark", "Follow Windows' light and dark", and every theme by name ("Theme: Nord") once you type.

## v0.2.0 (2026-10-29)

**Highlights**

- **Notes, rebuilt.** Type `/` for headings, checklists, tables, callouts, toggles, and images; `@` links a task, routine, or day.
- **Share a note** as a live, read-only link, end-to-end encrypted, for an hour, a day, or a week.
- **A journal**: a page a day with the day's focus at the top, optional prompts, a one-tap mood, and a lock (Windows Hello or a PIN).
- **Counters**: routines with a daily goal ("Protein, 150 g"), logged from Home.
- **Start with Windows**, the same switch as Windows' own.
- **Leaving early, simpler:** solo, the seal ends after the paragraph; the emergency unlock is daily.
- **Motion and room:** rows glide, numbers roll, and lists breathe.
- **Sanctum's site:** a home page, docs, and this changelog.

**Everything in detail**


- **Notes are block documents** (TipTap/ProseMirror, fully offline). Type "/" for a menu of blocks (text, headings, bulleted and numbered lists, checklist, table, quote, callout, toggle, divider, code, and "Make it a task for today", which puts the line on Today and links it), "@" to link a task, routine, tracker, or day in Sanctum, and markdown shortcuts as you type ("- ", "1. ", "[] ", "## ", "> ", "---"). Checklists nest with Tab; tables resize and Tab between cells. Drag a block by the handle at its left, or move it with Alt+↑/↓. Older plain notes convert the first time they open (lists, checkboxes, headings kept). Notes keep a plain-text copy for search, previews, and exports. Migration 0021. A small toolbar sits above each note: text size for every note (A− / A+, 12 to 22 px, remembered), bold, italic, strikethrough, two heading sizes, lists, checklist, table, and callout. The note panel has wider margins so the drag handle (now bigger) never spills past its edge. **Images:** paste or drop an image file into a note, or use "/image" or the toolbar. PNG, JPEG, GIF, or WebP up to 10 MB, stored in Sanctum's database (so backups carry them; the same image is kept once), shown on a private scheme, and resizable by their corners. Images no note uses any more are cleared after a day. Migration 0022.

- **Share a note as a live, read-only link** (needs the Sanctum account). Share → 1 hour, 1 day, or 7 days → copy the link; edits show up on the open page as you type; Stop sharing takes it down at once, and it dies on its own at expiry. **End-to-end encrypted:** the app encrypts the note and its images with a key that lives only in the link's #fragment, which browsers never send to a server, so Sanctum's server stores ciphertext only. The page (partner site, /n/<token>) draws the note from its blocks with no HTML from the note, so nothing in a note can run there; it's kept out of search engines and referrers. Images leave without their hidden data (location, camera, times). Supabase: note_shares table + get_note_share + a private note-shares bucket (supabase/migrations/20261029120000_note_shares.sql). App migration 0023.

- **Journal** (sidebar, Ctrl 6): one page per day, with a two-week strip to move between days (a dot where you wrote) and the notes editor. Each page opens with the day's card: focus time, sessions (and whether a seal broke), tasks done, counters against their goals, and a one-tap mood that's saved to the Mood tracker. **Its own setup** the first time it opens (closing part way starts it over): pick prompts from theme tabs (Productivity, Reflection, Emotional understanding, Gratitude, Focus review) or quick picks (Morning intentions, Evening reflection, Gratitude, Focus review), how many a day (drawn fresh each day so pages don't repeat, or all of them), and a lock: none, Windows Hello, or a journal PIN (argon2id, a pause after 5 wrong tries). Locked, the backend refuses pages; it relocks when you leave the Journal, hide Sanctum, or idle 5 minutes. A page of untouched prompts isn't saved. Kept on this PC only, never shared or synced, and open while sealed. Migration 0024.

- **Motion and room** (Motion library, 150 to 450 ms, crisp ease). Rows on Home and in the notes list glide to their new place when they reorder or a checked item drops to the bottom. Focus time and counter totals roll to their new value; a counter's bar shimmers once when it meets its goal; a checked box glows. Panels lift on hover, and dialogs blur what's behind them. The Open screen gets the same mesh as Sealed, barely there. List rows are 38px (were 34) and Home has wider margins. All of it follows Windows' reduce-motion setting.

- **Sanctum's site** (partner/, deployed from main). `/` is now a home page (the app's screenshots, the seal, leaving early, notes and journal, stats, local first, download), with **Docs** (`/docs`, Markdown in `docs/guide/`, sidebar, search with `/`, "On this page"), a **Changelog** (`/changelog`, read live from GitHub Releases), and the partner pages at **`/partner`** (email links to `/approve` and `/invite` are unchanged; `/about` lands on the home page). Light and dark, following the system with a toggle. Partners see their past requests (approved, denied, expired). The release workflow now writes each version's CHANGELOG section into its GitHub release (`scripts/release-notes.mjs`) and stops if the section is missing. The home page and docs can be indexed by search engines; partner and shared-note pages stay out.
- **The home page moves.** The headline arrives word by word, then its line, buttons, and the app shot, which stands on a slight tilt and lies flat as you scroll to it. Four lights drift slowly behind the hero. Sections rise in as they come into view (text from its side, screenshots out of a soft blur), the second screenshot of a pair drifts against the first, the leaving-early steps fill cobalt in turn, cards catch a light under the pointer, primary buttons get a sheen on hover, and a light travels the closing panel's edge. All of it is off with Windows' (or the system's) reduce-motion setting, and content never waits on it: without script or scroll-driven animations it's simply still.
- **Partner emails** for broken seals and emergency unlocks now link to `/partner` (`notify` deployed), and the emergency unlock email says it comes back at midnight (it's daily since 2026-10-06; the email still said weekly).
- **Journal setup lives on the page.** The first visit shows the setup steps in the Journal itself, not in a dialog over a placeholder that said the same thing; finishing opens today's page directly (the extra "Ready" step is gone). Journal settings still opens the steps in a dialog later.
- **Pre-release pass (security, bugs).** Deleting a shared note takes its link down first; before, the encrypted copy stayed online until it expired. Quitting from the tray, the close button, or the tray panel saves what's still waiting (typing in a note or the journal, deletes in their 5 s undo window) before Sanctum exits; before, those were lost. The journal saves the last words typed before it relocks, or when you move to another day. A Windows Hello prompt no longer opens a PIN-locked journal, and wrong PINs pause longer each round (30 s, doubling, up to an hour). Note images are served with `nosniff`, and the shared-note page fetches images only from Sanctum's own bucket.

### Also in v0.2.0 (planned as v0.1.4)

- **Start with Windows:** a switch in Setup › General that is the same switch as Windows' Settings › Apps › Startup (either one shows the other). Fix: the startup entry was written only on the very first run, so an update or reinstall could drop it for good and Sanctum quietly stopped starting with Windows; it's now rewritten on every launch with the current install's path, never touching your on/off choice.
- **A seal broken by downtime is logged as tamper:** more than a minute gone mid-seal breaks it, as before, but now it's recorded as tamper, `shutdown` when the PC rebooted (Windows' uptime tells) or `killed` when Sanctum was closed or crashed, and the partner is told and the window says why on the next start. Migration 0020.
- Deleting a counter's tracker turns the routine back into a plain checkbox at once.
- **Counter routines:** a routine can be a counter ("Protein, 150 g a day"). Turn on Counter in the routine editor, set a daily goal, a unit, and whether each entry needs a note (required, optional, or off). On Home, counters sit at the top of Routines with a progress bar and a small box to add an amount and a note; it checks itself off when the day's total reaches the goal (and unchecks if you remove an entry). Every entry lands in a number tracker of the same name, so Trackers keeps the chart and table. Number tracker entries can now carry a note. Migration 0019.
- **Break the seal:** solo, the session ends after the paragraph (no 30-minute cooldown); a linked partner who can't be reached means one more 5-minute wait. Waits pause while you're away from the window instead of restarting. The emergency unlock is once a day, back at midnight.
- **Extension:** a seal can't get stuck after a restart (the blocking rules and the extension's copy of the seal now survive a browser restart together, and stale rules clear themselves). Extension 0.2.1.
- **Extension, Sanctum closed with the browser open:** the bridge's "offline" message counted as hearing from Sanctum, so a seal outlived a closed (or crashed) Sanctum forever. It now lifts at its planned end, like any seal Sanctum can't vouch for. Idle time that extends a seal now reaches the extension too, so that end is the real one. Extension 0.2.2.

## v0.1.3 (2026-10-01)

Released with the v0.1.2 fix below in one installer (its About says 0.1.2).

- **Undo deletes:** deleting an item or routine hides it at once and shows "Deleted “Pay rent”." with **Undo** for 5 seconds; the real delete (and its Google Calendar event) waits until then. A reload in the meantime doesn't bring it back.
- **No day yet in the item editor:** a checkbox beside Date parks the item on this week or next (Pending); unchecking gives a pending item its day.
- **Add to pending understands quick add:** "@deep 90m" sets the profile and length, "next week" parks it a week later, and a day ("thu", "tomorrow") schedules it instead.
- The Stats legend wraps on a narrow window instead of cutting the day's details short.
- **Reorder from the keyboard:** Alt+↑ / Alt+↓ on a row moves it, on Home (untimed, open items) and on Week › Routines. Focus stays on the row.

## v0.1.2 (2026-10-01)

A fix for v0.1.1.

- Fix: 15-minute sessions and profile defaults now save. The database still required 30 minutes (a CHECK from 0001); migration 0018 rebuilds `sessions` and `profiles` with foreign keys off for that one step, then checks them, so no history is lost.

## v0.1.1 (2026-10-01)

The first update after v0.1.0. Details are under v0.1 features below.

- Today on Home: Routines and Today side by side, drag to reorder, checked items sink.
- Pending: items for this week or next with no day yet, on Home, Week, and List.
- A resizable window down to 900×640 (vertical monitors): the sidebar folds and Week goes to two rows.
- Focus lengths in 15-minute steps, 15 min to 2 h.
- The moments rotate their words: Home headlines, the held line, the overlay, Welcome back.
- Dropdown menus open dark. README: an animated WebP hero and fresh screenshots.

## v0.1 features (2026-09-30)

### Added
- **Link a task to a session** (migration `0013_session_task`).
  - Hover a Today task and click Focus: the next session is for it, with its profile picked. A strip above the wheels shows it, with × to unlink.
  - Sealed, the task's name is in the top strip. The held page offers "Mark … done", and Enter again keeps the task.
  - A suggested block links its own routine or item.
- **Quiet hours** (Setup › Distractions, `quiet.rs`, migration `0014_quiet`).
  - The Distractions list is blocked on a schedule outside sessions (days plus From and Until, overnight windows allowed). The extension blocks sites too.
  - Soft: pause 15 minutes from the tray or the quiet overlay, with a one-sentence reason kept on this PC. No ladder, no partner, and streaks don't change.
  - The schedule can't change mid-window. The sidebar shows "Quiet to 7:00 AM".
- **Do Not Disturb while sealed** (Setup › General, `dnd.rs`). Sets Windows to alarms only through the internal Focus Assist switch and restores your setting afterward, even after a crash. On by default; the hint says when this Windows won't allow it.
- **Your data** (Setup › General, `backup.rs`). Export to JSON or a folder of CSVs, back up the whole database, and restore a backup (the current data is backed up first). Files go to Documents\Sanctum. Sign-ins aren't included.
- **Blocking gaps.**
  - Microsoft Store apps in the app picker, with their names and logos, launched through shell:AppsFolder.
  - Faster blocking: a process snapshot every 150 ms closes a sealed app as it starts, before the 1-second tick.
  - The guard can close sealed apps run as administrator (Setup › Protection). Off by default, with a warning that unsaved work is lost; it stays on until the seal ends. Reinstall the guard (Repair) to pick it up.
- **Planner depth.**
  - Drag one-time items and single-day events between days in Week.
  - Recurring Google events: This event or All events. All events changes the name, time, and length of every occurrence, or deletes the series (migration `0015_gcal_series`).
- **Start over** (Setup › General): erases this PC's data after typing "start over", then runs setup again. Waits while sealed.
- **Sounds** (Setup › General): six cues with a Chime, Latch, or Deep style each, auditioned on click, plus a volume. Defaults are Deep for enter, held, and check-in; Chime for blocked, broken, and exit. Seal broken, let out early, and check-in now play.

### Changed
- **The focus row is the scroll wheels again**, for Open, Sealed, and In event alike: labeled boxes the wheels' height, with Compact and End early filling the row.
- **The state is the page.** Sealed has the held mesh gradient, dimmed and slowed, behind every page; In event has a coral (ember) version. They cross-fade between states, the page eases in, and the top color rule is gone. The mesh stops moving when the window is minimized or in the tray.
- On Home, the date turns white while sealed or in an event, and the streak, search, and Customize step aside until Open.
- The boot splash logo no longer shakes while the wordmark tightens.
- Tests: 215 frontend and 101 Rust.

### Fixed (release pass)
- A restored backup taken mid-seal no longer comes back sealed: its unfinished session closes as broken, so the guard and the next start don't treat the PC as sealed.
- Backups are one self-contained file (journal mode DELETE), so they open without the live database's WAL files.
- "All events" on a timed series refuses All day with a clear message instead of ignoring it.
- Quiet hours controls dim while the switch is off. Start over says this PC signs out of Google and the account.
- Ctrl K: Pause or resume quiet hours, Back up now, Export data as JSON or CSV.
- CI: the cloud URL test no longer needs a Supabase URL at build time (CI builds without one).
- **Home page, privacy policy, and terms** for Google's consent screen: `/about`, `/privacy`, and `/terms` on the partner site, linked from every page's footer. Contact: the maintainer's email.
- **Delete account** in Setup › Partner and on the partners page: typed confirmation, never while sealed. A new Edge Function (`account-delete`) removes the account; everything that belongs to it cascades.
- **The moments rotate their words** (`src/pages/headlines.ts`). Home's headline picks one line a day per state: eight for Open (plus one for the part of the day: morning, afternoon, evening, late), five for Sealed, nine payoffs for In event. Under "Sanctum held." the line says what the session did when it's worth saying ("First one down.", "3 days running.", "Goal met for today, but the best never stopped here.", "Tempted 4 times. Held anyway."), else one of seven general lines. The blocked overlay's closing line and Welcome back rotate too. Picks are seeded by the day or the session, so a line holds still while you read it. "Sanctum held." and "<App> stays sealed." stay fixed (SPEC 8 core strings).
- **Focus lengths in 15-minute steps:** 15 min to 2 h (15, 30, 45 … 120) on Home's Length wheel, the tray, and a profile's default. 15 is the new minimum (SPEC 4.0 updated; was 30/60/90/120). Schedule suggestions snap to the nearest 15.
- **Dropdowns open dark:** native select menus (Activity rules, Setup, the Week editors, the tray) used Windows' white menu with washed-out text when hovered. The app now declares a dark color scheme, and options use the raised panel color.
- **Resizable window:** the default stays 1120×720, and it now drags down to 900×640, which fits a vertical 1080p monitor. Under about 1040 wide, the sidebar folds to its icon rail and Week goes to two rows (Monday to Thursday, then Friday to Sunday and Pending).
- **Pending:** things for this week or next with no day yet (one-time items gain `undated`, migration 0017; they never sync to Google), plus anything still open from before. Pending shows as a light, folded tab at the foot of Home's Today column, a strip under Week (the eighth box in two rows), and a section in List. Month and Routines leave it out. Add straight to it, drag an item onto a day to give it one, or drop a day's item on Pending to park it. Next week's items appear when that week starts.
- An item with no time drops its empty time slot, so its profile tag sits at the far right.
- **Today on Home splits in two:** routines on the left, what belongs to the day (one-time items and calendar events) on the right, each with its own count. Timed items run in time order, untimed ones follow in the order you drag them into, and checked-off items sink to the bottom of their column, still in order.
- **Drag to reorder:** untimed, open items on Home drag within their column, and every routine drags on Week › Routines. The order is saved (one-time items gain a `sort`, migration 0016; `reorder_routines` and `reorder_todos`).
- **Focus prefers the day's own items:** when a one-time item or event and a routine overlap or start together, the focus suggestion and the "starts now" prompt pick the one that belongs to the day.
- **README:** a product page with a hero animation and screenshots of every screen, generated by `npm run screenshots` (Edge via puppeteer-core, then `scripts/make-hero.py`). The hero is an animated WebP, not a GIF: full color with no banding, the transitions recorded in slow motion and re-timed to a steady 30 fps, and every cut a cross-fade.
- The sample data reads like a real week: everyday routines (Morning run, Plan the day, Deep work, Inbox and Slack), one Deep Work session across every window, a Weekly review note, Weight, Sleep, and Mood trackers, and stats whose attempts add up.
- The blocked overlay's Break the seal and Pause 15 min line up with the card's text instead of sitting indented.
- The compact timer keeps ticking in the browser preview (a StrictMode double mount dropped its tick listener).
- The tray panel opens beside the taskbar on whichever edge it sits (left, right, top, or bottom) and never covers it.
- **Emails carry the real app icon** (a PNG served by the partner site, since mail clients drop SVG) instead of a cobalt square, in the sign-in templates and every partner email.
- **Partner page icons and tab titles.** The app icon is the favicon and the phone home-screen icon. Titles lead with the state ("Sign in", "You're invited", "Request from Ryan", "Approved", "Denied, seal holds", "Holding the key", "Reset your PIN"), then "· Sanctum". While requests wait, the title leads with the count and the icon gets a coral dot.

## State colors and the focus row (2026-09-30)

### Changed
- **State colors, palette D.**
  - Open is now bright (`#E6E9EF`) instead of gray, and its pill is brighter too. Sealed stays cobalt.
  - In event is now coral (`#FF8A6B`) instead of teal. That covers the pill, the top rule, the event bar, calendar events, and the extension tokens.
  - Dots for "off" or "not connected" are now neutral (`faint`), not the Open color.
- **One card for all three states**, replacing the wheels. (Superseded the same day: the wheels are back; see v0.1 features.)
  - Open: "Seal [Interview Prep ▾] for [− 60 min +]" and a large Enter focus. The profile list shows what each one opens.
  - Sealed: "Sealed in [Interview Prep] for [32:14]" with Compact and End early.
  - In event: "In [Mock interview] for [18:00]" with Queue focus.
  - Each has the same size, a progress line when time is running, and one line of detail below.
- Tests: 190 frontend and 90 Rust.

## Partner page, emails, extension (2026-09-30)

### Added
- **One email template** (`supabase/functions/_shared/email.ts`).
  - A light, branded card per the design, with a preview line, an HTML part, and a plain-text part.
  - It covers the unlock request (reason, session, and a Review request button), seal broken, emergency unlock, and streak lost.
  - Two are new: **email the invite** (Setup › Partner › Email it, 5 a day) and **unlock decided**, which reaches you even when Sanctum is closed.
  - Supabase sign-in and confirm templates are generated from the same file (`npm run email:templates`).
  - `/emails` on the partner dev server previews every email.
- **Partner page** (PartnerApprove.dc.html), phone-first.
  - `/approve/<id>` is a full-screen request: headline, reason, Session / Time left / Asks this week, 6-box PIN, a note, "Deny, keep the seal" / "Approve, end it", and a clear result.
  - The dashboard links pending requests there. Invite and PIN reset use the PIN boxes too.
  - `/demo/approve` shows the screen with sample data in dev.
- **Unlock requests carry their session** (cloud migration `20260930140000_request_details`: `profile_name`, `ends_at`).
- **Extension 0.2.0.**
  - The blocked page says "Back to <the page you were on>", and keyword blocks get their own headline.
  - It shows a note when Sanctum isn't answering, and uses the source mark.
  - A **toolbar popup** shows sealed or open, a live countdown, the profile, what's sealed, and whether Sanctum is connected.
  - If Sanctum stays unreachable past a session's planned end, the extension lifts the seal itself.
  - `npm run ext:preview` shows the pages outside Chrome.

### Changed
- Tests: 190 frontend and 90 Rust.

## Polish: notes, calmer screens, motion (2026-09-30)

### Added
- **Notes** (Ctrl 5, migration `0012_notes`, `notes.rs`).
  - Titled plain-text notes for anything that isn't a task. They save as you type.
  - Pin a note to the top, delete it, or search from the list.
  - In a note, lines starting "- " read as a list, and "[ ] " as a checkbox you can tick without editing.
  - Notes stays open while sealed.
  - Ctrl K offers New note, Save "…" as a note, and Open note for notes that match.
- **Motion:** pages and Setup sections rise in (180 ms), checkboxes pop when ticked, and list rows ease in. Reduced motion shortens all of it to nothing.

### Changed
- **Home is one job:** start focus, then the day's list.
  - Calendar events now appear inside the Today list, and the separate Schedule panel is gone.
  - Focus today and the next check-in are a slim strip under the list.
- **Setup is a list of sections**, grouped as Focus, Tracking, Connections, and App. It shows one section at a time with a line saying what it's for.
  - Protection, Calendar, Browser, and Partner are now their own sections.
  - Distractions drops its repeated intro and the Protection panel.
- **Week is quieter:** each day's Add appears on hover or focus, and the key sits behind a Key button.
- Tests: 182 frontend and 90 Rust.

## M13: open-source release (2026-09-30)

### Added
- **Public repo:** MIT `LICENSE`, a `README` (install, extension, Protection, build from source, layout), and `docs/self-hosting.md`.
- **Bring-your-own services.**
  - The Supabase URL and key now come from `src-tauri/.env` at build time, like the Google OAuth client, and `.env.example` lists every key.
  - Without keys, Setup says Calendar or accounts aren't set up in this build, and everything else works.
  - The partner page reads its own env and says when it isn't set up.
- **Releases:** `.github/workflows/release.yml` builds an unsigned per-user NSIS installer for each `v*` tag. It publishes a draft GitHub Release with `latest.json` for the updater. `ci.yml` runs the type check and both test suites on push.
- **Updates:** tauri-plugin-updater checks GitHub Releases. Setup › General › About shows the version, Check for updates, and Install and restart, which is refused while sealed.
- **Diagnostics:**
  - Panics write `logs\crash-*.log` under app data, and the last 5 are kept.
  - **Copy diagnostics** puts the version, Windows version, schema, protection, configured services, and the latest crash on the clipboard for a GitHub issue. It includes no titles, sites, or emails.
- **The installer ships the extension** (bundle resources, without `.key.pem`). Release builds point Setup at the installed copy.

### Changed
- The code signing, store listings, and remote crash reporting planned in SPEC are replaced (SPEC 4.0.4 and 7, decided 2026-09-30).
- The `.gitignore` now covers `.env` files everywhere except `.env.example`.
- Tests: 176 frontend and 89 Rust.

## M12: tray, motion, tamper, command bar, polish (2026-09-30)

### Added
- **Tamper breaks the seal** (`tamper.rs`, migration `0011_tamper`).
  - The seal breaks if the clock jumps by more than 2 minutes, or if the guard stays stopped for 20 seconds. Clock jumps are measured against uptime, so sleep doesn't count.
  - It also breaks if a browser whose extension was connected at seal start keeps running without it for 90 seconds.
  - Each break is logged, and the partner is emailed once.
  - The window explains why. The seal stays on until its planned end.
- **Tray panel** (Tray.dc.html).
  - It shows a state pill and the pulsing mark.
  - Sealed: timer, progress, and until-time, with Compact timer and Open Sanctum.
  - Open: profile and length pickers with Enter focus, which is sent to the main window.
  - It lists today's next three items (checkable) with a done count, an add-a-task field, and the next check-in.
  - Break the seal or Quit.
- **Logo motion** (LogoMotion.dc.html).
  - A 2.2 s boot splash plays once per launch.
  - While sealed, the keyhole breathes on the sidebar mark and on the tray icon, whose frames are faded from the icon's own cobalt pixels.
  - Everything stops under reduced motion.
- **Ctrl K command bar.**
  - Go to any tab or Setup section.
  - Enter focus with any profile, or break the seal and open the compact timer while sealed.
  - Log a tracker entry, and toggle the sidebar.
  - Act on what you typed: add it as a task for today, or flag it as a distraction.
  - The Home "Search or command" button opens it too.

### Changed
- **Home:** the In event bar now matches the Sealed bar, so the layout no longer shifts between states. It shows a countdown, "In event · title · Ends", a teal progress bar, and the same height.
- **Home:** the Enter focus label and its shortcut sit centered together, a little higher. "Next check-in" no longer wraps.
- **Week:** card titles hyphenate instead of breaking mid-word, and day columns hide their scrollbars.
- Tests: 175 frontend and 88 Rust.

## M8: protection (2026-09-30)

### Added
- **Sanctum Guard**, a Windows service (`guard.rs`, run as `sanctum.exe --guard run`).
  - It installs from **Setup > Distractions > Protection**, or from onboarding's browser step, with one admin prompt.
  - It runs from a copy under `%ProgramData%\Sanctum\guard`, so rebuilds and updates never fight a locked exe.
  - Windows restarts it if it's killed.
- **Hosts file blocking while sealed.**
  - Every whole-domain flagged site (plus www. and m.) goes into a marked section of the hosts file, so it's blocked in every browser, even without the extension.
  - The section comes out when the seal ends, when the service stops, and on uninstall. DNS is flushed on each change.
  - Links, keywords, and sites with Allow pages stay with the extension.
- **Watchdog.**
  - If Sanctum's process is gone mid-seal, the guard relaunches it into your desktop session within seconds, and the seal resumes.
  - Each restart is logged in `tamper_events` (migration `0010_guard`) and shown in the Protection panel.
  - It relaunches at most 5 times in 10 minutes.
- The Protection panel shows whether the guard is on and how many sites are blocked right now. It offers Repair, and Turn off, which is refused while sealed.

### Fixed
- A test for the page shown when a session finishes failed when run just after midnight. Its clock is now fixed at midday.

### Changed
- Tests: 168 frontend and 86 Rust.

## M11: trackers and check-ins (2026-09-29)

### Added
- **Custom trackers** (migration `0009_trackers`, `trackers.rs`).
  - A number with a unit, yes or no, a 1 to 10 scale, or a text note.
  - Each has an optional goal and shows as a chart, a table, or both.
  - Nothing is seeded. New tracker offers templates to start from: Weight, Body fat, Sleep, Mood, Workout, and Journal.
- **Setup > Trackers:**
  - Trackers and check-ins can each be edited in place.
  - A check-in has a time, days, the trackers it asks for, and an optional goal review.
  - A switch sets "Check in on startup".
  - Setup's old Tracking tab is now called Activity.
- **Scheduled check-ins:**
  - A 15-second loop in Rust finds today's due check-ins.
  - When one is due, it brings the window forward, always on top.
  - Actions: Log (↵), Skip today, or Snooze 15m. Closing snoozes.
  - Check-ins wait while sealed and appear when the seal ends.
  - A check-in missed before startup only appears with "Check in on startup" on.
- **The check-in dialog** (Checkin.dc.html):
  - Numbers start at their last value and step with ± buttons. Each shows the change since the last entry and a sparkline.
  - Scales have 1 to 10 buttons, yes/no is a toggle, and text trackers get a note field.
  - The goal review lists today's open items: check one off, or move a one-time item to tomorrow. It also has three fields for tomorrow's top 3.
- **Trackers tab** (Tracking.dc.html):
  - One chart per tracker, spaced by date, with a dashed goal line and a hover tooltip.
  - Range toggle: 7D, 30D, 90D, 1Y, or All. Each chart shows its change over the range.
  - A Chart/Table switch. The entry table shows notes and deletes an entry on hover.
  - **Log entry** logs any trackers you fill in.
- **Home:** "Next check-in" shows the next one due today.

### Changed
- Tests: 165 frontend and 81 Rust.

## Distractions replace per-profile seals and allowlist mode (2026-09-29)

### Changed
- **One Distractions list for every focus session** (migration `0008_distractions`, `distractions.rs`).
  - Apps close, sites and links are blocked in the browser, and keywords block any window or tab with them in the title.
  - Flagged also means distracting in Activity and Stats; flags are checked before any other rule.
  - Existing profile seals and their Allow pages moved into the list automatically.
- **Profiles only open things now:** the launch set, length, and work types. The profile page shows a Seals card that points to Distractions.
- **Setup is split into tabs:** Profiles, Distractions, Tracking, Connections, and General. Each has a one-line explanation, and General holds a "Goal and streak" section.

### Added
- **Setup > Distractions:**
  - One field that takes a site, a link (`reddit.com/r/all`), or a keyword, and says which it read.
  - **Add an app** from the installed-app picker.
  - Allow a page on any flagged site.
  - **From your week:** your most-used apps and sites over the last 7 days, not already flagged or known productive, each with a Flag button.
  - **Common distractions**, one click each.
  - Adding works mid-seal and takes effect at once. Unflagging and allowing pages wait until the seal ends.
- **Onboarding** gains a Distractions step, so it now has 7 steps. The common four start picked, and it has a field and an app picker.

### Removed
- Allowlist mode, new-launch blocking, and the Always open list (in Setup and onboarding).

### Changed
- Tests: 149 frontend and 76 Rust (including one that runs the migration on a profile with seals).

## M7: break the seal (2026-09-29)

### Added
- **The ladder** (SPEC 4.5, Unlock.dc.html) replaces the reason-only End early. The state lives in Rust (`ladder.rs`, `unlock.rs`), so closing the dialog or reloading changes nothing.
  1. A reason of 50+ characters, then a 5-minute wait. Leaving the Sanctum window restarts the wait.
  2. Retype one of 20 built-in paragraphs exactly. Pasting and copying are blocked.
  3. **With a partner:** they get an email with your reason and approve or deny it with their PIN on the partner page, within 30 minutes. The dialog waits and shows their answer and note. **Solo, or when the partner can't be reached:** a 30-minute cooldown that restarts if you leave the window.
  - An approval (or the finished cooldown) ends the session as unlocked early, never broken. There's no grace window.
  - A denial or expiry keeps the seal. The next request opens after 15 minutes and starts again at level 2.
  - "Never mind, stay sealed" withdraws a pending request.
- **Emergency unlock:** once every 7 days it skips the ladder, ends the session as unlocked early (not broken), and tells the partner.
- **Server** (`unlock-respond` Edge Function, migration `m7_unlock_requests`):
  - The partner's PIN is checked with argon2id.
  - Three wrong PINs lock approvals for 30 minutes.
  - Requests expire after 30 minutes.
  - Only users with a partner can file a request, and they can withdraw it. The partner can't change a request except through the PIN check.
- **Partner page:** pending requests with the reason and time left, answered with Deny or Approve, the PIN, and an optional note. It refreshes every 10 seconds.
- **Partner email** for unlock requests, with the reason.

### Changed
- Tests: 146 frontend and 76 Rust.

## M6: optional account and accountability partner (2026-09-29)

### Added
- **Supabase project "Sanctum"** (free plan, us-west-1).
  - The schema from SPEC 5.2, with row-level security on every table (`supabase/migrations/`).
  - PINs have no client access at all.
  - A user can only *ask* to remove their partner; the partner releases them.
  - Tested with throwaway users in a transaction that was rolled back.
- **Edge Functions** (`supabase/functions/`), all behind sign-in:
  - `invite`: peek at an invite, or accept it and set a PIN, hashed with argon2id server-side.
  - `pin-set`: reset the PIN.
  - `notify`: stores a partner notification and emails it through Brevo once `BREVO_API_KEY` and `BREVO_SENDER` are set as Supabase secrets. Limited to 20 a day.
- **Desktop account** (`src-tauri/src/cloud.rs`).
  - Sign in with Google or an email link, both PKCE through a loopback on port 54917.
  - The refresh token is kept in Windows Credential Manager.
  - Setup > **Account**: sign in, create a single-use 48-hour invite link (copy or cancel), see your partner, ask to remove them (locked while sealed), and see whose partner you are.
- **A broken seal notifies the partner.**
- **Partner web page** (`partner/`, Vite + React, deploys to Vercel):
  - Sign in with Google or an email link.
  - Accept an invite and set a PIN.
  - See who you hold the key for, and release them or step down.
  - Reset your PIN.

### Changed
- Tests: 144 frontend and 70 Rust.

## M5 (complete): onboarding and streak marks (2026-09-29)

### Added
- **First-run setup** (Onboarding.dc.html, SPEC 4.11). It opens on a fresh install (no profiles and never finished), and Setup > Preferences > **Run setup again** reopens it. Six steps:
  1. Welcome: your name for Home.
  2. Profiles: work types per profile, with a live list of what opens and what's sealed. A profile with nothing picked is skipped.
  3. Goals: daily focus goal, idle threshold, and rest days.
  4. Calendar: connect Google (skippable).
  5. Browser: extension status with load-unpacked steps, plus Always open (skippable).
  6. Ready: a summary, then **Start using Sanctum**.

  Installs that already have profiles count as set up.
- **Streak marks in Week** (Week.dc.html): Kept, Broken with the time, Missed, Rest day, or In progress under each day.
- **Streak dots in Month.**

### Changed
- Tests: 143 frontend.

## M5 (part 1): Stats and streaks (2026-09-29)

### Added
- **Stats tab** (Ctrl 3; Trackers moves to Ctrl 4). Week or Month, with previous, This week or month, and next. Its summary row shows the current streak, longest streak, days kept, seals broken, and focus time.
  - **Week:** a bar per day against a dashed goal line. Kept bars are cobalt, today is outlined, and missed, broken, and rest days are marked.
  - **Month:** a heatmap after Month.dc.html. Kept days are shaded by focus against the goal, broken days outlined red, missed days flagged, and rest days dashed. Hover any day for details.
  - **What tempted you:** blocked attempts in the range, with the top apps, sites, keywords, and new-app launches.
  - **Where time went:** productive, neutral, distracting, and idle time from the activity tracker.
- **Streaks under the new rule** (`src-tauri/src/stats.rs`, SPEC 4.10 updated).
  - A day is kept when focus reaches the daily goal and no seal broke.
  - A missed goal or a broken seal resets the streak.
  - Planned rest days never break it and count toward it.
  - Today never breaks it while in progress, and a running session counts toward today.
  - Days start at the daily reset time.
- **Home's streak chip is live:** the current streak plus the last 7 days as marks. Click it to open Stats.
- **Setup > Preferences:** a Daily focus goal (30 min to 5 h) and Rest days (weekday toggles).

### Changed
- Tests: 140 frontend and 68 Rust.

## Allowlist mode, safer (2026-09-29)

### Changed
- **Allowlist mode only stops new launches.**
  - Apps already running when you enter focus stay open, and so do the windows and processes they start later: a dev build run from your editor's terminal, a browser's new window.
  - A new app opened from Start, the taskbar, or the desktop that isn't in the profile's launch set or Always open closes as it opens. The overlay shows it, and it counts as an attempt.
  - Apps sealed by name still close, running or not.
- **Always open** (Setup > Preferences) is one list for every profile, shown as chips with Add app. It replaces the Always allowed text field.
  - It starts with Claude, Spotify, Comet, Chrome, Edge, Brave, Firefox, Windows Terminal, Snipping Tool, Lightshot, ShareX, PowerShell, Command Prompt, Docker Desktop, Notepad, Calculator, 1Password, and Bitwarden, and keeps anything you had there.
  - New defaults arrive in batches, each added once, so a later batch reaches existing installs without bringing back anything you removed.
  - These can always start in allowlist mode.
- In allowlist mode the Seals list is no longer dimmed, since those seals still apply.

### Fixed
- Allowlist mode could close Sanctum itself when it ran from a terminal or editor. Sanctum's own process and everything that runs it (in dev: the terminal, npm, cargo) are never touched.
- Tests: 129 frontend and 65 Rust.

## 4b: browser extension (2026-09-29)

### Added
- **Sanctum's Chromium extension** (`extension/`, Manifest V3, pinned ID `iiapijigajhpjklfkokmjobdfconijag`).
  - While sealed it blocks the profile's sites and their subdomains with `declarativeNetRequest`, and moves tabs that are already open to a packaged blocked page (SiteBlocked.dc.html) with the seal's countdown.
  - Title keywords also block tabs whose path or title matches them.
  - When the seal ends, the page says "You're open again."
- **Allow exceptions.** Each sealed site in a profile's Seals panel gets **Allow a page**, for a subdomain or path that stays open, such as `youtube.com/@mitocw` (migration `0007_browser`, table `site_exceptions`).
- **Native messaging bridge** (`src-tauri/src/bridge.rs`, `browser.rs`).
  - At startup Sanctum copies itself to `sanctum-bridge.exe` in app data and registers it per-user, with no admin, for Comet, Chrome, Edge, and Brave.
  - The browser starts that copy, which relays to the running Sanctum over a localhost socket guarded by a token file.
  - Rules go out when a seal starts, resumes, or ends.
- **Sites blocked in the browser count as attempts** (kind `site`, with only the site or keyword recorded).
- **Missing extension mid-seal.** If a browser that has had the extension runs without it for 5 seconds during a seal with sites or keywords, the gap is logged once as an attempt (kind `extension`). That browser's windows stay minimized until the extension is back.
- **Activity knows the real site.** The extension reports the focused tab's domain (never the URL or title), so browser time is classified by site rules even when the title doesn't name the site.
- **Setup > Browser extension** lists each installed browser with its status (connected and version, not loaded, not allowed in private windows, or running without it). It also gives load-unpacked steps with the folder path, Copy path, and Open folder.

### Fixed
- A crash at launch when the compact timer's window moved before setup finished.

### Changed
- Tests: 127 frontend (extension matching, site exceptions, the Browser extension section) and 63 Rust (rules message, native message framing, site exceptions).

## 4d (complete): quick add and Month (2026-09-29)

### Added
- **Quick add popover.** Clicking any add field (Home's "Add a task for today", Week's per-day **Add**, List's To-do rows) opens a popover over it with the text box and quick picks:
  - Repeat (Once, Daily, Weekdays, Every <day>, then weekday toggles)
  - Day (Today, Tomorrow, the next five days, or the column's day)
  - Time, Length, and Profile
  - A live preview ("Mock interview · Once · Thu, Oct 1 · 3:00 PM · 90 min · Interview Prep").
  Enter adds and keeps it open, cleared, for the next one; Esc or clicking away closes it. A repeat makes a routine instead of a one-time item.
- **Typed quick add** (`src/lib/quickAdd.ts`) fills the same picks. It reads:
  - Days: today, tomorrow, thu, next thu, 10/3
  - Times: 3pm, 3:30pm, 15:00, noon, "at 3"
  - Lengths: 90m, 1.5h, 1h30, "for 45 min"
  - Profiles: @interview (prefix match)
  - Repeats: daily, weekdays, weekends, "every mon wed and fri"
  Anything it doesn't understand stays in the title, and a clicked pick wins over typed text.
- **Month view.** The month as a Monday-first grid with previous / This month / next. Each day shows its routines done/total (a plain count for future days) and its first three items and events, then "+N more". Clicking a day opens that week. Streak marks join at M5.

### Changed
- The inline "+ Add" card in Week is replaced by the quick-add popover. **New** now works in Month too.
- Tests: 119 frontend (quick add parsing, the popover's picks, override, and routine path, the month grid, and Month navigation).

## 4c: Google Calendar (2026-09-29)

### Added
- **Connect Google Calendar in Setup > Connections.** Sign-in opens your browser (loopback redirect on 127.0.0.1 with PKCE). The refresh token is stored in Windows Credential Manager, never in SQLite. The OAuth client is compiled in from the gitignored `src-tauri/.env`. The row shows the account, the last sync, and Reconnect when Google's sign-in expires.
- **Sanctum's own calendar.** On first connect Sanctum creates a "Sanctum" calendar in your time zone, or reuses the one a previous connection made. It then pushes routines (one recurring series each, weekly RRULE) and timed items dated today onward. Anytime and paused routines and untimed items stay local.
- **Two-way sync** (migration `0006_gcal`, `src-tauri/src/gcal/`).
  - Local edits queue in an outbox and go up right away, or on reconnect when offline.
  - Checking an item, or one day of a routine, prefixes that event (or occurrence) with ✓.
  - Edits made in Google come back through an incremental sync token: renames, moves, weekday changes, ✓, and deletes. A pending local edit wins.
  - Syncs run every 2 minutes, after local edits, and when the window regains focus.
- **Choose which calendars show** (main and Sanctum's are on by default). Their events are cached for last week through six weeks out, and for any other week you browse to.
- **Events in Week, List, and Home's Schedule** as teal cards (cobalt when tagged `#focus`), with all-day and multi-day events on each day they cover. The Week legend shows "Synced with Google Calendar", or a link to connect or reconnect.
- **Events are editable from Week:** title, date, time or all day, length, and focus profile (written into the title as `#focus:<profile>`). Delete asks once more, and Open in Google links to the event. Read-only calendars open as a summary. Recurring events are edited one occurrence at a time.
- **New item > Save to** puts a new one-time item straight onto one of your calendars as an event, instead of a Sanctum to-do.
- **`#focus` events drive the focus row** like profile-linked routines: they get the suggested card and the Enter / Skip prompt at their start. A bare `#focus` uses the profile picked on Home; a calendar named "Focus" counts too.
- **In event state from the calendar.** A timed event with at least one other person switches Home to In event, with the real title, time left, Open in Google, and **Queue focus at <end>**. When the meeting ends, Sanctum returns to open and starts the queued focus.
- Dev: the mock backend has a fake Google account, and `__sanctumMock.meetingNow(minutes, title)` starts a meeting.

### Focus row review (same day)
- The wheels show the selected value with half of each neighbor above and below (80px window).
- **Enter focus** is right-aligned (the wheels on the left, the button on the right) and as tall as the wheel boxes. Its 18px label sits at the exact vertical center, with the shortcut hanging just under it.
- The **"No focus block on your schedule"** card can be dismissed (×). Customize > "Empty schedule hint" brings it back; a real block always shows.
- Dev: editing a state module (`store`, `planner`, `calendar`) now reloads the page instead of hot-swapping it, which had left the UI reading an empty copy of the state. Its note ("Opens nothing · seals 1", or "Discord closes when you enter") sits above it in the same label style as Profile and Length.

### Notes
- While the Google app is in Testing, Google expires the sign-in every 7 days and Setup asks you to reconnect. Publishing the app (with Google's verification) is scheduled for M13.
- Tests: 108 frontend (15 new: tags, agenda placement, meetings, Setup connect/disconnect/remove, Week events and editing, In event and queued focus) and 59 Rust (13 new: PKCE, redirect parsing, RRULE round trips, outbox, backfill, event bodies, applying Google edits, the event cache).

## 4d (local half): Today + Week, routines, schedule-driven focus (2026-09-29)

### Added
- **Routines and one-time items in SQLite** (migration `0005_planner`, `planner.rs`).
  - Routines are the spec's `daily_goals`, extended with weekdays, an optional time, a length, and a profile. Checking one off marks only that day (`daily_goal_checks`).
  - One-time items are `todos` on a date, now linkable to a profile.
  - Everything is validated in Rust (names, times, dates, 5-480 min lengths, at least one weekday).
- **Week tab** (from `Week.dc.html`): 7 day columns (Monday first) with previous / This week / next and **+ New**.
  - Each day has an inline **+ Add** card for one-time items; time, length, and profile are optional behind one link.
  - Routine cards carry ↻ and a tinted edge; focus-linked items carry a cobalt edge. Clicking an item opens its editor.
  - Today's column is highlighted.
- **Routines view** (Week | Month | Routines): every recurring item in one list, with days ("Mon Wed Fri", "Weekdays", "Every day"), time, length, profile, and an active switch. **New routine** opens a distinct editor with weekday chips and Every day / Weekdays / Weekends presets. One-time and recurring items are created in visibly different places (SPEC 4.12).
- **Home Today list and Schedule use real data.** Today's routines and items are sorted by time, with profile tags and ↻, and adding from Home creates a one-time item for today. During a seal, the item it belongs to is marked **Now**. Schedule shows today's timed items, with the current one highlighted.
- **The day rolls over at the daily reset time** (4:00 AM by default), so late nights count as the day you started.
- **Schedule-driven focus row.**
  - A **suggested card** shows the block happening now or coming next (NOW / NEXT, title, time, profile, length), with **Use** to apply it.
  - During a profile-linked block, the row pre-fills that profile and the time left, rounded to 30/60/90/120.
  - A prompt at the block's start says "Interview Prep starts now." with Enter focus / Skip.
  - Your manual picks stick for the rest of that block.
- **Focus row redesign:** two vertical **snap wheels** (Profile, Length). A mouse-wheel notch moves one step, drag glides and locks onto the nearest value, and arrow keys and clicks work too. Changes from the schedule scroll into place. **Enter focus** is a 74px target.
- **Home panels** collapse to their header (remembered), and a **Customize** menu shows or hides Today list, Schedule, Focus today, and Streak. With the side panels hidden, the Today list takes the full width.
- Thin dark scrollbars app-wide, replacing Windows' bright default ones.
- Dev builds seed the sample routines from `Home.dc.html` once.

### Review fixes (same day)
- **Enter focus** is a calm 44px button (208px wide) centered exactly on the wheels, with its note ("Discord closes when you enter.") in muted text above. An earlier full-height version read as too loud.
- **The Week tab reopens on the last view used** (`week_view`).
- **Week header is stable:** the title and week navigation are on the left, and **New** and the view tabs (Week | List | Month | Routines) stay pinned on the right. New adapts to the view (a one-time item, or a routine).
- **Hover focus in Week:** the day under the pointer (or being added to) widens and the others dim, with an animated width.
- **List view**, laid out like a weekly agenda page. Days flow in two columns, Monday to Thursday then Friday to Sunday. Each day heading has its one-time items as checkboxes, a "To-do" row for quick add, then a **Repeat** group with that day's routines. Today is marked.
- **Pending** (in List view): unfinished one-time items from the last 60 days. Checking one off clears it.

### Decisions made in this slice (review)
- **Month tab:** a placeholder until streaks (M5).
- **Blocks without a length** count as 60 minutes for suggestions.
- **Look-ahead:** "Next" looks up to 12 hours ahead, into tomorrow.
- **Google Calendar sync** for timed items comes with 4c. Untimed items stay local by decision.
- **The browser extension (4b) is paused** while this slice took priority.

## Shell: collapsible sidebar (2026-09-29)
- The sidebar collapses to a 60px icon rail with the panel button or Ctrl B, and the choice is remembered (`sidebar_collapsed`). Collapsed, tab labels move to tooltips ("Week (Ctrl 2)", or "Week is locked while you're sealed"), the state pill becomes its dot (tooltip "Sealed · 42:00"), and locked tabs keep a small lock. Width animates with the shared motion tokens. New `sidebar-rail` size token. SPEC 4.0 updated.

## Milestone 4: Activity + idle tracking (2026-09-29)

### Added
- **Activity tracker** (`activity.rs`). Every 2s it records the foreground app and window title, whenever Sanctum runs, into local SQLite.
  - Consecutive samples of the same window extend one row.
  - After a sleep or long gap it starts a new row instead of stretching the old one across the gap.
  - Rows made during a seal are tagged with the session.
  - Raw activity older than the retention window (30 days by default) is deleted on startup and every hour.
- **Idle detection** via `GetLastInputInfo`, 3 minutes by default. Idle counts from your *last input*, so the threshold minutes are idle too, and the open row is trimmed back to that point. Apps in "Counts as present" (Zoom, Teams, Webex by default) never go idle while in front. Idle stretches are stored in `idle_periods`.
- **Idle extends the seal** (SPEC 4.8, decided 2026-09-29):
  - While idle, the countdown pauses and the end time moves later. The session bar says "Paused … Idle, the seal extends until you're back", and the compact timer says "Paused while you're away".
  - Idle totals persist, so a restart keeps the extension.
  - "In focus" and the daily focus total exclude idle time.
- **Welcome back.** Returning from idle mid-session shows a corner card: what you were in, how long you were away, and the seal's new end time. It never steals focus, and private titles never show.
- **Classification** (`classify.rs`) into productive / neutral / distracting, checked in this order:
  1. The running session's profile rules.
  2. The rules in Setup.
  3. Any profile's opens (productive) and seals (distracting).
  4. Anything else is neutral.

  Within a layer, app rules beat title and site rules. Site rules match browser titles by site name as a whole word ("YouTube" for `youtube.com`). Names under 3 letters (`x.com`) only match the full domain.
- **Rules seeded from the work-type catalog** (once, editable): what work types open is productive, and what they seal is distracting. Deleting a seeded rule sticks.
- **Private windows are redacted.** InPrivate, incognito, and private browser windows, password managers, and apps in "Private apps" are stored with the title `(private)`. The app name and time still count. Classification uses the real title in memory, but only the redacted one is stored.
- **Setup > Activity** (right column): today's productive / neutral / distracting / idle split, idle threshold, history length, "Counts as present", and "Private apps".
- **Setup > Activity rules:** every rule with its category (a select to change it), a "default" tag on catalog rules, remove on hover, and one input that works out whether you typed an app, a site, or a title keyword.

### Fixed
- **Close dialog** option descriptions ran past the card. The M2 rule that keeps button labels on one line also applied to these multi-line option buttons; they wrap again, and so do the Setup profile rows.
- Setup rows with a wrapped hint overflowed their fixed height. Rows now grow with their content.

### Decisions made in this milestone (review)
- **Sanctum's own window counts as neutral.**
- **Idle during downtime** (Sanctum closed) is a gap, not idle; the M3 downtime rule still applies.
- **Sleep and suspend:** the tracker starts a fresh row after any gap over 10s. Sleep mid-session is still measured by the engine's monotonic clock, so it's covered by the tamper review in M12.

## Milestone 3: Session engine + app blocking (2026-09-29)

### Added
- **Session engine** (`session.rs`, `engine.rs`). Enter focus writes a session row and seals in every build. The end time is fixed in wall-clock time when the session starts, and a monotonic clock measures time while it runs, so changing the system clock can't shorten a seal. State is saved every 10s.
  - **Restarts:** after a restart or crash, the seal resumes with the time left. If Sanctum was down for more than 60s, the session is marked broken but the seal still resumes.
  - **Ended while down:** if the session ended while Sanctum wasn't running, it closes as completed (or broken, if the downtime was too long).
  - Migration `0003_sessions` adds session bookkeeping, a `blocked_attempts` table, and default settings.
- **Blocker** (`blocker.rs`). A `Blocker` trait (`set_rules`, `block_apps`, `check_title`, `block_sites`, `unblock_all`) with a sysinfo/Win32 implementation that checks every 1s.
  - Closes sealed apps, counting one attempt per app per check (Discord's five processes count once).
  - Minimizes windows whose title matches a sealed keyword.
  - Apps in the profile's launch set are never closed, and neither are Windows, the shell, input and accessibility tools, or Sanctum and its WebView2.
  - **Allowlist mode** closes only apps with a visible window, keeps the default browser open when the profile opens URLs, and respects Setup > Always allowed (defaults: 1Password, Bitwarden, KeePassXC).
- **Pre-flight warning.** Before sealing, the focus row lists which open apps will close ("Discord closes when you enter."). It refreshes every 4s and when the window regains focus. Those apps close silently at the start, without counting as attempts.
- **Intercept window** (from `Blocked.dc.html`).
  - An always-on-top overlay: "Discord stays *sealed.*" with time elapsed and left, and the attempt number.
  - "Back to <last app>", which also happens on its own after 5s, or on Enter.
  - "Break the seal" opens Sanctum on the End early dialog.
  - Title keywords get a corner nudge instead ("“shorts” stays sealed.").
- **End early** (a stand-in for the M7 ladder). A reason of at least 50 characters, checked in Rust too, is saved as an unlock attempt, and the session is recorded as `unlocked_early`. The copy follows `Unlock.dc.html`: "Break the seal" / "Never mind, stay sealed".
- **Sanctum held page** (from `HeldPage.dc.html`, pulled forward from M12). A full-page takeover with the mesh gradient and grain, the torii build animation with two rings pulsing from the keyhole, stats (in focus, attempts blocked, today vs. goal), and Replay / Done (Esc) / Enter again (Enter). It stays until dismissed. The mark's geometry comes from `design/logo`, and a test keeps it identical.
- **Sound cues** (Web Audio, all on by default): enter, blocked tick, held chime, seal broken. There's a Sounds toggle in Setup. WebView2 runs with autoplay allowed so the cues play without a click.
- **Compact timer** (from `MiniTimer.dc.html`). Cobalt fills with progress while the ring and text stay white. It shows the countdown and "N min left · until 10:50", shows "Held. Nice." at 100% before the held page opens, and can be dragged; its position is remembered. Double-click or the expand button returns to Sanctum. "Go compact when focus starts" works.
- The **Home session bar** has a live countdown, progress, end time, "N apps sealed · N attempts blocked", and a note when downtime has broken the session. The sidebar pill shows the countdown, and "Focus today" shows real minutes against the daily goal (120 min default).

### Decisions made in this milestone (review)
- **Sites are not blocked yet.** Domain rules are saved but only take effect with the watchdog and extension in M8. The session bar counts only enforced app and keyword rules.
- **Held page stats:** the streak line ("6 days straight") waits for M5 and says "Promise kept." for now. "In focus" is the planned length minus downtime until idle tracking arrives in M4.
- **The held page uses the design's CSS mesh** (blurred animated blobs), not a WebGL library. It matches the mock and needs no dependency.
- **The dev state toggle** still fakes Open/Sealed/Event, but is disabled while a real session runs. Rust refuses to unseal a running session.
- **Elevated apps** (run as administrator) can't be closed without the elevated watchdog (M8). They're skipped silently.

### Fixed
- **App icons** had the Windows shortcut arrow baked in, and a few came out generic, because they were read from the `.lnk` itself. Icons now come from the shortcut's icon location (then its target exe, then the shortcut as a last resort), extracted at 48px so they stay sharp at 150–200% display scaling. Old icons without an alpha channel use their mask instead of rendering as opaque squares. Apps in a profile that aren't installed show a lettered tile and "not installed". `cargo test icon_sheet -- --ignored` renders every icon on the machine into one image for checking.
- **App picker noise.** It listed helper exes and leftovers (`Iediag`, `Acrobatinfo`, Windows accessories, SDK tools, installers, dead shortcuts), and launcher exes instead of the app that actually runs.
  - Dropped the App Paths registry source and skipped the Windows system folders and the Startup folder.
  - Shortcuts whose target no longer exists are skipped, and so are installers, updaters, and anything Sanctum may never close.
  - New **Running now** group: apps with a window open right now, under their real exe and file description. Games started by a launcher (e.g. `leagueclient.exe`) and Store apps can now be sealed.
  - The picker rescans each time it opens.
  - On this machine the list went from 50 to 37, all real apps.
- **Compact timer position:** it opens at the top middle of the primary screen. Dragging it saves an offset from that spot, and it snaps back to top middle if the offset would put it off-screen.
- A slow startup `get_session` reply could overwrite a newer session event (for example, bringing a finished session back as sealed). Replies older than the latest event are now ignored.

## Milestone 2: Profiles + Launcher (2026-09-29)

### Added
- **Profiles in SQLite.** Migration `0002_profiles` adds `profiles.work_types` and `profile_rules.label/path/sort`, plus a unique index so a rule can't be added twice. Rust `profiles.rs` handles create, update, delete, and add/remove rule, normalizing values so blocking can match them directly: exe names lowercase, domains as bare hosts (`https://www.YouTube.com/` becomes `youtube.com`), URLs absolute. Durations must be 30, 60, 90, or 120. Names are unique regardless of case.
- **Setup page** built from `Setup.dc.html`. Profiles list with work-type chips and seal counts, New profile, and Preferences (On login, Close button, Go compact when focus starts) saved to settings.
- **Profile detail view** (designed in-system; there is no mock for it). Name, default duration, allowlist mode, an **Opens** panel (apps + URLs), and a **Seals** panel (apps, sites, title keywords). Typing in the Seals input treats anything that looks like a host as a site and everything else as a title keyword. Also Test launch, and Delete with confirmation.
- **Installed-app picker.** Scans Start menu shortcuts (per-user and all-users) plus the App Paths registry key, skipping uninstallers, system folders, and Store app helpers. Squirrel shortcuts (Discord, Slack) resolve to the real exe. Each app shows its icon, extracted from the shortcut or exe as a PNG. The picker searches, allows several picks in a row, and can rescan.
- **Launcher.** `launch_profile` opens a profile's apps (via the saved shortcut, falling back to the app scan) and URLs (default browser). Apps that are already running get focused instead of opened again. Missing apps are reported. The last working launch path is saved per rule.
- **Home uses real profiles.** The profile dropdown comes from the database, picking a profile applies its default duration, and the note is generated ("Opens LeetCode, NeetCode · seals 8"). With no profiles, Home shows an empty state and Enter focus is disabled.
- **Work-type catalog** (`src/data/catalog.json`) mapping the onboarding work types to real rules. Onboarding (M5) will use it.
- **Hover and motion polish.** Shared `Button` (primary, raised, ghost, tint, and quiet variants) with hover, press, disabled, and keyboard-focus states. Row hover on lists and rule panels, one shared motion scale (`duration-ui` 120ms, `duration-enter` 180ms, `ease-ui`), dialogs fade and rise in, toasts rise in. All of it respects `prefers-reduced-motion`.
- General toast for launch results and errors, alongside the locked-tab toast.
- Mock backend (`src/lib/mockBackend.ts`) so `npm run dev` in a browser and the Vitest suite exercise the real UI flows without Tauri.

### Decisions made in this milestone (review)
- **Sample profiles are dev-only test data.** Dev builds seed the four sample profiles once. Release builds start with no profiles; onboarding sets them up. Dev builds now use their own `sanctum-dev.db`, so sample data never reaches a real install.
- **Allowlist mode** means "seal everything this profile does not open". While it's on, the Seals list is dimmed but kept, for when it's turned off. Enforcement arrives with blocking in M3/M8.
- **Enter focus** now opens the launch set in every build. Sealing still happens only in dev builds until the session engine lands (M3).
- **Profile edits are refused while sealed**, in both the store and the Rust commands (SPEC 6). Setup is locked while sealed anyway.
- **Store apps (UWP/MSIX)** such as the Microsoft Store versions of Spotify or WhatsApp aren't in the picker yet, because they have no Start menu shortcut or App Paths entry.
- The catalog drops mock items that aren't real apps or sites ("STAR stories doc", "Resume folder", "PDF reader") and maps "Notes" to Notion.

### Fixed
- The dev seed could run twice under React StrictMode, creating "Interview Prep 2" and so on. It now runs once per page load.

## Milestone 1: Scaffold (2026-09-28)

### Added
- Tauri v2 app with React 19, TypeScript, Vite 8, Tailwind 4, Zustand, and Vitest.
- Design tokens wired into Tailwind from `design/tokens.json` (`tailwind.config.ts` via `src/theme/tokens.ts`): colors (`bg-app`, `text-muted`, `border-sealed-line`, …), fonts (`font-sans`, `font-mono`, `font-serif`), radii (`rounded-control|panel|dialog`), sizes (`h-control`, `h-row`, `w-sidebar`), and type (`text-body`, `text-meta`, `text-moment`). `.headline` and `.page-title` follow the headline rule.
- Geist, Geist Mono, and Instrument Serif bundled locally (Fontsource), so the UI renders the same offline.
- Main window: 1120x720, centered, not resizable, app background. App and tray icons generated from `design/logo/`.
- `tauri-plugin-single-instance` (a second launch focuses the running window) and `tauri-plugin-autostart` (launches with `--autostart`). On login, Sanctum opens Home unless the `on_login` setting is `tray`.
- Local SQLite (`rusqlite`, bundled) at `%APPDATA%\app.sanctum.desktop\sanctum.db`. Migrations are embedded SQL files tracked with `PRAGMA user_version`. `0001_init` creates every table in SPEC 5.1 and seeds default settings. The `db_status` command reports readiness, schema version, and tables.
- App shell: shared `Sidebar` (mark, state pill, four tabs with shortcuts), 2px state rule, and Zustand store with the Open / Sealed / In event states. While sealed, Week, Trackers, and Setup lock and clicking one shows "<Tab> is locked while you're sealed. End focus to open it." Dev builds show a state toggle in the bottom right.
- System tray: right-click menu (Open Sanctum, Enter focus or Compact timer, Quit). Quit is disabled while sealed. Left click toggles a stub tray panel window.
- Close behavior: the window close is intercepted. The first time, the Close dialog offers Minimize to tray or Quit Sanctum, with "Don't ask again" on by default. The choice is saved to the `close_action` setting. While sealed, Quit is disabled, and a saved Quit goes to the tray.
- Stub windows: tray panel (340 wide) and compact timer (300x58, always on top, draggable).
- Placeholder Home: headline per state, focus row with Profile and Duration (30, 60, 90, 120), session bar (sealed), event bar (in event), a local-only task list, and schedule and progress cards. Week, Trackers, and Setup are title-only.
- Tests: tokens (json/css parity, Tailwind wiring, window config, no raw hex in components), state machine (tab locks, toast, Quit disabled when sealed, close resolution), Home per state, and Rust tests for migrations, settings, constraints, and close rules.

### Decisions made in this milestone (review)
- Design colors missing from the tokens (`#4A5266` locked tab, `#1A1F2B` toast, `#3A4155` checkbox border, `#E5484D` broken, scrim, toast and dialog shadows) live in `src/theme/extra.json` until they are added to `design/tokens.json`.
- Timestamps in SQLite are unix milliseconds. Dates are `YYYY-MM-DD` and times are `HH:MM`.
- Autostart is registered on first run in release builds only, so dev builds never touch the Run key.
- Enter focus (button, Ctrl Enter, tray menu) seals only in dev builds until the session engine lands in Milestone 3. End early unseals only in dev builds until the break-the-seal ladder lands in Milestone 7.
- The sidebar footer shows the `display_name` setting (hidden when empty) and the app version.
- Pressing close while sealed with no saved choice still shows the Close dialog (with Quit disabled), matching `CloseDialog.dc.html`. A saved choice goes straight to the tray.
