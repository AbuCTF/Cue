# For checks/meeting.sh. A closed terminal window takes the shell with it before it can tidy up. So this runs outside that window,
# waits for the shell to be gone, and then does it: the two programs the meeting wrote down, the turn, and the place in the queue.
param([int]$shell, [string]$who, [switch]$watch)
$root = Split-Path $PSScriptRoot
if (-not $watch) {
    $i = New-Object System.Diagnostics.ProcessStartInfo "powershell.exe", "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`" -shell $shell -who `"$who`" -watch"
    $i.UseShellExecute = $false
    $i.CreateNoWindow = $true
    [void][System.Diagnostics.Process]::Start($i)
    exit
}
Wait-Process -Id $shell -Timeout 2400 -ErrorAction SilentlyContinue
if (Get-Process -Id $shell -ErrorAction SilentlyContinue) { exit }
Start-Sleep 2
$meeting = "$root\target\meeting"
if (Test-Path "$meeting\pids") {
    $ids = (Get-Content "$meeting\pids") -split " "
    Get-CimInstance Win32_Process -Filter "ProcessId=$([int]$ids[0]) or ProcessId=$([int]$ids[1])" |
        Where-Object { $_.ExecutablePath -eq "$meeting\cue.exe" -or $_.CommandLine -like "*checks?speak.ps1*" } |
        ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
    Remove-Item "$meeting\pids"
}
# "held" is there only while the meeting holds a turn that it took itself, and says which.
if (Test-Path "$meeting\held") {
    if ((Test-Path "$root\target\turn\who") -and (Get-Content "$root\target\turn\who") -eq (Get-Content "$meeting\held")) {
        Remove-Item "$root\target\turn\who"
        Remove-Item "$root\target\turn"
    }
    Remove-Item "$meeting\held"
}
if ((Test-Path "$root\target\turn.next") -and (Get-Content "$root\target\turn.next") -eq $who) { Remove-Item "$root\target\turn.next" }
