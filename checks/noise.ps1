# Background noise for checks/meeting.ts, started by speak.ps1 as its child, so that Cue hears both. It ends with speak.ps1, after ten minutes at most.
param([string]$file, [int]$player)
$p = New-Object System.Media.SoundPlayer $file
$p.PlayLooping()
for ($i = 0; $i -lt 1200 -and (Get-Process -Id $player -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 500 }
