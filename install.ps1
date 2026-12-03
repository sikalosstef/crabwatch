# Crabwatch installer for Windows.
#   irm https://raw.githubusercontent.com/bossrider2006/crabwatch/main/install.ps1 | iex
#
# Downloads the latest crabwatch.exe from GitHub Releases, installs it to
# %USERPROFILE%\.crabwatch, adds observer hooks for Claude Code (and Codex / Gemini CLI
# if they are installed), then starts the overlay.

$ErrorActionPreference = 'Stop'
$url = 'https://github.com/bossrider2006/crabwatch/releases/latest/download/crabwatch.exe'
$tmp = Join-Path $env:TEMP 'crabwatch-setup.exe'

Write-Host 'Downloading Crabwatch...'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
Invoke-WebRequest -Uri $url -OutFile $tmp -UseBasicParsing

# A running overlay locks its exe; the installer renames it out of the way, but
# stopping it first keeps things simple.
Get-Process crabwatch -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500

Write-Host 'Installing...'
Start-Process -FilePath $tmp -ArgumentList 'install' -Wait -NoNewWindow
Remove-Item $tmp -ErrorAction SilentlyContinue

$exe = Join-Path $env:USERPROFILE '.crabwatch\crabwatch.exe'
if (-not (Test-Path $exe)) { throw "Install failed: $exe not found." }
Start-Process -FilePath $exe

Write-Host ''
Write-Host 'Crabwatch is running (look for the crab in the system tray).'
Write-Host 'Restart any open Claude Code / Codex / Gemini sessions so they load the hooks.'
Write-Host 'Codex only: approve the new hooks once with /hooks inside Codex.'
