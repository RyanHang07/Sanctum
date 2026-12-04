# Starts the local Supabase stack (Docker) with every migration, and prints where things are.
# -Reset wipes it back to the migrations alone: no accounts, no synced data.
param([switch]$Reset)
. "$PSScriptRoot\common.ps1"
Push-Location $Repo
try {
    npx --yes supabase@3.5.0 start
    if ($LASTEXITCODE -ne 0) { throw 'supabase start failed. Is Docker Desktop running?' }
    if ($Reset) {
        npx --yes supabase@3.5.0 db reset
        if ($LASTEXITCODE -ne 0) { throw 'supabase db reset failed.' }
    }
} finally { Pop-Location }
$hostIp = Get-HostAddress
Write-Host ''
Write-Host "API for this computer:  http://127.0.0.1:55321"
Write-Host "API for the Sandbox:    http://${hostIp}:55321"
Write-Host "Emails (Mailpit):       http://127.0.0.1:55324"
Write-Host "Studio:                 http://127.0.0.1:55323"
