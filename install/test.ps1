# The one-line install on Windows, as install/test.sh does on Linux: a fresh server hands out
# install.ps1 and the agent, the script installs and pairs it, and the server lists the device.
#
#   install\test.ps1 target\debug
#
# For a CI runner: it installs into this account's %LOCALAPPDATA%\Programs\Spielstand.
param([Parameter(Mandatory)][string]$Bin)
$ErrorActionPreference = "Stop"

$url = "http://127.0.0.1:8479"
$work = Join-Path ([IO.Path]::GetTempPath()) "spielstand-$([guid]::NewGuid())"
New-Item -ItemType Directory "$work\agent" | Out-Null
$served = "$work\agent\spielstand-agent-x86_64-windows.exe"
Copy-Item "$Bin\spielstand-agent.exe" $served

$env:SPIELSTAND_DATA = "$work\data"
$env:SPIELSTAND_LISTEN = "127.0.0.1:8479"
$env:SPIELSTAND_AGENT_DIR = "$work\agent"
$env:RUST_LOG = "warn"
$server = Start-Process -PassThru -NoNewWindow "$Bin\spielstand-server.exe" serve

function Assert($what, $holds) { if (-not $holds) { throw $what } }

try {
  foreach ($try in 1..100) {
    try { Invoke-RestMethod "$url/healthz" | Out-Null; break } catch { Start-Sleep -Milliseconds 100 }
  }
  $ask = @{ ContentType = "application/json"; Headers = @{ "x-spielstand-csrf" = "1" } }
  Invoke-RestMethod @ask -Method Post "$url/api/setup" -Body '{"password":"install-test"}' -SessionVariable session | Out-Null
  $ask.WebSession = $session
  # Always read as @(Get-Devices): Windows PowerShell hands out a single device without a list.
  function Get-Devices { @(Invoke-RestMethod @ask "$url/api/devices" | ForEach-Object { $_ }) }

  $env:SPIELSTAND_AGENT_HOME = "$work\home"
  $env:SPIELSTAND_NAME = "install-test"
  $env:SPIELSTAND_LANG = "en"
  # Exactly the command the web UI shows.
  $pair = Invoke-RestMethod @ask -Method Post "$url/api/pair-codes"
  Invoke-Expression $pair.windowsCommand
  $installed = "$env:LOCALAPPDATA\Programs\Spielstand\spielstand-agent.exe"
  Assert "agent not installed" (Test-Path $installed)
  Assert "device not paired" (@(Get-Devices).Count -eq 1)
  foreach ($try in 1..100) {
    if (@(Get-Devices)[0].online) { break }
    Start-Sleep -Milliseconds 200
  }
  Assert "the service does not run" (@(Get-Devices)[0].online)
  $entry = Get-ItemPropertyValue "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" "Spielstand"
  Assert "not started at sign-in: $entry" ($entry -like "*spielstand-agent.exe*run")

  # Again without a code, while the old one runs: an update, one device.
  Invoke-Expression $pair.windowsUpdateCommand
  Assert "the update changed the devices" (@(Get-Devices).Count -eq 1)

  # What the server sends does not run: the agent that is there stays.
  Set-Content $served "not a program"
  $refused = try { Invoke-Expression $pair.windowsUpdateCommand; $false } catch { $true }
  Assert "a broken agent was installed" $refused
  Assert "the working agent was replaced" ((& $installed --version) -like "spielstand-agent *")

  # The new one cannot take its place (a virus scanner holds it): the old agent is back.
  Copy-Item -Force "$Bin\spielstand-agent.exe" $served
  function Move-Item($from, $to) {
    if ($from -like "*.download.exe") { throw "held by another program" }
    Microsoft.PowerShell.Management\Move-Item $from $to
  }
  $refused = try { Invoke-Expression $pair.windowsUpdateCommand; $false } catch { "$_" -like "*held by*" }
  Remove-Item function:Move-Item
  Assert "a failed swap was not said" $refused
  Assert "no agent is left after a failed swap" ((& $installed --version) -like "spielstand-agent *")
  Write-Host "install test passed"
} finally {
  Get-Process spielstand-agent -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -like "$env:LOCALAPPDATA\Programs\Spielstand\*" } | Stop-Process -Force
  Stop-Process -Force $server
}
