# Shared by the sync test scripts (README.md here). Dot-source it: . "$PSScriptRoot\common.ps1"
# No ErrorActionPreference = Stop: Windows PowerShell treats npm's stderr notices as errors.
# Each native call checks $LASTEXITCODE instead.
$Repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Out = Join-Path $PSScriptRoot 'out'
# The test builds' own name: their own Credential Manager entries (gcal/secret.rs) and, with
# tauri.synctest.json, their own app data folder, so they never touch the Sanctum you use.
$Instance = 'synctest'

# The local stack's API key, read from `supabase status`.
function Get-LocalKey {
    Push-Location $Repo
    try {
        # Through cmd: npm writes notices to stderr, which Windows PowerShell treats as an error.
        $lines = cmd /c 'npx --yes supabase@3.5.0 status -o env 2>nul'
        if ($LASTEXITCODE -ne 0) { throw 'The local Supabase stack is not running. Run scripts/synctest/start.ps1 first.' }
    } finally { Pop-Location }
    foreach ($name in 'ANON_KEY', 'PUBLISHABLE_KEY') {
        $line = $lines | Where-Object { $_ -match "^$name=" } | Select-Object -First 1
        if ($line) { return ($line -replace "^$name=", '').Trim('"') }
    }
    throw 'supabase status gave no API key.'
}

# This computer's address on its network, which the Sandbox reaches it by.
function Get-HostAddress {
    $ip = Get-NetIPConfiguration | Where-Object { $_.IPv4DefaultGateway -and $_.NetAdapter.Status -eq 'Up' } |
        ForEach-Object { $_.IPv4Address.IPAddress } | Select-Object -First 1
    if (-not $ip) { throw 'No network address found. Pass -HostAddress.' }
    return $ip
}
