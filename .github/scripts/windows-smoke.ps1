# Starts the real app on Windows and checks clipboard, history, shortcut and setup.
param([string]$Exe)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
$env:RCLIPBOARD_HOME = Join-Path $env:RUNNER_TEMP 'rclip-smoke'
New-Item -ItemType Directory -Force $env:RCLIPBOARD_HOME | Out-Null
Set-Content (Join-Path $env:RCLIPBOARD_HOME 'config.toml') "[network]`nport = 47899`ndiscovery = false"
$out = Join-Path $env:RUNNER_TEMP 'rclip-out.txt'
$err = Join-Path $env:RUNNER_TEMP 'rclip-err.txt'
function Rclip([string[]]$a) {
  $p = Start-Process $Exe -ArgumentList $a -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
  if (-not $p.WaitForExit(20000)) { $p.Kill(); throw "timed out: $a" }
  $text = (Get-Content $out -Raw) + (Get-Content $err -Raw)
  if ($p.ExitCode -ne 0) { throw "failed: $a : $text" }
  return $text
}
$agent = Start-Process $Exe -PassThru
try {
  for ($i = 0; $i -lt 40 -and -not (Test-Path "$env:RCLIPBOARD_HOME/data/ipc"); $i++) { Start-Sleep -Milliseconds 250 }
  Start-Sleep 2
  Set-Clipboard 'first copy'; Start-Sleep 1
  Set-Clipboard 'second copy'; Start-Sleep 1
  $s = Rclip @('status'); Write-Host $s
  if ($s -notmatch '2 items in history') { throw 'copies did not reach the history' }
  if ($s -notmatch 'Ctrl\+Alt\+V') { throw 'the shortcut was not registered' }
  $run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
  Write-Host (Rclip @('setup', '--yes'))
  if (-not (Get-ItemProperty $run).rclipboard) { throw 'start at sign-in was not set' }
  Write-Host (Rclip @('setup', '--undo'))
  if ((Get-ItemProperty $run).rclipboard) { throw 'undo left the start entry behind' }
  $agent.Refresh(); Write-Host "agent memory: $([math]::Round($agent.WorkingSet64 / 1MB, 1)) MB"
  # Build servers may lack OpenGL, so the window is reported but does not fail the build.
  $p = Start-Process $Exe -ArgumentList 'popup' -PassThru -RedirectStandardError $err
  Start-Sleep 5; $p.Refresh()
  if ($p.HasExited) { Write-Host "::warning::history window did not stay open here: $(Get-Content $err -Raw)" }
  else { Write-Host "history window opened, title '$($p.MainWindowTitle)'"; $p.Kill() }
  Rclip @('quit') | Out-Null
  if (-not $agent.WaitForExit(5000)) { throw 'quit did not stop the app' }
  Write-Host 'Windows check passed'
} finally { if (-not $agent.HasExited) { $agent.Kill() } }
