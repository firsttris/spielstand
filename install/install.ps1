# Installs the Spielstand agent for the current Windows user and pairs it with the server.
#
#   & ([scriptblock]::Create((irm __SPIELSTAND_SERVER__/install.ps1))) <pairing-code>
#
# On a PC that is already paired with this server it updates the agent; no code is needed.
#
# No administrator rights needed: the program goes to %LOCALAPPDATA%\Programs\Spielstand and is
# started at every sign-in by an entry of the current user (HKCU ...\Run).
# Environment: SPIELSTAND_NAME (device name), SPIELSTAND_NO_SERVICE=1 (do not start it, now or at
# sign-in), SPIELSTAND_LANG (de or en, instead of the account's language).
param([string]$Code = "")

# In a function, so that a download cut off in the middle does nothing. For the PowerShell 5.1
# that comes with Windows as well as 7.
function Install-Spielstand([string]$Code) {
  $ErrorActionPreference = "Stop"
  # The progress bar makes Windows PowerShell's downloads many times slower.
  $ProgressPreference = "SilentlyContinue"
  $server = "__SPIELSTAND_SERVER__"
  $version = "__SPIELSTAND_VERSION__"

  $language = if ($env:SPIELSTAND_LANG) { $env:SPIELSTAND_LANG } else { (Get-Culture).Name }
  # Take the German and the English text.
  function Pick($de, $en) { if ($language -like "de*") { $de } else { $en } }
  function Say($de, $en) { Write-Host (Pick $de $en) }

  $configDir = if ($env:SPIELSTAND_AGENT_HOME) { Join-Path $env:SPIELSTAND_AGENT_HOME "config" }
  else { Join-Path $env:APPDATA "spielstand" }
  $paired = Test-Path (Join-Path $configDir "agent.toml")
  if (-not $Code -and -not $paired) {
    throw (Pick "Kopplungscode fehlt: ... install.ps1))) <code>" "the pairing code is missing: ... install.ps1))) <code>")
  }
  # An ARM PC runs it too, through Windows' emulation.
  if (-not [Environment]::Is64BitOperatingSystem) {
    throw (Pick "32-Bit-Windows wird nicht unterstützt" "32-bit Windows is not supported")
  }

  $binDir = Join-Path $env:LOCALAPPDATA "Programs\Spielstand"
  $bin = Join-Path $binDir "spielstand-agent.exe"
  New-Item -ItemType Directory -Force $binDir | Out-Null

  Say "Lade Spielstand-Agent $version ..." "Downloading Spielstand agent $version ..."
  $new = Join-Path $binDir "spielstand-agent.download.exe"
  try {
    Invoke-WebRequest -UseBasicParsing "$server/download/agent/x86_64-windows" -OutFile $new
    # A page of a proxy, or a build for another system, must not take the place of a working agent.
    $answer = try { & $new --version 2>$null } catch { "" }
    if ("$answer" -notlike "spielstand-agent *") {
      throw (Pick "was $server geschickt hat, ist kein Agent, der hier läuft. Nichts wurde geändert" `
          "what $server sent is no agent that runs here. Nothing was changed")
    }
    # Windows does not replace a program that runs (a game may be running through it), but
    # renames it; the old one goes with the next update.
    $old = Join-Path $binDir "spielstand-agent.old-$([guid]::NewGuid()).exe"
    if (Test-Path $bin) {
      Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $binDir "spielstand-agent.old*.exe")
      Move-Item $bin $old
    }
    # A virus scanner may hold the new file: the old agent goes back to its place then.
    try { Move-Item $new $bin } catch {
      if (Test-Path $old) { Move-Item $old $bin }
      throw
    }
  } finally {
    if (Test-Path $new) { Remove-Item -Force $new }
  }

  if ($Code) {
    $name = $env:SPIELSTAND_NAME
    if (-not $paired -and -not $name) {
      $name = $env:COMPUTERNAME
      $chosen = Read-Host "$(Pick 'Name für dieses Gerät' 'Name for this device') [$name]"
      if ($chosen) { $name = $chosen }
    }
    # Pairing again keeps the device and its name.
    $as = if ($name) { @("--name", $name) } else { @() }
    & $bin pair --server $server --code $Code @as
    if ($LASTEXITCODE -ne 0) { throw (Pick "das Koppeln ist fehlgeschlagen" "pairing failed") }
  } else {
    Say "Bereits gekoppelt: nur der Agent wird aktualisiert." "Paired already: only the agent is updated."
  }

  if ($env:SPIELSTAND_NO_SERVICE -ne "1") {
    # conhost --headless: a console program without a window.
    $conhost = Join-Path $env:SystemRoot "System32\conhost.exe"
    $run = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
    New-ItemProperty -Force -Path $run -Name "Spielstand" -Value "`"$conhost`" --headless `"$bin`" run" | Out-Null
    # The one that runs is the old version. Only the service: `launch` belongs to a game.
    Get-CimInstance Win32_Process -Filter "Name LIKE 'spielstand-agent%'" |
      Where-Object { $_.CommandLine -like "*spielstand-agent*exe* run" -and $_.ExecutablePath -like "$binDir\*" } |
      ForEach-Object { Stop-Process -Force -Id $_.ProcessId }
    Start-Process -WindowStyle Hidden $conhost -ArgumentList "--headless", "`"$bin`"", "run"
    Say "Der Agent läuft und startet bei jeder Anmeldung." "The agent runs and starts whenever you sign in."
  } else {
    Say "Starte den Agent mit: & '$bin' run" "Start the agent with: & '$bin' run"
  }

  Say "" ""
  Say "Fertig: Spielstand-Agent $version, gekoppelt mit $server." "Done: Spielstand agent $version, paired with $server."
  Say "Optional für Steam-Spiele (lädt vor dem Start, sichert danach):" `
    "Optional for Steam games (loads before the start, backs up afterwards):"
  Say "  Startoption: `"$bin`" launch %command%" "  Launch option: `"$bin`" launch %command%"
}

Install-Spielstand $Code
