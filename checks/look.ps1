# Every 100 ms: where Cue's window is, whether it is hidden from capture, and what is in front. Presses nothing, moves nothing.
param([int]$cue, [int]$seconds)
Add-Type @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public class W {
  public delegate bool P(IntPtr h, IntPtr l); [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] public static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool GetWindowDisplayAffinity(IntPtr h, out uint a);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern IntPtr GetWindowLongPtr(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  public static List<string> Of(uint pid) { var o = new List<string>(); EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid && IsWindowVisible(h)) { R r; uint a; GetWindowRect(h, out r); GetWindowDisplayAffinity(h, out a); var s = new StringBuilder(99); GetWindowText(h, s, 99);
    long x = GetWindowLongPtr(h, -20).ToInt64(); o.Add(s + " " + r.l + "," + r.t + " " + (r.r - r.l) + "x" + (r.b - r.t) + " affinity " + a + (( x & 8) != 0 ? " topmost" : " NOT TOPMOST") + ((x & 0x08000000) != 0 ? " noactivate" : " CAN ACTIVATE") + ((x & 0x80) != 0 ? " toolwindow" : " IN ALT-TAB")); } return true; }, IntPtr.Zero); return o; }
  public static uint Front() { uint p; GetWindowThreadProcessId(GetForegroundWindow(), out p); return p; }
}
'@
[void][W]::SetProcessDpiAwarenessContext([IntPtr](-4))
$t = [Diagnostics.Stopwatch]::StartNew(); $last = ''; $front = 0
while ($t.Elapsed.TotalSeconds -lt $seconds) {
  if ([W]::Front() -eq $cue) { $front++ }
  $now = ([W]::Of($cue)) -join ' ; '
  if ($now -ne $last) { '{0,6:N2}  {1}' -f $t.Elapsed.TotalSeconds, $(if ($now) { $now } else { '(no visible window)' }); $last = $now }
  Start-Sleep -Milliseconds 100
}
"Cue was the window in front in $front checks"
