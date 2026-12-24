# Seconds since anyone last touched the PC. Ask this before a step that shows a window.
Add-Type 'using System;using System.Runtime.InteropServices;public class I{[StructLayout(LayoutKind.Sequential)]public struct L{public uint s,t;}[DllImport("user32.dll")]public static extern bool GetLastInputInfo(ref L l);public static int S(){L l=new L();l.s=8;GetLastInputInfo(ref l);return (int)((uint)(Environment.TickCount-(int)l.t)/1000);}}'
[I]::S()
