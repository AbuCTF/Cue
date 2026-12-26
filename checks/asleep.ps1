# What all programs on this PC together ask Windows for: 1 = don't sleep, 2 = leave the screen on, 3 = both. Only reads.
Add-Type -Namespace Cue -Name Power -MemberDefinition '[DllImport("powrprof.dll")] public static extern uint CallNtPowerInformation(int level, System.IntPtr inBuffer, uint inSize, out uint state, uint size);'
$state = [uint32]0; $code = [Cue.Power]::CallNtPowerInformation(16, [System.IntPtr]::Zero, 0, [ref]$state, 4)
if ($code -ne 0) { "failed $code"; exit 1 }
$state -band 3
