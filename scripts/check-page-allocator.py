"""Check the test-page-allocator BIOS image against each guest's handoff map."""

from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
PAGE_SIZE = 4096
QEMU = shutil.which("qemu-system-x86_64") or r"C:\msys64\ucrt64\bin\qemu-system-x86_64.exe"


def check(cpu):
    with tempfile.TemporaryDirectory() as directory:
        log = Path(directory) / "serial.log"
        vm = subprocess.Popen([
            QEMU, "-machine", "pc", "-cpu", cpu, "-m", "32", "-display", "none",
            "-monitor", "none", "-no-reboot", "-serial", f"file:{log}",
            "-drive", "format=raw,if=ide,snapshot=on,file=build/aunivra-page-allocator.img",
        ], cwd=ROOT)
        try:
            deadline = time.monotonic() + 60
            while time.monotonic() < deadline and vm.poll() is None:
                data = log.read_bytes() if log.exists() else b""
                if b"AUNIVRA: IDENTITY_MAP_REMOVED" in data:
                    break
                time.sleep(0.1)
            else:
                raise RuntimeError(f"{cpu}: boot failed or timed out")
        finally:
            vm.kill()
            vm.wait()

    regions = re.findall(rb"AUNIVRA: MMAP base=(0x\w+) len=(0x\w+) type=(0x\w+)", data)
    ranges = []
    for fields in regions:
        base, length, kind = (int(field, 16) for field in fields)
        if kind == 1:  # Boot protocol MemoryType::Usable
            start = (base + PAGE_SIZE - 1) // PAGE_SIZE * PAGE_SIZE
            end = (base + length) // PAGE_SIZE * PAGE_SIZE
            ranges.append(range(start, end, PAGE_SIZE))
    expected = max(ranges, key=len)
    lines = data.splitlines()
    start = lines.index(b"AUNIVRA: PAGE_ALLOC_EXHAUSTED") - len(expected)
    if not expected or start < 0 or sum(line.startswith(b"AUNIVRA: PAGE_ALLOC=")
                                         for line in lines) != len(expected):
        raise RuntimeError(f"{cpu}: allocation count mismatch")
    for address, line in zip(expected, lines[start:]):
        if line != f"AUNIVRA: PAGE_ALLOC=0x{address:016x}".encode():
            raise RuntimeError(f"{cpu}: expected page {address:#x}, got {line!r}")
    print(f"{cpu}: {len(expected)} pages verified, then exhaustion")


if __name__ == "__main__":
    for cpu_model in ("max", "pentium3"):
        check(cpu_model)
