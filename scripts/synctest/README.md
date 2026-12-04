# Testing sync on two devices locally

Two real copies of Sanctum on one Windows computer, syncing through a local Supabase in Docker:

- **Device A:** a dev build on this computer (`host.ps1`).
- **Device B:** an installed release build inside Windows Sandbox, a clean Windows with its own computer name, Credential Manager and app data (`build-sandbox.ps1`).

Both are tagged test builds (`SANCTUM_INSTANCE=synctest`, named "Sanctum Sync Test"). They keep their own data folder (`%APPDATA%\app.sanctum.synctest`) and their own Credential Manager entries. They leave the browsers' extension bridge alone. The Sanctum you use and your normal dev build aren't touched, and nothing reaches the live Supabase project.

## Once

1. Docker Desktop running.
2. Windows Sandbox turned on. In an admin PowerShell, then restart:

   ```powershell
   Enable-WindowsOptionalFeature -Online -FeatureName Containers-DisposableClientVM -All
   ```

## Each time

From the repo root:

1. `scripts/synctest/start.ps1` starts the local stack on ports 55321 to 55329, with every migration applied. Another local Supabase project can keep the default 543xx ports. `-Reset` wipes it back to an empty server.
2. `scripts/synctest/host.ps1` starts device A. The first run builds into `src-tauri/target/synctest` and takes a while.
3. `scripts/synctest/build-sandbox.ps1` builds device B's installer and writes `scripts/synctest/out/Sanctum sync test.wsb`. The build talks to `127.0.0.1:55321`, like device A. When the Sandbox starts, it forwards that port to this computer's network address. When the address changes, run it with `-AddressOnly` instead of rebuilding. `-HostAddress` sets the address by hand.
4. Open `Sanctum sync test.wsb`. The Sandbox downloads and installs Microsoft's WebView2 (Windows 10's Sandbox has none), installs the test build, and opens it.

On device A, create an account with any made-up address: email confirmation is off on the local stack. Turn on sync and choose Add a device. On device B, sign in to the same account and join with the code.

- **Emails** (reset codes) arrive in Mailpit, `http://127.0.0.1:55324`, not in a real inbox.
- **Studio**, to look at the server's rows, is at `http://127.0.0.1:55323`.

## What to try

- **Edits converge:** a task, a note and a setting on each device. Also edit the same task's title on A while you mark it done on B.
- **Offline:** in the Sandbox, in an admin PowerShell (the Sandbox user is an admin), take B offline:

  ```powershell
  Get-NetAdapter | Disable-NetAdapter -Confirm:$false
  ```

  Edit on both devices, then turn it back on with `Enable-NetAdapter`. The newer edit to each field wins.
- **Notes conflict:** edit one note on both devices while B is offline. The other version comes back as "(from …)".
- **A seal:** seal A, loosen something on B, check that it waits on A until the seal ends.
- **Remove:** remove B from A. B is signed out and can't upload. Signing in again on B needs a code from A.
- **Lost sign-in:** reset the password on A (the code is in Mailpit). B pauses. Signing in again on B resumes it.
- **Recovery:** close the Sandbox (device B is gone for good), sign out on A, then open a new Sandbox and recover with the recovery key.
- **Category switches:** turn Notes off on A. B follows. Edit notes on both, then turn Notes back on.

## Limits

- **Two devices at most:** Windows 10 runs one Sandbox at a time.
- **Closing the Sandbox deletes device B.** Its row stays on the server: remove it from A, or start again with `start.ps1 -Reset`.
- **Google:** signing in to Sanctum with Google doesn't work on the local stack. Google Calendar itself does, with the Google client in `src-tauri/.env`, if you want to test the calendar lease.
- **Edge Functions** (account delete, invites, partner email) aren't served unless you run `npx --yes supabase@3.5.0 functions serve` beside the stack.

## Troubleshooting

- **The Sandbox can't connect:** open `http://127.0.0.1:55321/auth/v1/health` in its Edge. If it fails, check `C:\synctest\host-address.txt` against this computer's address, and `netsh interface portproxy show all` in the Sandbox. If it times out, allow the ports in an admin PowerShell on this computer:

  ```powershell
  New-NetFirewallRule -DisplayName "Sanctum sync test" -Direction Inbound -Protocol TCP -LocalPort 55321,55324 -Action Allow
  ```

- **Looking at device B's data:** the Sandbox can write to `C:\synctest-out`, which is `scripts/synctest/out/from-sandbox` here. In the Sandbox, close Sanctum Sync Test, then copy `%APPDATA%\app.sanctum.synctest\sanctum.db` there.

## Clean up

- **The local stack:** `npx --yes supabase@3.5.0 stop`.
- **Device A's data:** delete `%APPDATA%\app.sanctum.synctest`.
- **Device A's keys:** delete the Credential Manager entries ending in `-synctest`.
