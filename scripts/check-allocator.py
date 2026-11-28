"""Exercise physical allocator boundaries and RAM ownership in QEMU."""

import re
import subprocess
import importlib.util
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("check_boot", ROOT / "scripts/check-boot.py")
check_boot = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check_boot)

BUILD = ROOT / "build"
QEMU = Path("C:/msys64/ucrt64/bin/qemu-system-x86_64.exe")
OVMF = Path("C:/msys64/ucrt64/share/qemu/edk2-x86_64-code.fd")
IMAGE = "aunivra-hybrid-allocator.img"
RAM_BUDGET = 32 * 1024 * 1024


def fields(line):
    return {key: int(value, 16) for key, value in re.findall(r"([a-z_]+)=0x([0-9a-fA-F]+)", line)}


def marker(log, prefix):
    return next((line for line in log.splitlines() if prefix in line), None)


def main():
    subprocess.run(
        ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
         str(ROOT / "scripts/build-hybrid.ps1"), "-TestAllocator"],
        cwd=ROOT,
        check=True,
    )
    for mode in ("max", "pentium2", "uefi"):
        memory_mb = 64 if mode == "uefi" else 32
        with check_boot.Machine(
            mode, IMAGE, f"allocator-{mode}", QEMU, OVMF, memory_mb=memory_mb
        ) as vm:
            log = vm.wait(
                lambda: vm.serial()
                if "AUNIVRA: MEMORY_AFTER_TEARDOWN" in vm.serial()
                else None
            )
            assert "AUNIVRA: PAGE_ALLOCATOR_TESTS_OK" in log
            assert "AUNIVRA: KERNEL_ENTRY" in log
            assert "AUNIVRA: PANIC" not in log

            ready = marker(log, "AUNIVRA: PAGE_ALLOCATOR_READY")
            summary = marker(log, "AUNIVRA: MMAP_TOTAL")
            after = marker(log, "AUNIVRA: MEMORY_AFTER_TEARDOWN")
            assert ready and summary and after
            allocator = fields(ready)
            handoff = fields(summary)
            steady = fields(after)
            assert allocator["managed"] == allocator["usable"] + allocator["reclaimable"]
            assert steady["reclaimed"] == allocator["reclaimable"]
            assert steady["owned_total"] <= RAM_BUDGET, (mode, steady)
            assert handoff["owned_tracked"] <= RAM_BUDGET, (mode, handoff)
            handoff_plus_reclaimable = (
                handoff["owned_tracked"] + handoff["loader_reclaimable_classified"]
            )
            print(
                f"PASS allocator {mode} ({memory_mb} MiB QEMU RAM): "
                f"steady_owned={steady['owned_total']} handoff_owned={handoff['owned_tracked']} "
                f"loader_reclaimable={handoff['loader_reclaimable_classified']} "
                f"handoff_plus_reclaimable={handoff_plus_reclaimable} "
                f"reclaimed={steady['reclaimed']}",
                flush=True,
            )


if __name__ == "__main__":
    main()
