# Device B: builds the installer the Sandbox runs, pointed at this computer's local stack, and
# writes out\Sanctum sync test.wsb. Open that file to start the Sandbox. The build talks to
# 127.0.0.1:55321, as device A does; inside the Sandbox that port is forwarded to this computer's
# address (out\host-address.txt) when it starts, so a new address needs only `-AddressOnly`,
# not a rebuild. (A hosts-file name was tried first: the Sandbox's resolver ignores it.)
param([string]$HostAddress, [switch]$AddressOnly)
. "$PSScriptRoot\common.ps1"
if (-not $HostAddress) { $HostAddress = Get-HostAddress }
New-Item -ItemType Directory -Force $Out | Out-Null
Set-Content -Path (Join-Path $Out 'host-address.txt') -Value $HostAddress -Encoding ascii
if ($AddressOnly) { Write-Host "The Sandbox will reach this computer at $HostAddress."; return }
$env:SANCTUM_SUPABASE_URL = "http://127.0.0.1:55321"
$env:SANCTUM_SUPABASE_KEY = Get-LocalKey
$env:SANCTUM_INSTANCE = $Instance
$target = Join-Path $Repo 'src-tauri\target\synctest-release'
$env:CARGO_TARGET_DIR = $target
Push-Location $Repo
try {
    npx --no-install tauri build --bundles nsis --config scripts/synctest/tauri.synctest.json
    if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
} finally { Pop-Location }

$installer = Get-ChildItem (Join-Path $target 'release\bundle\nsis') -Filter '*-setup.exe' |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $installer) { throw 'No installer was made.' }
Get-ChildItem $Out -Filter '*-setup.exe' | Remove-Item
Copy-Item $installer.FullName (Join-Path $Out 'Sanctum-sync-test-setup.exe')
Copy-Item (Join-Path $PSScriptRoot 'sandbox-setup.cmd') $Out -Force

# Writable, for copying device B's database out to look at (README: Troubleshooting).
$Back = Join-Path $Out 'from-sandbox'
New-Item -ItemType Directory -Force $Back | Out-Null
$wsb = @"
<Configuration>
  <Networking>Enable</Networking>
  <ClipboardRedirection>Enable</ClipboardRedirection>
  <MappedFolders>
    <MappedFolder>
      <HostFolder>$Out</HostFolder>
      <SandboxFolder>C:\synctest</SandboxFolder>
      <ReadOnly>true</ReadOnly>
    </MappedFolder>
    <MappedFolder>
      <HostFolder>$Back</HostFolder>
      <SandboxFolder>C:\synctest-out</SandboxFolder>
      <ReadOnly>false</ReadOnly>
    </MappedFolder>
  </MappedFolders>
  <LogonCommand>
    <Command>C:\synctest\sandbox-setup.cmd</Command>
  </LogonCommand>
</Configuration>
"@
$wsbPath = Join-Path $Out 'Sanctum sync test.wsb'
Set-Content -Path $wsbPath -Value $wsb -Encoding utf8
Write-Host ''
Write-Host "Installer built for http://127.0.0.1:55321 (forwarded to ${HostAddress}:55321 in the Sandbox)"
Write-Host "Start the Sandbox: $wsbPath"
