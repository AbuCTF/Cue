# Writes its process id to a file and plays a recording 5 seconds later. With a third file name it waits until that file exists,
# for $wait seconds at most, and plays nothing if it never does. It stays open for $stay seconds after that.
param([string]$file, [string]$pidfile, [string]$go, [int]$wait = 60, [int]$stay = 0)
$PID | Out-File -Encoding ascii $pidfile
if ($go) {
    for ($i = 0; $i -lt $wait * 10 -and -not (Test-Path $go); $i++) { Start-Sleep -Milliseconds 100 }
    if (-not (Test-Path $go)) { exit 1 }
} else { Start-Sleep 5 }
$p = New-Object System.Media.SoundPlayer $file
$p.PlaySync()
Start-Sleep $stay # so Cue doesn't say that the app it listens to has closed
