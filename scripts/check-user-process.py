"""Verify user ELF loading, ring-3 syscalls, isolation, and fault cleanup."""
import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
BUILD = ROOT / "build"
QEMU = shutil.which("qemu-system-x86_64") or r"C:\msys64\ucrt64\bin\qemu-system-x86_64.exe"
OVMF = os.environ.get("AUNIVRA_OVMF_CODE") or r"C:\msys64\ucrt64\share\qemu\edk2-x86_64-code.fd"
spec = importlib.util.spec_from_file_location("check_boot", ROOT / "scripts/check-boot.py")
check_boot = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = check_boot
spec.loader.exec_module(check_boot)


def boot(mode: str, image: str, label: str, expected: tuple[str, ...], forbidden: tuple[str, ...] = ()) -> None:
    with check_boot.Machine(mode, image, label, QEMU, OVMF) as vm:
        text = vm.wait(lambda: all(marker in vm.serial() for marker in expected) or
                       any(marker in vm.serial() for marker in forbidden))
        serial = vm.serial()
        missing = [marker for marker in expected if marker not in serial]
        if missing:
            raise AssertionError(f"{label}: missing {missing}\n{serial}")
        present = [marker for marker in forbidden if marker in serial]
        if present:
            raise AssertionError(f"{label}: unexpected {present}\n{serial}")
        if text is None:
            raise AssertionError(f"{label}: serial capture failed")


def main() -> None:
    success = (
        "AUNIVRA: USER_FILE_LOADED",
        "AUNIVRA: USER_ADDRESS_SPACE_READY",
        "AUNIVRA: USER_PROCESS_ENTER",
        "AUNIVRA: USER_OUTPUT AUNIVRA: USER_HELLO\n",
        "AUNIVRA: USER_EXIT status=0x0000000000000000",
        "AUNIVRA: USER_PROCESS_RETURNED",
        "AUNIVRA: USER_MEMORY_RECLAIMED",
    )
    boot("max", "aunivra-hybrid.img", "user-bios", success,
         ("AUNIVRA: EXCEPTION", "AUNIVRA: PANIC", "USER_MEMORY_LEAK"))
    boot("uefi", "aunivra-hybrid.img", "user-uefi", success,
         ("AUNIVRA: EXCEPTION", "AUNIVRA: PANIC", "USER_MEMORY_LEAK"))

    subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                    str(ROOT / "scripts/build-hybrid.ps1"), "-TestUserFault"], check=True, cwd=ROOT)
    boot("max", "aunivra-hybrid-user-fault.img", "user-divide-fault",
         ("AUNIVRA: USER_FAULT vector=0x0000000000000000",
          "AUNIVRA: USER_PROCESS_RETURNED", "AUNIVRA: USER_MEMORY_RECLAIMED"),
         ("AUNIVRA: EXCEPTION", "AUNIVRA: PANIC", "USER_MEMORY_LEAK"))
    boot("uefi", "aunivra-hybrid-user-fault.img", "user-divide-fault-uefi",
         ("AUNIVRA: USER_FAULT vector=0x0000000000000000",
          "AUNIVRA: USER_PROCESS_RETURNED", "AUNIVRA: USER_MEMORY_RECLAIMED"),
         ("AUNIVRA: EXCEPTION", "AUNIVRA: PANIC", "USER_MEMORY_LEAK"))

    subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                    str(ROOT / "scripts/build-hybrid.ps1"), "-TestUserIsolation"], check=True, cwd=ROOT)
    boot("max", "aunivra-hybrid-user-isolation.img", "user-kernel-isolation",
         ("AUNIVRA: USER_FAULT vector=0x000000000000000e",
          "AUNIVRA: USER_PROCESS_RETURNED", "AUNIVRA: USER_MEMORY_RECLAIMED"),
         ("AUNIVRA: EXCEPTION", "AUNIVRA: PANIC", "USER_MEMORY_LEAK"))
    boot("uefi", "aunivra-hybrid-user-isolation.img", "user-kernel-isolation-uefi",
         ("AUNIVRA: USER_FAULT vector=0x000000000000000e",
          "AUNIVRA: USER_PROCESS_RETURNED", "AUNIVRA: USER_MEMORY_RECLAIMED"),
         ("AUNIVRA: EXCEPTION", "AUNIVRA: PANIC", "USER_MEMORY_LEAK"))

    subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                    str(ROOT / "scripts/build-hybrid.ps1"), "-TestUserCodeWrite"], check=True, cwd=ROOT)
    code_write = (
        "AUNIVRA: USER_FAULT vector=0x000000000000000e",
        "AUNIVRA: USER_PROCESS_RETURNED",
        "AUNIVRA: USER_MEMORY_RECLAIMED",
    )
    boot("max", "aunivra-hybrid-user-code-write.img", "user-code-readonly", code_write,
         ("AUNIVRA: EXCEPTION", "AUNIVRA: PANIC", "USER_MEMORY_LEAK"))
    boot("uefi", "aunivra-hybrid-user-code-write.img", "user-code-readonly-uefi", code_write,
         ("AUNIVRA: EXCEPTION", "AUNIVRA: PANIC", "USER_MEMORY_LEAK"))

    for flag, image, label in (
        ("-TestUserBadElf", "aunivra-hybrid-user-bad-elf.img", "user-bad-magic"),
        ("-TestUserTruncated", "aunivra-hybrid-user-truncated.img", "user-truncated"),
    ):
        subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                        str(ROOT / "scripts/build-hybrid.ps1"), flag], check=True, cwd=ROOT)
        expected_invalid = ("AUNIVRA: USER_FILE_LOADED", "AUNIVRA: USER_ELF_INVALID")
        boot("max", image, label, expected_invalid,
             ("AUNIVRA: USER_PROCESS_ENTER", "AUNIVRA: PANIC"))
        boot("uefi", image, f"{label}-uefi", expected_invalid,
             ("AUNIVRA: USER_PROCESS_ENTER", "AUNIVRA: PANIC"))

    subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                    str(ROOT / "scripts/build-hybrid.ps1"), "-TestUserOversized"], check=True, cwd=ROOT)
    boot("max", "aunivra-hybrid-user-oversized.img", "user-oversized-bios",
         ("AUNIVRA: USER_FILE_UNAVAILABLE",), ("AUNIVRA: USER_PROCESS_ENTER",))
    boot("uefi", "aunivra-hybrid-user-oversized.img", "user-oversized-uefi",
         ("AUNIVRA: LOADER_ERROR", "USER_IMAGE_SIZE"), ("AUNIVRA: USER_PROCESS_ENTER",))

    subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                    str(ROOT / "scripts/build-hybrid.ps1"), "-TestUserFileMissing"], check=True, cwd=ROOT)
    boot("max", "aunivra-hybrid-user-missing.img", "user-file-missing",
         ("AUNIVRA: USER_FILE_UNAVAILABLE",), ("AUNIVRA: USER_PROCESS_ENTER",))
    print("PASS user process (BIOS/UEFI: syscall, exit, fault recovery, isolation, read-only code)")


if __name__ == "__main__":
    main()
