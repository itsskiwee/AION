"""Boot built regression images and verify serial, idle, and framebuffer output."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import socket
import struct
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
BUILD = ROOT / "build"
QEMU_DIR = Path("C:/msys64/ucrt64")
FONT = (ROOT / "crates/kernel/src/font8x16.bin").read_bytes()


class Machine:
    def __init__(self, mode, image, log, qemu, ovmf, *, debugger=False, serial=True,
                 no_8042=False):
        self.log = BUILD / f"{log}.log"
        self.log.unlink(missing_ok=True)
        address = self.free_address()
        if debugger:
            self.gdb_address = self.free_address()
            gdb_host, gdb_port = self.gdb_address
            debug_args = ["-gdb", f"tcp:{gdb_host}:{gdb_port}", "-qtest", "stdio"]
        else:
            debug_args = []
        firmware = (
            ["-machine", "q35", "-m", "128", "-drive",
             f"if=pflash,format=raw,readonly=on,file={ovmf}"]
            if mode == "uefi"
            else ["-machine", "pc" + (",i8042=off" if no_8042 else ""),
                  "-cpu", mode, "-m", "32", "-boot", "c"]
        )
        self.process = subprocess.Popen(
            [qemu, *firmware, "-drive", f"format=raw,file={image},snapshot=on",
             "-display", "none", "-no-reboot", "-serial", f"file:{self.log}" if serial else "none",
             "-qmp", f"tcp:{address[0]}:{address[1]},server=on,wait=off", *debug_args],
            cwd=BUILD,
            stdin=subprocess.PIPE if debugger else None,
            stdout=subprocess.PIPE if debugger else None,
        )
        try:
            self.socket = self.wait(lambda: self.connect(address))
            self.stream = self.socket.makefile("rwb")
            self.stream.readline()
            self.qmp("qmp_capabilities")
        except BaseException:
            self.process.kill()
            self.process.wait()
            raise

    @staticmethod
    def free_address():
        with socket.socket() as port:
            port.bind(("127.0.0.1", 0))
            return port.getsockname()

    @staticmethod
    def connect(address):
        try:
            connection = socket.create_connection(address, 0.5)
            connection.settimeout(5)
            return connection
        except (ConnectionRefusedError, TimeoutError):
            return None

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.stream.close()
        self.socket.close()
        if self.process.poll() is None:
            self.process.terminate()
        self.process.wait(timeout=5)
        if self.process.stdin:
            self.process.stdin.close()
            self.process.stdout.close()

    def serial(self):
        return self.log.read_text(errors="replace") if self.log.exists() else ""

    def wait(self, predicate):
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline and self.process.poll() is None:
            result = predicate()
            if result:
                return result
            time.sleep(0.025)
        raise AssertionError(f"{self.log.name}: timed out or reset\n{self.serial()}")

    def qmp(self, command, **args):
        self.stream.write(json.dumps({"execute": command, "arguments": args}).encode() + b"\n")
        self.stream.flush()
        while True:
            reply = json.loads(self.stream.readline())
            if "return" in reply:
                return reply["return"]
            if "error" in reply:
                raise AssertionError(reply["error"])

    def hmp(self, command):
        return self.qmp("human-monitor-command", **{"command-line": command})

    def idle(self):
        self.wait(lambda: re.search(r"HLT=1", self.hmp("info registers")))

    def key(self, key):
        self.hmp(f"sendkey {key} 5")
        time.sleep(0.04)

    def qtest(self, command):
        self.process.stdin.write(command.encode() + b"\n")
        self.process.stdin.flush()
        status, *values = self.process.stdout.readline().split()
        assert status == b"OK", (command, status, values)
        return values

    def scancode(self, byte):
        self.qtest("outb 0x64 0xd2")
        self.qtest(f"outb 0x60 {byte:#x}")

    def screenshot(self, name):
        path = BUILD / f"{name}.ppm"
        self.qmp("screendump", filename=path.name)
        with path.open("rb") as image:
            assert image.readline() == b"P6\n"
            width, height = map(int, image.readline().split())
            assert image.readline() == b"255\n"
            pixels = image.read()
        assert len(pixels) == width * height * 3
        return width, height, pixels


def glyph(screen, column, row, char):
    width, _, pixels = screen
    for dy, bits in enumerate(FONT[ord(char) * 16:ord(char) * 16 + 16]):
        for dx in range(8):
            offset = ((row * 16 + dy) * width + column * 8 + dx) * 3
            color = 0xaa if bits & (0x80 >> dx) else 0
            assert pixels[offset:offset + 3] == bytes([color]) * 3, (column, row, char)


def check_console(vm, mode):
    text = vm.wait(lambda: "AUNIVRA: KEYBOARD_READY" in vm.serial() and vm.serial())
    for marker in ("KERNEL_ENTRY", "BOOT_INFO_OK", "FRAMEBUFFER_READY", "IDENTITY_MAP_REMOVED"):
        assert f"AUNIVRA: {marker}" in text
    vm.idle()
    screen = vm.screenshot(f"idle-{mode}")
    glyph(screen, 0, 4, ">")
    glyph(screen, 2, 4, " ")
    for key in ("a", "b", "backspace"):
        vm.key(key)
        vm.idle()
    screen = vm.screenshot(f"echo-{mode}")
    glyph(screen, 2, 4, "a")
    glyph(screen, 3, 4, " ")

    columns = screen[0] // 8
    for _ in range(columns - 3):
        vm.key("a")
    vm.key("b")
    vm.idle()
    screen = vm.screenshot(f"wrap-{mode}")
    glyph(screen, columns - 1, 4, "a")
    glyph(screen, 0, 5, "b")
    vm.key("backspace")
    vm.key("backspace")
    vm.idle()
    screen = vm.screenshot(f"erase-{mode}")
    glyph(screen, 0, 5, " ")
    glyph(screen, columns - 1, 4, " ")

    rows = screen[1] // 16
    for _ in range(rows + 3):
        vm.key("ret")
    vm.idle()
    screen = vm.screenshot(f"scroll-{mode}")
    for row in range(rows):
        glyph(screen, 0, row, ">")
        glyph(screen, 2, row, " ")
        glyph(screen, columns - 1, row, " ")
    assert "AUNIVRA: KEYBOARD_DATA_ERROR" not in vm.serial()
    assert "AUNIVRA: EXCEPTION" not in vm.serial()


def check_idle_edge(vm, mode):
    vm.wait(lambda: "AUNIVRA: KEYBOARD_READY" in vm.serial())
    vm.idle()
    registers = vm.hmp("info registers")
    # HLT saves the next IP. The preceding two bytes must be STI; HLT.
    address = int(re.search(r"(?:RIP|EIP)=([0-9a-f]+)", registers)[1], 16) - 2
    with socket.create_connection(vm.gdb_address, 5) as connection, connection.makefile("rb") as rsp:
        def reply():
            assert rsp.read(1) == b"$"
            data = bytearray()
            while (byte := rsp.read(1)) != b"#":
                assert byte
                data += byte
            assert int(rsp.read(2), 16) == sum(data) % 256
            connection.sendall(b"+")
            return data

        def packet(command, receive=True):
            data = command.encode()
            connection.sendall(b"$" + data + b"#" + f"{sum(data) % 256:02x}".encode())
            assert rsp.read(1) == b"+"
            return reply() if receive else None

        packet("?")
        assert packet(f"m{address:x},2") == b"fbf4"
        assert packet(f"Z1,{address:x},1") == b"OK"
        packet("c", receive=False)
        vm.hmp("sendkey a 5")
        assert reply().startswith((b"T05", b"S05"))
        # Inject Set 1 make code B into the 8042 output buffer with IF clear.
        vm.scancode(0x30)
        assert packet(f"z1,{address:x},1") == b"OK"
        packet("c", receive=False)
        vm.idle()
        screen = vm.screenshot(f"idle-edge-{mode}")
        glyph(screen, 2, 4, "a")
        glyph(screen, 3, 4, "b")

    # Translated Set 1 Print Screen make/break contains extended fake Shift
    # bytes. Check ordinary make/break and real Shift across both sequences.
    for byte in (0xe0, 0x2a, 0xe0, 0x37, 0x2e, 0xae,
                 0x2a, 0xe0, 0xb7, 0xe0, 0xaa, 0x20, 0xa0, 0xaa, 0x12, 0x92):
        vm.scancode(byte)
        vm.wait(lambda: not (int(vm.qtest("inb 0x64")[0], 16) & 1))
        vm.idle()
    screen = vm.screenshot(f"scancodes-{mode}")
    for column, char in enumerate("abcDe ", start=2):
        glyph(screen, column, 4, char)

    # Pause is a six-byte sequence in translated Set 1. None of its bytes
    # should become key events, and decoding must resume at the next byte.
    for byte in (0xe1, 0x1d, 0x45, 0xe1, 0x9d, 0xc5, 0x2e, 0xae):
        vm.scancode(byte)
        vm.wait(lambda: not (int(vm.qtest("inb 0x64")[0], 16) & 1))
        vm.idle()
    screen = vm.screenshot(f"malformed-{mode}")
    glyph(screen, 8, 4, "c")
    glyph(screen, 9, 4, " ")
    assert "AUNIVRA: KEYBOARD_DATA_ERROR" not in vm.serial()

    # Fill the 15-event ring while the guest is stopped, then resume and
    # verify overflow is reported and queued events remain consumable.
    vm.hmp("stop")
    for _ in range(20):
        vm.scancode(0x1e)
        vm.scancode(0x9e)
    vm.hmp("cont")
    vm.wait(lambda: "AUNIVRA: KEYBOARD_QUEUE_OVERFLOW" in vm.serial())
    vm.key("ret")
    vm.wait(lambda: vm.serial().count("AUNIVRA: KEYBOARD_QUEUE_OVERFLOW") >= 2)
    assert "AUNIVRA: EXCEPTION" not in vm.serial()



def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--qemu", default=shutil.which("qemu-system-x86_64") or
                        QEMU_DIR / "bin/qemu-system-x86_64.exe")
    parser.add_argument("--ovmf", default=os.environ.get("AUNIVRA_OVMF_CODE") or
                        QEMU_DIR / "share/qemu/edk2-x86_64-code.fd")
    args = parser.parse_args()
    for mode in ("max", "pentium2", "uefi"):
        with Machine(mode, "aunivra-hybrid.img", f"release-{mode}", args.qemu, args.ovmf) as vm:
            check_console(vm, mode)
        with Machine(mode, "aunivra-hybrid-exception.img", f"exception-{mode}",
                     args.qemu, args.ovmf) as vm:
            marker = "AUNIVRA: EXCEPTION vector=0x0000000000000006"
            vm.wait(lambda: marker in vm.serial())
            assert vm.serial().index("IDENTITY_MAP_REMOVED") < vm.serial().index(marker)
            assert "KEYBOARD_READY" not in vm.serial()
            vm.idle()
        with Machine(mode, "aunivra-hybrid.img", f"idle-edge-{mode}",
                     args.qemu, args.ovmf, debugger=True) as vm:
            check_idle_edge(vm, mode)
        print(f"PASS {mode}", flush=True)
    with Machine("max", "aunivra-hybrid.img", "no-8042", args.qemu, args.ovmf,
                 no_8042=True) as vm:
        text = vm.wait(lambda: "AUNIVRA: KEYBOARD_UNAVAILABLE" in vm.serial()
                       and vm.serial())
        assert "AUNIVRA: IDLE" in text
        vm.wait(lambda: "AUNIVRA: TIMER_TICK" in vm.serial())
        vm.wait(lambda: vm.serial().count("AUNIVRA: TIMER_ALIVE") >= 2)
        vm.idle()
        print("PASS BIOS without 8042", flush=True)
    with Machine("max", "aunivra-hybrid.img", "no-com1", args.qemu, args.ovmf,
                 serial=False) as vm:
        def prompt_visible():
            try:
                glyph(vm.screenshot("no-com1"), 0, 4, ">")
            except (AssertionError, ValueError):
                return False
            return True
        vm.wait(prompt_visible)
        vm.idle()
        print("PASS BIOS without COM1", flush=True)
    for case, marker in (("exact", "KEYBOARD_READY"), ("overflow", "BIOS_ERROR=0xB004")):
        with Machine("max", f"aunivra-bios-e820-{case}.img", f"e820-{case}",
                     args.qemu, args.ovmf) as vm:
            vm.wait(lambda: marker in vm.serial())
            if case == "overflow":
                assert "KERNEL_ENTRY" not in vm.serial()
            print(f"PASS E820 {case}", flush=True)

    bios = (BUILD / "aunivra-bios.img").read_bytes()
    broken = bytearray(bios)
    # Locate the x86-64 BIOS disk address packet in stage 2.
    dap_offset = bios.index(bytes.fromhex("00000010") + struct.pack("<Q", 17), 512, 17 * 512)
    struct.pack_into("<Q", broken, dap_offset + 4, len(bios) // 512)
    for case, image, marker in (
        ("stage2", bios[:512], "BIOS_ERROR=0xB001"),
        ("kernel", broken, "BIOS_ERROR=0xB003"),
    ):
        path = BUILD / f"bios-invalid-{case}.img"
        path.write_bytes(image)
        with Machine("max", path.name, path.stem, args.qemu, args.ovmf) as vm:
            vm.wait(lambda: marker in vm.serial())
            assert "KERNEL_ENTRY" not in vm.serial()
            print(f"PASS BIOS bad {case} read", flush=True)


if __name__ == "__main__":
    main()
