# The quiet player for checks/meeting.ts: one process that Cue listens to for a whole meeting.
# Prints its process id, then plays each file named on a line of its input. A line "noise <file>" loops that file behind them,
# from a child of this process. It ends when the input closes.
[Console]::Out.WriteLine("pid $PID")
$noise = $null
while ($true) {
    $file = [Console]::In.ReadLine()
    if (-not $file) { break }
    if ($file.StartsWith("noise ")) {
        $i = New-Object System.Diagnostics.ProcessStartInfo "powershell.exe", "-NoProfile -ExecutionPolicy Bypass -File `"$PSScriptRoot\noise.ps1`" `"$($file.Substring(6))`" $PID"
        $i.UseShellExecute = $false
        $noise = [System.Diagnostics.Process]::Start($i)
        continue
    }
    $p = New-Object System.Media.SoundPlayer $file
    $p.Load()
    [Console]::Out.WriteLine("start")
    $p.PlaySync()
    [Console]::Out.WriteLine("done")
}
if ($noise -and -not $noise.HasExited) { $noise.Kill() }
