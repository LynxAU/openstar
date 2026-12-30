"""Puts the function names and lines into a crash file of a Windows release build.

    python tools/read_crash.py <file.crash.txt> <openstar.pdb, or a folder to look for it in>

The crash file has only addresses, as players do not get the .pdb. It names its build by the id the linker gave the
.exe and the .pdb alike, so of a folder with the .pdb of many builds the right one is taken. Each release has its own
as openstar-<version>-x86_64-pc-windows-msvc-pdb.zip; unpack it first. Runs on Windows (it asks dbghelp.dll).
"""

import ctypes as c
import re
import sys
import uuid
from ctypes import wintypes as w
from pathlib import Path

PROCESS = w.HANDLE(1)  # Any number of our own: no process is looked into.
IMAGE_SIZE = 1 << 30  # More than the .exe takes.
MAX_NAME = 2000


class IndexInfo(c.Structure):  # SYMSRV_INDEX_INFOW
    _fields_ = [("size_of", w.DWORD), ("file", w.WCHAR * 261), ("stripped", w.BOOL), ("timestamp", w.DWORD),
                ("size", w.DWORD), ("dbg_file", w.WCHAR * 261), ("pdb_file", w.WCHAR * 261), ("guid", c.c_ubyte * 16),
                ("sig", w.DWORD), ("age", w.DWORD)]


class Symbol(c.Structure):  # SYMBOL_INFOW
    _fields_ = [("size_of", w.ULONG), ("type_index", w.ULONG), ("reserved", c.c_uint64 * 2), ("index", w.ULONG),
                ("size", w.ULONG), ("mod_base", c.c_uint64), ("flags", w.ULONG), ("value", c.c_uint64),
                ("address", c.c_uint64), ("register", w.ULONG), ("scope", w.ULONG), ("tag", w.ULONG),
                ("name_len", w.ULONG), ("max_name_len", w.ULONG), ("name", w.WCHAR * MAX_NAME)]


class Line(c.Structure):  # IMAGEHLP_LINEW64
    _fields_ = [("size_of", w.DWORD), ("key", c.c_void_p), ("number", w.DWORD), ("file", w.LPWSTR),
                ("address", c.c_uint64)]


def load_dbghelp():
    d = c.WinDLL("dbghelp", use_last_error=True)
    u64, ptr = c.c_uint64, c.c_void_p
    for name, result, args in [
        ("SymInitializeW", w.BOOL, [w.HANDLE, w.LPCWSTR, w.BOOL]),
        ("SymSrvGetFileIndexInfoW", w.BOOL, [w.LPCWSTR, ptr, w.DWORD]),
        ("SymLoadModuleExW", u64, [w.HANDLE, w.HANDLE, w.LPCWSTR, w.LPCWSTR, u64, w.DWORD, ptr, w.DWORD]),
        ("SymAddrIncludeInlineTrace", w.DWORD, [w.HANDLE, u64]),
        ("SymQueryInlineTrace", w.BOOL, [w.HANDLE, u64, w.DWORD, u64, u64, ptr, ptr]),
        ("SymFromInlineContextW", w.BOOL, [w.HANDLE, u64, w.ULONG, ptr, ptr]),
        ("SymGetLineFromInlineContextW", w.BOOL, [w.HANDLE, u64, w.ULONG, u64, ptr, ptr]),
        ("SymFromAddrW", w.BOOL, [w.HANDLE, u64, ptr, ptr]),
        ("SymGetLineFromAddrW64", w.BOOL, [w.HANDLE, u64, ptr, ptr]),
    ]:
        f = getattr(d, name)
        f.restype, f.argtypes = result, args
    d.SymSetOptions(0x2 | 0x10)  # SYMOPT_UNDNAME | SYMOPT_LOAD_LINES
    return d


def build_of(d, pdb):
    info = IndexInfo(size_of=c.sizeof(IndexInfo))
    if not d.SymSrvGetFileIndexInfoW(str(pdb), c.byref(info), 0):
        return None
    return str(uuid.UUID(bytes_le=bytes(info.guid)))


def names_at(d, address):
    """The function at `address` and where in it, after those inlined there, the innermost first."""
    found = []

    def add(symbol_call, line_call):
        symbol = Symbol(size_of=Symbol.name.offset + 4, max_name_len=MAX_NAME)
        line, past, past_line = Line(size_of=c.sizeof(Line)), c.c_uint64(), w.DWORD()
        if symbol_call(c.byref(past), c.byref(symbol)):
            where = f"{line.file}:{line.number}" if line_call(c.byref(past_line), c.byref(line)) else None
            found.append((symbol.name, where))

    context, index = w.DWORD(), w.DWORD()
    inlined = d.SymAddrIncludeInlineTrace(PROCESS, address)
    if inlined and d.SymQueryInlineTrace(PROCESS, address, 0, address, address, c.byref(context), c.byref(index)):
        for i in range(context.value, context.value + inlined):
            add(lambda past, s: d.SymFromInlineContextW(PROCESS, address, i, past, s),
                lambda past, l: d.SymGetLineFromInlineContextW(PROCESS, address, i, 0, past, l))
    add(lambda past, s: d.SymFromAddrW(PROCESS, address, past, s),
        lambda past, l: d.SymGetLineFromAddrW64(PROCESS, address, past, l))
    return found


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    text = Path(sys.argv[1]).read_text(encoding="utf-8")
    place = Path(sys.argv[2])
    head = re.search(r"^build: ([0-9a-f-]{36}), loaded at (0x[0-9a-f]+)", text, re.M)
    if not head:
        sys.exit("the crash file does not name its build: it is from another system or an older version")
    build, base = head[1], int(head[2], 16)

    d = load_dbghelp()
    pdbs = sorted(place.rglob("*.pdb")) if place.is_dir() else [place]
    pdb = next((p for p in pdbs if build_of(d, p) == build), None)
    if not pdb:
        sys.exit(f"no .pdb of build {build} among the {len(pdbs)} at {place}")
    if not d.SymInitializeW(PROCESS, None, False):
        sys.exit(f"SymInitialize: {c.WinError(c.get_last_error())}")
    if not d.SymLoadModuleExW(PROCESS, None, str(pdb), None, base, IMAGE_SIZE, None, 0):
        sys.exit(f"cannot load {pdb}: {c.WinError(c.get_last_error())}")

    sys.stdout.reconfigure(encoding="utf-8")
    print(f"(read with {pdb})")
    for line in text.splitlines():
        frame = re.match(r"\s*\d+:\s+(0x[0-9a-f]+) - ", line)
        address = int(frame[1], 16) if frame else 0
        # A frame's address is where its call returns to, which may be past the caller's last line: look before it.
        names = names_at(d, address - 1) if base <= address < base + IMAGE_SIZE else []
        if not names:
            print(line)
        for i, (name, where) in enumerate(names):
            print((frame[0] if i == 0 else " " * len(frame[0])) + name)
            if where:
                print(" " * len(frame[0]) + "    at " + where)


if __name__ == "__main__":
    main()
