"""Runs a program on a desktop of its own, which is on no monitor: python apart.py <program> <arguments>

Whatever it opens is a real window there, for Windows too, but nobody sees it and it can't take the focus, the keyboard or the mouse from the person at
the PC. It's for windows that Windows places itself, such as the file picker. A screen capture doesn't see this desktop, so it proves nothing about a share.
Everything that was started ends together with this script.
"""
import ctypes, os, shutil, subprocess, sys
from ctypes import wintypes as w

k, u = ctypes.WinDLL("kernel32", use_last_error=True), ctypes.WinDLL("user32", use_last_error=True)
for f, kind in ((u.CreateDesktopW, w.HANDLE), (k.CreateJobObjectW, w.HANDLE), (k.GetStdHandle, w.HANDLE)):
    f.restype = kind


class Start(ctypes.Structure):
    _fields_ = [("cb", w.DWORD), ("reserved", w.LPWSTR), ("desktop", w.LPWSTR), ("title", w.LPWSTR), ("numbers", w.DWORD * 7), ("flags", w.DWORD), ("show", w.WORD), ("more", w.WORD), ("more2", ctypes.c_void_p), ("std", w.HANDLE * 3)]


class Limits(ctypes.Structure):
    _fields_ = [("times", ctypes.c_int64 * 2), ("flags", w.DWORD), ("sizes", ctypes.c_size_t * 2), ("active", w.DWORD), ("affinity", ctypes.c_size_t), ("priority", w.DWORD * 2), ("io", ctypes.c_uint64 * 6), ("memory", ctypes.c_size_t * 4)]


def must(ok, what):
    if not ok:
        sys.exit(f"NOT RUN: {what}, Windows error {ctypes.get_last_error()}")
    return ok


name = f"cue-check-{os.getpid()}"
desk = must(u.CreateDesktopW(name, None, None, 0, 0x10000000, None), "no desktop of its own")
job = must(k.CreateJobObjectW(None, None), "no job")
limits = Limits(flags=0x2000)  # everything ends when the last handle of the job is closed, also if this script is stopped
must(k.SetInformationJobObject(w.HANDLE(job), 9, ctypes.byref(limits), ctypes.sizeof(limits)), "the job can't be set")
std = [k.GetStdHandle(w.DWORD(n)) for n in (-10 & 0xffffffff, -11 & 0xffffffff, -12 & 0xffffffff)]
for h in std:
    k.SetHandleInformation(w.HANDLE(h), 1, 1)
start, made = Start(desktop=name, flags=0x100, std=(w.HANDLE * 3)(*std)), (w.HANDLE * 3)()  # process, thread, and the two numbers
start.cb = ctypes.sizeof(start)
line = ctypes.create_unicode_buffer(subprocess.list2cmdline([shutil.which(sys.argv[1]) or sys.argv[1], *sys.argv[2:]]))
must(k.CreateProcessW(None, line, None, None, True, 0x4 | 0x08000000, None, None, ctypes.byref(start), made), "it didn't start")
must(k.AssignProcessToJobObject(w.HANDLE(job), w.HANDLE(made[0])), "it isn't in the job")
k.ResumeThread(w.HANDLE(made[1]))
code = w.DWORD(1)
k.WaitForSingleObject(w.HANDLE(made[0]), w.DWORD(0xffffffff))
k.GetExitCodeProcess(w.HANDLE(made[0]), ctypes.byref(code))
sys.exit(code.value)
