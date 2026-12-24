# For checks/hour.ts: once a minute, what Cue and its browser processes hold, and what the PC is doing. Ends with its parent, or after -most seconds.
param([int]$cue, [int]$parent, [string]$out, [int]$most = 4000, [int]$every = 60)
$ErrorActionPreference = "SilentlyContinue"
"seconds,processes,private MB,working MB,handles,cpu seconds,load %,free MB,busiest other" | Set-Content -Encoding ascii $out
$start = Get-Date
$before = @{}
while ((Get-Process -Id $parent) -and ((Get-Date) - $start).TotalSeconds -lt $most) {
    # Cue and everything it started, and what those started.
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
    $mine = New-Object System.Collections.Generic.HashSet[int]
    [void]$mine.Add($cue)
    do { $n = $mine.Count; foreach ($p in $all) { if ($mine.Contains([int]$p.ParentProcessId)) { [void]$mine.Add([int]$p.ProcessId) } } } while ($mine.Count -gt $n)
    $procs = @(Get-Process -Id @($mine))
    if (-not $procs.Count) { break }
    $load = (Get-CimInstance Win32_Processor | Measure-Object LoadPercentage -Average).Average
    $free = [int]((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1024)
    $now = @{}; $busiest = ""; $top = 0
    foreach ($p in Get-Process) { $now[$p.Id] = $p.CPU; if (-not $mine.Contains($p.Id) -and $before.ContainsKey($p.Id)) { $d = $p.CPU - $before[$p.Id]; if ($d -gt $top) { $top = $d; $busiest = $p.ProcessName + " " + [int](100 * $d / $every) + "% of a core" } } }
    $before = $now
    $row = @([int]((Get-Date) - $start).TotalSeconds, $procs.Count, [int](($procs | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB), [int](($procs | Measure-Object WorkingSet64 -Sum).Sum / 1MB),
        ($procs | Measure-Object HandleCount -Sum).Sum, [int](($procs | Measure-Object CPU -Sum).Sum), [int]$load, $free, $busiest)
    ($row -join ",") | Add-Content -Encoding ascii $out
    $next = $every - (((Get-Date) - $start).TotalSeconds % $every)
    Start-Sleep -Milliseconds ([int](1000 * $next))
}
