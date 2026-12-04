# Device A: a dev build on this computer, against the local stack. It keeps its own data folder
# and Credential Manager entries, and builds into its own target folder, so your normal dev
# build and the installed Sanctum are left alone.
. "$PSScriptRoot\common.ps1"
$env:SANCTUM_SUPABASE_URL = 'http://127.0.0.1:55321'
$env:SANCTUM_SUPABASE_KEY = Get-LocalKey
$env:SANCTUM_INSTANCE = $Instance
$env:CARGO_TARGET_DIR = Join-Path $Repo 'src-tauri\target\synctest'
Push-Location $Repo
try {
    npx --no-install tauri dev --config scripts/synctest/tauri.synctest.json
} finally { Pop-Location }
